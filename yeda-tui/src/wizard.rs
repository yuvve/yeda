use crate::field::{Done, Edit, Kind, Opt};
use crate::keys::Scheme;
use crate::nav::{self, Nav};
use crate::ui::{cut, draw_options, editing_spans, wrapped};
use anyhow::Result;
use ratatui::DefaultTerminal;
use ratatui::crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use ratatui::layout::{Constraint, Flex, Layout, Rect};
use ratatui::style::{Color, Stylize};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Clear, Paragraph};
use std::path::PathBuf;
use yeda_core::library::Dav;
use yeda_core::search::Searcher;

/// Where the PDFs go; `Nowhere` keeps imported ones in Zotero's storage, or sets no storage yet.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Dest {
    Folder,
    Webdav,
    Dropbox,
    Nowhere,
}

const IMPORT_DESTS: [(Dest, &str); 4] =
    [(Dest::Folder, "copy to a folder"), (Dest::Webdav, "upload to WebDAV"), (Dest::Dropbox, "upload to Dropbox"), (Dest::Nowhere, "leave in Zotero's storage")];
const INIT_DESTS: [(Dest, &str); 4] = [(Dest::Folder, "a folder"), (Dest::Webdav, "a WebDAV folder"), (Dest::Dropbox, "a Dropbox folder"), (Dest::Nowhere, "none yet")];

/// What `yeda init` was told.
pub struct Answers {
    pub keys: Scheme,
    pub import: bool,
    pub zotero: PathBuf,
    pub library: PathBuf,
    pub dest: Dest,
    pub folder: PathBuf,
    /// The WebDAV folder and its password, tested.
    pub dav: Option<(Dav, String)>,
    pub git_remote: Option<String>,
    pub stignore: bool,
    pub make_default: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum F {
    Keys,
    Start,
    Zotero,
    Library,
    Dest,
    Folder,
    Url,
    User,
    Password,
    Git,
    Syncthing,
    Default,
}

const FIELDS: [(F, &str, &str); 12] = [
    (F::Keys, "Keys", "startup keys: vim (j/k, dd, :) or non-vim (arrows, Delete, Ctrl, Alt and F-keys); default_key_scheme in config.toml"),
    (F::Start, "Start", "import a Zotero library, or start an empty one"),
    (F::Zotero, "Zotero", "Zotero's data folder, the one holding zotero.sqlite; Zotero is only read"),
    (F::Library, "Library", "the new library's folder: created if missing; an existing yeda library gets what it lacks"),
    (F::Dest, "PDFs", "Missing local files come from Zotero's WebDAV; linked files are copied too"),
    (F::Folder, "Folder", "where the PDFs are copied to, as <citekey>/<file>; created if missing"),
    (F::Url, "WebDAV URL", "the folder PDFs go in, e.g. https://dav.example.com/yeda/; created if missing"),
    (F::User, "User", ""),
    (F::Password, "Password", "kept in the secret store"),
    (F::Git, "Git remote", "the library is a git repository; with a URL (git@github.com:you/papers.git) it is pushed there, for :sync; empty keeps it on this device"),
    (F::Syncthing, "Syncthing", "write .stignore so Syncthing leaves .git and temporary files alone"),
    (F::Default, "Default Library", "open this library when yeda is given no folder (library = in config.toml)"),
];

fn picked(f: F) -> bool {
    matches!(f, F::Keys | F::Start | F::Dest | F::Syncthing | F::Default)
}

struct Form {
    keys: Scheme,
    /// The Start field says import from Zotero.
    import: bool,
    values: Vec<String>,
    dest: usize,
    stignore: bool,
    make_default: bool,
    sel: usize,
    error: String,
    edit: Option<Edit>,
    pending_d: bool,
    searcher: Searcher,
}

impl Form {
    fn new(library: &str, keys: Scheme) -> Self {
        let mut values = vec![String::new(); FIELDS.len()];
        values[F::Zotero as usize] = "~/Zotero".into();
        values[F::Library as usize] = library.into();
        values[F::Folder as usize] = default_folder(Dest::Folder).into();
        Self { keys, import: false, values, dest: 0, stignore: true, make_default: true, sel: F::Keys as usize, error: String::new(), edit: None, pending_d: false, searcher: Searcher::new() }
    }

