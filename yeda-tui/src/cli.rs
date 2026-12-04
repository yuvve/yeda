//! Subcommands that run one TUI command without the TUI, for scripts and agents.

use crate::{citations, discover, fetch, ops, pdftext};
use anyhow::{Context, Result, bail};
use clap::ValueHint;
use clap_complete::engine::ValueCompleter;
use clap_complete::{ArgValueCandidates, ArgValueCompleter, CompletionCandidate, PathCompleter};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};
use yeda_core::annotations;
use yeda_core::browse::{self, Filter, Sort, SortField};
use yeda_core::clusters::Kind;
use yeda_core::library::{self, Library, LlmFeature, Ref};
use yeda_core::search::{self, Searcher};
use yeda_core::tables;

/// Commands that run one TUI command without the TUI, for scripts and agents.
/// A <KEY>… argument may be `-` to read keys from stdin, one per line.
#[derive(clap::Subcommand)]
pub enum Script {
    /// List references matching a query
    Search(SearchArgs),
    /// Show the annotations of a reference
    Annotations(AnnotationsArgs),
    /// Add references by DOI, arXiv ID or ISBN
    Add(AddArgs),
    /// Add a reference by hand
    New(NewArgs),
    /// Delete references
    Delete(RefsArgs),
    /// Print citations
    Cite(CiteArgs),
    /// Export a table as CSV
    Export(ExportArgs),
    /// Attach a PDF to a reference
    Attach(AttachArgs),
    /// Detach a PDF from a reference
    Detach(DetachArgs),
    /// Fetch PDFs from open access or through the library proxy
    Fetch(FetchArgs),
    /// Download remote PDFs to this device; all of them when no key is given
    Cache(RefsArgs),
    /// Extract the annotations stored in PDFs
    Extract(RefsArgs),
    /// Print the citation graph of references, or their clusters by tags or a table column
    Graph(GraphArgs),
    /// Find papers matching a description or like given references
    Discover(DiscoverArgs),
    /// Fill a table's columns with an LLM
    Summarize(SummarizeArgs),
    /// Sync the library through git
    Sync(LibArg),
}

#[derive(clap::Args)]
pub struct LibArg {
    /// Library folder [default: the current folder if it is a library, else `library` in config.toml]
    #[arg(long = "lib", value_name = "DIR", value_hint = ValueHint::DirPath)]
    dir: Option<PathBuf>,
}

#[derive(clap::Args)]
pub struct SearchArgs {
    #[command(flatten)]
    lib: LibArg,
    #[arg(value_name = "QUERY")]
    pub(crate) query: Vec<String>,
    #[arg(long, value_name = "NAME")]
    saved: Option<String>,
    #[arg(long, value_name = "[-]FIELD", allow_hyphen_values = true, add = ArgValueCandidates::new(sort_candidates))]
    pub(crate) sort: Option<String>,
    #[arg(long)]
    pub(crate) json: bool,
}

#[derive(clap::Args)]
pub struct AnnotationsArgs {
    #[command(flatten)]
    lib: LibArg,
    #[arg(value_name = "KEY", add = ArgValueCandidates::new(key_candidates))]
    key: String,
    #[arg(long)]
    json: bool,
}

#[derive(clap::Args)]
pub struct AddArgs {
    #[command(flatten)]
    lib: LibArg,
    #[arg(value_name = "ID", required = true)]
    ids: Vec<String>,
    #[arg(long, value_name = "COLLECTION")]
    to: Option<String>,
    #[arg(long)]
    tag: Vec<String>,
}

#[derive(clap::Args)]
pub struct NewArgs {
    #[command(flatten)]
    lib: LibArg,
    #[arg(long)]
    title: String,
    #[arg(long = "type")]
    kind: Option<String>,
    #[arg(long, value_name = "\"A; B\"")]
    authors: Option<String>,
    #[arg(long)]
    year: Option<String>,
    #[arg(long)]
    doi: Option<String>,
    #[arg(long)]
    url: Option<String>,
    #[arg(long)]
    journal: Option<String>,
    #[arg(long)]
    publisher: Option<String>,
    #[arg(long)]
    r#abstract: Option<String>,
    #[arg(long, value_name = "COLLECTION")]
    to: Option<String>,
    #[arg(long)]
    tag: Vec<String>,
}

#[derive(clap::Args)]
pub struct RefsArgs {
    #[command(flatten)]
    lib: LibArg,
    #[arg(value_name = "KEY", add = ArgValueCandidates::new(key_candidates))]
    keys: Vec<String>,
}

