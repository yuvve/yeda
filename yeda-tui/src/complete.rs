use std::path::Path;
use crate::app::{ACTIONS, COMMANDS};
use yeda_core::cite;
use yeda_core::library::Library;
use yeda_core::search::{self, FILTER_FIELDS};

/// Tab completion of a command line: the candidates, and the line before the word they replace.
pub struct Completion {
    pub head: String,
    pub candidates: Vec<String>,
    pub at: usize,
}

impl Completion {
    /// `None` when nothing completes the last word of `line`.
    pub fn new(lib: &Library, line: &str) -> Option<Completion> {
        let start = line.rfind(' ').map_or(0, |i| i + 1);
        let (head, word) = line.split_at(start);
        let tag = head.starts_with("tag ");
        let lower = if tag { word.trim_start_matches('"') } else { word }.to_lowercase();
        let candidates: Vec<_> = options(lib, head).into_iter()
            .filter(|c| c.to_lowercase().starts_with(&lower))
            .map(|c| if tag && c.contains(char::is_whitespace) { format!("\"{c}\"") } else { c })
            .collect();
        (!candidates.is_empty()).then(|| Completion { head: head.to_string(), candidates, at: 0 })
    }

    pub fn line(&self) -> String {
        format!("{}{}", self.head, self.candidates[self.at])
    }

    pub fn step(&mut self, back: bool) {
        let n = self.candidates.len();
        self.at = if back { (self.at + n - 1) % n } else { (self.at + 1) % n };
    }
}

/// What a box offers to complete: its last word, the whole line, or a folder path.
pub enum Words {
    Last(Vec<String>),
    Whole(Vec<String>),
    Path,
}

impl Words {
    /// The query terms of `/`: field names, and the values the library has for each.
    pub fn search(lib: &Library) -> Self {
        let mut words = vec!["text:".to_string()];
        for (name, _) in FILTER_FIELDS {
            words.push(format!("{name}:"));
            if matches!(name, "title" | "doi") {
                continue;
            }
            for value in search::suggestions(&lib.refs, name) {
                words.push(if value.contains(char::is_whitespace) { format!("{name}:\"{value}\"") } else { format!("{name}:{value}") });
            }
        }
        Words::Last(words)
    }
}

impl Completion {
    /// `None` when nothing in `words` completes `line`.
    pub fn of(words: &Words, line: &str) -> Option<Completion> {
        let (head, candidates) = match words {
            Words::Last(list) => {
                let (head, word) = line.split_at(line.rfind(' ').map_or(0, |i| i + 1));
                (head, starting_with(list, word))
            }
            Words::Whole(list) => ("", starting_with(list, line)),
            Words::Path => ("", folders(line)),
        };
        (!candidates.is_empty()).then(|| Completion { head: head.to_string(), candidates, at: 0 })
    }
}

fn starting_with(list: &[String], word: &str) -> Vec<String> {
    let bare = |s: &str| s.replace('"', "").to_lowercase();
    let lower = bare(word);
    let mut found: Vec<String> = list.iter().filter(|c| bare(c).starts_with(&lower)).cloned().collect();
    found.sort();
    found.dedup();
    found
}

fn folders(typed: &str) -> Vec<String> {
    if typed == "~" {
        return vec!["~/".into()];
    }
    let prefix = typed.rsplit('/').next().unwrap_or_default();
    let dir = &typed[..typed.len() - prefix.len()];
    let real = match dir.strip_prefix("~/") {
        Some(rest) => std::env::var_os("HOME").map(|h| Path::new(&h).join(rest)).unwrap_or_default(),
        None if dir.is_empty() => ".".into(),
        None => dir.into(),
    };
    let Ok(entries) = std::fs::read_dir(real) else { return Vec::new() };
    let mut found: Vec<String> = entries.flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|n| n.starts_with(prefix) && (prefix.starts_with('.') || !n.starts_with('.')))
        .map(|n| format!("{dir}{n}/"))
        .collect();
    found.sort();
    found
}

/// Tab: the first candidate, then the next; shift-Tab goes back. Returns the completed line, and
/// clears `slot` when there is only one candidate.
pub fn tab(slot: &mut Option<Completion>, back: bool, make: impl FnOnce() -> Option<Completion>) -> Option<String> {
    match slot {
        Some(c) => c.step(back),
        None => {
            let mut c = make()?;
            if back {
                c.step(true);
            }
            *slot = Some(c);
        }
    }
    let c = slot.as_ref()?;
    let line = c.line();
    if c.candidates.len() == 1 {
        *slot = None;
    }
    Some(line)
}

