mod app;
mod assist;
mod citations;
mod cli;
mod cluster;
mod complete;
mod critic;
mod discover;
mod discoverform;
mod fetch;
mod field;
mod keydoc;
mod keys;
mod log;
mod nav;
mod ops;
mod pdftext;
mod poppler;
mod setup;
mod sync;
mod table;
mod ui;
mod undo;
mod websearch;
mod wizard;

use anyhow::{Context, Result};
use app::App;
use ratatui::DefaultTerminal;
use ratatui_image::picker::Picker;
use ratatui_image::picker::cap_parser::QueryStdioOptions;
use std::io::{IsTerminal, Write};
use ratatui::crossterm::event::{self, Event, KeyEventKind};
use ratatui::crossterm::{execute, terminal};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};
use yeda_core::library::{self, Library};
use yeda_core::{tables, zotero};

/// A reference manager built on plain-text files and a terminal interface.
#[derive(clap::Parser)]
#[command(name = "yeda", args_conflicts_with_subcommands = true)]
struct Cli {
    /// Library folder to open [default: the current folder if it is a library, else `library` in config.toml]
    #[arg(value_name = "DIR", value_hint = clap::ValueHint::DirPath)]
    library: Option<PathBuf>,
    #[command(subcommand)]
    action: Option<Action>,
}

#[derive(clap::Subcommand)]
#[expect(clippy::large_enum_variant, reason = "The action is parsed once; boxing would add a heap allocation")]
enum Action {
    /// Create a library or move a Zotero library, PDFs included, into a new one; then set up an LLM
    Init,
    /// Open a PDF in the reader
    Read(yeda_reader_lib::ReadArgs),
    /// Import a Zotero data folder into a library
    ImportZotero {
        #[arg(value_name = "ZOTERO_DIR", value_hint = clap::ValueHint::DirPath)]
        zotero: PathBuf,
        #[arg(value_name = "LIBRARY_DIR", value_hint = clap::ValueHint::DirPath)]
        library: Option<PathBuf>,
        /// Then copy the PDFs to this storage
        #[arg(long, value_name = "STORAGE")]
        pdfs_to: Option<String>,
    },
    /// Import a table from CSV
    ImportTable {
        table: String,
        #[arg(value_name = "FILE.csv", value_hint = clap::ValueHint::FilePath)]
        csv: PathBuf,
        #[arg(value_name = "LIBRARY_DIR", value_hint = clap::ValueHint::DirPath)]
        library: Option<PathBuf>,
    },
    /// Copy every PDF from one storage to another and point the references at the copies
    CopyPdfs {
        from: String,
        to: String,
        #[arg(value_name = "LIBRARY_DIR", value_hint = clap::ValueHint::DirPath)]
        library: Option<PathBuf>,
    },
    /// Print the script that sets up Tab completion in a shell
    Completions { shell: Shell },
    #[command(hide = true)]
    FetchWindow,
    #[command(flatten)]
    Script(cli::Script),
}

#[derive(Clone, Copy, clap::ValueEnum)]
enum Shell {
    Bash,
    Zsh,
    Fish,
}