    fn get(&self, f: F) -> &str {
        self.values[f as usize].trim()
    }

    fn dests(&self) -> &'static [(Dest, &'static str); 4] {
        if self.import { &IMPORT_DESTS } else { &INIT_DESTS }
    }

    fn visible(&self) -> Vec<usize> {
        let dest = self.dests()[self.dest].0;
        (0..FIELDS.len())
            .filter(|&i| match FIELDS[i].0 {
                F::Zotero => self.import,
                F::Folder => matches!(dest, Dest::Folder | Dest::Dropbox),
                F::Url | F::User | F::Password => dest == Dest::Webdav,
                _ => true,
            })
            .collect()
    }

    fn hint(&self) -> &'static str {
        match (FIELDS[self.sel].0, self.import) {
            (F::Library, false) => "the new library's folder: created if missing",
            (F::Dest, false) => "where PDFs you add or fetch are kept; more storage can be added later",
            (F::Folder, false) if self.dests()[self.dest].0 == Dest::Dropbox => "inside yeda's Dropbox app folder, as <citekey>/<file>; empty is its root",
            (F::Folder, false) => "where PDFs are kept, as <citekey>/<file>; created if missing",
            _ => FIELDS[self.sel].2,
        }
    }

    fn step(&mut self, nav: &Nav, page: usize) {
        let vis = self.visible();
        let at = vis.iter().position(|&i| i == self.sel).unwrap_or(0);
        self.sel = vis[nav::step(at, vis.len(), nav, page)];
    }

    fn set_dest(&mut self, i: usize) {
        let before = self.dests()[self.dest].0;
        self.dest = i;
        let after = self.dests()[i].0;
        let folder = &mut self.values[F::Folder as usize];
        if *folder == default_folder(before) {
            *folder = default_folder(after).into();
        }
    }

    fn path_field(&self, field: F) -> bool {
        matches!(field, F::Zotero | F::Library) || (field == F::Folder && self.dests()[self.dest].0 == Dest::Folder)
    }

    fn open_field(&mut self, at_start: bool) {
        self.edit = Some(match FIELDS[self.sel].0 {
            F::Keys => {
                let options = [("vim", "vim"), ("non-vim: arrows, Ctrl, Alt and F-keys", "non-vim")]
                    .into_iter().map(|(label, value)| Opt { label: label.into(), value: value.into() }).collect();
                Edit::new(self.keys.name(), Kind::Pick, options, at_start)
            }
            F::Start => {
                let options = [("a new, empty library", "init"), ("import from Zotero", "import")]
                    .into_iter().map(|(label, value)| Opt { label: label.into(), value: value.into() }).collect();
                Edit::new(if self.import { "import" } else { "init" }, Kind::Pick, options, at_start)
            }
            F::Dest => {
                let options = self.dests().iter().enumerate().map(|(i, (_, label))| Opt {
                    label: (*label).into(), value: i.to_string(),
                }).collect();
                Edit::new(&self.dest.to_string(), Kind::Pick, options, at_start)
            }
            f @ (F::Syncthing | F::Default) => {
                let yes = if f == F::Syncthing { self.stignore } else { self.make_default };
                let options = ["yes", "no"].into_iter().map(|s| Opt { label: s.into(), value: s.into() }).collect();
                Edit::new(if yes { "yes" } else { "no" }, Kind::Pick, options, at_start)
            }
            f if self.path_field(f) => Edit::folder(&self.values[self.sel], at_start),
            _ => Edit::new(&self.values[self.sel], Kind::Text, Vec::new(), at_start),
        });
    }

    fn key(&mut self, k: KeyEvent, page: usize) -> Outcome {
        self.error.clear();
        if k.code == KeyCode::Char('c') && k.modifiers.contains(KeyModifiers::CONTROL) {
            return Outcome::Close;
        }
        if let Some(edit) = &mut self.edit {
            let done = edit.key(k, &mut self.searcher);
            let save = matches!(&done, Done::Save(_));
            match done {
                Done::Commit(value) | Done::Save(value) => {
                    match FIELDS[self.sel].0 {
                        F::Keys => self.keys = if value == Scheme::NonVim.name() { Scheme::NonVim } else { Scheme::Vim },
                        F::Start => self.import = value == "import",
                        F::Dest => self.set_dest(value.parse().expect("destination option has an index")),
                        F::Syncthing => self.stignore = value == "yes",
                        F::Default => self.make_default = value == "yes",
                        _ => self.values[self.sel] = value,
                    }
                    self.edit = None;
                    if save { return Outcome::Save; }
                }
                Done::Cancel => self.edit = None,
                Done::Stay => {}
            }
            return Outcome::Stay;
        }
        let nav = nav::nav(&k, &mut self.pending_d, self.keys);
        match nav {
            Nav::Close => return Outcome::Close,
            Nav::Save => return Outcome::Save,
            Nav::Open { at_start } => self.open_field(at_start),
            Nav::Delete if !picked(FIELDS[self.sel].0) => self.values[self.sel].clear(),
            Nav::Down | Nav::Up | Nav::HalfDown | Nav::HalfUp | Nav::First | Nav::Last => self.step(&nav, page),
            _ => {}
        }
        Outcome::Stay
    }

    fn paste(&mut self, text: &str) {
        self.pending_d = false;
        if picked(FIELDS[self.sel].0) { return; }
        if self.edit.is_none() { self.open_field(false); }
        if let Some(edit) = &mut self.edit {
            edit.paste(text, &mut self.searcher);
        }
    }

    /// Checks the answers; a WebDAV folder is logged into, and created if missing.
    fn answers(&self) -> Result<Answers, String> {
        let zotero = expand(self.get(F::Zotero));
        if self.import && !zotero.join("zotero.sqlite").exists() {
            return Err(format!("{} has no zotero.sqlite", zotero.display()));
        }
        let library = expand(self.get(F::Library));
        if library.as_os_str().is_empty() || (!yeda_fs::is_library(&library) && std::fs::read_dir(&library).is_ok_and(|mut d| d.next().is_some())) {
            return Err(format!("{} isn't empty and isn't a yeda library", library.display()));
        }
        let dest = self.dests()[self.dest].0;
        // A Dropbox folder is a path inside the app folder, not on this machine.
        let folder = if dest == Dest::Dropbox { PathBuf::from(self.get(F::Folder)) } else { expand(self.get(F::Folder)) };
        if (dest == Dest::Folder && folder.as_os_str().is_empty()) || (dest == Dest::Dropbox && !folder.components().all(|c| matches!(c, std::path::Component::Normal(_)))) {
            return Err("give the folder for the PDFs".into());
        }
        let dav = match dest {
            Dest::Webdav => {
                let (url, user, password) = (self.get(F::Url), self.get(F::User), self.values[F::Password as usize].clone());
                if user.is_empty() || password.is_empty() {
                    return Err("give the WebDAV URL (https://…), user and password".into());
                }
                yeda_core::require_https(url).map_err(|e| format!("{e:#}"))?;
                let dav = Dav { url: url.into(), user: user.into(), alias: None };
                yeda_net::webdav::login(&dav, &password).map_err(|e| format!("{e:#}"))?;
                Some((dav, password))
            }
            _ => None,
        };
        Ok(Answers {
            keys: self.keys, import: self.import, zotero, library, dest, folder, dav,
            git_remote: Some(self.get(F::Git).to_string()).filter(|s| !s.is_empty()),
            stignore: self.stignore, make_default: self.make_default,
        })
    }
}