#[derive(clap::Args)]
pub struct CiteArgs {
    #[command(flatten)]
    lib: LibArg,
    #[arg(value_name = "KEY", add = ArgValueCandidates::new(key_candidates))]
    keys: Vec<String>,
    #[arg(long, value_name = "bibtex|ident|style|FILE.csl", add = ArgValueCompleter::new(format_candidates))]
    format: Option<String>,
}

#[derive(clap::Args)]
pub struct ExportArgs {
    #[command(flatten)]
    lib: LibArg,
    table: String,
    #[arg(value_name = "FILE.csv", value_hint = ValueHint::FilePath)]
    file: Option<String>,
}

#[derive(clap::Args)]
pub struct AttachArgs {
    #[command(flatten)]
    lib: LibArg,
    #[arg(value_name = "KEY", add = ArgValueCandidates::new(key_candidates))]
    key: String,
    #[arg(value_name = "FILE.pdf", value_hint = ValueHint::FilePath)]
    file: String,
    #[arg(long, value_name = "LOCATION")]
    to: Option<String>,
}

#[derive(clap::Args)]
pub struct DetachArgs {
    #[command(flatten)]
    lib: LibArg,
    #[arg(value_name = "KEY", add = ArgValueCandidates::new(key_candidates))]
    key: String,
    #[arg(long, value_name = "ID")]
    pdf: Option<String>,
}

#[derive(clap::Args)]
pub struct FetchArgs {
    #[command(flatten)]
    lib: LibArg,
    #[arg(value_name = "KEY", add = ArgValueCandidates::new(key_candidates))]
    keys: Vec<String>,
    #[arg(long, value_name = "LOCATION")]
    to: Option<String>,
    #[arg(long)]
    no_window: bool,
}

#[derive(clap::Args)]
pub struct GraphArgs {
    #[command(flatten)]
    lib: LibArg,
    #[arg(value_name = "KEY", add = ArgValueCandidates::new(key_candidates))]
    keys: Vec<String>,
    #[arg(long, conflicts_with_all = ["tags", "column"])]
    refresh: bool,
    #[arg(long, conflicts_with = "column")]
    tags: bool,
    #[arg(long)]
    column: Option<String>,
}

#[derive(clap::Args)]
pub struct DiscoverArgs {
    #[command(flatten)]
    lib: LibArg,
    #[arg(value_name = "DESCRIPTION")]
    description: Vec<String>,
    #[arg(long, value_name = "KEY", add = ArgValueCandidates::new(key_candidates))]
    like: Vec<String>,
    #[arg(long, value_name = "PROFILE")]
    llm: Option<String>,
    #[arg(long)]
    json: bool,
}

#[derive(clap::Args)]
pub struct SummarizeArgs {
    #[command(flatten)]
    lib: LibArg,
    #[arg(value_name = "KEY", add = ArgValueCandidates::new(key_candidates))]
    keys: Vec<String>,
    #[arg(long)]
    table: Option<String>,
    #[arg(long, value_name = "PROFILE")]
    llm: Option<String>,
    #[arg(long)]
    overwrite: bool,
}

/// `println!` that returns an error instead of panicking when stdout is closed, as by `| head`.
macro_rules! out {
    ($($arg:tt)*) => { writeln!(std::io::stdout(), $($arg)*)? };
}

impl Script {
    fn lib(&self) -> Option<&Path> {
        match self {
            Self::Search(a) => a.lib.dir.as_deref(),
            Self::Annotations(a) => a.lib.dir.as_deref(),
            Self::Add(a) => a.lib.dir.as_deref(),
            Self::New(a) => a.lib.dir.as_deref(),
            Self::Delete(a) => a.lib.dir.as_deref(),
            Self::Cite(a) => a.lib.dir.as_deref(),
            Self::Export(a) => a.lib.dir.as_deref(),
            Self::Attach(a) => a.lib.dir.as_deref(),
            Self::Detach(a) => a.lib.dir.as_deref(),
            Self::Fetch(a) => a.lib.dir.as_deref(),
            Self::Cache(a) => a.lib.dir.as_deref(),
            Self::Extract(a) => a.lib.dir.as_deref(),
            Self::Graph(a) => a.lib.dir.as_deref(),
            Self::Discover(a) => a.lib.dir.as_deref(),
            Self::Summarize(a) => a.lib.dir.as_deref(),
            Self::Sync(a) => a.dir.as_deref(),
        }
    }
}