/// `yeda init`: asks in a form, creates or imports the library, makes it a git repository, then opens it to set up an LLM.
fn init() -> Result<()> {
    let config = ensure_config()?;
    let text = config.as_deref().map(yeda_fs::read_optional).transpose()?.flatten();
    let scheme = keys::default_scheme(text.as_deref())?;
    let mut term = ratatui::init();
    execute!(std::io::stdout(), event::EnableBracketedPaste)?;
    let answers = wizard::run(&mut term, "~/yeda", scheme);
    let _ = execute!(std::io::stdout(), event::DisableBracketedPaste);
    ratatui::restore();
    let Some(a) = answers? else { return Ok(()) };
    let dir = &a.library;
    fs::create_dir_all(dir)?;
    // An empty yeda.toml is what makes a folder a library.
    if !dir.join(library::CONFIG).exists() {
        yeda_fs::write_atomic(&dir.join(library::CONFIG), b"")?;
    }
    sync::write_new(&dir.join(".gitignore"), sync::GITIGNORE)?;
    if a.stignore {
        sync::write_new(&dir.join(".stignore"), sync::STIGNORE)?;
    }
    if a.import {
        println!("{}", import_zotero(&a.zotero, dir)?);
    }
    if a.dest != wizard::Dest::Nowhere {
        const PDF_STORAGE: &str = "pdfs";
        let mut lib = load_library(dir)?;
        let storage: toml::Value = match (&a.dav, a.dest) {
            (Some((dav, _)), _) => toml::Table::from_iter([("kind".to_string(), "webdav".into()), ("url".to_string(), dav.url.clone().into()), ("user".to_string(), dav.user.clone().into())]).into(),
            (None, wizard::Dest::Dropbox) => {
                let cloud = dropbox_sign_in(PDF_STORAGE, &a.folder)?;
                toml::Table::from_iter([("kind".to_string(), "dropbox".into()), ("folder".to_string(), cloud.folder.into())]).into()
            }
            (None, _) => {
                fs::create_dir_all(&a.folder)?;
                if a.stignore {
                    sync::write_new(&a.folder.join(".stignore"), "*.tmp\n")?;
                }
                library::local_storage(&a.folder.to_string_lossy())
            }
        };
        let effect = lib.update_config(|t| {
            library::config_section(t, "storage")?.insert(PDF_STORAGE.into(), storage);
            Ok(())
        })?;
        yeda_fs::apply(dir, vec![effect])?;
        if let Some((dav, password)) = &a.dav {
            remember_password(dav, password);
            if let Err(e) = yeda_secrets::set(&yeda_secrets::webdav_account(&dav.user, &dav.url), password) {
                eprintln!("the WebDAV password wasn't saved to the secret store ({e:#}); yeda will ask for it next time");
            }
        }
        let lib = load_library(dir)?;
        let sources: std::collections::BTreeSet<String> = lib.refs.iter().flat_map(|r| &r.pdfs).map(|p| p.storage.clone()).filter(|l| *l != PDF_STORAGE).collect();
        for from in sources {
            copy_pdfs(&from, PDF_STORAGE, dir)?;
        }
    }
    git_init(dir, a.git_remote.as_deref());
    set_device_value(config.as_deref(), keys::DEFAULT_SCHEME_KEY, a.keys.name())?;
    if a.make_default {
        let home = dirs::home_dir();
        let shown = match home.as_deref().and_then(|h| dir.strip_prefix(h).ok()) {
            Some(rest) => format!("~/{}", rest.display()),
            None => dir.display().to_string(),
        };
        set_device_value(config.as_deref(), "library", &shown)?;
    } else {
        println!("open it later with: yeda {}", dir.display());
    }
    open_tui(a.library, config.as_deref(), true)
}

/// Prints Git failures because the library is usable without Git.
fn git_init(dir: &Path, remote: Option<&str>) {
    match sync::own_repository(dir) {
        Ok(true) => println!("{} is a git repository already; left as it is", dir.display()),
        Ok(false) => match sync::init(dir, remote, &|line| eprintln!("{line}")) {
            Ok(msg) => println!("{msg}"),
            Err(e) => eprintln!("{e:#}"),
        },
        Err(e) => eprintln!("{e:#}"),
    }
}

/// `~/.config/yeda/config.toml`, written from the template when it doesn't exist.
fn ensure_config() -> Result<Option<PathBuf>> {
    let config = device_config_path();
    if let Some(path) = config.as_deref().filter(|p| !p.exists()) {
        fs::create_dir_all(path.parent().unwrap())?;
        yeda_fs::write_atomic(path, CONFIG_TEMPLATE.as_bytes())?;
    }
    Ok(config)
}

fn device_config_path() -> Option<PathBuf> {
    dirs::config_dir().map(|d| d.join("yeda/config.toml"))
}

