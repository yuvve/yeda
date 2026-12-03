use crate::app::edit_line;
use crate::complete::{self, Completion, Words};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::{fs, io, path::Path};
use yeda_core::search::Searcher;

/// Half the options `draw_options` shows at once.
const HALF_PAGE: usize = 4;

#[derive(Clone)]
pub struct Opt {
    pub label: String,
    pub value: String,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind { Text, Free, Pick, Segments, Folder }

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
    words: Option<Words>,
    cycle: Option<Completion>,
}

impl Edit {
    pub fn new(value: &str, kind: Kind, base: Vec<Opt>, at_start: bool) -> Self {
        let shown = (0..base.len()).map(|i| (i, Vec::new())).collect();
        let sel = base.iter().position(|o| o.value == value);
        Self {
            buf: value.to_owned(), back: if at_start { value.chars().count() } else { 0 },
            kind, base, shown, sel, typed: false, note: None, words: None, cycle: None,
        }
    }

    pub fn folder(value: &str, at_start: bool) -> Self {
        let mut edit = Self::new(value, Kind::Folder, Vec::new(), at_start);
        edit.refresh_folders(true);
        edit
    }

    /// Tab completes the text from `words`, for boxes whose options are not a list of values.
    pub fn completing(mut self, words: Words) -> Self {
        self.words = Some(words);
        self
    }

    pub fn set_base(&mut self, base: Vec<Opt>, s: &mut Searcher) {
        self.base = base;
        self.refresh(s);
        self.sel = if self.typed { self.first() } else { self.base.iter().position(|o| o.value == self.buf) };
    }

