//! The reader's Tauri commands; yeda-android registers them next to its own.

#[cfg(desktop)]
pub mod fetch;

use std::path::PathBuf;
use std::sync::Mutex;

use serde::Serialize;
use serde_json::{Map, Value as Json};
use tauri::State;
use tauri::ipc::{InvokeBody, Request, Response};
use yeda_core::annotations;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, clap::ValueEnum, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum KeyScheme {
    #[default]
    Vim,
    NonVim,
}

pub struct Doc {
    pub pdf: PathBuf,
    pub annotations: PathBuf,
    pub page: Option<u32>,
    pub keys: KeyScheme,
}

impl Doc {
    pub fn with_sidecar(pdf: PathBuf, page: Option<u32>) -> Doc {
        let mut sidecar = pdf.clone().into_os_string();
        sidecar.push(".annotations");
        Doc { pdf, annotations: sidecar.into(), page, keys: KeyScheme::Vim }
    }
}

/// The open document; desktop sets it from the command line, Android when a reference or file is opened.
#[derive(Default)]
pub struct Current(pub Mutex<Option<Doc>>);

impl Current {
    fn with<T>(&self, f: impl FnOnce(&Doc) -> anyhow::Result<T>) -> Result<T, String> {
        let doc = self.0.lock().unwrap();
        f(doc.as_ref().ok_or("no document open")?).map_err(|e| format!("{e:#}"))
    }

    pub fn open(&self, doc: Doc) {
        *self.0.lock().unwrap() = Some(doc);
    }
}

/// Every command `invoke_handler` registers.
pub const COMMANDS: &[&str] = &[
    "launch", "read_pdf", "load_annotations", "load_critic_annotations",
    "save_annotations", "delete_annotations", "read_image", "save_image",
];

pub fn invoke_handler<R: tauri::Runtime>() -> impl Fn(tauri::ipc::Invoke<R>) -> bool + Send + Sync + 'static {
    tauri::generate_handler![
        launch, read_pdf, load_annotations, load_critic_annotations,
        save_annotations, delete_annotations, read_image, save_image,
    ]
}

#[derive(Serialize)]
struct Launch {
    title: String,
    page: Option<u32>,
    keys: KeyScheme,
}

#[tauri::command]
fn launch(current: State<Current>) -> Option<Launch> {
    current
        .with(|doc| {
            let title = doc.pdf.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            Ok(Launch { title, page: doc.page, keys: doc.keys })
        })
        .ok()
}

#[tauri::command]
fn read_pdf(current: State<Current>) -> Result<Response, String> {
    current.with(|doc| std::fs::read(&doc.pdf).map(Response::new).map_err(|e| anyhow::anyhow!("{}: {e}", doc.pdf.display())))
}

fn annotations_file(doc: &Doc) -> PathBuf {
    doc.annotations.join(annotations::FILE)
}

#[tauri::command]
fn load_annotations(current: State<Current>) -> Result<Vec<Json>, String> {
    current.with(|doc| annotations::to_json(yeda_fs::read_optional(&annotations_file(doc))?.as_deref()))
}

#[tauri::command]
fn load_critic_annotations(current: State<Current>) -> Result<Vec<Json>, String> {
    current.with(|doc| annotations::to_json(yeda_fs::read_optional(&doc.annotations.join(annotations::CRITIC_FILE))?.as_deref()))
}

/// Re-reads the file right before merging, since yeda-tui may have written it since.
#[tauri::command]
fn save_annotations(current: State<Current>, annotations: Vec<Map<String, Json>>) -> Result<(), String> {
    current.with(|doc| {
        yeda_fs::locked(&doc.annotations, || {
            let path = annotations_file(doc);
            let merged = annotations::merge(yeda_fs::read_optional(&path)?.as_deref(), annotations)?;
            Ok(yeda_fs::write_atomic(&path, merged.as_bytes())?)
        })
    })
}