/// Replacing the line that sets or shows the key preserves the surrounding comments.
fn set_device_value(config: Option<&Path>, key: &str, value: &str) -> Result<()> {
    let Some(config) = config else { return Ok(()) };
    let line = format!("{key} = {}", toml::Value::String(value.into()));
    let text = yeda_fs::read_optional(config)?.unwrap_or_default();
    let at = text.lines().position(|l| {
        l.split_once('=').is_some_and(|(name, _)| name.trim_start_matches(['#', ' ', '\t']).trim_end() == key)
    });
    let text = match at {
        Some(i) => text.lines().enumerate().map(|(n, l)| if n == i { line.as_str() } else { l }).collect::<Vec<_>>().join("\n") + "\n",
        None => format!("{line}\n{text}"),
    };
    yeda_fs::write_atomic(config, text.as_bytes())?;
    Ok(())
}

/// Written to `~/.config/yeda/config.toml` when there is none.
const CONFIG_TEMPLATE: &str = r#"# Settings for this device. Everything else goes in the library's yeda.toml.

# The library yeda opens when given no folder and not started inside one.
# library = "~/papers"

# Startup keys: "vim" or "non-vim". yeda init asks; F12 switches for this session.
# default_key_scheme = "vim"

# The PDF reader: "default" is yeda's own. Another command is run as <command> <pdf>
# --annotations <dir>, and yeda sees only the annotations it saves in the PDF (x extracts them).
# reader = "default"

# This device's folders for the library's PDF storage.
# [storage.zotero]
# kind = "local"
# path = "~/Zotero/storage"

# TUI overrides per scheme and context (normal, library, graph, cluster, table, annotations).
# A binding runs a command without the leading colon; "" unbinds it.
# [vim_keys.normal]
# "ctrl-d" = "half-down"
#
# [non_vim_keys.normal]
# "F6" = "half-down"
"#;

/// `arg` if given; else the current folder if it is a library; else `library` from config.toml; else the current folder.
fn library_dir(arg: Option<&Path>) -> Result<PathBuf> {
    if let Some(a) = arg {
        return Ok(a.to_path_buf());
    }
    let here = PathBuf::from(".");
    if yeda_fs::is_library(&here) {
        return Ok(here);
    }
    #[derive(serde::Deserialize)]
    struct Machine {
        library: Option<String>,
    }
    let config = dirs::config_dir().map(|d| d.join("yeda/config.toml"));
    let text = config.as_deref().map(yeda_fs::read_optional).transpose()?.flatten();
    let machine: Option<Machine> = text.map(|t| toml::from_str(&t)).transpose().context("config.toml")?;
    Ok(match machine.and_then(|m| m.library) {
        Some(l) => match (l.strip_prefix("~/"), dirs::home_dir()) {
            (Some(rest), Some(home)) => home.join(rest),
            _ => l.into(),
        },
        None => here,
    })
}

pub fn load_library(dir: &Path) -> Result<Library> {
    let machine = dirs::config_dir().map(|d| d.join("yeda/config.toml"));
    let mut lib = yeda_fs::load_library(dir, machine.as_deref(), dirs::home_dir().as_deref())?;
    lib.cache = dirs::cache_dir().map(|d| d.join("yeda"));
    Ok(lib)
}

fn import_zotero(zotero: &Path, dir: &Path) -> Result<String> {
    // Zotero holds an exclusive lock on its database while running, so read a copy.
    let tmp = std::env::temp_dir().join(format!("yeda-zotero-{}", std::process::id()));
    fs::create_dir_all(&tmp)?;
    let result = (|| {
        eprint!("copying Zotero's database…");
        for name in ["zotero.sqlite", "zotero.sqlite-wal"] {
            let src = zotero.join(name);
            if src.exists() {
                fs::copy(&src, tmp.join(name)).with_context(|| src.display().to_string())?;
            }
        }
        let db = rusqlite::Connection::open(tmp.join("zotero.sqlite"))?;
        eprint!("\rreading items and annotations…{:20}", "");
        let mut images = 0;
        let mut image = |src: &zotero::ImageSource| {
            images += 1;
            eprint!("\rimage annotations: {images} (from Zotero's cache or rendered from the PDF){:10}", "");
            fs::read(&src.cached).ok().or_else(|| {
                let (page, rect) = src.area?;
                poppler::render_area(src.pdf?, page, rect).ok()
            })
        };
        let linked = zotero_pref("baseAttachmentPath").map(PathBuf::from);
        let (report, effects) = zotero::import(&db, zotero, linked.as_deref(), load_library(dir)?, dirs::home_dir().as_deref(), &mut image)?;
        eprint!("\rwriting {} files…{:60}", effects.len(), "");
        yeda_fs::apply(dir, effects)?;
        eprint!("\r{:80}\r", "");
        Ok(report)
    })();
    let _ = fs::remove_dir_all(&tmp);
    result
}

