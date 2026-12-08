//! `:discover` without arguments: the papers and the text to search from, and the LLM to ask.

use crate::complete::Words;
use crate::field::{Done, Edit, Kind, Opt};
use crate::keys::Scheme;
use crate::nav::{self, Nav};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::collections::HashSet;
use yeda_core::{library::{Library, LlmFeature, Ref}, search::Searcher};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Row {
    Header(&'static str),
    Paper(usize),
    AddPaper,
    Text,
    Llm,
}

const END_ROWS: [Row; 5] = [Row::AddPaper, Row::Header("Looking for"), Row::Text, Row::Header("Model"), Row::Llm];

pub struct Paper {
    pub key: String,
    pub title: String,
}

pub enum Outcome {
    Stay,
    Close,
    Search { fresh: bool },
}

pub struct DiscoverForm {
    pub papers: Vec<Paper>,
    pub text: String,
    pub llms: Vec<String>,
    pub llm: usize,
    /// Why the wanted LLM profile could not be preselected.
    pub llm_note: Option<String>,
    pub sel: usize,
    pub edit: Option<(Row, Edit)>,
    pending_d: bool,
}

impl DiscoverForm {
    /// Starts with `papers`; the LLM is `llm`, else the Discover or global default, else the first profile.
    /// A wrong name is only reported, since the form can still pick another.
    pub fn new(lib: &Library, papers: &[&Ref], llm: Option<&str>) -> Self {
        let llms: Vec<String> = lib.llm.keys().cloned().collect();
        let wanted = llm.or(lib.llm_defaults.pick(LlmFeature::Discover));
        let at = wanted.and_then(|w| llms.iter().position(|l| l == w));
        let llm_note = match (wanted, at) {
            _ if llms.is_empty() => Some("no [llm.<name>] profile configured".to_string()),
            (Some(name), None) => Some(format!("{name} is not an llm profile")),
            _ => None,
        };
        let papers: Vec<Paper> = papers.iter().map(|r| Paper { key: r.key.clone(), title: r.title.clone() }).collect();
        let sel = papers.len() + 1;
        Self { papers, text: String::new(), llms, llm: at.unwrap_or(0), llm_note, sel, edit: None, pending_d: false }
    }

    pub fn rows(&self) -> Vec<Row> {
        let mut rows = vec![Row::Header("Papers")];
        rows.extend((0..self.papers.len()).map(Row::Paper));
        rows.extend(END_ROWS);
        rows
    }

    fn selected(&self) -> Option<Row> {
        match self.sel.checked_sub(self.papers.len() + 1) {
            None if self.sel > 0 => Some(Row::Paper(self.sel - 1)),
            Some(i) => END_ROWS.get(i).copied(),
            _ => None,
        }
    }

    pub fn llm_name(&self) -> Option<&str> {
        self.llms.get(self.llm).map(String::as_str)
    }

    /// What a search would send, for the line under the form.
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        match self.papers.len() {
            0 => {}
            1 => parts.push("1 paper".to_string()),
            n => parts.push(format!("{n} papers")),
        }
        if !self.text.trim().is_empty() {
            parts.push("text".into());
        }
        if parts.is_empty() {
            return "uses nothing yet".into();
        }
        parts.extend(self.llm_name().map(String::from));
        format!("uses {}", parts.join(" · "))
    }

    fn open_field(&mut self, lib: &Library, at_start: bool) {
        let Some(row) = self.selected() else { return };
        let edit = match row {
            Row::AddPaper => {
                let added: HashSet<_> = self.papers.iter().map(|p| p.key.as_str()).collect();
                let options = lib.refs.iter().filter(|r| !added.contains(r.key.as_str())).map(|r| {
                    let author = r.authors.first().and_then(|a| a.split(',').next()).unwrap_or_default();
                    let year = r.year.map(|y| y.to_string()).unwrap_or_default();
                    let label = match (author.is_empty(), year.is_empty()) {
                        (true, true) => r.title.clone(),
                        (false, true) => format!("{} · {author}", r.title),
                        (true, false) => format!("{} · {year}", r.title),
                        (false, false) => format!("{} · {author} {year}", r.title),
                    };
                    Opt { label, value: r.key.clone() }
                }).collect();
                Edit::new("", Kind::Pick, options, at_start)
            }
            Row::Text => {
                let topics = lib.refs.iter().flat_map(|r| r.tags.iter().chain(&r.collections)).cloned().collect();
                Edit::new(&self.text, Kind::Text, Vec::new(), at_start).completing(Words::Last(topics))
            }
            Row::Llm => {
                let options = self.llms.iter().map(|name| Opt { label: name.clone(), value: name.clone() }).collect();
                Edit::new(self.llm_name().unwrap_or_default(), Kind::Pick, options, at_start)
            }
            Row::Header(_) | Row::Paper(_) => return,
        };
        self.pending_d = false;
        self.edit = Some((row, edit));
    }

    pub fn open_text_for_paste(&mut self, lib: &Library) -> bool {
        self.pending_d = false;
        if self.selected() != Some(Row::Text) { return false; }
        if self.edit.is_none() {
            self.open_field(lib, false);
        }
        true
    }

    fn remove_here(&mut self) {
        match self.selected() {
            Some(Row::Paper(i)) => drop(self.papers.remove(i)),
            Some(Row::Text) => self.text.clear(),
            _ => {}
        }
    }

    pub fn key(&mut self, k: KeyEvent, lib: &Library, s: &mut Searcher, page: usize, scheme: Scheme) -> Outcome {
        if let Some((row, edit)) = &mut self.edit {
            let row = *row;
            let done = edit.key(k, s);
            let save = matches!(&done, Done::Save(_));
            match done {
                Done::Commit(value) | Done::Save(value) => {
                    self.edit = None;
                    match row {
                        Row::AddPaper if let Some(r) = lib.get(&value) => {
                            self.papers.push(Paper { key: value, title: r.title.clone() });
                            self.sel = self.papers.len() + 1;
                        }
                        Row::Text => self.text = value.split_whitespace().collect::<Vec<_>>().join(" "),
                        Row::Llm if let Some(i) = self.llms.iter().position(|p| *p == value) => {
                            self.llm = i;
                            self.llm_note = None;
                        }
                        _ => {}
                    }
                    if save { return Outcome::Search { fresh: false }; }
                }
                Done::Cancel => self.edit = None,
                Done::Stay => {}
            }
            return Outcome::Stay;
        }
        let nav = nav::nav(&k, &mut self.pending_d, scheme);
        match nav {
            Nav::Close => return Outcome::Close,
            Nav::Save => return Outcome::Search { fresh: false },
            Nav::Other if (scheme == Scheme::Vim && k.code == KeyCode::Char('!') && !k.modifiers.contains(KeyModifiers::CONTROL))
                || (scheme == Scheme::NonVim && k.code == KeyCode::F(5)) => {
                return Outcome::Search { fresh: true };
            }
            Nav::Open { at_start } => self.open_field(lib, at_start),
            Nav::Add => {
                self.sel = self.papers.len() + 1;
                self.open_field(lib, false);
            }
            Nav::Delete => self.remove_here(),
            Nav::Down | Nav::Up | Nav::HalfDown | Nav::HalfUp | Nav::First | Nav::Last => {
                self.sel = nav::step_selectable(self.sel, &self.rows(), &nav, page, |r| !matches!(r, Row::Header(_)));
            }
            _ => {}
        }
        Outcome::Stay
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONFIG: &str = "[llm.a]\nprovider = \"p\"\nmodel = \"m\"\n[llm.b]\nprovider = \"p\"\nmodel = \"m\"\n[providers.p]\nprotocol = \"chat-completions\"\nbase_url = \"https://x.test/v1\"\nauth = \"api-key\"\n[llm_defaults]\ndefault = \"b\"\n";

    fn key(form: &mut DiscoverForm, lib: &Library, code: KeyCode) -> Outcome {
        form.key(KeyEvent::from(code), lib, &mut Searcher::new(), 10, Scheme::Vim)
    }

    fn press(form: &mut DiscoverForm, lib: &Library, keys: &str) {
        for c in keys.chars() {
            key(form, lib, KeyCode::Char(c));
        }
    }

    #[test]
    fn starts_with_the_given_papers_and_the_discover_or_global_profile() {
        let lib = Library::parse(Some(CONFIG), None, [], None).unwrap();
        let seed = Ref { key: "seed".into(), title: "Seed".into(), ..Default::default() };
        let form = DiscoverForm::new(&lib, &[&seed], None);
        assert_eq!((form.summary().as_str(), form.llm_name(), form.llm_note.as_deref()), ("uses 1 paper · b", Some("b"), None));
        assert_eq!(DiscoverForm::new(&lib, &[], None).summary(), "uses nothing yet");

        let lib = Library::parse(Some(&format!("{CONFIG}discover = \"a\"\n")), None, [], None).unwrap();
        assert_eq!(DiscoverForm::new(&lib, &[], None).llm_name(), Some("a"));
    }

    #[test]
    fn a_wrong_default_profile_still_opens_the_form() {
        let lib = Library::parse(Some(&CONFIG.replace("default = \"b\"", "default = \"gone\"")), None, [], None).unwrap();
        let mut form = DiscoverForm::new(&lib, &[], None);
        assert_eq!((form.llm_name(), form.llm_note.as_deref()), (Some("a"), Some("gone is not an llm profile")));
        form.sel = form.rows().iter().position(|r| *r == Row::Llm).unwrap();
        key(&mut form, &lib, KeyCode::Enter);
        key(&mut form, &lib, KeyCode::Down);
        key(&mut form, &lib, KeyCode::Enter);
        assert_eq!((form.llm_name(), form.llm_note.as_deref()), (Some("b"), None));
        let none = DiscoverForm::new(&Library::parse(None, None, [], None).unwrap(), &[], Some("x"));
        assert_eq!((none.llm_name(), none.llm_note.as_deref()), (None, Some("no [llm.<name>] profile configured")));
    }

    #[test]
    fn adds_and_removes_a_paper_and_writes_the_text() {
        let refs = [("doe2020".into(), "title = \"Swarm exploration\"\nauthors = [\"Doe, Jane\"]\nyear = 2020\n".into())];
        let lib = Library::parse(Some(CONFIG), None, refs, None).unwrap();
        let mut form = DiscoverForm::new(&lib, &[], Some("a"));
        assert_eq!(form.llm_name(), Some("a"));
        key(&mut form, &lib, KeyCode::Enter);
        press(&mut form, &lib, "swrm");
        key(&mut form, &lib, KeyCode::Enter);
        assert_eq!(form.papers.iter().map(|p| p.key.as_str()).collect::<Vec<_>>(), ["doe2020"]);
        form.sel = form.rows().iter().position(|r| *r == Row::Text).unwrap();
        key(&mut form, &lib, KeyCode::Enter);
        press(&mut form, &lib, "robots  decentralized");
        let outcome = form.key(KeyEvent::new(KeyCode::Char('s'), KeyModifiers::CONTROL), &lib, &mut Searcher::new(), 10, Scheme::Vim);
        assert!(matches!(outcome, Outcome::Search { fresh: false }));
        assert_eq!(form.summary(), "uses 1 paper · text · a");
        assert_eq!(form.text, "robots decentralized");
        form.sel = form.rows().iter().position(|r| *r == Row::Paper(0)).unwrap();
        press(&mut form, &lib, "d");
        assert_eq!(form.papers.len(), 1);
        press(&mut form, &lib, "d");
        assert!(form.papers.is_empty());
    }
}
