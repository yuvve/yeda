use crate::app::edit_line;
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use yeda_core::search::Searcher;

#[derive(Clone)]
pub struct Opt {
    pub label: String,
    pub value: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind { Text, Free, Pick, Segments }

#[derive(Debug, PartialEq, Eq)]
pub enum Done { Stay, Commit(String), Cancel, Save(String) }

pub struct Edit {
    pub buf: String,
    pub back: usize,
    pub kind: Kind,
    base: Vec<Opt>,
    /// The options that match, as indices into `base`, with the label characters the query matched.
    pub shown: Vec<(usize, Vec<u32>)>,
    pub sel: Option<usize>,
    typed: bool,
    pub note: Option<String>,
}

impl Edit {
    pub fn new(value: &str, kind: Kind, base: Vec<Opt>, at_start: bool) -> Self {
        let shown = (0..base.len()).map(|i| (i, Vec::new())).collect();
        let sel = base.iter().position(|o| o.value == value);
        Self {
            buf: value.to_owned(), back: if at_start { value.chars().count() } else { 0 },
            kind, base, shown, sel, typed: false, note: None,
        }
    }

    pub fn set_base(&mut self, base: Vec<Opt>, s: &mut Searcher) {
        self.base = base;
        self.refresh(s);
        self.sel = if self.typed { None } else { self.base.iter().position(|o| o.value == self.buf) };
    }

    pub fn label(&self, shown: usize) -> &str {
        &self.base[self.shown[shown].0].label
    }

    pub fn hits(&self, shown: usize) -> &[u32] {
        &self.shown[shown].1
    }

    fn refresh(&mut self, s: &mut Searcher) {
        self.shown.clear();
        let query = if !self.typed { "" } else if self.kind == Kind::Segments {
            self.buf.rsplit('|').next().unwrap_or_default().trim()
        } else {
            self.buf.trim()
        };
        if query.is_empty() {
            self.shown.extend((0..self.base.len()).map(|i| (i, Vec::new())));
            return;
        }
        let mut ranked: Vec<_> = self.base.iter().enumerate().filter_map(|(i, o)| {
            let score = s.score(query, &o.label).or_else(|| s.score(query, &o.value))?;
            let hits = s.indices(query, &o.label).unwrap_or_default();
            Some((i, hits, score))
        }).collect();
        ranked.sort_by_key(|&(_, _, score)| std::cmp::Reverse(score));
        self.shown.extend(ranked.into_iter().map(|(i, hits, _)| (i, hits)));
    }

    fn option(&self, first: bool) -> Option<String> {
        let shown = self.sel.or(if first { Some(0) } else { None })?;
        let value = &self.base[self.shown.get(shown)?.0].value;
        if self.kind == Kind::Segments && let Some((head, _)) = self.buf.rsplit_once('|') {
            Some(format!("{head}|{value}"))
        } else {
            Some(value.clone())
        }
    }

    pub fn key(&mut self, k: KeyEvent, s: &mut Searcher) -> Done {
        let ctrl = k.modifiers.contains(KeyModifiers::CONTROL);
        let len = self.shown.len();
        match (k.code, ctrl) {
            (KeyCode::Esc, _) => return Done::Cancel,
            (KeyCode::Up, _) | (KeyCode::Char('p'), true) if len > 0 => {
                self.sel = Some(self.sel.filter(|&i| i > 0).map_or(len - 1, |i| i - 1));
            }
            (KeyCode::Down, _) | (KeyCode::Char('n'), true) if len > 0 => {
                self.sel = Some(self.sel.map_or(0, |i| (i + 1) % len));
            }
            (KeyCode::Tab, false) if !k.modifiers.contains(KeyModifiers::SHIFT) => {
                if let Some(value) = self.option(true) {
                    self.buf = value;
                    self.back = 0;
                    self.typed = true;
                    self.sel = None;
                    self.refresh(s);
                }
            }
            (KeyCode::Enter, _) | (KeyCode::Char('s'), true) => {
                let value = match self.option(self.kind == Kind::Pick) {
                    Some(value) => value,
                    None if self.kind == Kind::Pick => return Done::Stay,
                    None => std::mem::take(&mut self.buf),
                };
                return if k.code == KeyCode::Enter { Done::Commit(value) } else { Done::Save(value) };
            }
            (code, _) if matches!(code, KeyCode::Char(_) if !ctrl)
                || matches!(code, KeyCode::Backspace | KeyCode::Delete)
                || ctrl && matches!(code, KeyCode::Char('u' | 'w')) =>
            {
                if edit_line(&mut self.buf, &mut self.back, code, ctrl) {
                    self.typed = true;
                    self.sel = None;
                    self.refresh(s);
                }
            }
            (code, _) => { edit_line(&mut self.buf, &mut self.back, code, ctrl); }
        }
        Done::Stay
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options() -> Vec<Opt> {
        ["Johnson", "Jones"].into_iter().map(|s| Opt { value: s.into(), label: s.into() }).collect()
    }

    fn key(edit: &mut Edit, code: KeyCode) -> Done {
        edit.key(KeyEvent::from(code), &mut Searcher::new())
    }

    #[test]
    fn free_fields_keep_typed_text_until_an_option_is_highlighted() {
        let mut edit = Edit::new("jo", Kind::Free, options(), false);
        key(&mut edit, KeyCode::Char('n'));
        assert_eq!(key(&mut edit, KeyCode::Enter), Done::Commit("jon".into()));
        let mut edit = Edit::new("", Kind::Free, options(), false);
        key(&mut edit, KeyCode::Down);
        assert_eq!(key(&mut edit, KeyCode::Enter), Done::Commit("Johnson".into()));
    }

    #[test]
    fn pick_uses_the_first_match_and_stays_open_without_one() {
        let mut edit = Edit::new("", Kind::Pick, options(), false);
        key(&mut edit, KeyCode::Char('e'));
        assert_eq!(key(&mut edit, KeyCode::Enter), Done::Commit("Jones".into()));
        let mut edit = Edit::new("", Kind::Pick, options(), false);
        key(&mut edit, KeyCode::Char('z'));
        assert_eq!(key(&mut edit, KeyCode::Enter), Done::Stay);
    }

    #[test]
    fn tab_completes_only_the_final_segment() {
        let mut edit = Edit::new("smith|jo", Kind::Segments, options(), false);
        key(&mut edit, KeyCode::Char('n'));
        key(&mut edit, KeyCode::Tab);
        assert_eq!(edit.buf, "smith|Jones");
    }

    #[test]
    fn opening_shows_all_options_and_highlights_the_current_value() {
        let mut edit = Edit::new("Jones", Kind::Free, options(), true);
        assert_eq!(edit.shown.len(), 2);
        assert_eq!(edit.sel.map(|i| edit.label(i)), Some("Jones"));
        assert_eq!(edit.back, 5);
        assert_eq!(key(&mut edit, KeyCode::Esc), Done::Cancel);
    }
}