/// Writes the registration script; the shell then calls `COMPLETE=<shell> yeda` on each Tab.
fn print_completions(shell: Shell) -> Result<()> {
    let name = match shell {
        Shell::Bash => "bash",
        Shell::Zsh => "zsh",
        Shell::Fish => "fish",
    };
    let shells = clap_complete::env::Shells::builtins();
    let completer = shells.completer(name).expect("clap_complete supports bash, zsh and fish");
    completer.write_registration("COMPLETE", "yeda", "yeda", "yeda", &mut std::io::stdout())?;
    Ok(())
}

fn main() -> Result<()> {
    use clap::{CommandFactory, FromArgMatches, parser::ValueSource};

    clap_complete::CompleteEnv::with_factory(Cli::command).complete();
    let mut matches = Cli::command().get_matches();
    let device_read_keys = matches.subcommand_matches("read")
        .is_some_and(|read| read.value_source("keys") == Some(ValueSource::DefaultValue));
    let cli = Cli::from_arg_matches_mut(&mut matches).unwrap_or_else(|err| err.exit());
    let action = match cli.action {
        Some(Action::Read(mut args)) => {
            if device_read_keys {
                let config = device_config_path().as_deref().map(yeda_fs::read_optional).transpose()?.flatten();
                args.keys = match keys::default_scheme(config.as_deref())? {
                    keys::Scheme::Vim => yeda_reader_lib::KeyScheme::Vim,
                    keys::Scheme::NonVim => yeda_reader_lib::KeyScheme::NonVim,
                };
            }
            yeda_reader_lib::run_with(args);
            return Ok(());
        }
        Some(Action::FetchWindow) => {
            let job: yeda_reader_lib::fetch::Job = serde_json::from_reader(std::io::stdin()).context("fetch-window: a job as JSON on stdin")?;
            yeda_reader_lib::fetch::run(job);
            return Ok(());
        }
        Some(Action::Completions { shell }) => return print_completions(shell),
        action => action,
    };
    yeda_net::llm::set_install_id(ops::install_id());
    match action {
        Some(Action::Script(script)) => cli::run(script),
        Some(Action::Init) => init(),
        Some(Action::ImportZotero { zotero, library, pdfs_to }) => {
            let lib = &library_dir(library.as_deref())?;
            println!("{}", import_zotero(&zotero, lib)?);
            if let Some(to) = pdfs_to {
                copy_pdfs(ZOTERO_STORAGE, &to, lib)?;
            }
            Ok(())
        }
        Some(Action::CopyPdfs { from, to, library }) => copy_pdfs(&from, &to, &library_dir(library.as_deref())?),
        Some(Action::ImportTable { table, csv, library }) => {
            let dir = &library_dir(library.as_deref())?;
            let mut lib = load_library(dir)?;
            let csv = fs::read_to_string(&csv).with_context(|| csv.display().to_string())?;
            let (report, effects) = tables::import_csv(&mut lib, &table, &csv)?;
            yeda_fs::apply(dir, effects)?;
            println!("{report}");
            Ok(())
        }
        Some(Action::Read(_) | Action::FetchWindow | Action::Completions { .. }) => unreachable!("handled above"),
        None => {
            let config = ensure_config()?;
            open_tui(library_dir(cli.library.as_deref())?, config.as_deref(), false)
        }
    }
}