#[tauri::command]
fn delete_annotations(current: State<Current>, ids: Vec<String>) -> Result<(), String> {
    current.with(|doc| {
        yeda_fs::locked(&doc.annotations, || {
            let path = annotations_file(doc);
            let (kept, images) = annotations::delete(yeda_fs::read_optional(&path)?.as_deref(), &ids)?;
            yeda_fs::write_atomic(&path, kept.as_bytes())?;
            let effects = images.into_iter().map(yeda_core::Effect::remove);
            yeda_fs::apply(&doc.annotations, effects)
        })
    })
}

fn image_path(doc: &Doc, id: &str) -> anyhow::Result<PathBuf> {
    Ok(doc.annotations.join(annotations::image_name(id)?))
}

#[tauri::command]
fn read_image(current: State<Current>, id: String) -> Result<Response, String> {
    current.with(|doc| Ok(Response::new(std::fs::read(image_path(doc, &id)?)?)))
}

/// Takes the PNG as the raw request body and the annotation id in the `id` header.
#[tauri::command]
fn save_image(current: State<Current>, request: Request) -> Result<(), String> {
    // Android's postMessage IPC has no raw bodies; it sends the bytes as a JSON array.
    let png = match request.body() {
        InvokeBody::Raw(png) => png.clone(),
        InvokeBody::Json(v) => serde_json::from_value(v.clone()).map_err(|_| "expected PNG bytes")?,
    };
    let id = request.headers().get("id").and_then(|v| v.to_str().ok()).ok_or("missing id header")?;
    current.with(|doc| Ok(yeda_fs::write_atomic(&image_path(doc, id)?, &png)?))
}

/// A PDF to open in the reader.
#[derive(clap::Args)]
pub struct ReadArgs {
    /// The PDF file
    #[arg(value_hint = clap::ValueHint::FilePath)]
    pub pdf: PathBuf,
    /// Folder for its annotations [default: <file.pdf>.annotations]
    #[arg(long, value_name = "DIR", value_hint = clap::ValueHint::DirPath)]
    pub annotations: Option<PathBuf>,
    /// Page to open at
    #[arg(long, value_name = "N")]
    pub page: Option<u32>,
    /// Keys: vim or non-vim
    #[arg(long, value_enum, default_value_t = KeyScheme::Vim)]
    pub keys: KeyScheme,
}

#[derive(clap::Parser)]
#[command(name = "yeda-reader", about = "yeda's PDF reader and annotator")]
struct Cli {
    #[command(flatten)]
    read: ReadArgs,
}

fn doc(args: ReadArgs) -> Doc {
    let doc = Doc::with_sidecar(args.pdf, args.page);
    Doc { annotations: args.annotations.unwrap_or(doc.annotations), keys: args.keys, ..doc }
}

pub fn run() {
    run_with(<Cli as clap::Parser>::parse().read)
}

/// Runs the reader on the PDF in `args`.
pub fn run_with(args: ReadArgs) {
    let doc = doc(args);
    let current = Current::default();
    current.open(doc);
    tauri::Builder::default()
        .manage(current)
        .invoke_handler(invoke_handler())
        .run(tauri::generate_context!())
        .expect("error while running tauri application");
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn sidecar_defaults_next_to_pdf() {
        use clap::Parser;

        let parsed = doc(Cli::try_parse_from(["yeda-reader", "a/b.pdf", "--page", "3"]).unwrap().read);
        assert_eq!(parsed.annotations, Path::new("a/b.pdf.annotations"));
        assert_eq!(parsed.page, Some(3));
        assert_eq!(parsed.keys, KeyScheme::Vim);
        let parsed = doc(Cli::try_parse_from(["yeda-reader", "b.pdf", "--annotations", "lib/annotations/k", "--keys", "non-vim"]).unwrap().read);
        assert_eq!(parsed.annotations, Path::new("lib/annotations/k"));
        assert_eq!(parsed.keys, KeyScheme::NonVim);
    }
}