    /// The first match, once something is typed; an empty field has nothing to take.
    fn first(&self) -> Option<usize> {
        let typed = if self.kind == Kind::Segments { self.buf.rsplit('|').next().unwrap_or_default() } else { &self.buf };
        (!self.shown.is_empty() && !typed.trim().is_empty()).then_some(0)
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

    fn refresh_folders(&mut self, browse: bool) {
        self.base = folder_options(&self.buf, browse);
        self.shown.clear();
        self.shown.extend((0..self.base.len()).map(|i| (i, Vec::new())));
        self.sel = None;
    }

    fn edited(&mut self, s: &mut Searcher) {
        self.typed = true;
        if self.kind == Kind::Folder {
            self.refresh_folders(false);
        } else {
            self.refresh(s);
            self.sel = self.first();
        }
    }

    pub fn paste(&mut self, text: &str, s: &mut Searcher) {
        let text = text.trim_end();
        if text.is_empty() { return; }
        let at = if self.back == 0 { self.buf.len() } else {
            self.buf.char_indices().rev().nth(self.back - 1).map_or(0, |(at, _)| at)
        };
        if text.contains(['\r', '\n']) {
            self.buf.insert_str(at, &text.replace("\r\n", "\n").replace(['\r', '\n'], " "));
        } else {
            self.buf.insert_str(at, text);
        }
        self.cycle = None;
        self.edited(s);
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
        if !matches!(k.code, KeyCode::Tab | KeyCode::BackTab) {
            self.cycle = None;
        }
        let len = self.shown.len();
        match (k.code, ctrl) {
            (KeyCode::Esc, _) => return Done::Cancel,
            (KeyCode::Up, _) | (KeyCode::Char('p'), true) if len > 0 => {
                // Free fields can step up past the first option to the typed text itself.
                self.sel = match self.sel {
                    Some(0) if self.kind != Kind::Pick => None,
                    Some(i) if i > 0 => Some(i - 1),
                    _ => Some(len - 1),
                };
            }
            (KeyCode::Down, _) | (KeyCode::Char('n'), true) if len > 0 => {
                self.sel = Some(self.sel.map_or(0, |i| (i + 1) % len));
            }
            (KeyCode::PageDown, _) | (KeyCode::Char('d'), true) if len > 0 => {
                self.sel = Some((self.sel.unwrap_or(0) + HALF_PAGE).min(len - 1));
            }
            (KeyCode::PageUp, _) | (KeyCode::Char('u'), true) if len > 0 => {
                self.sel = Some(self.sel.unwrap_or(0).saturating_sub(HALF_PAGE));
            }
            (KeyCode::Tab, false) if self.kind == Kind::Folder => {
                if let Some(value) = self.option(true) {
                    self.buf = value;
                    self.back = 0;
                    self.refresh_folders(false);
                }
            }
            (KeyCode::Tab | KeyCode::BackTab, _) if self.words.is_some() => {
                let words = self.words.as_ref().unwrap();
                if let Some(line) = complete::tab(&mut self.cycle, k.code == KeyCode::BackTab, || Completion::of(words, &self.buf)) {
                    self.buf = line;
                    self.back = 0;
                }
            }
            (KeyCode::Tab, false) if !k.modifiers.contains(KeyModifiers::SHIFT) => {
                if let Some(value) = self.option(true) {
                    self.buf = value;
                    self.back = 0;
                    self.typed = true;
                    self.refresh(s);
                    self.sel = self.first();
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
                || ctrl && matches!(code, KeyCode::Char('u' | 'w' | 'h')) =>
            {
                if edit_line(&mut self.buf, &mut self.back, code, ctrl) {
                    self.edited(s);
                }
            }
            (code, _) => { edit_line(&mut self.buf, &mut self.back, code, ctrl); }
        }
        Done::Stay
    }
}

fn read_folder(path: &str) -> io::Result<fs::ReadDir> {
    if let Some(rest) = path.strip_prefix("~/") {
        let home = dirs::home_dir().ok_or(io::ErrorKind::NotFound)?;
        return fs::read_dir(home.join(rest));
    }
    fs::read_dir(if path.is_empty() { "." } else { path })
}

fn parent_folder(dir: &str) -> Option<String> {
    let path = Path::new(dir);
    if dir.is_empty() || path == Path::new(".") {
        return Some("../".into());
    }
    if path.ends_with("..") {
        return Some(format!("{dir}../"));
    }
    let home;
    let parent = if dir == "~/" {
        home = dirs::home_dir()?;
        home.parent()?
    } else {
        path.parent()?
    };
    let parent = parent.to_str()?;
    Some(if parent.is_empty() { "./".into() } else { format!("{}/", parent.trim_end_matches('/')) })
}

fn folder_options(path: &str, browse: bool) -> Vec<Opt> {
    if path == "~" {
        return vec![Opt { label: "~/".into(), value: "~/".into() }];
    }
    let prefix = path.rsplit('/').next().unwrap_or_default();
    let dir = &path[..path.len() - prefix.len()];
    if browse && !prefix.is_empty() && let Ok(entries) = read_folder(path) {
        return folder_entries(entries, &format!("{path}/"), "");
    }
    match read_folder(dir) {
        Ok(entries) => folder_entries(entries, dir, if browse { "" } else { prefix }),
        Err(_) => Vec::new(),
    }
}

fn folder_entries(entries: fs::ReadDir, dir: &str, prefix: &str) -> Vec<Opt> {
    let mut options: Vec<_> = entries.flatten().filter_map(|entry| {
        let mut label = entry.file_name().into_string().ok()?;
        if !label.starts_with(prefix) || label.starts_with('.') && !prefix.starts_with('.') {
            return None;
        }
        let kind = entry.file_type().ok()?;
        if !(kind.is_dir() || kind.is_symlink() && entry.path().is_dir()) {
            return None;
        }
        label.push('/');
        let value = format!("{dir}{label}");
        Some(Opt { label, value })
    }).collect();
    options.sort_unstable_by(|a, b| a.label.cmp(&b.label));
    if let Some(value) = parent_folder(dir) {
        options.push(Opt { label: "../".into(), value });
    }
    options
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
    fn free_fields_take_the_highlighted_match_or_the_typed_text_when_nothing_matches() {
        let mut edit = Edit::new("", Kind::Free, options(), false);
        for c in "jon".chars() {
            key(&mut edit, KeyCode::Char(c));
        }
        let best = edit.sel.map(|i| edit.label(i).to_owned()).expect("the first match is highlighted");
        assert_eq!(key(&mut edit, KeyCode::Enter), Done::Commit(best));
        let mut edit = Edit::new("", Kind::Free, options(), false);
        for c in "xyz".chars() {
            key(&mut edit, KeyCode::Char(c));
        }
        assert_eq!(key(&mut edit, KeyCode::Enter), Done::Commit("xyz".into()));
        let mut edit = Edit::new("", Kind::Free, options(), false);
        for c in "jo".chars() {
            key(&mut edit, KeyCode::Char(c));
        }
        key(&mut edit, KeyCode::Up);
        assert_eq!(key(&mut edit, KeyCode::Enter), Done::Commit("jo".into()));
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
    fn half_pages_move_through_the_options_without_wrapping() {
        let many: Vec<Opt> = (0..10).map(|i| Opt { value: format!("o{i}"), label: format!("o{i}") }).collect();
        let mut edit = Edit::new("", Kind::Free, many, false);
        key(&mut edit, KeyCode::PageDown);
        key(&mut edit, KeyCode::PageDown);
        key(&mut edit, KeyCode::PageDown);
        assert_eq!(edit.sel, Some(9));
        key(&mut edit, KeyCode::PageUp);
        assert_eq!(edit.sel, Some(5));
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

    #[test]
    fn tab_completes_the_last_word_of_a_text_box_and_cycles() {
        let words = Words::Last(vec!["author:".into(), "year:".into()]);
        let mut edit = Edit::new("swarm a", Kind::Text, Vec::new(), false).completing(words);
        key(&mut edit, KeyCode::Tab);
        assert_eq!(edit.buf, "swarm author:");
        key(&mut edit, KeyCode::Char('x'));
        assert_eq!(edit.buf, "swarm author:x");
    }

    #[test]
    fn folder_dropdown_browses_existing_directories_and_keeps_new_paths() {
        let root = std::env::temp_dir().join(format!("yeda-folders-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(root.join("papers/with spaces")).unwrap();
        fs::create_dir(root.join("inbox")).unwrap();
        fs::create_dir(root.join(".hidden")).unwrap();
        fs::write(root.join("paper.txt"), "").unwrap();
        let new_path = root.join("new-library").into_os_string().into_string().unwrap();
        let mut edit = Edit::folder(&new_path, false);
        let labels: Vec<_> = (0..edit.shown.len()).map(|i| edit.label(i)).collect();
        assert_eq!(labels, ["inbox/", "papers/", "../"]);
        assert_eq!(key(&mut edit, KeyCode::Enter), Done::Commit(new_path));

        let mut edit = Edit::folder(&root.to_string_lossy(), false);
        key(&mut edit, KeyCode::Down);
        key(&mut edit, KeyCode::Down);
        key(&mut edit, KeyCode::Tab);
        assert_eq!(edit.buf, format!("{}/papers/", root.display()));
        assert_eq!(edit.label(0), "with spaces/");
        key(&mut edit, KeyCode::Up);
        key(&mut edit, KeyCode::Tab);
        assert_eq!(edit.buf, format!("{}/", root.display()));
        edit.paste("pap", &mut Searcher::new());
        assert_eq!((edit.label(0), edit.label(1)), ("papers/", "../"));
        key(&mut edit, KeyCode::Down);
        assert_eq!(key(&mut edit, KeyCode::Enter), Done::Commit(format!("{}/papers/", root.display())));
        fs::remove_dir_all(root).unwrap();
    }
}
