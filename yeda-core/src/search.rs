use crate::library::Ref;
use nucleo_matcher::pattern::{CaseMatching, Normalization, Pattern};
use nucleo_matcher::{Config, Matcher, Utf32Str};
use std::collections::HashMap;

#[derive(Debug, PartialEq)]
pub struct Query {
    pub fields: Vec<(String, String)>,
    pub free: String,
}

/// Whitespace-separated tokens; `"…"` groups words. Returns each token and whether it was quoted.
fn tokens(q: &str) -> Vec<(String, bool)> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let (mut quoted, mut in_quote) = (false, false);
    for c in q.chars() {
        match c {
            '"' => {
                in_quote = !in_quote;
                quoted = true;
            }
            c if c.is_whitespace() && !in_quote => {
                if !cur.is_empty() || quoted {
                    out.push((std::mem::take(&mut cur), quoted));
                }
                quoted = false;
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() || quoted {
        out.push((cur, quoted));
    }
    out
}

/// Field terms are `name:value`; a value of `""` means "field is empty", a leading `!` negates.
pub fn parse(q: &str) -> Query {
    let mut fields = Vec::new();
    let mut free = Vec::new();
    for (tok, quoted) in tokens(q) {
        match tok.split_once(':') {
            Some((name, value))
                if !name.is_empty() && !value.starts_with('/') && name.chars().all(|c| c.is_ascii_alphabetic()) =>
            {
                // An unquoted empty value is a field name still being typed.
                if !value.is_empty() || quoted {
                    fields.push((name.to_lowercase(), value.to_string()));
                }
            }
            _ if quoted => free.push(escape_spaces(&tok)),
            _ => free.push(tok),
        }
    }
    Query { fields, free: free.join(" ") }
}

/// The fields a filter form offers, as `(field name, label)`.
pub const FILTER_FIELDS: [(&str, &str); 9] = [
    ("author", "Author"),
    ("title", "Title"),
    ("year", "Year"),
    ("tag", "Tag"),
    ("coll", "Collection"),
    ("status", "Status"),
    ("type", "Type"),
    ("doi", "DOI"),
    ("pdf", "PDF"),
];

/// Writes a query that `parse` reads back as these field terms and free text.
pub fn compose(fields: &[(String, String)], free: &str) -> String {
    let quote = |v: &str| if v.contains(char::is_whitespace) || v.is_empty() { format!("\"{v}\"") } else { v.to_string() };
    fields
        .iter()
        .map(|(name, value)| format!("{name}:{}", quote(value)))
        .chain(Some(free.trim().to_string()).filter(|f| !f.is_empty()))
        .collect::<Vec<_>>()
        .join(" ")
}

/// One value per `FILTER_FIELDS` entry, the remaining field terms (including repeats), and free text.
#[derive(Debug, PartialEq)]
pub struct FormQuery {
    pub values: Vec<String>,
    pub other: Vec<(String, String)>,
    pub free: String,
}

pub fn form_query(q: &str) -> FormQuery {
    let q = parse(q);
    let mut values = vec![String::new(); FILTER_FIELDS.len()];
    let mut other = Vec::new();
    for (name, value) in q.fields {
        let canonical = match name.as_str() {
            "authors" => "author",
            "collection" => "coll",
            n => n,
        };
        match FILTER_FIELDS.iter().position(|(f, _)| *f == canonical) {
            Some(i) if values[i].is_empty() && !value.is_empty() => values[i] = value,
            _ => other.push((name, value)),
        }
    }
    FormQuery { values, other, free: q.free.replace("\\ ", " ") }
}

pub fn compose_form(values: &[String], other: &[(String, String)], free: &str) -> String {
    let mut fields = Vec::with_capacity(FILTER_FIELDS.len().min(values.len()) + other.len());
    // A repeat must not take over the editable field the next time the form opens.
    for ((name, _), value) in FILTER_FIELDS.iter().zip(values) {
        let value = value.trim();
        if !value.is_empty() {
            fields.push((name.to_string(), value.to_string()));
        }
    }
    fields.extend_from_slice(other);
    compose(&fields, free)
}

/// Splits on spaces that aren't escaped as `\\ ` (quoted phrases are escaped by `parse`).
fn words(free: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut start = 0;
    let bytes = free.as_bytes();
    for (i, &b) in bytes.iter().enumerate() {
        if b == b' ' && (i == 0 || bytes[i - 1] != b'\\') {
            out.push(&free[start..i]);
            start = i + 1;
        }
    }
    out.push(&free[start..]);
    out.retain(|w| !w.is_empty());
    out
}

fn escape_spaces(s: &str) -> String {
    s.replace(' ', "\\ ")
}

/// Every distinct value `field` takes across `refs`, sorted.
pub fn suggestions(refs: &[Ref], field: &str) -> Vec<String> {
    let values: std::collections::BTreeSet<_> = refs.iter().flat_map(|r| field_values(r, field)).filter(|v| !v.is_empty()).collect();
    values.into_iter().collect()
}

fn field_values(r: &Ref, name: &str) -> Vec<String> {
    match name {
        "author" | "authors" => r.authors.clone(),
        "title" => vec![r.title.clone()],
        "year" => r.year.map(|y| y.to_string()).into_iter().collect(),
        "doi" => r.doi.clone().into_iter().collect(),
        "type" => vec![r.kind.clone()],
        "tag" => r.tags.clone(),
        "coll" | "collection" => r.collections.clone(),
        "key" => vec![r.key.clone()],
        "status" => vec![r.status.clone()],
        "pdf" => vec![if r.pdfs.is_empty() { "no" } else { "yes" }.to_string()],
        other => r
            .extra
            .get(other)
            .map(|v| v.as_str().map(String::from).unwrap_or_else(|| v.to_string()))
            .into_iter()
            .chain(r.tables.values().filter_map(|row| row.get(other).cloned()))
            .collect(),
    }
}

impl Default for Searcher {
    fn default() -> Self {
        Self::new()
    }
}

/// Where a query matched what a list row shows, as char indices into the title, the first author's family name and the year.
#[derive(Default, Debug, PartialEq)]
pub struct Hits {
    pub title: Vec<u32>,
    pub author: Vec<u32>,
    pub year: Vec<u32>,
    /// Some `text:` term matched the paper's PDF text, which no list column shows.
    pub text: bool,
}

/// Where a query matched one value of a reference field, as char indices. `field` is the name the
/// details list gives it: key, title, authors, year, doi, type, status, tags, collections, or an extra's name.
#[derive(Debug, PartialEq)]
pub struct FieldHit {
    pub field: String,
    pub value: usize,
    pub indices: Vec<u32>,
}

pub struct Searcher {
    matcher: Matcher,
    buf: Vec<char>,
    /// The text of each reference's PDFs, lowercased with whitespace collapsed, by key.
    texts: HashMap<String, String>,
}

impl Searcher {
    pub fn new() -> Self {
        Self { matcher: Matcher::new(Config::DEFAULT), buf: Vec::new(), texts: HashMap::new() }
    }

    pub fn score(&mut self, needle: &str, hay: &str) -> Option<u32> {
        Pattern::parse(needle, CaseMatching::Ignore, Normalization::Smart)
            .score(Utf32Str::new(hay, &mut self.buf), &mut self.matcher)
    }

    /// The char indices of `hay` that `needle` matched, sorted and deduplicated; None when it doesn't match.
    pub fn indices(&mut self, needle: &str, hay: &str) -> Option<Vec<u32>> {
        let mut found = Vec::new();
        Pattern::parse(needle, CaseMatching::Ignore, Normalization::Smart).indices(Utf32Str::new(hay, &mut self.buf), &mut self.matcher, &mut found)?;
        found.sort_unstable();
        found.dedup();
        Some(found)
    }

    /// Where `q` matched in what a list row shows. `text:` terms and other fields have nothing to show.
    pub fn hits(&mut self, q: &Query, r: &Ref) -> Hits {
        let mut hits = Hits::default();
        let family = r.authors.first().and_then(|a| a.split(',').next()).unwrap_or_default();
        let year = r.year.map(|y| y.to_string()).unwrap_or_default();
        for (name, value) in &q.fields {
            let (into, text) = match name.as_str() {
                "title" => (&mut hits.title, r.title.as_str()),
                "author" | "authors" => (&mut hits.author, family),
                "year" => (&mut hits.year, year.as_str()),
                _ => continue,
            };
            if value.is_empty() || value.starts_with('!') {
                continue;
            }
            if let Some(found) = value.split('|').find_map(|alt| self.indices(&escape_spaces(alt), text)) {
                into.extend(found);
            }
        }
        let (title_at, author_at) = (r.key.chars().count() + 1, r.key.chars().count() + 1 + r.title.chars().count() + 1);
        let year_at = author_at + r.authors.join(" ").chars().count() + 1;
        let hay = format!("{} {} {} {} {}", r.key, r.title, r.authors.join(" "), year, r.tags.join(" "));
        let (title_len, family_len, year_len) = (r.title.chars().count(), family.chars().count(), year.chars().count());
        for word in words(&q.free) {
            let Some(found) = word.split('|').find_map(|alt| self.indices(alt, &hay)) else { continue };
            for at in found.into_iter().map(|i| i as usize) {
                if (title_at..title_at + title_len).contains(&at) {
                    hits.title.push((at - title_at) as u32);
                } else if (author_at..author_at + family_len).contains(&at) {
                    hits.author.push((at - author_at) as u32);
                } else if (year_at..year_at + year_len).contains(&at) {
                    hits.year.push((at - year_at) as u32);
                }
            }
        }
        for hit in [&mut hits.title, &mut hits.author, &mut hits.year] {
            hit.sort_unstable();
            hit.dedup();
        }
        hits.text = self.text_matched(q, r);
        hits
    }

    /// Where `q` matched each value of `r`'s fields, for the details list; only what the search used.
    pub fn field_hits(&mut self, q: &Query, r: &Ref) -> Vec<FieldHit> {
        let mut found: Vec<FieldHit> = Vec::new();
        for (name, value) in &q.fields {
            let field = match name.as_str() {
                "text" | "pdf" => continue,
                "author" | "authors" => "authors",
                "tag" => "tags",
                "coll" | "collection" => "collections",
                other => other,
            };
            if value.is_empty() || value.starts_with('!') {
                continue;
            }
            for (i, text) in field_values(r, name).iter().enumerate() {
                if let Some(indices) = value.split('|').find_map(|alt| self.indices(&escape_spaces(alt), text)) {
                    found.push(FieldHit { field: field.into(), value: i, indices });
                }
            }
        }
        let year = r.year.map(|y| y.to_string()).unwrap_or_default();
        let mut parts: Vec<(&str, usize, usize, usize)> = Vec::new();
        let mut at = 0;
        let mut part = |field: &'static str, value: usize, text: &str, at: &mut usize| {
            let len = text.chars().count();
            parts.push((field, value, *at, len));
            *at += len + 1;
        };
        part("key", 0, &r.key, &mut at);
        part("title", 0, &r.title, &mut at);
        for (i, a) in r.authors.iter().enumerate() {
            part("authors", i, a, &mut at);
        }
        if r.authors.is_empty() {
            at += 1;
        }
        part("year", 0, &year, &mut at);
        for (i, t) in r.tags.iter().enumerate() {
            part("tags", i, t, &mut at);
        }
        let hay = format!("{} {} {} {} {}", r.key, r.title, r.authors.join(" "), year, r.tags.join(" "));
        for word in words(&q.free) {
            let Some(indices) = word.split('|').find_map(|alt| self.indices(alt, &hay)) else { continue };
            for index in indices.into_iter().map(|i| i as usize) {
                if let Some(&(field, value, start, _)) = parts.iter().find(|(_, _, start, len)| (*start..start + len).contains(&index)) {
                    found.push(FieldHit { field: field.into(), value, indices: vec![(index - start) as u32] });
                }
            }
        }
        found.sort_by(|a, b| (&a.field, a.value).cmp(&(&b.field, b.value)));
        let mut merged: Vec<FieldHit> = Vec::new();
        for hit in found {
            match merged.last_mut() {
                Some(last) if last.field == hit.field && last.value == hit.value => last.indices.extend(hit.indices),
                _ => merged.push(hit),
            }
        }
        for hit in &mut merged {
            hit.indices.sort_unstable();
            hit.indices.dedup();
        }
        merged
    }

    /// Whether a `text:` term of the query found its words in the PDF text of `r`; the paper may match for other reasons too. Plain words never search the PDF text.
    pub fn text_matched(&self, q: &Query, r: &Ref) -> bool {
        let text = self.texts.get(&r.key).map_or("", String::as_str);
        let found = |value: &str| !value.starts_with('!') && value.split('|').any(|alt| {
            let alt = alt.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
            !alt.is_empty() && text.contains(&alt)
        });
        q.fields.iter().any(|(name, value)| name == "text" && found(value))
    }

    pub fn fuzzy(&mut self, needle: &str, hay: &str) -> bool {
        self.score(needle, hay).is_some()
    }

    /// Adds the text of one of `key`'s PDFs, for `text:` terms.
    pub fn add_text(&mut self, key: &str, text: &str) {
        let all = self.texts.entry(key.to_string()).or_default();
        for word in text.split_whitespace() {
            all.push(' ');
            all.push_str(&word.to_lowercase());
        }
    }

    /// Every field term and free-text word must match (AND); within one, `|` separates
    /// alternatives of which one must match (OR).
    pub fn matches(&mut self, q: &Query, r: &Ref) -> bool {
        for (name, value) in &q.fields {
            let ok = if name == "text" {
                // A whole paper matches nearly anything fuzzily, and is too long to match fuzzily fast.
                let text = self.texts.get(&r.key).map_or("", String::as_str);
                let any = |v: &str| v.split('|').any(|alt| text.contains(&alt.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase()));
                match value.strip_prefix('!') {
                    _ if value.is_empty() => text.is_empty(),
                    Some(v) => !any(v),
                    None => any(value),
                }
            } else {
                let values = field_values(r, name);
                let any = |s: &mut Self, v: &str| v.split('|').any(|alt| values.iter().any(|x| s.fuzzy(&escape_spaces(alt), x)));
                match value.strip_prefix('!') {
                    _ if value.is_empty() => values.iter().all(|v| v.is_empty()),
                    Some(v) => !any(self, v),
                    None => any(self, value),
                }
            };
            if !ok {
                return false;
            }
        }
        if q.free.is_empty() {
            return true;
        }
        let year = r.year.map(|y| y.to_string()).unwrap_or_default();
        let hay = format!("{} {} {} {} {}", r.key, r.title, r.authors.join(" "), year, r.tags.join(" "));
        words(&q.free).iter().all(|w| w.split('|').any(|alt| self.fuzzy(alt, &hay)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_splits_fields_and_free_text() {
        let q = parse("author:smith deep learning year:2020 http://x");
        assert_eq!(q.fields, vec![("author".into(), "smith".into()), ("year".into(), "2020".into())]);
        assert_eq!(q.free, "deep learning http://x");
        let q = parse(r#"status:"To Read" status:"" "big cat" author:"#);
        assert_eq!(q.fields, vec![("status".into(), "To Read".into()), ("status".into(), "".into())]);
        assert_eq!(q.free, r"big\ cat");
    }

    #[test]
    fn form_query_keeps_repeats_and_maps_aliases() {
        let form = form_query("authors:smith tag:a tag:b x");
        assert_eq!(form.values[0], "smith");
        assert_eq!(form.values[3], "a");
        assert_eq!(form.other, [("tag".into(), "b".into())]);
        assert_eq!(form.free, "x");
        assert_eq!(form_query(&compose_form(&form.values, &form.other, &form.free)), form);
    }

    #[test]
    fn matches_fields_and_free_text() {
        let r = Ref {
            key: "smith2020".into(),
            title: "Deep Learning for Cats".into(),
            authors: vec!["Smith, John".into()],
            year: Some(2020),
            tags: vec!["ml".into(), "priority 1".into()],
            status: "To Read".into(),
            ..Default::default()
        };
        let mut s = Searcher::new();
        assert!(s.matches(&parse(r#"status:"^To Read$""#), &r));
        assert!(!s.matches(&parse(r#"status:"^Read$""#), &r));
        assert!(!s.matches(&parse(r#"status:"""#), &r));
        assert!(s.matches(&parse(r#"doi:"""#), &r));
        assert!(s.matches(&parse("tag:!'physics"), &r));
        assert!(!s.matches(&parse("tag:!'ml"), &r));
        assert!(s.matches(&parse(r#"tag:"'priority 1""#), &r));
        assert!(s.matches(&parse("author:smth dplearn"), &r));
        assert!(s.matches(&parse("tag:ml year:2020"), &r));
        assert!(!s.matches(&parse("year:2021"), &r));
        assert!(!s.matches(&parse("author:doe"), &r));
        assert!(!s.matches(&parse("quantum"), &r));
    }

    #[test]
    fn pdf_field_matches_whether_a_reference_has_a_pdf() {
        let with = Ref {
            key: "a".into(),
            pdfs: vec![crate::library::Pdf { id: "1".into(), storage: "papers".into(), path: "a.pdf".into() }],
            ..Default::default()
        };
        let without = Ref { key: "b".into(), ..Default::default() };
        let mut s = Searcher::new();
        for (query, expected) in [
            ("pdf:yes", [true, false]),
            ("pdf:no", [false, true]),
            ("pdf:!yes", [false, true]),
            ("pdf:yes|no", [true, true]),
        ] {
            let q = parse(query);
            assert_eq!([s.matches(&q, &with), s.matches(&q, &without)], expected, "{query}");
        }
        assert!(s.field_hits(&parse("pdf:yes"), &with).is_empty());
        assert_eq!(suggestions(&[with, without], "pdf"), ["no", "yes"]);
    }

    #[test]
    fn compose_round_trips_through_parse() {
        let fields = vec![("author".to_string(), "smith".to_string()), ("status".into(), "To Read".into()), ("doi".into(), "".into())];
        let q = compose(&fields, "deep learning");
        assert_eq!(q, r#"author:smith status:"To Read" doi:"" deep learning"#);
        assert_eq!(parse(&q), Query { fields, free: "deep learning".into() });
    }

    #[test]
    fn suggests_distinct_sorted_values() {
        let a = Ref { tags: vec!["ml".into(), "cats".into()], ..Default::default() };
        let b = Ref { tags: vec!["ml".into()], ..Default::default() };
        assert_eq!(suggestions(&[a, b], "tag"), ["cats", "ml"]);
    }

    #[test]
    fn alternatives_match_any() {
        let r = Ref { key: "k".into(), title: "Deep Learning for Cats".into(), tags: vec!["ml".into(), "priority 1".into()], year: Some(2020), ..Default::default() };
        let mut s = Searcher::new();
        assert!(s.matches(&parse("tag:physics|ml"), &r));
        assert!(!s.matches(&parse("tag:physics|chemistry"), &r));
        assert!(s.matches(&parse(r#"tag:"'priority 1|'priority 2""#), &r));
        assert!(!s.matches(&parse("tag:!physics|ml"), &r));
        assert!(s.matches(&parse("year:2019|2020"), &r));
        assert!(s.matches(&parse("dogs|cats learning"), &r));
        assert!(!s.matches(&parse("dogs|birds learning"), &r));
        assert!(s.matches(&parse(r#""for cats" deep"#), &r));
        assert_eq!(words(r"a b\ c  d"), ["a", r"b\ c", "d"]);
    }

    #[test]
    fn text_matches_pdf_text_exactly() {
        let r = Ref { key: "k".into(), title: "Cats".into(), ..Default::default() };
        let mut s = Searcher::new();
        assert!(!s.matches(&parse("text:swarm"), &r));
        assert!(s.matches(&parse("text:!swarm"), &r));
        s.add_text("k", "Multi-robot Swarm\nexploration");
        assert!(s.matches(&parse("text:swarm"), &r));
        assert!(s.matches(&parse(r#"text:"swarm  exploration""#), &r));
        assert!(!s.matches(&parse("text:swrm"), &r));
        assert!(s.matches(&parse("text:multi-robot"), &r));
        assert!(s.matches(&parse("text:dogs|robot"), &r));
        assert!(!s.matches(&parse("text:!robot"), &r));
    }

    #[test]
    fn indices_are_char_positions_of_the_match() {
        let mut s = Searcher::new();
        assert_eq!(s.indices("dplearn", "Deep Learning"), Some(vec![0, 3, 5, 6, 7, 8, 9]));
        assert_eq!(s.indices("'learn", "Deep Learning"), Some(vec![5, 6, 7, 8, 9]));
        assert_eq!(s.indices("^deep", "Deep Learning"), Some(vec![0, 1, 2, 3]));
        assert_eq!(s.indices("xyz", "Deep Learning"), None);
        assert_eq!(s.indices("mod", "Güçlü modeller"), Some(vec![6, 7, 8]));
    }

    #[test]
    fn hits_cover_title_first_author_and_year_only() {
        let r = Ref { key: "k1".into(), title: "Deep Learning".into(), authors: vec!["Smith, John".into()], year: Some(2016), tags: vec!["ml".into()], ..Default::default() };
        let mut s = Searcher::new();
        let hits = s.hits(&parse("smth title:deep 2016"), &r);
        assert_eq!((hits.title, hits.author, hits.year), (vec![0, 1, 2, 3], vec![0, 1, 3, 4], vec![0, 1, 2, 3]));
        assert_eq!(s.hits(&parse("!deep"), &r), Hits::default());
        assert_eq!(s.hits(&parse("tag:ml text:deep doi:x"), &r), Hits::default());
    }

    #[test]
    fn text_matches_are_reported_apart_from_the_columns() {
        let r = Ref { key: "k".into(), title: "Cats".into(), ..Default::default() };
        let mut s = Searcher::new();
        s.add_text("k", "Multi-robot Swarm exploration");
        assert!(s.text_matched(&parse("text:swarm"), &r));
        assert!(s.hits(&parse("cats text:swarm"), &r).text);
        assert!(!s.text_matched(&parse("text:!swarm"), &r));
        assert!(!s.text_matched(&parse("text:dogs"), &r));
        assert!(!s.text_matched(&parse("cats"), &r));
        assert!(s.text_matched(&parse("cats text:SWARM"), &r));
        assert!(!s.text_matched(&parse("swarm"), &r));
    }

    #[test]
    fn field_hits_name_each_value_the_search_used() {
        let r = Ref { key: "k1".into(), title: "Deep Learning".into(), authors: vec!["Doe, Jane".into(), "Smith, John".into()], year: Some(2016), tags: vec!["ml".into(), "vision".into()], status: "Read".into(), ..Default::default() };
        let mut s = Searcher::new();
        let hit = |field: &str, value: usize, indices: &[u32]| FieldHit { field: field.into(), value, indices: indices.to_vec() };
        assert_eq!(s.field_hits(&parse("tag:vis status:^re"), &r), vec![hit("status", 0, &[0, 1]), hit("tags", 1, &[0, 1, 2])]);
        assert_eq!(s.field_hits(&parse("smth"), &r), vec![hit("authors", 1, &[0, 1, 3, 4])]);
        assert_eq!(s.field_hits(&parse("!deep text:deep"), &r), vec![]);
    }
}