fn open_tui(dir: PathBuf, config: Option<&Path>, init_wizard: bool) -> Result<()> {
    let dir = dir.canonicalize().unwrap_or(dir);
    let lib = load_library(&dir)?;
    let user = config.map(yeda_fs::read_optional).transpose()?.flatten();
    let keymap = keys::Keymap::load(user.as_deref())?;
    let mut term = ratatui::init();
    execute!(std::io::stdout(), event::EnableBracketedPaste, event::EnableMouseCapture)?;
    let picker = detect_picker();
    let mut app = App::new(dir, lib, picker, keymap);
    if init_wizard {
        app.start_init_wizard();
    }
    let res = run(&mut term, &mut app);
    let _ = execute!(std::io::stdout(), event::DisableBracketedPaste, event::DisableMouseCapture);
    ratatui::restore();
    res
}

/// Reads a password from the terminal without echoing it.
fn ask_password(label: &str) -> Result<String> {
    use event::{KeyCode, KeyModifiers};
    eprint!("password for {label}: ");
    std::io::stderr().flush()?;
    terminal::enable_raw_mode()?;
    let mut password = String::new();
    let result = loop {
        match event::read() {
            Ok(Event::Key(k)) if k.kind == KeyEventKind::Press => match k.code {
                KeyCode::Enter => break Ok(()),
                KeyCode::Char('c') if k.modifiers.contains(KeyModifiers::CONTROL) => break Err(anyhow::anyhow!("cancelled")),
                KeyCode::Backspace => drop(password.pop()),
                KeyCode::Char(c) => password.push(c),
                _ => {}
            },
            Ok(_) => {}
            Err(e) => break Err(e.into()),
        }
    };
    terminal::disable_raw_mode()?;
    eprintln!();
    result.map(|()| password)
}

/// The storage `import-zotero` creates for Zotero's storage folder.
const ZOTERO_STORAGE: &str = "zotero";

/// A string setting `extensions.zotero.<name>` from Zotero's preferences.
fn zotero_pref(name: &str) -> Option<String> {
    let base = dirs::home_dir()?.join(".zotero/zotero");
    let profiles = fs::read_to_string(base.join("profiles.ini")).ok()?;
    let profile = profiles.lines().find_map(|l| l.strip_prefix("Path="))?;
    let prefs = fs::read_to_string(base.join(profile).join("prefs.js")).ok()?;
    let line = prefs.lines().find(|l| l.contains(&format!("\"extensions.zotero.{name}\"")))?;
    line.rsplit(", \"").next()?.split('"').next().map(String::from)
}

/// Zotero's file-sync WebDAV folder, from its preferences, if it syncs files over WebDAV.
fn zotero_webdav() -> Option<library::Dav> {
    let pref = |name: &str| zotero_pref(&format!("sync.storage.{name}"));
    if pref("protocol")? != "webdav" {
        return None;
    }
    // Zotero keeps its files in a `zotero` folder under the configured URL.
    let url = format!("{}://{}/zotero", pref("scheme").unwrap_or_else(|| "https".into()), pref("url")?.trim_end_matches('/'));
    Some(library::Dav { url, user: pref("username")?, alias: None })
}

/// What the secret store holds for the storage `name`: a WebDAV password, asked for in the
/// terminal when missing, or a cloud drive's sign-in, which only `:setup storage` can make.
fn remote_secret(name: &str, remote: &library::Remote) -> Result<String> {
    match remote {
        library::Remote::Webdav(dav) => dav_password(dav),
        _ => yeda_secrets::get(&yeda_secrets::remote_account(name, remote))?
            .with_context(|| format!("{name}: not signed in to {}; run :setup storage in yeda", remote.label())),
    }
}