/// Runs `script`; a closed stdout (as by `| head`) is not an error.
pub fn run(script: Script) -> Result<()> {
    dispatch(script).or_else(|e| {
        if e.downcast_ref::<std::io::Error>().is_some_and(|e| e.kind() == std::io::ErrorKind::BrokenPipe) {
            Ok(())
        } else {
            Err(e)
        }
    })
}

fn dispatch(script: Script) -> Result<()> {
    let dir = crate::library_dir(script.lib())?;
    let dir = dir.canonicalize().unwrap_or(dir);
    let mut lib = crate::load_library(&dir)?;
    for (_, e) in &lib.unreadable {
        eprintln!("left out: {e}");
    }
    for warning in &lib.warnings {
        eprintln!("warning: {warning}");
    }
    match &script {
        Script::Search(a) => search(&lib, a),
        Script::Annotations(a) => show_annotations(&lib, &dir, a),
        Script::Add(a) => add(&mut lib, &dir, a),
        Script::New(a) => new(&lib, &dir, a),
        Script::Delete(a) => {
            let keys = keys(&lib, &a.keys)?;
            let effects = keys.iter().map(|k| lib.delete(k)).collect::<Result<Vec<_>>>()?;
            yeda_fs::apply(&dir, effects.concat())?;
            eprintln!("deleted {}", keys.join(", "));
            Ok(())
        }
        Script::Cite(a) => {
            let refs = refs(&lib, &a.keys)?;
            write!(std::io::stdout(), "{}", ops::cite_text(&lib, &dir, &refs, a.format.as_deref().unwrap_or_default())?.0)?;
            Ok(())
        }
        Script::Export(a) => {
            let table = &a.table;
            let (csv, n) = tables::export_csv(&lib, table)?;
            match &a.file {
                Some(path) => {
                    let path = ops::expand_home(path);
                    std::fs::write(&path, csv).with_context(|| path.display().to_string())?;
                    eprintln!("exported {n} rows of '{table}' to {}", path.display());
                }
                None => write!(std::io::stdout(), "{csv}")?,
            }
            Ok(())
        }
        Script::Attach(a) => attach(&lib, &dir, a),
        Script::Detach(a) => detach(&lib, &dir, a),
        Script::Fetch(a) => fetch_pdfs(&mut lib, &dir, a),
        Script::Cache(a) => cache(&lib, a),
        Script::Extract(a) => {
            for key in keys(&lib, &a.keys)? {
                let r = &lib.refs[ops::ref_index(&lib, &key)?];
                let n = ops::extract_annotations(&lib, &dir, r, &mut |effects| yeda_fs::apply(&dir, effects))?;
                eprintln!("{key}: {n} annotations extracted");
            }
            Ok(())
        }
        Script::Graph(a) => graph(&mut lib, &dir, a),
        Script::Discover(a) => discover(&lib, a),
        Script::Summarize(a) => summarize(&mut lib, &dir, a),
        Script::Sync(_) => {
            let report = crate::sync::run(&dir, None, &|line| eprintln!("{line}"))?;
            eprintln!("{report}");
            Ok(())
        }
    }
}

/// Keys and titles from the default library.
fn key_candidates() -> Vec<CompletionCandidate> {
    let Ok(lib) = crate::library_dir(None).and_then(|d| crate::load_library(&d)) else { return Vec::new() };
    lib.refs.into_iter().map(|r| CompletionCandidate::new(r.key).help(Some(r.title.into()))).collect()
}

fn sort_candidates() -> Vec<CompletionCandidate> {
    SortField::ALL
        .into_iter()
        .filter_map(|f| match serde_json::to_value(f).ok()? {
            Value::String(name) => Some(name),
            _ => None,
        })
        .flat_map(|f| [format!("-{f}"), f])
        .map(CompletionCandidate::new)
        .collect()
}

fn format_candidates(current: &std::ffi::OsStr) -> Vec<CompletionCandidate> {
    let prefix = current.to_string_lossy();
    let mut found: Vec<_> = ["bibtex", "ident", "style"].into_iter().filter(|f| f.starts_with(&*prefix)).map(CompletionCandidate::new).collect();
    found.extend(PathCompleter::any().filter(|p| p.extension().is_some_and(|e| e == "csl") && p.is_file()).complete(current));
    found
}