enum Outcome { Stay, Close, Save }

/// Dropbox folders sit inside the app folder, so the default is not a path under `~`.
fn default_folder(dest: Dest) -> &'static str {
    match dest {
        Dest::Dropbox => "pdfs",
        _ => "~/yeda-pdfs",
    }
}

/// `~/x` under the home folder.
pub fn expand(path: &str) -> PathBuf {
    match (path.strip_prefix("~/"), dirs::home_dir()) {
        (Some(rest), Some(home)) => home.join(rest),
        _ => PathBuf::from(path),
    }
}

/// Asks for everything `yeda init` needs; `None` when quit with Esc.
pub fn run(term: &mut DefaultTerminal, library: &str, keys: Scheme) -> Result<Option<Answers>> {
    let mut form = Form::new(library, keys);
    loop {
        let page = term.draw(|f| draw(f, &form))?.area.height.saturating_sub(2) as usize;
        match event::read()? {
            Event::Key(k) if k.kind != KeyEventKind::Release => match form.key(k, page) {
                Outcome::Close => return Ok(None),
                Outcome::Save => {
                    form.error = "checking…".into();
                    term.draw(|f| draw(f, &form))?;
                    match form.answers() {
                        Ok(a) => return Ok(Some(a)),
                        Err(e) => form.error = e,
                    }
                }
                Outcome::Stay => {}
            },
            Event::Paste(text) => form.paste(&text),
            _ => {}
        }
    }
}