/// The WebDAV password for `dav`, from the secret store or asked for in the terminal.
fn dav_password(dav: &library::Dav) -> Result<String> {
    let account = yeda_secrets::webdav_account(&dav.user, &dav.url);
    if let Some(p) = KNOWN_PASSWORDS.lock().unwrap().get(&account) {
        return Ok(p.clone());
    }
    if let Ok(Some(p)) = yeda_secrets::get_as(&account, dav.alias.as_deref()) {
        return Ok(p);
    }
    let p = ask_password(&format!("{}@{}", dav.user, dav.url))?;
    remember_password(dav, &p);
    if std::io::stdin().is_terminal() {
        eprint!("save it in the secret store? [y/N] ");
        let mut answer = String::new();
        std::io::stdin().read_line(&mut answer)?;
        if answer.trim().eq_ignore_ascii_case("y") {
            yeda_secrets::set(&account, &p)?;
        }
    }
    Ok(p)
}

/// WebDAV passwords entered or tested in this run, by secret-store account, so a run asks once.
static KNOWN_PASSWORDS: std::sync::Mutex<std::collections::BTreeMap<String, String>> = std::sync::Mutex::new(std::collections::BTreeMap::new());

fn remember_password(dav: &library::Dav, password: &str) {
    KNOWN_PASSWORDS.lock().unwrap().insert(yeda_secrets::webdav_account(&dav.user, &dav.url), password.into());
}

/// Signs in to yeda's Dropbox app for a new storage: prints the link, opens it, and asks for the
/// code Dropbox shows. The sign-in goes to the secret store under the storage's name.
fn dropbox_sign_in(name: &str, folder: &Path) -> Result<library::Cloud> {
    let cloud = library::Cloud { folder: folder.to_string_lossy().trim_matches('/').to_string(), client_id: None };
    let sign_in = yeda_net::dropbox::start(&cloud)?;
    println!("\nAllow yeda access to its Dropbox folder:\n\n  {}\n", sign_in.url);
    let _ = Command::new("xdg-open").arg(&sign_in.url).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).spawn();
    eprint!("paste the code Dropbox shows: ");
    std::io::stderr().flush()?;
    let mut code = String::new();
    std::io::stdin().read_line(&mut code)?;
    let secret = yeda_net::dropbox::finish(&cloud, &sign_in.verifier, code.trim())?;
    let remote = library::Remote::Dropbox(cloud.clone());
    yeda_net::remote::login(&remote, &secret)?;
    yeda_secrets::set(&yeda_secrets::remote_account(name, &remote), &secret)?;
    Ok(cloud)
}

/// A file from Zotero's WebDAV, where attachment `KEY/file` is stored as `KEY.zip`. Only reads.
fn from_zotero_webdav(dav: &library::Dav, password: &str, path: &str) -> Result<Vec<u8>> {
    let (key, file) = path.split_once('/').context("not a Zotero storage path")?;
    let (zip, _) = yeda_net::webdav::download(dav, password, &format!("{key}.zip"))?;
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(zip)).context("not a zip file")?;
    let index = archive.index_for_name(file).or((archive.len() == 1).then_some(0)).with_context(|| format!("{file} is not in {key}.zip"))?;
    let mut bytes = Vec::new();
    std::io::Read::read_to_end(&mut archive.by_index(index)?, &mut bytes)?;
    Ok(bytes)
}