/// `args`, or the first word of each line of stdin when `args` is `-`; each must be a key in the library.
fn keys(lib: &Library, args: &[String]) -> Result<Vec<String>> {
    let keys: Vec<String> = match args {
        [dash] if dash == "-" => {
            let lines = std::io::stdin().lock().lines().collect::<std::io::Result<Vec<_>>>()?;
            lines.iter().filter_map(|l| l.split_whitespace().next()).map(String::from).collect()
        }
        _ => args.to_vec(),
    };
    anyhow::ensure!(!keys.is_empty(), "name at least one reference by its key");
    for k in &keys {
        ops::ref_index(lib, k)?;
    }
    Ok(keys)
}

fn refs(lib: &Library, args: &[String]) -> Result<Vec<Ref>> {
    Ok(keys(lib, args)?.iter().filter_map(|k| lib.get(k).cloned()).collect())
}

/// Shows `s` on one line of a terminal, replacing the last; `""` clears it.
fn progress(s: &str) {
    use std::io::IsTerminal;
    if std::io::stderr().is_terminal() {
        eprint!("\r\x1b[K{s}");
    }
}

fn ref_json(r: &Ref) -> Value {
    let mut v = serde_json::to_value(r).unwrap_or_default();
    v["key"] = r.key.clone().into();
    v["tables"] = serde_json::to_value(&r.tables).unwrap_or_default();
    v
}

fn print_json(v: &Value) -> Result<()> {
    out!("{}", serde_json::to_string_pretty(v)?);
    Ok(())
}

fn short_authors(authors: &[String]) -> String {
    match authors {
        [] => String::new(),
        [one] => one.clone(),
        [first, ..] => format!("{first} et al."),
    }
}

/// `-year` sorts by year, newest first; `field` alone ascending.
fn parse_sort(s: &str) -> Result<Sort> {
    let (descending, field) = s.strip_prefix('-').map_or((false, s), |f| (true, f));
    let field = SortField::ALL
        .into_iter()
        .find(|f| serde_json::to_value(f).ok().and_then(|v| v.as_str().map(|n| n == field)).unwrap_or(false))
        .with_context(|| format!("sort by key, title, author, year, status or type, not '{field}'"))?;
    Ok(Sort { field, descending })
}

fn search(lib: &Library, a: &SearchArgs) -> Result<()> {
    let query = a.query.join(" ");
    let (filter, mut sort) = match a.saved.as_deref() {
        Some(name) => {
            let saved = lib.searches.get(name).with_context(|| format!("no saved search named '{name}'"))?;
            (Filter::Search(name.into(), saved.query.clone()), saved.order().unwrap_or_default())
        }
        None => (Filter::All, Sort::default()),
    };
    if let Some(s) = a.sort.as_deref() {
        sort = parse_sort(s)?;
    }
    let mut searcher = Searcher::new();
    let uses_text = [query.as_str(), if let Filter::Search(_, q) = &filter { q } else { "" }]
        .iter()
        .any(|q| search::parse(q).fields.iter().any(|(name, _)| name == "text"));
    if uses_text {
        index_text(lib, &mut searcher);
    }
    let mut visible = browse::visible(&mut searcher, lib, &filter, &query);
    browse::sort(lib, &mut visible, sort);
    let found = visible.iter().map(|&i| &lib.refs[i]);
    if a.json {
        return print_json(&Value::Array(found.map(ref_json).collect()));
    }
    for r in found {
        out!("{}\t{}\t{}\t{}", r.key, r.year.map(|y| y.to_string()).unwrap_or_default(), short_authors(&r.authors), r.title);
    }
    Ok(())
}

/// Gives `searcher` the text of every PDF on this device, for `text:` terms.
fn index_text(lib: &Library, searcher: &mut Searcher) {
    let pdfs: Vec<(String, PathBuf)> =
        lib.refs.iter().flat_map(|r| r.pdfs.iter().filter_map(|p| Some((r.key.clone(), lib.pdf_path(p).ok()?)))).filter(|(_, p)| p.is_file()).collect();
    eprintln!("reading the text of {} PDFs…", pdfs.len());
    for (key, text) in pdftext::spawn(pdfs, lib.cache.clone()) {
        match text {
            Ok(t) => searcher.add_text(&key, &t),
            Err(e) => eprintln!("{key}: {e}"),
        }
    }
}