fn draw(f: &mut ratatui::Frame, form: &Form) {
    const LABEL_WIDTH: usize = 15;
    let indent = LABEL_WIDTH + 2;
    let mut lines = vec![Line::raw("")];
    let width = 100.min(f.area().width);
    let value_width = usize::from(width).saturating_sub(2 + indent);
    let mut edit_row = None;
    for i in form.visible() {
        let (field, label, _) = FIELDS[i];
        let edit = form.edit.as_ref().filter(|_| i == form.sel);
        let mut spans = vec![Span::raw(format!("{label:>LABEL_WIDTH$}  ")).bold()];
        if let Some(edit) = edit {
            edit_row = Some(lines.len());
            spans.extend(editing_spans(edit, field == F::Password, value_width));
        } else {
            let value = match field {
                F::Keys => form.keys.name().into(),
                F::Start => if form.import { "import from Zotero" } else { "a new, empty library" }.into(),
                F::Dest => form.dests()[form.dest].1.into(),
                F::Syncthing => if form.stignore { "yes" } else { "no" }.into(),
                F::Default => if form.make_default { "yes" } else { "no" }.into(),
                F::Password => "•".repeat(form.values[i].chars().count()),
                _ => form.values[i].clone(),
            };
            spans.push(Span::raw(cut(&value, value_width.saturating_sub(2))));
            if picked(field) || form.path_field(field) { spans.push(Span::raw(" ▾").dim()); }
        }
        let line = Line::from(spans);
        lines.push(if i == form.sel && edit.is_none() { line.reversed() } else { line });
    }
    lines.push(Line::raw(""));
    for line in wrapped(form.hint(), value_width) {
        lines.push(Line::raw(format!("{:indent$}{line}", "")).dim());
    }
    for line in wrapped(&form.error, value_width).into_iter().filter(|_| !form.error.is_empty()) {
        lines.push(Line::raw(format!("{:indent$}{line}", "")).fg(Color::Red));
    }
    let height = (lines.len() as u16 + 2).min(f.area().height);
    let [area] = Layout::horizontal([Constraint::Length(width)]).flex(Flex::Center).areas(f.area());
    let [area] = Layout::vertical([Constraint::Length(height)]).flex(Flex::Center).areas(area);
    f.render_widget(Clear, area);
    let title = " Set up yeda · Enter edit · Ctrl-S next · Esc quit ";
    f.render_widget(Paragraph::new(lines).block(Block::bordered().title(title).border_style(Color::Cyan)), area);
    if let (Some(row), Some(edit)) = (edit_row, &form.edit) {
        let y = area.y.saturating_add(1 + row as u16);
        let x = area.x.saturating_add(1 + indent as u16);
        if y < area.bottom().saturating_sub(1) {
            let limit = f.area();
            draw_options(f, edit, Rect::new(x, y, area.right().saturating_sub(x + 1), 1), limit);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form() -> Form {
        let library = std::env::temp_dir().join(format!("yeda-wizard-{}", std::process::id()));
        Form::new(&library.to_string_lossy(), Scheme::Vim)
    }

    #[test]
    fn start_picks_init_or_import() {
        let mut f = form();
        assert_eq!(f.sel, F::Keys as usize);
        f.sel = F::Start as usize;
        assert!(!f.visible().contains(&(F::Zotero as usize)));
        for key in [KeyCode::Enter, KeyCode::Down, KeyCode::Enter] {
            f.key(key.into(), 10);
        }
        assert!(f.import);
        assert!(f.visible().contains(&(F::Zotero as usize)));
        assert_eq!(f.dests()[f.dest].1, "copy to a folder");

        f.import = false;
        f.values[F::Git as usize] = "git@example.com:me/p.git".into();
        f.stignore = false;
        let answers = f.answers().unwrap();
        assert_eq!(answers.git_remote.as_deref(), Some("git@example.com:me/p.git"));
        assert!(!answers.stignore);
    }

    #[test]
    fn keys_field_picks_non_vim_and_stops_letter_navigation() {
        let mut f = form();
        for key in [KeyCode::Enter, KeyCode::Down, KeyCode::Enter] {
            f.key(key.into(), 10);
        }
        assert_eq!(f.keys, Scheme::NonVim);
        f.key(KeyCode::Char('j').into(), 10);
        assert_eq!(f.sel, F::Keys as usize);
        f.key(KeyCode::Down.into(), 10);
        assert_eq!(f.sel, F::Start as usize);
        assert_eq!(f.answers().unwrap().keys, Scheme::NonVim);
    }

    #[test]
    fn choosing_dropbox_takes_the_paths_back_to_its_app_folder() {
        let mut f = form();
        f.sel = F::Dest as usize;
        let next_dest = |f: &mut Form| {
            for key in [KeyCode::Enter, KeyCode::Down, KeyCode::Enter] {
                assert!(matches!(f.key(KeyEvent::from(key), 10), Outcome::Stay));
            }
        };
        next_dest(&mut f);
        assert_eq!(f.dests()[f.dest].0, Dest::Webdav);
        next_dest(&mut f);
        assert_eq!(f.dests()[f.dest].0, Dest::Dropbox);
        assert_eq!(f.get(F::Folder), "pdfs");
        // The Dropbox folder is checked for escapes, not for a `~/` path.
        f.values[F::Folder as usize] = "../etc".into();
        assert!(f.answers().is_err());
        f.values[F::Folder as usize] = String::new();
        assert!(f.answers().unwrap().folder.as_os_str().is_empty());
        next_dest(&mut f);
        assert_eq!(f.dests()[f.dest].0, Dest::Nowhere);
    }

    #[test]
    fn paste_edits_at_the_cursor_without_committing() {
        let mut f = form();
        f.sel = F::Git as usize;
        f.values[F::Git as usize] = "papers.git".into();
        f.key(KeyCode::Char('i').into(), 10);
        f.paste("work-");
        assert_eq!(f.get(F::Git), "papers.git");
        f.key(KeyCode::Enter.into(), 10);
        assert_eq!(f.get(F::Git), "work-papers.git");
    }
}