/// What the next word after `head` can be.
fn options(lib: &Library, head: &str) -> Vec<String> {
    let mut words: Vec<&str> = head.split_whitespace().collect();
    if words.last() == Some(&"--llm") {
        return lib.llm.keys().cloned().collect();
    }
    if let Some(i) = words.iter().position(|w| *w == "--llm") {
        words.drain(i..=i + 1);
    }
    let Some((command, args)) = words.split_first() else { return command_names() };
    let tables = || lib.tables.keys().cloned().collect::<Vec<_>>();
    let locations = || lib.locations.keys().chain(lib.remotes.keys()).cloned().collect::<Vec<_>>();
    let mut options = match (command.trim_end_matches('!'), args.len()) {
        ("summarize", 0) | ("export", 0) => tables(),
        ("summarize", 1) => vec!["--llm".into()],
        ("critic", _) => vec!["--llm".into()],
        ("discover", _) => ["--like", "--llm"].map(String::from).to_vec(),
        ("tag", _) => lib.refs.iter().flat_map(|r| r.tags.iter().cloned()).collect(),
        ("table", 0) => [tables(), vec!["close".into(), "rename".into()]].concat(),
        ("table", 1) if args[0] == "rename" => tables(),
        ("graph", 0) => ["citations", "tags", "col", "close"].map(String::from).to_vec(),
        ("graph", 1) if args[0] == "col" => lib.tables.values().flat_map(|t| t.columns.clone()).collect(),
        ("fetch", 0) | ("attach", 1) => locations(),
        ("setup", 0) => ["llm", "openalex", "proxy", "storage", "table", "web-search"].map(String::from).to_vec(),
        ("setup", 1) if args[0] == "llm" => ["defaults", "profiles", "providers"].map(String::from).to_vec(),
        ("config", 0) => ["device", "library"].map(String::from).to_vec(),
        ("storage", 0) => ["migrate"].map(String::from).to_vec(),
        ("storage", 1) if args[0] == "migrate" => locations(),
        ("cite", 0) => ["bibtex", "ident"].into_iter().chain(cite::style_names()).map(String::from).collect(),
        _ => Vec::new(),
    };
    options.sort();
    options.dedup();
    options
}

fn command_names() -> Vec<String> {
    let commands = COMMANDS.iter().filter_map(|(c, _)| c.strip_prefix(':')?.split([' ', '[']).next());
    let mut names: Vec<String> = commands.chain(ACTIONS.iter().map(|(a, _)| *a)).filter(|n| !n.starts_with('<')).map(String::from).collect();
    names.sort();
    names.dedup();
    names
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn completes_commands_and_arguments() {
        let cfg = "[tables.lit]\ncolumns = []\n[tables.lab]\ncolumns = []\n[providers.claude]\nprotocol = \"chat-completions\"\nbase_url = \"https://api.anthropic.com/v1\"\nauth = \"api-key\"\n[llm.claude]\nprovider = \"claude\"\nmodel = \"m\"\n";
        let lib = Library::parse(Some(cfg), None, [("a".into(), "tags = [\"generative models\"]".into())], None).unwrap();
        let c = Completion::new(&lib, "summ").unwrap();
        assert_eq!(c.candidates, ["summarize"]);
        assert_eq!(Completion::new(&lib, "summarize! l").unwrap().candidates, ["lab", "lit"]);
        assert_eq!(Completion::new(&lib, "summarize lit ").unwrap().line(), "summarize lit --llm");
        assert_eq!(Completion::new(&lib, "summarize lit --llm c").unwrap().line(), "summarize lit --llm claude");
        assert_eq!(Completion::new(&lib, "summarize! --llm claude l").unwrap().candidates, ["lab", "lit"]);
        assert_eq!(Completion::new(&lib, "discover --llm ").unwrap().candidates, ["claude"]);
        assert_eq!(Completion::new(&lib, "discover swarm robots --llm ").unwrap().candidates, ["claude"]);
        assert_eq!(Completion::new(&lib, "table ").unwrap().candidates, ["close", "lab", "lit", "rename"]);
        assert_eq!(Completion::new(&lib, "table rename l").unwrap().candidates, ["lab", "lit"]);
        assert!(Completion::new(&lib, "cite ie").unwrap().candidates.contains(&"ieee".to_string()));
        assert_eq!(Completion::new(&lib, "graph c").unwrap().candidates, ["citations", "close", "col"]);
        assert_eq!(Completion::new(&lib, "setup ").unwrap().candidates, ["llm", "openalex", "proxy", "storage", "table", "web-search"]);
        assert_eq!(Completion::new(&lib, "setup llm ").unwrap().candidates, ["defaults", "profiles", "providers"]);
        assert!(Completion::new(&lib, "setup w").unwrap().candidates.contains(&"web-search".to_string()));
        assert!(Completion::new(&lib, "zzz").is_none());
        assert!(Completion::new(&lib, "save x").is_none());
        assert_eq!(Completion::new(&lib, "tag gen").unwrap().line(), "tag \"generative models\"");
    }

    #[test]
    fn search_terms_complete_field_names_and_library_values() {
        let lib = Library::parse(None, None, [("a".into(), "title = \"T\"\ntags = [\"generative models\", \"ml\"]\n".into())], None).unwrap();
        let words = Words::search(&lib);
        assert_eq!(Completion::of(&words, "swarm tag:g").unwrap().line(), "swarm tag:\"generative models\"");
        assert_eq!(Completion::of(&words, "au").unwrap().candidates, ["author:"]);
        assert_eq!(Completion::of(&words, "tag:").unwrap().candidates, ["tag:", "tag:\"generative models\"", "tag:ml"]);
        assert_eq!(Completion::of(&words, "pdf:").unwrap().candidates, ["pdf:", "pdf:no"]);
    }

    #[test]
    fn folders_complete_to_the_directories_that_exist() {
        let dir = std::env::temp_dir().join(format!("yeda-complete-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("papers/sub")).unwrap();
        std::fs::write(dir.join("paper.txt"), "").unwrap();
        let base = format!("{}/", dir.display());
        assert_eq!(Completion::of(&Words::Path, &format!("{base}pap")).unwrap().candidates, [format!("{base}papers/")]);
        assert_eq!(Completion::of(&Words::Path, &format!("{base}papers/")).unwrap().candidates, [format!("{base}papers/sub/")]);
        std::fs::remove_dir_all(dir).unwrap();
    }
}