fn show_annotations(lib: &Library, dir: &Path, a: &AnnotationsArgs) -> Result<()> {
    let key = &a.key;
    let r = &lib.refs[ops::ref_index(lib, key)?];
    let mut out = Vec::new();
    for pdf in &r.pdfs {
        let file = dir.join(annotations::file_path(key, pdf));
        let folder = dir.join(library::pdf_annotations_dir(key, pdf));
        for an in ops::load_annotations(dir, key, pdf) {
            let image = an.image.as_ref().map(|i| folder.join(i));
            if a.json {
                let mut v = serde_json::to_value(&an)?;
                v["pdf"] = pdf.id.clone().into();
                v["file"] = file.to_string_lossy().into();
                v["image"] = image.map(|p| p.to_string_lossy().into_owned()).into();
                out.push(v);
            } else {
                let what = [an.text.as_deref(), an.comment.as_deref(), image.as_deref().and_then(Path::to_str)];
                let what: Vec<&str> = what.into_iter().flatten().map(str::trim).filter(|s| !s.is_empty()).collect();
                out!("p. {}\t{}\t{}", an.page, an.kind, what.join(" · ").replace('\n', " "));
            }
        }
    }
    if a.json {
        print_json(&Value::Array(out))?;
    }
    Ok(())
}

fn add(lib: &mut Library, dir: &Path, a: &AddArgs) -> Result<()> {
    let ids = a.ids.iter().flat_map(|p| yeda_core::ids::split_ids(p));
    let tags = &a.tag;
    let mut failed = 0;
    for id in ids {
        let result = (|| -> Result<(String, bool)> {
            let mut r = yeda_net::wand::fetch(id)?;
            if let Some(x) = r.doi.as_deref().and_then(|d| lib.find_doi(d)) {
                let key = x.key.clone();
                if !tags.is_empty() {
                    let mut x = x.clone();
                    if x.add_tags(tags) {
                        yeda_fs::apply(dir, [lib.save(&x)?])?;
                        *lib.refs.iter_mut().find(|r| r.key == key).unwrap() = x;
                    }
                }
                return Ok((key, true));
            }
            r.key = lib.unique_key(&r);
            r.collections = a.to.iter().cloned().collect();
            r.add_tags(tags);
            yeda_fs::apply(dir, [lib.save(&r)?])?;
            let key = r.key.clone();
            lib.refs.push(r);
            Ok((key, false))
        })();
        match result {
            Ok((key, false)) => out!("{key}"),
            Ok((key, true)) => {
                out!("{key}");
                eprintln!("{id}: already in the library as {key}");
            }
            Err(e) => {
                failed += 1;
                eprintln!("{id}: {e:#}");
            }
        }
    }
    anyhow::ensure!(failed == 0, "{failed} could not be added");
    Ok(())
}