/// Copies every PDF at storage `from` to storage `to`, as `<citekey>/<file>`, and points the
/// references at the copies. The originals stay where they are. For Zotero's storage folder, a
/// file missing on disk is downloaded from Zotero's WebDAV, which is only read.
fn copy_pdfs(from: &str, to: &str, dir: &Path) -> Result<()> {
    let mut lib = load_library(dir)?;
    let zotero_dav = (from == ZOTERO_STORAGE).then(zotero_webdav).flatten();
    if let (Some(z), Some(library::Remote::Webdav(target))) = (&zotero_dav, lib.remotes.get(to))
        && target.url.trim_end_matches('/').starts_with(z.url.trim_end_matches('/'))
    {
        anyhow::bail!("{to} is inside Zotero's WebDAV folder ({}); use a folder of its own", z.url);
    }
    let mut zotero_password: Option<String> = None;
    let password = |name: &str| lib.remotes.get(name).map(|r| remote_secret(name, r)).transpose();
    let (from_password, to_password) = (password(from)?, password(to)?);
    let todo: Vec<(usize, usize)> =
        lib.refs.iter().enumerate().flat_map(|(i, r)| r.pdfs.iter().enumerate().filter(|(_, p)| p.storage == from).map(move |(j, _)| (i, j))).collect();
    let mut failed = Vec::new();
    for (n, &(i, j)) in todo.iter().enumerate() {
        let key = lib.refs[i].key.clone();
        eprint!("\r{}/{} {key:<40}", n + 1, todo.len());
        let result = (|| -> Result<library::Ref> {
            let r = &lib.refs[i];
            let pdf = &r.pdfs[j];
            let bytes = match (lib.remote_pdf(pdf), &from_password) {
                (Some(remote), Some(p)) => yeda_net::remote::download(remote.remote, p, &remote.path)?.0,
                _ => {
                    let path = lib.pdf_path(pdf)?;
                    match (fs::read(&path), &zotero_dav) {
                        (Ok(bytes), _) => bytes,
                        (Err(e), Some(z)) if e.kind() == std::io::ErrorKind::NotFound => {
                            let password = match &zotero_password {
                                Some(p) => p.clone(),
                                None => zotero_password.insert(dav_password(z)?).clone(),
                            };
                            from_zotero_webdav(z, &password, &pdf.path)?
                        }
                        (Err(e), _) => return Err(anyhow::Error::from(e).context(path.display().to_string())),
                    }
                }
            };
            // The copy keeps its id, and so its annotations.
            let copy = library::Pdf { id: pdf.id.clone(), ..lib.attach(r, to, &pdf.path)? };
            let mut r = r.clone();
            r.pdfs[j] = copy.clone();
            let dest = lib.pdf_path(&copy)?;
            yeda_fs::write_atomic(&dest, &bytes)?;
            if let (Some(remote), Some(p)) = (lib.remote_pdf(&copy), &to_password) {
                yeda_net::remote::upload(remote.remote, p, &remote.path, &bytes)?;
                yeda_fs::set_cached_version(&dest, yeda_net::remote::current_version(remote.remote, p, &remote.path)?.as_deref())?;
            }
            yeda_fs::apply(dir, [lib.save(&r)?])?;
            Ok(r)
        })();
        match result {
            Ok(r) => lib.refs[i] = r,
            Err(e) if yeda_net::remote::is_unauthorized(&e) => return Err(e),
            Err(e) => failed.push(format!("{key}: {e:#}")),
        }
    }
    eprintln!("\rcopied {} of {} PDFs from {from} to {to}{:30}", todo.len() - failed.len(), todo.len(), "");
    for f in &failed {
        eprintln!("  failed: {f}");
    }
    Ok(())
}

fn detect_picker() -> Picker {
    let options = QueryStdioOptions { terminal_background_color_osc: true, ..QueryStdioOptions::default() };
    let deadline = options.timeout;
    let started = Instant::now();
    let picker = Picker::from_query_stdio_with_options(options).unwrap_or_else(|_| Picker::halfblocks());
    // On timeout (e.g. tmux without passthrough) ratatui-image leaves a thread blocked on stdin
    // that would swallow the first keypress; a plain status request gives it a reply to exit on.
    if started.elapsed() >= deadline {
        let mut out = std::io::stdout();
        let _ = out.write_all(b"\x1b[5n").and_then(|_| out.flush());
    }
    picker
}

fn run(term: &mut DefaultTerminal, app: &mut App) -> Result<()> {
    while !app.quit {
        term.draw(|f| ui::draw(f, app))?;
        if event::poll(Duration::from_millis(200))? {
            match event::read()? {
                Event::Key(k) if k.kind == KeyEventKind::Press => app.on_key(k),
                Event::Paste(text) => app.on_paste(&text),
                Event::Mouse(m) => app.on_mouse(m),
                _ => {}
            }
        }
        app.poll_worker();
        app.poll_graph();
        app.poll_fetch();
        app.poll_setup();
        app.poll_discover();
        app.poll_secret();
        app.poll_store();
        app.poll_critic();
        app.poll_assist();
        app.poll_plan();
        app.poll_git();
        app.poll_text();
        app.poll_cache();
        app.poll_migrate();
        app.log.write(&app.status);
        if let Some(job) = app.job.take() {
            term.draw(|f| ui::draw(f, app))?;
            app.run_job(job);
        }
        if let Some((path, target)) = app.edit_text.take() {
            let mut result = None;
            suspend(term, || result = Some(editor().arg(&path).status()))?;
            match result.unwrap() {
                Ok(_) => app.text_edited(&path, target),
                Err(e) => app.status = format!("editor: {e}"),
            }
        }
        if let Some((path, line)) = app.edit_file.take() {
            if let Some(parent) = path.parent() {
                let _ = fs::create_dir_all(parent);
            }
            let mut result = None;
            suspend(term, || result = Some(editor().args(line.map(|n| format!("+{n}"))).arg(&path).status()))?;
            match result.unwrap() {
                Ok(_) => app.reload(),
                Err(e) => app.status = format!("editor: {e}"),
            }
        }
    }
    Ok(())
}

/// `$EDITOR`, which may carry arguments (`code -w`), else vi.
fn editor() -> Command {
    let editor = std::env::var("EDITOR").unwrap_or_default();
    let mut words = editor.split_whitespace();
    let mut command = Command::new(words.next().unwrap_or("vi"));
    command.args(words);
    command
}

/// Hands the terminal to `f`, then takes it back.
fn suspend(term: &mut DefaultTerminal, f: impl FnOnce()) -> Result<()> {
    execute!(std::io::stdout(), event::DisableBracketedPaste, event::DisableMouseCapture)?;
    ratatui::restore();
    f();
    terminal::enable_raw_mode()?;
    execute!(std::io::stdout(), terminal::EnterAlternateScreen, event::EnableBracketedPaste, event::EnableMouseCapture)?;
    term.clear()?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use clap::{CommandFactory, Parser};

    #[test]
    fn cli_is_consistent() {
        Cli::command().debug_assert();
    }

    #[test]
    fn parses_script_options() {
        let parsed = Cli::try_parse_from(["yeda", "search", "--sort", "-year", "--json", "coll:x"]).unwrap();
        let Some(Action::Script(cli::Script::Search(args))) = parsed.action else { panic!("expected search") };
        assert_eq!(args.sort.as_deref(), Some("-year"));
        assert!(args.json);
        assert_eq!(args.query, ["coll:x"]);
        assert!(Cli::try_parse_from(["yeda", "search", "--nope"]).is_err());
        assert!(Cli::try_parse_from(["yeda", "fetch", "k", "--to"]).is_err());
        let parsed = Cli::try_parse_from(["yeda", "mylib"]).unwrap();
        assert_eq!(parsed.library.as_deref(), Some(Path::new("mylib")));
        assert!(parsed.action.is_none());
    }

    #[test]
    fn completes_subcommands_and_options() {
        let complete = |args: &[&str], index| {
            clap_complete::engine::complete(&mut Cli::command(), args.iter().map(Into::into).collect(), index, None)
                .unwrap()
                .into_iter()
                .map(|c| c.get_value().to_string_lossy().into_owned())
                .collect::<Vec<_>>()
        };
        let commands = complete(&["yeda", ""], 1);
        assert!(commands.iter().any(|c| c == "search"));
        assert!(commands.iter().any(|c| c == "completions"));
        assert!(!commands.iter().any(|c| c == "fetch-window"));
        let options = complete(&["yeda", "search", "--s"], 2);
        assert!(options.iter().any(|c| c == "--saved"));
        assert!(options.iter().any(|c| c == "--sort"));
        let sort = complete(&["yeda", "search", "--sort", "-y"], 3);
        assert!(sort.iter().any(|c| c == "-year"));
    }
}