fn new(lib: &Library, dir: &Path, a: &NewArgs) -> Result<()> {
    let title = a.title.trim();
    anyhow::ensure!(!title.is_empty(), "give it a --title");
    let mut r = Ref {
        kind: a.kind.as_deref().map_or_else(|| "article".into(), str::to_lowercase),
        title: title.into(),
        authors: a.authors.as_deref().unwrap_or_default().split(';').map(str::trim).filter(|s| !s.is_empty()).map(String::from).collect(),
        year: a.year.as_deref().map(|y| y.parse().context("the year is a number")).transpose()?,
        doi: a.doi.as_deref().map(str::to_lowercase),
        collections: a.to.iter().cloned().collect(),
        ..Default::default()
    };
    if let Some(x) = r.doi.as_deref().and_then(|d| lib.find_doi(d)) {
        bail!("{} has this DOI already", x.key);
    }
    for (k, v) in [("url", &a.url), ("journal", &a.journal), ("publisher", &a.publisher), ("abstract", &a.r#abstract)] {
        if let Some(v) = v {
            r.extra.insert(k.into(), toml::Value::String(v.clone()));
        }
    }
    r.add_tags(&a.tag);
    r.key = lib.unique_key(&r);
    yeda_fs::apply(dir, [lib.save(&r)?])?;
    out!("{}", r.key);
    Ok(())
}

/// The location named by `--to`, else `fallback`, else the only one there is; with its remote secret.
fn location(lib: &Library, to: Option<&str>, fallback: Option<&String>) -> Result<(String, Option<String>)> {
    let names: Vec<&String> = lib.locations.keys().chain(lib.remotes.keys()).collect();
    let location = match (to, fallback, names.as_slice()) {
        (Some(l), ..) => l.to_string(),
        (None, Some(l), _) => l.clone(),
        (None, None, [only]) => only.to_string(),
        _ => bail!("name a location with --to: {}", names.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")),
    };
    anyhow::ensure!(names.contains(&&location), "no location named '{location}'");
    let password = lib.remotes.get(&location).map(|r| crate::remote_secret(&location, r)).transpose()?;
    Ok((location, password))
}

fn attach(lib: &Library, dir: &Path, a: &AttachArgs) -> Result<()> {
    let key = &a.key;
    let r = &lib.refs[ops::ref_index(lib, key)?];
    let (location, password) = location(lib, a.to.as_deref(), None)?;
    let r = ops::attach_file(lib, r, &ops::expand_home(&a.file), &location, password.as_deref())?;
    yeda_fs::apply(dir, [lib.save(&r)?])?;
    let pdf = r.pdfs.last().unwrap();
    eprintln!("attached {}:{} as PDF {}", pdf.location, pdf.path, pdf.id);
    Ok(())
}

fn detach(lib: &Library, dir: &Path, a: &DetachArgs) -> Result<()> {
    let key = &a.key;
    let mut r = lib.refs[ops::ref_index(lib, key)?].clone();
    let pdf = match (a.pdf.as_deref(), r.pdfs.as_slice()) {
        (Some(id), pdfs) => pdfs.iter().find(|p| p.id == id).with_context(|| format!("{key} has no PDF {id}"))?,
        (None, []) => bail!("{key} has no PDF"),
        (None, [only]) => only,
        (None, pdfs) => bail!("{key} has several PDFs; pick one with --pdf: {}", pdfs.iter().map(|p| format!("{} ({}:{})", p.id, p.location, p.path)).collect::<Vec<_>>().join(", ")),
    }
    .clone();
    r.pdfs.retain(|p| p.id != pdf.id);
    yeda_fs::apply(dir, [lib.save(&r)?, yeda_core::Effect::remove(library::pdf_annotations_dir(key, &pdf))])?;
    eprintln!("detached {}:{}", pdf.location, pdf.path);
    Ok(())
}

fn fetch_pdfs(lib: &mut Library, dir: &Path, a: &FetchArgs) -> Result<()> {
    let keys = keys(lib, &a.keys)?;
    let (location, password) = location(lib, a.to.as_deref(), lib.fulltext.location.as_ref())?;
    let refs: Vec<&Ref> = keys.iter().filter_map(|k| lib.get(k)).collect();
    let request = ops::fetch_request(lib, refs, !a.no_window, None);
    anyhow::ensure!(!request.items.is_empty(), "they already have PDFs");
    let mut failed = 0;
    for msg in fetch::spawn(request) {
        progress("");
        let (key, result) = match msg {
            fetch::Msg::Progress(s) => {
                progress(&s);
                continue;
            }
            fetch::Msg::Done => break,
            fetch::Msg::Failed { key, reason } => (key, Err(anyhow::anyhow!(reason))),
            fetch::Msg::Saved { key, file, verify } => {
                let result = (|| {
                    let i = ops::ref_index(lib, &key)?;
                    if verify {
                        ops::check_download(&lib.refs[i], &file)?;
                    }
                    let r = ops::attach_file(lib, &lib.refs[i], &file, &location, password.as_deref())?;
                    yeda_fs::apply(dir, [lib.save(&r)?])?;
                    lib.refs[i] = r;
                    let _ = std::fs::remove_file(&file);
                    Ok(())
                })();
                (key, result)
            }
        };
        match result {
            Ok(()) => out!("{key}"),
            Err(e) => {
                failed += 1;
                eprintln!("{key}: {e:#}");
            }
        }
    }
    anyhow::ensure!(failed == 0, "{failed} PDFs not fetched");
    Ok(())
}

fn cache(lib: &Library, a: &RefsArgs) -> Result<()> {
    let refs: Vec<Ref> = if a.keys.is_empty() { lib.refs.clone() } else { refs(lib, &a.keys)? };
    let pdfs: Vec<_> = refs.iter().flat_map(|r| &r.pdfs).filter_map(|p| Some((lib.remote_pdf(p)?, lib.pdf_path(p).ok()?))).collect();
    let mut passwords: HashMap<String, String> = HashMap::new();
    let mut failed = 0;
    for (n, (remote, path)) in pdfs.iter().enumerate() {
        let account = yeda_secrets::remote_account(remote.location, remote.remote);
        if !passwords.contains_key(&account) {
            passwords.insert(account.clone(), crate::remote_secret(remote.location, remote.remote)?);
        }
        eprint!("\r{}/{}", n + 1, pdfs.len());
        match ops::sync_pdf(remote.remote, &passwords[&account], &remote.path, path) {
            Ok(()) => {}
            Err(e) if yeda_net::remote::is_unauthorized(&e) => return Err(e),
            Err(e) => {
                failed += 1;
                eprintln!("\r{}: {e:#}", remote.path);
            }
        }
    }
    eprintln!("\r{} of {} remote PDFs cached", pdfs.len() - failed, pdfs.len());
    anyhow::ensure!(failed == 0, "{failed} failed");
    Ok(())
}

fn graph(lib: &mut Library, dir: &Path, a: &GraphArgs) -> Result<()> {
    let refs = refs(lib, &a.keys)?;
    if a.tags || a.column.is_some() {
        let clusters = ops::clusters(lib, refs.iter().collect(), a.column.as_deref())?;
        let labels: Vec<Value> = clusters
            .nodes
            .iter()
            .filter(|n| n.kind == Kind::Label)
            .map(|n| {
                let papers: Vec<&str> = n.links.iter().filter_map(|&i| match &clusters.nodes[i].kind {
                    Kind::Paper(key) => Some(key.as_str()),
                    Kind::Label => None,
                }).collect();
                json!({ "label": n.name, "papers": papers })
            })
            .collect();
        return print_json(&Value::Array(labels));
    }
    let request = |key: Option<String>| citations::Request {
        refs: lib.refs.clone(),
        seeds: refs.iter().map(|r| r.key.clone()).collect(),
        settings: lib.graph.clone(),
        cache: lib.cache.clone().unwrap_or_else(std::env::temp_dir),
        key,
        refresh: a.refresh,
        explored: Vec::new(),
        opened: Vec::new(),
    };
    let mut key = None;
    let fetched = loop {
        let mut result = None;
        for msg in citations::spawn(request(key.clone())) {
            match msg {
                citations::Msg::Progress(s) => progress(&s),
                citations::Msg::Done(r) => result = Some(r.map_err(anyhow::Error::msg)),
                citations::Msg::OverBudget if key.is_none() => {
                    key = yeda_secrets::get(yeda_secrets::OPENALEX)?;
                    if key.is_none() {
                        bail!("OpenAlex's keyless daily budget is used up; set an API key in yeda with :setup openalex");
                    }
                }
                citations::Msg::OverBudget => bail!("OpenAlex's daily budget for this key is used up; what was fetched is cached"),
            }
        }
        progress("");
        if let Some(r) = result {
            break r?;
        }
    };
    let unknown = fetched.unknown.clone();
    let (graph, effects) = ops::finish_graph(lib, fetched);
    yeda_fs::apply(dir, effects.into_iter().collect::<Result<Vec<_>>>()?)?;
    let nodes: Vec<Value> = graph
        .nodes
        .iter()
        .map(|n| {
            json!({
                "id": n.id, "key": n.key, "seed": n.seed, "title": n.title, "year": n.year, "first_author": n.first_author,
                "doi": n.doi, "cited_by": n.cited_by, "cited_by_seeds": n.cited_by_seeds, "cites_seeds": n.cites_seeds,
            })
        })
        .collect();
    let edges: Vec<Value> = graph.edges.iter().map(|&(citing, cited)| json!({ "citing": graph.nodes[citing].id, "cited": graph.nodes[cited].id })).collect();
    print_json(&json!({ "nodes": nodes, "edges": edges, "not_in_openalex": unknown }))
}

/// The API key or OAuth credentials for the profile's provider, from the secret store.
fn llm_key(b: &yeda_core::llm::Bound) -> Result<Option<String>> {
    let account = yeda_secrets::provider_account(&b.provider, b.url());
    let alias = b.settings.alias.as_deref();
    let mut key = yeda_secrets::get_as(&account, alias)?;
    anyhow::ensure!(key.is_some() || !b.needs_key(), "no credential stored for provider '{}'; set it in yeda with :setup llm providers", b.provider);
    ops::renew_credential(b, &mut key, false)?;
    Ok(key)
}

fn discover(lib: &Library, a: &DiscoverArgs) -> Result<()> {
    let prompt = a.description.join(" ");
    let like = &a.like;
    for k in like {
        ops::ref_index(lib, k)?;
    }
    anyhow::ensure!(!prompt.trim().is_empty() || !like.is_empty(), "describe what to look for, or name references with --like");
    let (name, profile) = lib.llm_profile(LlmFeature::Discover, a.llm.as_deref())?;
    let key = llm_key(&profile)?;
    let from: Vec<Ref> = like.iter().filter_map(|k| lib.get(k)).cloned().collect();
    let mut keys = std::collections::HashMap::new();
    for (provider, account) in [
        (yeda_core::web_search::Provider::Keenable, yeda_secrets::KEENABLE),
        (yeda_core::web_search::Provider::Exa, yeda_secrets::EXA),
        (yeda_core::web_search::Provider::Parallel, yeda_secrets::PARALLEL),
        (yeda_core::web_search::Provider::Firecrawl, yeda_secrets::FIRECRAWL),
    ] {
        if let Some(k) = yeda_secrets::get(account).ok().flatten() {
            keys.insert(provider, k);
        }
    }
    keys.extend(crate::websearch::searxng_login(&lib.web_search));
    eprintln!("asking {name} at {}…", profile.url());
    let input = discover::Input {
        profile,
        key,
        prompt,
        from,
        openalex_key: yeda_secrets::get(yeda_secrets::OPENALEX).ok().flatten(),
        settings: lib.web_search.clone(),
        keys,
        cache: lib.cache.clone(),
        fresh: false,
    };
    let (found, note) = discover::run(&input, &|line| eprintln!("{line}"))?;
    if let Some(note) = note {
        eprintln!("note: {note}");
    }
    if a.json {
        let found: Vec<Value> = found
            .iter()
            .map(|c| {
                json!({
                    "id": c.id(), "title": c.title(), "authors": c.authors(), "year": c.work.as_ref().and_then(|w| w.year).or(c.found.year),
                    "why": c.found.why, "in_openalex": c.work.is_some(), "in_library": c.in_library(lib).map(|r| &r.key),
                })
            })
            .collect();
        return print_json(&Value::Array(found));
    }
    for c in &found {
        let mark = if c.in_library(lib).is_some() { "in library" } else if c.work.is_some() { "" } else { "not in OpenAlex" };
        let year = c.work.as_ref().and_then(|w| w.year).or(c.found.year).map(|y| y.to_string()).unwrap_or_default();
        out!("{}\t{year}\t{}\t{}\t{mark}", c.id().unwrap_or_default(), c.authors(), c.title());
    }
    Ok(())
}

fn summarize(lib: &mut Library, dir: &Path, a: &SummarizeArgs) -> Result<()> {
    let keys = keys(lib, &a.keys)?;
    let table_name = ops::table_name(lib, a.table.as_deref())?;
    let table = lib.tables[&table_name].clone();
    let (profile_name, profile) = lib.llm_profile(LlmFeature::Summarize, a.llm.as_deref())?;
    let overwrite = a.overwrite;
    let mut jobs = Vec::new();
    for key in &keys {
        let r = &lib.refs[ops::ref_index(lib, key)?];
        let pdf = ops::pdfs_by_annotations(dir, r).into_iter().next().map(|(p, _)| p);
        let annots = pdf.as_ref().map(|p| ops::load_annotations(dir, key, p)).unwrap_or_default();
        jobs.extend(tables::plan(lib, &table_name, &table, r, pdf.as_ref(), &annots, overwrite));
    }
    anyhow::ensure!(!jobs.is_empty(), "nothing to fill in '{table_name}' (--overwrite regenerates existing cells)");
    let mut key = llm_key(&profile)?;
    let (total, mut failed) = (jobs.len(), 0);
    let mut usage = yeda_core::llm::Usage::default();
    for (n, job) in jobs.into_iter().enumerate() {
        let k = job.key.clone();
        eprintln!("summarizing {k} ({}/{total}) with {profile_name} at {}…", n + 1, profile.url());
        let result = ops::summarize_renewing(&profile, job, &mut key).and_then(|(row, note, used)| {
            usage.add(&used);
            let i = ops::ref_index(lib, &k)?;
            tables::merge(&mut lib.refs[i], &table_name, row, overwrite);
            yeda_fs::apply(dir, [lib.save_ai(&lib.refs[i])?])?;
            Ok(note)
        });
        match result {
            Ok(note) => {
                out!("{k}");
                if let Some(note) = note {
                    eprintln!("{k}: {note}");
                }
            }
            Err(e) => {
                failed += 1;
                eprintln!("{k}: {e:#}");
            }
        }
    }
    if let Some(used) = usage.summary() {
        eprintln!("{used}");
    }
    anyhow::ensure!(failed == 0, "{failed} of {total} not summarized");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_sort() {
        assert_eq!(parse_sort("-year").unwrap(), Sort { field: SortField::Year, descending: true });
        assert!(parse_sort("bogus").is_err());
    }
}
