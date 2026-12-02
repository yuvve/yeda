use std::collections::BTreeMap;

use anyhow::{Context, Result, bail};
use serde::Deserialize;
use yeda_core::browse::SortField;
use yeda_core::library::{Dav, Library, Ref, Remote, SavedSearch};
use yeda_core::llm::{Auth, Bound, Documents, Profile, Protocol, Provider, StructuredOutput};
use yeda_core::web_search::Provider as WebProvider;

#[derive(Clone, Copy, PartialEq)]
pub enum Kind {
    /// A `[providers.<name>]` entry: where to connect, and how.
    Provider,
    Llm,
    /// A `[locations.<name>]` table for PDFs: a local folder, a WebDAV server or Dropbox.
    Storage,
    /// Editing a saved search; nothing to test.
    Search,
    /// The optional OpenAlex API key, which only goes to the secret store.
    Openalex,
    /// A reference typed in by hand; nothing to test.
    Reference,
    /// `[fulltext] proxies`; nothing to test, since a proxy wants a login.
    Proxy,
    /// A literature table: its name, columns, then one description per column.
    Table,
    /// The optional API key of a web search provider.
    Keenable,
    Exa,
    Parallel,
    Firecrawl,
    /// The URL of a SearXNG instance.
    Searxng,
    LlmDefaults,
}

impl Kind {
    /// The web search provider this form sets up.
    pub fn web_search_provider(self) -> Option<WebProvider> {
        match self {
            Kind::Keenable => Some(WebProvider::Keenable),
            Kind::Exa => Some(WebProvider::Exa),
            Kind::Parallel => Some(WebProvider::Parallel),
            Kind::Firecrawl => Some(WebProvider::Firecrawl),
            Kind::Searxng => Some(WebProvider::Searxng),
            _ => None,
        }
    }
}

/// The `:setup` form for one LLM profile or WebDAV location, whose last field is the secret; a saved search being edited; or a new reference.
pub struct SetupForm {
    pub kind: Kind,
    pub values: Vec<String>,
    pub sel: usize,
    /// The connection is being tested; the form waits.
    pub testing: bool,
    /// The saved search's name before editing, or the key of the reference being duplicated.
    pub old: Option<String>,
    /// A sign-in waiting for the browser: the link the user was given.
    pub sign_in_url: Option<String>,
    /// A Dropbox sign-in waiting for its code: the link the user was given, and the PKCE verifier
    /// the code is exchanged with.
    pub code_link: Option<(String, String)>,
    /// The name and URL of the provider being edited, as they were when the form opened.
    pub origin: Option<(String, String)>,
    /// Waiting for y/n: the provider's key would be sent to a new URL.
    pub confirm_move: bool,
    pub moving_confirmed: bool,
    /// An OpenAlex key is in the secret store already.
    pub key_stored: bool,
    /// `[fulltext] proxies` as they were when the form opened; a proxy form saves the whole list.
    proxies: Vec<String>,
    /// `[fulltext.proxy]`, likewise.
    own: BTreeMap<String, String>,
    profiles: Vec<String>,
    /// A table's columns that have description fields now, and every description typed, by column.
    shown: Vec<String>,
    described: BTreeMap<String, String>,
}

/// A `:setup` field whose values are known, but which still accepts a typed one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Choice {
    Presets,
    ProxyPresets,
    Protocols,
    Auth,
    Documents,
    StructuredOutput,
    BoundProviders,
    StorageKinds,
    /// Filled from the network, not from the library.
    Models,
    Sort,
    RefKind,
    Profiles,
    SyncProfiles,
}

const LLM_DEFAULT_FIELDS: [(&str, &str, &str); 6] = [
    ("default", "Default", "the profile every feature uses unless it names its own"),
    ("discover", "Discover", "empty uses the default"),
    ("summarize", "Summarize", "empty uses the default"),
    ("critic", "Critic", "empty uses the default"),
    ("do", "Do", "plans for :do; empty uses the default"),
    ("sync", "Sync", "writes :sync's commit message from the staged diff, which goes to the provider; none turns it off; empty uses the default"),
];

/// The Preset field's value for a provider whose every field is set by hand.
pub const CUSTOM: &str = "custom";

fn preset(name: &str) -> Option<&'static Provider> {
    yeda_core::llm::preset(&name.trim().to_lowercase())
}

/// The preset proxy `typed` names, whatever its case.
fn proxy_named(typed: &str) -> Option<&'static str> {
    yeda_core::fulltext::proxy_preset_names().find(|n| n.eq_ignore_ascii_case(typed.trim()))
}

fn auth_of(name: &str) -> Auth {
    match name {
        "oauth" => Auth::Oauth,
        "none" => Auth::None,
        _ => Auth::ApiKey,
    }
}

/// The reference form's last fields, kept in `Ref::extra`.
pub const EXTRAS: [&str; 4] = ["url", "journal", "publisher", "abstract"];

const ALIAS_HINT: &str = "optional; names the environment variable for this secret when several share a server: YEDA_…_ALIAS_<ALIAS>";
const NAME_HINT: &str = "used as pdf.location and in :attach";
const SIGN_IN_HINT: &str = "press Ctrl-S with this field empty to sign in in the browser; a saved sign-in is reused, type signin to sign in again";
const CHOICE_HINT: &str = "Enter opens the list · type to filter · Tab completes · free text works";

/// What the form saves, once its connection works.
#[derive(Clone, Debug)]
pub enum Setup {
    Provider(String, Box<Provider>),
    Llm(String, Profile),
    Webdav(Dav),
    /// A Dropbox location by name: its secret is a sign-in, which the form makes.
    Cloud(String, Remote),
    /// A local folder, kept in the device config because its path belongs to this device.
    Local(String, String),
    Search(SavedSearch),
    Openalex,
    Reference(Ref),
    /// A web search provider's key, tested with one real search, which spends quota.
    ApiKey(WebProvider),
    /// A SearXNG instance URL, tested with one JSON search.
    Searxng(String),
    /// Saved as it is, with nothing to test.
    Untested,
}

impl SetupForm {
    /// Filled in from the location, search or reference `name`, if there is one. Provider and LLM
    /// forms start empty: the preset or provider the user picks fills the rest of the form.
    pub fn new(kind: Kind, name: &str, lib: &Library) -> SetupForm {
        let values = match kind {
            Kind::Provider => match lib.providers.get(name) {
                Some(p) => {
                    let preset = p.preset.as_deref().unwrap_or(CUSTOM);
                    [name, preset, p.protocol.name(), p.url(), p.auth.name(), p.alias.as_deref().unwrap_or_default(), ""].map(String::from).to_vec()
                }
                None => [name, "", "", "", "", "", ""].map(String::from).to_vec(),
            },
            Kind::Llm => match lib.llm.get(name) {
                Some(p) => vec![
                    name.into(),
                    p.provider.clone(),
                    p.model.clone(),
                    p.documents.map(Documents::name).unwrap_or_default().into(),
                    p.structured_output.map(StructuredOutput::name).unwrap_or_default().into(),
                ],
                None => vec![name.into(), String::new(), String::new(), String::new(), String::new()],
            },
            Kind::Storage => {
                let row = |cells: &[&str]| cells.iter().map(|c| c.to_string()).collect::<Vec<_>>();
                match (lib.remotes.get(name), lib.locations.get(name)) {
                    (Some(Remote::Webdav(d)), _) => row(&[name, "webdav", &d.url, &d.user, d.alias.as_deref().unwrap_or_default(), ""]),
                    (Some(Remote::Dropbox(c)), _) => row(&[name, "dropbox", &c.folder, ""]),
                    (None, Some(path)) => row(&[name, "local", &path.to_string_lossy()]),
                    (None, None) => row(&[name, ""]),
                }
            }
            Kind::Search => {
                let s = lib.searches.get(name);
                let sort = s.and_then(|s| Some(format!("{}{}", if s.descending { "-" } else { "" }, sort_name(s.sort?))));
                vec![name.into(), s.map(|s| s.query.clone()).unwrap_or_default(), sort.unwrap_or_default()]
            }
            Kind::Openalex => vec![String::new()],
            Kind::Keenable | Kind::Exa | Kind::Parallel | Kind::Firecrawl => vec![String::new()],
            Kind::Searxng => vec![lib.web_search.searxng_url.clone().unwrap_or_default(), String::new(), String::new()],
            Kind::LlmDefaults => {
                let d = &lib.llm_defaults;
                [&d.default, &d.discover, &d.summarize, &d.critic, &d.r#do, &d.sync]
                    .into_iter()
                    .map(|v| v.clone().unwrap_or_default())
                    .collect()
            }
            Kind::Proxy => match (yeda_core::fulltext::proxy_preset(name), lib.fulltext.proxy.get(name)) {
                (Some(url), _) => vec![name.into(), name.into(), url.into()],
                (None, Some(url)) => vec![CUSTOM.into(), name.into(), url.clone()],
                (None, None) => vec![String::new(), name.into(), String::new()],
            },
            Kind::Table => vec![name.into(), lib.tables.get(name).map(|t| t.columns.join(", ")).unwrap_or_default()],
            Kind::Reference => {
                let r = lib.get(name).cloned().unwrap_or(Ref { kind: "article".into(), ..Default::default() });
                let extra = |k: &str| r.extra.get(k).and_then(|v| v.as_str()).unwrap_or_default().to_string();
                vec![
                    r.kind.clone(),
                    r.title.clone(),
                    r.authors.join("; "),
                    r.year.map(|y| y.to_string()).unwrap_or_default(),
                    // A copy is another work, and a DOI names one.
                    String::new(),
                ]
                .into_iter()
                .chain(EXTRAS.map(extra))
                .chain([r.tags.join("; ")])
                .collect()
            }
        };
        let sel = match kind {
            Kind::Reference => 1,
            Kind::Provider | Kind::Llm if !name.is_empty() => 1,
            Kind::Proxy if !name.is_empty() => 1,
            Kind::Provider | Kind::Llm | Kind::Openalex | Kind::Proxy | Kind::Searxng => 0,
            Kind::Keenable | Kind::Exa | Kind::Parallel | Kind::Firecrawl | Kind::LlmDefaults => 0,
            _ if name.is_empty() => 0,
            _ => 1,
        };
        let old = match kind {
            Kind::Search => Some(name.to_string()),
            Kind::Reference | Kind::Proxy => Some(name.to_string()).filter(|n| !n.is_empty()),
            _ => None,
        };
        let described = if kind == Kind::Table { lib.tables.get(name).map(|t| t.describe.clone()).unwrap_or_default() } else { BTreeMap::new() };
        let origin = lib.providers.get(name).filter(|_| kind == Kind::Provider).map(|p| (name.to_string(), p.url().to_string()));
        let (proxies, own) = (lib.fulltext.proxies.clone(), lib.fulltext.proxy.clone());
        let profiles = if kind == Kind::LlmDefaults { lib.llm.keys().cloned().collect() } else { Vec::new() };
        let mut form = SetupForm { kind, values, sel, testing: false, old, sign_in_url: None, code_link: None, origin, confirm_move: false, moving_confirmed: false, key_stored: false, proxies, own, profiles, shown: Vec::new(), described };
        form.sync_columns();
        form
    }

    /// Gives each column in a table's Columns field a description field, with what was typed for that column before.
    pub fn sync_columns(&mut self) {
        if self.kind != Kind::Table {
            return;
        }
        for (column, text) in self.shown.iter().zip(&self.values[2..]) {
            self.described.insert(column.clone(), text.clone());
        }
        self.shown = self.values[1].split(',').map(str::trim).filter(|c| !c.is_empty()).map(String::from).collect();
        self.values.truncate(2);
        self.values.extend(self.shown.iter().map(|c| self.described.get(c).cloned().unwrap_or_default()));
    }

    /// The saved-search form filled in from `name`, under a name not yet taken, saving a new search.
    pub fn duplicate(name: &str, lib: &Library) -> SetupForm {
        let mut form = SetupForm::new(Kind::Search, name, lib);
        let copy = std::iter::once(format!("{name} copy")).chain((2..).map(|n| format!("{name} copy {n}"))).find(|n| !lib.searches.contains_key(n));
        form.values[0] = copy.unwrap_or_default();
        form.sel = 0;
        form.old = None;
        form
    }

    /// The Kind field was edited: the form gets that kind's fields, and keeps the name and the
    /// path, URL or folder, which every kind has.
    pub fn storage_kind_changed(&mut self) {
        let wanted = match self.values[1].trim().to_lowercase().as_str() {
            "local" => 3,
            "webdav" => 6,
            "dropbox" => 4,
            _ => 2,
        };
        if self.values.len() != wanted {
            self.values.truncate(wanted.min(3));
            self.values.resize(wanted, String::new());
            self.code_link = None;
        }
    }

    /// A preset fills the protocol, base URL and auth with its own, which cannot be typed over.
    pub fn provider_changed(&mut self) {
        if let Some(p) = preset(&self.values[1]) {
            self.values[2] = p.protocol.name().into();
            self.values[3] = p.url().into();
            self.values[4] = p.auth.name().into();
        }
    }

    pub fn warning(&self) -> Option<&'static str> {
        if self.kind != Kind::Provider || self.origin.is_some() {
            return None;
        }
        let sign_in = preset(&self.values[1])?.sign_in.as_deref()?;
        yeda_core::llm::sign_in(sign_in)?.warning.as_deref()
    }

    /// Whether the field cannot be typed in: a preset's fields are its own.
    pub fn locked(&self, field: usize) -> bool {
        match self.kind {
            Kind::Provider => (2..=4).contains(&field) && preset(&self.values[1]).is_some(),
            Kind::Proxy => (1..=2).contains(&field) && proxy_named(&self.values[0]).is_some(),
            _ => false,
        }
    }

    /// A preset proxy fills the name and URL with its own; moving off one clears its name, which yours may not take.
    pub fn proxy_changed(&mut self) {
        match proxy_named(&self.values[0]) {
            Some(name) => {
                self.values[1] = name.into();
                self.values[2] = yeda_core::fulltext::proxy_preset(name).unwrap().into();
            }
            None if yeda_core::fulltext::proxy_preset(self.values[1].trim()).is_some() => self.values[1].clear(),
            None => {}
        }
    }

    /// The keys of the saved table that the form rewrites, so the ones it leaves out go away;
    /// a preset drops every field set by hand.
    pub fn rewritten(&self) -> Vec<&'static str> {
        match self.kind {
            Kind::Provider if preset(&self.values[1]).is_some() => vec!["alias", "preset", "protocol", "base_url", "auth", "sign_in", "headers", "user_agent", "client_version", "system_prefix", "fields", "defaults"],
            Kind::Provider => vec!["alias", "preset", "protocol", "base_url", "auth"],
            Kind::Llm => vec!["documents", "structured_output"],
            Kind::Table => vec!["describe"],
            Kind::Proxy => vec!["proxies", "proxy"],
            Kind::LlmDefaults => LLM_DEFAULT_FIELDS.iter().map(|&(key, _, _)| key).collect(),
            Kind::Storage => vec!["kind", "url", "user", "alias", "folder"],
            _ => vec![],
        }
    }

    /// Each field's label and hint.
    pub fn fields(&self) -> Vec<(String, &'static str)> {
        let fields: &[(&str, &str)] = match self.kind {
            Kind::Table => {
                let head = [("Name".to_string(), "a new name makes a new table; :table rename renames one"), ("Columns".into(), "separated by commas")];
                let describe = self.shown.iter().map(|c| (c.clone(), "what the LLM puts in this column; optional"));
                return head.into_iter().chain(describe).collect();
            }
            Kind::Proxy => &[
                ("Proxy", "a preset, or custom for a proxy of your own; they are tried in the order of the list"),
                ("Name", if self.locked(1) { "the preset's" } else { "names it in the list" }),
                ("URL", if self.locked(2) { "the preset's" } else { "https, with {url} where the paper's address goes" }),
            ],
            Kind::LlmDefaults => return LLM_DEFAULT_FIELDS.iter().map(|&(_, label, hint)| (label.into(), hint)).collect(),
            Kind::Provider => {
                let token = match auth_of(&self.values[4]) {
                    Auth::None => "none: this server takes no key",
                    Auth::Oauth => "leave this field empty and press Ctrl-S to sign in through your browser; Esc cancels",
                    Auth::ApiKey if self.origin.is_some() => "blank keeps the stored key, moved to the new name or URL if either changed; type one to replace it",
                    Auth::ApiKey => "API key",
                };
                &[
                    ("Name", "profiles name it: [llm.<name>] provider = \"…\""),
                    ("Preset", "a preset, or custom to set every field; :help providers shows each preset"),
                    ("Protocol", if self.locked(2) { "the preset's" } else { CHOICE_HINT }),
                    ("Base URL", if self.locked(3) { "the preset's" } else { "any https server" }),
                    ("Auth", if self.locked(4) { "the preset's" } else { CHOICE_HINT }),
                    ("Alias", ALIAS_HINT),
                    ("Key / token", token),
                ]
            }
            Kind::Llm => &[
                ("Name", "used as --llm <name>"),
                ("Provider", CHOICE_HINT),
                ("Model", CHOICE_HINT),
                ("Documents", "how the paper goes: file (default) or text, for a model that takes no PDF"),
                ("Structured output", "json-schema (default); json-object or prompt for a model without strict schemas"),
            ],
            Kind::Storage => match self.values[1].trim().to_lowercase().as_str() {
                "local" => &[("Name", NAME_HINT), ("Kind", CHOICE_HINT), ("Path", "this device's folder for the PDFs, e.g. ~/papers; made if missing")],
                "webdav" => &[
                    ("Name", NAME_HINT),
                    ("Kind", CHOICE_HINT),
                    ("URL", "the folder PDFs go in, e.g. https://dav.example.com/pdfs/"),
                    ("User", ""),
                    ("Alias", ALIAS_HINT),
                    ("Password", "kept in the secret store"),
                ],
                "dropbox" => &[
                    ("Name", NAME_HINT),
                    ("Kind", CHOICE_HINT),
                    ("Folder", "inside yeda's Dropbox app folder, e.g. pdfs; empty is the app folder itself"),
                    ("Code", if self.code_link.is_some() { "paste the code Dropbox shows, then press Ctrl-S" } else { SIGN_IN_HINT }),
                ],
                _ => &[("Name", NAME_HINT), ("Kind", CHOICE_HINT)],
            },
            Kind::Openalex if self.key_stored => &[("API key", "a key is stored in the secret store; type a new one to replace it")],
            Kind::Openalex => &[("API key", "not set; free at openalex.org/settings/api; kept in the secret store")],
            Kind::Keenable => &[("API key", "optional; without one, search uses the shared public tier (1,000 requests/hour per IP); the test runs one real search and uses quota")],
            Kind::Exa => &[("API key", "optional; without one, search uses the shared free tier, which needs a direct IPv4 connection; the test runs one real search and uses quota")],
            Kind::Parallel => &[("API key", "optional; without one, search uses the shared free tier; keyed use is billed by Parallel; the test runs one real search and uses quota")],
            Kind::Firecrawl => &[("API key", "optional; without one, search uses the shared free tier with lower limits; the test runs one real search and uses quota")],
            Kind::Searxng => &[
                ("Instance URL", "e.g. https://searx.example.org; https only; the instance must have JSON output enabled (search.formats in settings.yml)"),
                ("User", "optional, for an instance behind basic auth; kept with the password in the secret store; blank keeps what is stored"),
                ("Password", "kept in the secret store"),
            ],
            Kind::Reference => &[
                ("Type", CHOICE_HINT),
                ("Title", ""),
                ("Authors", "Surname, Given; separated by ;"),
                ("Year", ""),
                ("DOI", "optional, like the rest; e edits other fields later"),
                ("URL", ""),
                ("Journal", ""),
                ("Publisher", ""),
                ("Abstract", "Ctrl-G edits it in $EDITOR"),
                ("Tags", "separated by ;"),
            ],
            Kind::Search => &[
                ("Name", ""),
                ("Query", "as typed after /"),
                ("Sort", CHOICE_HINT),
            ],
        };
        fields.iter().map(|(label, hint)| (label.to_string(), *hint)).collect()
    }

    /// Whether this field offers known values, which it may still ignore in favour of typed text.
    pub fn choice(&self, field: usize) -> Option<Choice> {
        match (self.kind, field) {
            (Kind::Provider, 1) => Some(Choice::Presets),
            (Kind::Provider, 2) if !self.locked(2) => Some(Choice::Protocols),
            (Kind::Provider, 4) if !self.locked(4) => Some(Choice::Auth),
            (Kind::Llm, 1) => Some(Choice::BoundProviders),
            (Kind::Llm, 3) => Some(Choice::Documents),
            (Kind::Llm, 4) => Some(Choice::StructuredOutput),
            (Kind::Storage, 1) => Some(Choice::StorageKinds),
            (Kind::Llm, 2) => Some(Choice::Models),
            (Kind::Search, 2) => Some(Choice::Sort),
            (Kind::Reference, 0) => Some(Choice::RefKind),
            (Kind::Proxy, 0) => Some(Choice::ProxyPresets),
            (Kind::LlmDefaults, 0..=4) => Some(Choice::Profiles),
            (Kind::LlmDefaults, 5) => Some(Choice::SyncProfiles),
            _ => None,
        }
    }

    pub fn name(&self) -> &str {
        match self.kind {
            Kind::Openalex => "openalex",
            Kind::Proxy => "proxy",
            Kind::LlmDefaults => "llm_defaults",
            Kind::Keenable => "keenable",
            Kind::Exa => "exa",
            Kind::Parallel => "parallel",
            Kind::Firecrawl => "firecrawl",
            Kind::Searxng => "searxng",
            _ => self.values[0].trim(),
        }
    }

    fn has_secret(&self) -> bool {
        if self.kind == Kind::Storage {
            return matches!(self.values[1].trim().to_lowercase().as_str(), "webdav" | "dropbox");
        }
        matches!(self.kind, Kind::Provider | Kind::Openalex | Kind::Keenable | Kind::Exa | Kind::Parallel | Kind::Firecrawl | Kind::Searxng)
    }

    /// What goes in the secret store: the last field, or `user:password` for SearXNG.
    pub fn secret(&self) -> Option<String> {
        let last = self.values.last()?.trim();
        if self.kind == Kind::Searxng {
            let user = self.values[1].trim();
            return (!user.is_empty() && !last.is_empty()).then(|| format!("{user}:{last}"));
        }
        Some(self.values.last()?.clone()).filter(|s| !s.is_empty() && self.has_secret())
    }

    pub fn masked(&self, field: usize) -> bool {
        self.has_secret() && field == self.values.len() - 1
    }

    /// The `[providers.<name>]`, `[llm.<name>]`, `[locations.<name>]` or `[tables.<name>]` table, or
    /// `[fulltext]`'s proxies, checked by reading it back as yeda does.
    pub fn section(&self) -> Result<(toml::Table, Setup)> {
        if self.kind == Kind::Reference {
            return Ok((toml::Table::new(), Setup::Reference(self.reference()?)));
        }
        if self.name().is_empty() {
            bail!("give it a name");
        }
        let v: Vec<&str> = self.values.iter().map(|s| s.trim()).collect();
        let mut t = toml::Table::new();
        let setup = match self.kind {
            Kind::Provider => {
                match preset(v[1]) {
                    Some(_) => {
                        t.insert("preset".into(), v[1].to_lowercase().into());
                    }
                    None if v[1].is_empty() || v[1].eq_ignore_ascii_case(CUSTOM) => {
                        t.insert("protocol".into(), v[2].to_lowercase().into());
                        t.insert("base_url".into(), v[3].trim_end_matches('/').into());
                        t.insert("auth".into(), v[4].to_lowercase().into());
                    }
                    None => bail!("no preset '{}'; pick one, or custom", v[1]),
                }
                if !v[5].is_empty() {
                    t.insert("alias".into(), v[5].into());
                }
                let p = Provider::deserialize(toml::Value::Table(t.clone())).map_err(|e| anyhow::anyhow!("{}", e.message()))?;
                p.check()?;
                if let Some(alias) = &p.alias {
                    yeda_core::check_alias(alias)?;
                }
                // A sign-in starts when the field is empty; an API key has to be pasted,
                // since its key is bound to this URL and a new one has none yet.
                // An edited provider has its stored key moved along, which the app looks up.
                let editing = self.origin.is_some();
                if p.auth == Auth::ApiKey && self.secret().is_none() && !editing {
                    bail!("{} needs an API key", v[0]);
                }
                Setup::Provider(v[0].to_string(), Box::new(p))
            }
            Kind::Llm => {
                t.insert("provider".into(), v[1].into());
                t.insert("model".into(), v[2].into());
                for (key, value) in [("documents", v[3]), ("structured_output", v[4])] {
                    if !value.is_empty() {
                        t.insert(key.into(), value.to_lowercase().into());
                    }
                }
                let p = Profile::deserialize(toml::Value::Table(t.clone())).map_err(|e| anyhow::anyhow!("{}", e.message()))?;
                if p.provider.is_empty() {
                    bail!("pick a provider; set one up with :setup llm providers");
                }
                if p.model.is_empty() {
                    bail!("give the model's name");
                }
                Setup::Llm(v[0].to_string(), p)
            }
            Kind::Storage => {
                let kind = v[1].to_lowercase();
                if kind == "local" {
                    if v[2].is_empty() {
                        bail!("give the folder's path");
                    }
                    return Ok((toml::Table::new(), Setup::Local(v[0].to_string(), v[2].to_string())));
                }
                t.insert("kind".into(), kind.clone().into());
                match kind.as_str() {
                    "webdav" => {
                        // The password goes with every request.
                        yeda_core::require_https(v[2])?;
                        if v[3].is_empty() || self.secret().is_none() {
                            bail!("give the user name and password");
                        }
                        t.insert("url".into(), v[2].into());
                        t.insert("user".into(), v[3].into());
                        if !v[4].is_empty() {
                            yeda_core::check_alias(v[4])?;
                            t.insert("alias".into(), v[4].into());
                        }
                    }
                    "dropbox" => {
                        t.insert("folder".into(), v[2].trim_matches('/').into());
                    }
                    _ => bail!("the kind is local, webdav or dropbox"),
                }
                match Remote::deserialize(toml::Value::Table(t.clone()))? {
                    Remote::Webdav(d) => Setup::Webdav(d),
                    remote => Setup::Cloud(v[0].to_string(), remote),
                }
            }
            Kind::Openalex if self.secret().is_none() => bail!("paste the API key"),
            Kind::Openalex => Setup::Openalex,
            Kind::Keenable | Kind::Exa | Kind::Parallel | Kind::Firecrawl if self.secret().is_none() => bail!("paste the API key"),
            Kind::Keenable | Kind::Exa | Kind::Parallel | Kind::Firecrawl => Setup::ApiKey(self.kind.web_search_provider().unwrap()),
            Kind::Searxng => {
                yeda_core::web_search::check_searxng_url(v[0])?;
                if v[1].is_empty() != v[2].is_empty() {
                    bail!("give the user name and the password, or neither");
                }
                if v[1].contains(':') {
                    bail!("a basic-auth user name has no ':'");
                }
                t.insert("searxng_url".into(), v[0].trim_end_matches('/').into());
                Setup::Searxng(v[0].trim_end_matches('/').to_string())
            }
            Kind::Reference => unreachable!(),
            Kind::Proxy => {
                let (name, url) = match proxy_named(v[0]) {
                    Some(name) => (name.to_string(), yeda_core::fulltext::proxy_preset(name).unwrap()),
                    None if v[0].is_empty() || v[0].eq_ignore_ascii_case(CUSTOM) => (v[1].to_string(), v[2]),
                    None => bail!("no preset '{}'; pick one, or custom", v[0]),
                };
                if name.is_empty() {
                    bail!("give it a name");
                }
                let is_preset = yeda_core::fulltext::proxy_preset(&name).is_some();
                if is_preset && !v[0].eq_ignore_ascii_case(&name) {
                    bail!("'{name}' is a preset; give yours another name");
                }
                yeda_core::fulltext::check_proxy_url(url)?;
                let mut proxies = self.proxies.clone();
                if proxies.contains(&name) && self.old.as_deref() != Some(name.as_str()) {
                    bail!("{name} is in the list already");
                }
                match self.old.as_ref().and_then(|old| proxies.iter().position(|p| p == old)) {
                    Some(i) => proxies[i] = name.clone(),
                    None => proxies.push(name.clone()),
                }
                let mut own = self.own.clone();
                if let Some(old) = &self.old {
                    own.remove(old);
                }
                if !is_preset {
                    own.insert(name, url.to_string());
                }
                t.insert("proxies".into(), proxies.into());
                if !own.is_empty() {
                    t.insert("proxy".into(), toml::Value::try_from(own)?);
                }
                Setup::Untested
            }
            Kind::LlmDefaults => {
                for ((key, label, _), v) in LLM_DEFAULT_FIELDS.into_iter().zip(v) {
                    if v.is_empty() {
                        continue;
                    }
                    anyhow::ensure!((key == "sync" && v == "none") || self.profiles.iter().any(|n| n == v), "no LLM profile '{v}' for {label}; pick one");
                    t.insert(key.into(), v.into());
                }
                Setup::Untested
            }
            Kind::Table => {
                if self.shown.is_empty() {
                    bail!("give it columns");
                }
                if let Some(c) = self.shown.iter().enumerate().find_map(|(i, c)| self.shown[..i].contains(c).then_some(c)) {
                    bail!("{c} is there twice");
                }
                let describe: toml::Table = self.shown.iter().zip(&v[2..]).filter(|(_, d)| !d.is_empty()).map(|(c, d)| (c.clone(), (*d).into())).collect();
                t.insert("columns".into(), self.shown.clone().into());
                if !describe.is_empty() {
                    t.insert("describe".into(), describe.into());
                }
                Setup::Untested
            }
            Kind::Search => {
                let (descending, field) = match v[2].strip_prefix('-') {
                    Some(f) => (true, f),
                    None => (false, v[2]),
                };
                let sort = match field {
                    "" => None,
                    f => Some(SortField::deserialize(toml::Value::String(f.into())).map_err(|_| anyhow::anyhow!("sort by key, title, author, year, status or type"))?),
                };
                Setup::Search(SavedSearch { query: v[1].into(), sort, descending: descending && sort.is_some() })
            }
        };
        Ok((t, setup))
    }
}

impl SetupForm {
    /// The reference the form describes, without a key.
    fn reference(&self) -> Result<Ref> {
        let v: Vec<&str> = self.values.iter().map(|s| s.trim()).collect();
        if v[1].is_empty() {
            bail!("give it a title");
        }
        let year = match v[3] {
            "" => None,
            y => Some(y.parse().map_err(|_| anyhow::anyhow!("the year is a number"))?),
        };
        let mut r = Ref {
            kind: if v[0].is_empty() { "misc".into() } else { v[0].to_lowercase() },
            title: v[1].into(),
            authors: v[2].split(';').map(str::trim).filter(|a| !a.is_empty()).map(String::from).collect(),
            year,
            doi: Some(v[4].to_lowercase()).filter(|d| !d.is_empty()),
            ..Default::default()
        };
        for (k, value) in EXTRAS.iter().zip(&v[5..9]) {
            if !value.is_empty() {
                r.extra.insert(k.to_string(), (*value).into());
            }
        }
        let tags: Vec<_> = v[9].split(';').map(str::trim).filter(|t| !t.is_empty()).collect();
        r.add_tags(&tags);
        Ok(r)
    }
}

/// Values the choice fields offer, as `(label, value)`; free text is always allowed too.
pub fn choices(choice: Choice, lib: &Library) -> Vec<(String, String)> {
    let pairs: &[(&str, &str)] = match choice {
        Choice::Presets => return yeda_core::llm::preset_names().chain([CUSTOM]).map(|n| (n.to_string(), n.to_string())).collect(),
        Choice::ProxyPresets => return yeda_core::fulltext::proxy_preset_names().chain([CUSTOM]).map(|n| (n.to_string(), n.to_string())).collect(),
        Choice::Protocols => return Protocol::ALL.map(|p| (p.name().to_string(), p.name().to_string())).into(),
        Choice::Documents => return Documents::ALL.map(|d| (d.name().to_string(), d.name().to_string())).into(),
        Choice::StructuredOutput => return StructuredOutput::ALL.map(|s| (s.name().to_string(), s.name().to_string())).into(),
        Choice::BoundProviders => return lib.providers.keys().map(|n| (n.clone(), n.clone())).collect(),
        Choice::Profiles => return lib.llm.keys().map(|n| (n.clone(), n.clone())).collect(),
        Choice::SyncProfiles => return std::iter::once("none").chain(lib.llm.keys().map(String::as_str).filter(|n| *n != "none")).map(|n| (n.into(), n.into())).collect(),
        Choice::Models => return Vec::new(),
        Choice::Auth => &[("api-key", "api-key"), ("none", "none")],
        Choice::StorageKinds => &[("local: a folder on this device", "local"), ("webdav: any WebDAV server", "webdav"), ("dropbox", "dropbox")],
        Choice::Sort => &[
            ("key", "key"),
            ("title", "title"),
            ("author", "author"),
            ("year", "year"),
            ("status", "status"),
            ("type", "type"),
            ("key descending", "-key"),
            ("title descending", "-title"),
            ("author descending", "-author"),
            ("year descending", "-year"),
            ("status descending", "-status"),
            ("type descending", "-type"),
        ],
        Choice::RefKind => &[
            ("article", "article"),
            ("inproceedings", "inproceedings"),
            ("incollection", "incollection"),
            ("book", "book"),
            ("preprint", "preprint"),
            ("report", "report"),
            ("thesis", "thesis"),
            ("misc", "misc"),
        ],
    };
    pairs.iter().map(|(label, value)| (label.to_string(), value.to_string())).collect()
}

/// Whether `:setup` lists the existing entries of this kind to pick from, before the form.
pub fn listed(kind: Kind) -> bool {
    matches!(kind, Kind::Provider | Kind::Llm | Kind::Storage | Kind::Table | Kind::Proxy)
}

/// What an entry of a listed kind is called in the picker.
pub fn kind_name(kind: Kind) -> &'static str {
    match kind {
        Kind::Provider => "provider",
        Kind::Llm => "LLM profile",
        Kind::Storage => "storage location",
        Kind::Table => "table",
        Kind::Proxy => "proxy",
        _ => "",
    }
}

/// The existing entries of a listed kind, as name and how it is set now.
pub fn entries(kind: Kind, lib: &Library) -> Vec<(String, String)> {
    match kind {
        Kind::Provider => lib.providers.iter().map(|(n, p)| (n.clone(), format!("{} · {}", p.preset.as_deref().unwrap_or(p.protocol.name()), p.url()))).collect(),
        Kind::Llm => lib.llm.iter().map(|(n, p)| (n.clone(), format!("{} · {}", p.provider, p.model))).collect(),
        Kind::Storage => {
            let local = lib.locations.iter().map(|(n, path)| (n.clone(), format!("local {}", path.display())));
            let remote = lib.remotes.iter().map(|(n, r)| (n.clone(), r.label()));
            local.chain(remote).collect::<BTreeMap<_, _>>().into_iter().collect()
        }
        Kind::Table => lib.tables.iter().map(|(n, t)| (n.clone(), t.columns.join(", "))).collect(),
        // In the order they are tried.
        Kind::Proxy => lib.fulltext.proxies.iter().map(|p| (p.clone(), proxy_detail(p, lib))).collect(),
        _ => Vec::new(),
    }
}

fn proxy_detail(entry: &str, lib: &Library) -> String {
    match (yeda_core::fulltext::proxy_preset(entry), lib.fulltext.proxy.get(entry)) {
        (Some(url), _) => format!("preset · {url}"),
        (None, Some(url)) => url.clone(),
        (None, None) => "not defined".into(),
    }
}

pub struct MenuRow {
    pub what: &'static str,
    pub about: &'static str,
    pub command: &'static str,
    /// Why the row cannot be opened yet.
    pub blocked: Option<&'static str>,
}

pub fn overview() -> Vec<MenuRow> {
    [
        ("LLM", "providers, profiles, and the profile each feature uses", "setup llm"),
        ("Storage", "where the PDFs are kept", "setup storage"),
        ("OpenAlex API key", "lifts OpenAlex's daily limit on metadata lookups", "setup openalex"),
        ("Web search", "the search providers :discover uses", "setup web-search"),
        ("Library proxies", "the proxies :fetch opens paywalled papers through", "setup proxy"),
        ("Tables", "one row per paper, one column per question the LLM answers", "setup table"),
        ("yeda.toml", "everything else in the library's config", "config library"),
        ("config.toml", "this device's config", "config device"),
    ]
    .map(|(what, about, command)| MenuRow { what, about, command, blocked: None })
    .into()
}

pub fn llm_menu(lib: &Library) -> Vec<MenuRow> {
    vec![
        MenuRow {
            what: "Providers",
            about: "the servers that answer LLM requests, and how to sign in to them",
            command: "setup llm providers",
            blocked: None,
        },
        MenuRow {
            what: "Profiles",
            about: "a provider and a model",
            command: "setup llm profiles",
            blocked: lib.providers.is_empty().then_some("set up a provider first"),
        },
        MenuRow {
            what: "Defaults",
            about: "the profile each feature uses; :sync's summary or none",
            command: "setup llm defaults",
            blocked: lib.llm.is_empty().then_some("set up a profile first"),
        },
    ]
}

/// The profile bound to the provider it names.
pub fn bind(providers: &BTreeMap<String, Provider>, name: &str, p: &Profile) -> Result<Bound> {
    let provider = providers.get(&p.provider).with_context(|| format!("no provider named '{}'; set it up with :setup llm providers", p.provider))?;
    Bound::new(name, p, &p.provider, provider)
}

/// A profile bound to its provider, plus the credential a connection test sends: whatever the
/// provider's account holds, or nothing when the provider takes no key.
pub fn profile_credential(
    providers: &BTreeMap<String, Provider>,
    name: &str,
    p: &Profile,
    lookup: impl FnOnce(&str) -> Result<Option<String>>,
) -> Result<(Bound, Option<String>)> {
    let bound = bind(providers, name, p)?;
    let key = lookup(&yeda_secrets::provider_account(&bound.provider, bound.url()))?;
    if bound.needs_key() && key.is_none() {
        bail!("provider '{}' has no credential yet; set it with :setup llm providers", bound.provider);
    }
    Ok((bound, key))
}

/// Tests the connection; blocks. A provider form has no model, so its profile tests it.
pub fn test(providers: &BTreeMap<String, Provider>, setup: &Setup, secret: Option<&str>) -> Result<()> {
    match setup {
        Setup::Provider(..) => Ok(()),
        Setup::Llm(name, p) => {
            yeda_net::llm::check(&bind(providers, name, p)?, secret)
        }
        Setup::Webdav(d) => yeda_net::webdav::login(d, secret.unwrap_or_default()),
        Setup::Cloud(_, remote) => yeda_net::remote::login(remote, secret.unwrap_or_default()),
        Setup::Local(..) => Ok(()),
        Setup::Search(_) | Setup::Reference(_) | Setup::Untested => Ok(()),
        Setup::Openalex => yeda_net::openalex::Client::new(secret.map(String::from)).one_by_doi("10.1038/nature16961").map(drop),
        Setup::ApiKey(provider) => yeda_net::web_search::search(&yeda_net::web_search::Search {
            provider: *provider,
            query: "yeda api key test",
            limit: 3,
            key: Some(secret.unwrap_or_default()),
            searxng_url: None,
        })
        .map(drop)
        .map_err(|e| anyhow::anyhow!(e)),
        Setup::Searxng(url) => yeda_net::web_search::search(&yeda_net::web_search::Search {
            provider: WebProvider::Searxng,
            query: "yeda searxng test",
            limit: 3,
            key: secret,
            searxng_url: Some(url),
        })
        .map(drop)
        .map_err(|e| anyhow::anyhow!(e)),
    }
}

/// The secret-store account the secret is kept under.
pub fn account(setup: &Setup) -> String {
    match setup {
        Setup::Provider(name, p) => yeda_secrets::provider_account(name, p.url()),
        Setup::Webdav(d) => yeda_secrets::webdav_account(&d.user, &d.url),
        Setup::Cloud(name, remote) => yeda_secrets::remote_account(name, remote),
        Setup::Local(..) => String::new(),
        Setup::Llm(..) | Setup::Search(_) | Setup::Reference(_) | Setup::Untested => String::new(),
        Setup::Openalex => yeda_secrets::OPENALEX.into(),
        Setup::ApiKey(provider) => crate::websearch::account(*provider).into(),
        Setup::Searxng(url) => yeda_secrets::searxng_account(url),
    }
}

/// As `[searches]` entries spell it.
fn sort_name(f: SortField) -> &'static str {
    match f {
        SortField::Author => "author",
        SortField::Status => "status",
        f => f.name(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_form_picks_profiles_per_feature() {
        let cfg = "[providers.p]\nprotocol = \"chat-completions\"\nbase_url = \"https://x.example\"\nauth = \"none\"\n[llm.a]\nprovider = \"p\"\nmodel = \"m\"\n[llm.none]\nprovider = \"p\"\nmodel = \"m\"\n";
        let lib = Library::parse(Some(cfg), None, [], None).unwrap();
        let blank = SetupForm::new(Kind::LlmDefaults, "", &lib);
        assert_eq!(blank.values, ["", "", "", "", "", ""]);
        assert!(blank.section().unwrap().0.is_empty());
        let lib = Library::parse(Some(&format!("{cfg}[llm_defaults]\ndefault = \"a\"\nsync = \"none\"\n")), None, [], None).unwrap();
        let mut form = SetupForm::new(Kind::LlmDefaults, "", &lib);
        assert_eq!(form.values, ["a", "", "", "", "", "none"]);
        assert_eq!(choices(form.choice(0).unwrap(), &lib), [("a".into(), "a".into()), ("none".into(), "none".into())]);
        assert_eq!(choices(form.choice(5).unwrap(), &lib), [("none".into(), "none".into()), ("a".into(), "a".into())]);
        assert_eq!(form.section().unwrap().0.to_string(), "default = \"a\"\nsync = \"none\"\n");
        form.values[3] = "b".into();
        assert_eq!(form.section().unwrap_err().to_string(), "no LLM profile 'b' for Critic; pick one");
        assert_eq!(form.rewritten(), ["default", "discover", "summarize", "critic", "do", "sync"]);
    }

    #[test]
    fn choice_fields_offer_known_values() {
        let cfg = "[providers.claude]\npreset = \"anthropic\"\n";
        let lib = Library::parse(Some(cfg), None, [], None).unwrap();
        let llm = SetupForm::new(Kind::Llm, "new", &lib);
        assert_eq!(llm.choice(1), Some(Choice::BoundProviders));
        assert_eq!(llm.choice(2), Some(Choice::Models));
        assert_eq!((llm.choice(3), llm.choice(4)), (Some(Choice::Documents), Some(Choice::StructuredOutput)));
        assert_eq!(choices(Choice::BoundProviders, &lib), [("claude".into(), "claude".into())]);
        assert!(choices(Choice::Models, &lib).is_empty());
        let presets: Vec<String> = choices(Choice::Presets, &lib).into_iter().map(|(_, v)| v).collect();
        assert_eq!(presets, ["anthropic", "claude", "codex", "opencode-go", "openrouter", "custom"]);
        let mut provider = SetupForm::new(Kind::Provider, "", &lib);
        assert_eq!((provider.choice(1), provider.choice(2), provider.choice(4), provider.choice(5)), (Some(Choice::Presets), Some(Choice::Protocols), Some(Choice::Auth), None));
        provider.values[1] = "openrouter".into();
        assert_eq!((provider.choice(2), provider.choice(4)), (None, None), "a preset's fields offer nothing to pick");
        let search = SetupForm::new(Kind::Search, "", &lib);
        assert_eq!(search.choice(2), Some(Choice::Sort));
        assert!(choices(Choice::Sort, &lib).contains(&("year descending".into(), "-year".into())));
        let reference = SetupForm::new(Kind::Reference, "", &lib);
        assert_eq!(reference.choice(0), Some(Choice::RefKind));
    }

    #[test]
    fn claude_warns_only_when_adding_a_provider() {
        let lib = Library::parse(Some("[providers.claude]\npreset = \"claude\"\n"), None, [], None).unwrap();
        let mut added = SetupForm::new(Kind::Provider, "", &lib);
        added.values[1] = "claude".into();
        assert!(added.warning().is_some_and(|warning| !warning.trim().is_empty()));
        added.values[1] = "anthropic".into();
        assert_eq!(added.warning(), None);
        let edited = SetupForm::new(Kind::Provider, "claude", &lib);
        assert_eq!(edited.warning(), None);
        let profile = SetupForm::new(Kind::Llm, "", &lib);
        assert_eq!(profile.warning(), None);
    }

    #[test]
    fn builds_provider_keys_and_searxng() {
        let lib = Library::parse(None, None, [], None).unwrap();
        let mut key = SetupForm::new(Kind::Exa, "", &lib);
        assert!(key.section().unwrap_err().to_string().contains("paste the API key"));
        key.values[0] = "k".into();
        let (t, setup) = key.section().unwrap();
        assert!(t.is_empty());
        assert!(matches!(setup, Setup::ApiKey(WebProvider::Exa)));
        assert_eq!(account(&setup), yeda_secrets::EXA);

        let mut searx = SetupForm::new(Kind::Searxng, "", &lib);
        searx.values[0] = "http://searx.example.org".into();
        assert!(searx.section().unwrap_err().to_string().contains("https://"));
        searx.values[0] = "https://searx.example.org/".into();
        let (t, setup) = searx.section().unwrap();
        assert_eq!(t["searxng_url"].as_str(), Some("https://searx.example.org"));
        assert!(matches!(setup, Setup::Searxng(ref url) if url == "https://searx.example.org"));
        assert_eq!(searx.secret(), None);
        assert_eq!(account(&setup), "searxng:https://searx.example.org");

        searx.values[1] = "me".into();
        assert!(searx.section().unwrap_err().to_string().contains("or neither"));
        searx.values[2] = "pw".into();
        assert_eq!(searx.secret().as_deref(), Some("me:pw"));
        let (t, _) = searx.section().unwrap();
        assert!(!t.values().any(|v| v.as_str().is_some_and(|s| s.contains("pw"))));
        searx.values[1] = "a:b".into();
        assert!(searx.section().unwrap_err().to_string().contains("':'"));
        assert!(searx.masked(2) && !searx.masked(1));
    }

    #[test]
    fn builds_providers_from_presets() {
        let lib = Library::parse(None, None, [], None).unwrap();
        let mut f = SetupForm::new(Kind::Provider, "", &lib);
        assert_eq!(f.values, [""; 7], "a new provider form starts empty");
        f.values[0] = "cx".into();
        f.values[1] = "codex".into();
        f.provider_changed();
        assert_eq!(f.values, ["cx", "codex", "responses", "https://api.openai.com/v1", "oauth", "", ""]);
        assert!(f.locked(2) && f.locked(3) && f.locked(4) && !f.locked(5));
        // A sign-in starts with an empty field, so the section builds without a credential.
        let (t, s) = f.section().unwrap();
        assert_eq!(t.to_string(), "preset = \"codex\"\n");
        assert_eq!(account(&s), "provider:cx:https://api.openai.com/v1");
        assert!(f.rewritten().contains(&"headers"), "a preset drops what was set by hand");

        let mut g = SetupForm::new(Kind::Provider, "", &lib);
        g.values[..6].clone_from_slice(&["claude", "anthropic", "", "", "", "work"].map(String::from));
        g.provider_changed();
        assert!(g.section().unwrap_err().to_string().contains("needs an API key"));
        g.values[6] = "k".into();
        let (t, s) = g.section().unwrap();
        assert_eq!(t.to_string(), "preset = \"anthropic\"\nalias = \"work\"\n");
        assert_eq!(account(&s), "provider:claude:https://api.anthropic.com/v1");
        let saved = Library::parse(Some(&format!("[providers.claude]\n{t}")), None, [], None).unwrap();
        let edited = SetupForm::new(Kind::Provider, "claude", &saved);
        assert_eq!(edited.values, ["claude", "anthropic", "messages", "https://api.anthropic.com/v1", "api-key", "work", ""], "editing fills the form");

        g.values[1] = "nowhere".into();
        assert!(g.section().unwrap_err().to_string().contains("no preset 'nowhere'"));
    }

    #[test]
    fn builds_custom_providers() {
        let lib = Library::parse(None, None, [], None).unwrap();
        let mut f = SetupForm::new(Kind::Provider, "", &lib);
        f.values[..5].clone_from_slice(&["lan", "custom", "chat-completions", "https://localhost:8080/v1/", "none"].map(String::from));
        assert!(!f.locked(3));
        let (t, s) = f.section().unwrap();
        assert_eq!(t.to_string(), "protocol = \"chat-completions\"\nbase_url = \"https://localhost:8080/v1\"\nauth = \"none\"\n");
        assert_eq!(account(&s), "provider:lan:https://localhost:8080/v1");
        assert!(!f.rewritten().contains(&"headers"), "a custom provider keeps its headers");
        f.values[3] = "http://localhost:8080/v1".into();
        assert!(f.section().unwrap_err().to_string().contains("https://"));
        f.values[3] = "https://localhost:8080/v1".into();
        f.values[2] = "openai".into();
        assert!(f.section().is_err());
        f.values[2] = "chat-completions".into();
        f.values[4] = "oauth".into();
        assert!(f.section().unwrap_err().to_string().contains("sign_in"));
    }

    #[test]
    fn builds_profiles_on_saved_providers() {
        let cfg = "[providers.claude]\npreset = \"anthropic\"\n[providers.codex]\npreset = \"codex\"\n";
        let lib = Library::parse(Some(&format!("{cfg}[llm.cx]\nprovider = \"codex\"\nmodel = \"gpt-5.1\"\ndocuments = \"text\"\n")), None, [], None).unwrap();
        let f = SetupForm::new(Kind::Llm, "cx", &lib);
        assert_eq!(f.values, ["cx", "codex", "gpt-5.1", "text", ""], "an existing profile fills its form");
        let mut g = SetupForm::new(Kind::Llm, "new", &lib);
        assert_eq!(g.values, ["new", "", "", "", ""]);
        g.values[1] = "codex".into();
        g.values[2] = "gpt-5.1".into();
        let (t, s) = g.section().unwrap();
        assert_eq!(t.to_string(), "provider = \"codex\"\nmodel = \"gpt-5.1\"\n");
        assert!(account(&s).is_empty());
        g.values[4] = "json-object".into();
        let (t, _) = g.section().unwrap();
        assert_eq!(t["structured_output"].as_str(), Some("json-object"));
        g.values[4] = "loose".into();
        assert!(g.section().is_err());
        g.values[4].clear();
        let saved = Library::parse(Some(&format!("{cfg}[llm.new]\n{t}")), None, [], None).unwrap();
        let (name, b) = saved.llm_profile(yeda_core::library::LlmFeature::Discover, Some("new")).unwrap();
        assert_eq!((name.as_str(), b.model.as_str(), b.provider.as_str(), b.url()), ("new", "gpt-5.1", "codex", "https://api.openai.com/v1"));
        g.values[2].clear();
        assert!(g.section().unwrap_err().to_string().contains("model"));
        g.values[1].clear();
        g.values[2] = "m".into();
        assert!(g.section().unwrap_err().to_string().contains(":setup llm providers"));

        // A profile that names a provider the library lacks is refused when it is tested.
        let orphans = Library::parse(Some("[llm.ghost]\nprovider = \"nowhere\"\nmodel = \"m\"\n"), None, [], None).unwrap();
        let mut ghost = SetupForm::new(Kind::Llm, "ghost", &orphans);
        ghost.values[..3].clone_from_slice(&["ghost".into(), "nowhere".into(), "m".into()]);
        let (_, orphan) = ghost.section().unwrap();
        assert!(test(&orphans.providers, &orphan, None).unwrap_err().to_string().contains("no provider named 'nowhere'"));
    }

    #[test]
    fn a_profile_tests_with_its_providers_credential() {
        let cfg = "[providers.cx]\npreset = \"codex\"\n[providers.local]\nprotocol = \"chat-completions\"\nbase_url = \"https://localhost:8080/v1\"\nauth = \"none\"\n[llm.a]\nprovider = \"cx\"\nmodel = \"gpt-5.1\"\n[llm.b]\nprovider = \"cx\"\nmodel = \"gpt-5.1-mini\"\n[llm.c]\nprovider = \"local\"\nmodel = \"qwen\"\n";
        let lib = Library::parse(Some(cfg), None, [], None).unwrap();
        let lookup = |account: &str| Ok::<_, anyhow::Error>((account == "provider:cx:https://api.openai.com/v1").then(|| "cred".to_string()));
        let (a, key) = profile_credential(&lib.providers, "a", &lib.llm["a"], lookup).unwrap();
        assert_eq!((a.url(), a.model.as_str(), key.as_deref()), ("https://api.openai.com/v1", "gpt-5.1", Some("cred")));
        let (b, key) = profile_credential(&lib.providers, "b", &lib.llm["b"], lookup).unwrap();
        assert_eq!((a.provider.as_str(), b.provider.as_str(), key.as_deref()), ("cx", "cx", Some("cred")));
        let (c, key) = profile_credential(&lib.providers, "c", &lib.llm["c"], lookup).unwrap();
        assert!((c.url(), key.as_deref()) == ("https://localhost:8080/v1", None));

        let err = profile_credential(&lib.providers, "a", &lib.llm["a"], |_| Ok(None)).unwrap_err().to_string();
        assert!(err.contains("provider 'cx'") && err.contains(":setup llm providers"), "{err}");
        let err = profile_credential(&lib.providers, "a", &lib.llm["a"], |_| Err(anyhow::anyhow!("secret store unavailable"))).unwrap_err().to_string();
        assert!(err.contains("secret store unavailable"), "{err}");

        let orphan = Library::parse(Some("[llm.x]\nprovider = \"nowhere\"\nmodel = \"m\"\n"), None, [], None).unwrap();
        assert!(profile_credential(&orphan.providers, "x", &orphan.llm["x"], |_| Ok(None)).unwrap_err().to_string().contains("no provider named 'nowhere'"));
    }

    #[test]
    fn a_profile_test_sends_the_credential_it_is_given() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        server.set_nonblocking(true).unwrap();
        let provider: Provider = toml::from_str(&format!("protocol = \"chat-completions\"\nbase_url = \"http://{}/v1\"\nauth = \"api-key\"\n", server.local_addr().unwrap())).unwrap();
        let providers = BTreeMap::from([("cx".to_string(), provider)]);
        let setup = Setup::Llm("a".into(), Profile::new("cx", "gpt-5.1"));
        // Past the credential check, the plain-http address is what stops the request.
        let err = test(&providers, &setup, Some("k")).unwrap_err().to_string();
        assert!(err.contains("only go over https://") && !err.contains("credential"), "{err}");
        assert_eq!(server.accept().unwrap_err().kind(), std::io::ErrorKind::WouldBlock);
    }

    #[test]
    fn overview_explains_each_setting() {
        let rows = overview();
        assert!(rows.iter().all(|r| !r.about.is_empty()));
        assert_eq!((rows[0].what, rows[0].command), ("LLM", "setup llm"));
    }


    #[test]
    fn entries_list_the_settings() {
        let cfg = "[llm_defaults]\ndefault = \"b\"\n[providers.p]\nprotocol = \"chat-completions\"\nbase_url = \"https://x.example\"\nauth = \"none\"\n[llm.a]\nprovider = \"p\"\nmodel = \"m\"\n[llm.b]\nprovider = \"p\"\nmodel = \"n\"\n[fulltext]\nlocation = \"dav\"\n[locations.dav]\nkind = \"webdav\"\nurl = \"https://dav.example/\"\nuser = \"u\"\n";
        let lib = Library::parse(Some(cfg), None, [], None).unwrap();
        let llm = entries(Kind::Llm, &lib);
        assert_eq!((llm[0].1.as_str(), llm[1].1.as_str()), ("p · m", "p · n"));
        assert_eq!(entries(Kind::Storage, &lib)[0].0, "dav");
        assert!(entries(Kind::Openalex, &lib).is_empty());
    }

    #[test]
    fn an_existing_provider_fills_its_form_and_keeps_its_key() {
        let cfg = "[providers.claude]\nprotocol = \"messages\"\nbase_url = \"https://api.anthropic.com/v1\"\nauth = \"api-key\"\nalias = \"work\"\nheaders = { X-Team = \"lab\" }\n";
        let lib = Library::parse(Some(cfg), None, [], None).unwrap();
        let mut f = SetupForm::new(Kind::Provider, "claude", &lib);
        assert_eq!(f.values, ["claude", "custom", "messages", "https://api.anthropic.com/v1", "api-key", "work", ""]);
        assert_eq!(f.origin, Some(("claude".into(), "https://api.anthropic.com/v1".into())));
        let (t, setup) = f.section().unwrap();
        assert_eq!(t["base_url"].as_str(), Some("https://api.anthropic.com/v1"));
        assert_eq!(account(&setup), "provider:claude:https://api.anthropic.com/v1");
        f.values[3] = "https://proxy.example".into();
        let (_, setup) = f.section().unwrap();
        assert_eq!(account(&setup), "provider:claude:https://proxy.example");
        let mut fresh = SetupForm::new(Kind::Provider, "other", &lib);
        fresh.values[2..5].clone_from_slice(&["chat-completions".into(), "https://x.example".into(), "api-key".into()]);
        assert!(fresh.origin.is_none() && fresh.section().unwrap_err().to_string().contains("needs an API key"));
    }

    #[test]
    fn builds_and_checks_sections() {
        let lib = Library::parse(Some("[providers.local]\nprotocol = \"chat-completions\"\nbase_url = \"https://localhost:8080/v1\"\nauth = \"none\"\n"), None, [], None).unwrap();
        let mut f = SetupForm::new(Kind::Storage, "dav", &lib);
        assert_eq!(f.values, ["dav", ""]);
        f.values[1] = "webdav".into();
        f.storage_kind_changed();
        assert_eq!((f.values.len(), f.fields().len(), f.masked(5)), (6, 6, true));
        f.values[2..].clone_from_slice(&["https://dav.example.com/pdfs".into(), "me".into(), "work".into(), "pw".into()]);
        let (t, s) = f.section().unwrap();
        assert!(!t.contains_key("password"));
        assert_eq!((t["kind"].as_str(), t["alias"].as_str()), (Some("webdav"), Some("work")));
        f.values[4] = "my-work".into();
        assert!(f.section().unwrap_err().to_string().contains("letters and digits"));
        f.values[4] = "work".into();
        f.values[2] = "http://nas.local/pdfs".into();
        assert!(f.section().unwrap_err().to_string().contains("only go over https://"));
        assert_eq!(account(&s), "webdav:me@https://dav.example.com/pdfs");

        let mut cloud = SetupForm::new(Kind::Storage, "box", &lib);
        assert!(cloud.section().unwrap_err().to_string().contains("local, webdav or dropbox"));
        cloud.values[1] = "dropbox".into();
        cloud.storage_kind_changed();
        cloud.values[2] = "/yeda/".into();
        let (t, s) = cloud.section().unwrap();
        assert_eq!((t["kind"].as_str(), t["folder"].as_str(), cloud.values.len()), (Some("dropbox"), Some("yeda"), 4));
        assert_eq!(account(&s), "dropbox:box");
        assert!(cloud.masked(3) && !cloud.masked(2));

        // Switching kind keeps the name and the where, and drops the rest.
        cloud.values[3] = "a code".into();
        cloud.values[1] = "local".into();
        cloud.storage_kind_changed();
        assert_eq!(cloud.values, ["box", "local", "/yeda/"]);
        assert!(!cloud.masked(2) && cloud.secret().is_none());
        let (t, s) = cloud.section().unwrap();
        assert!(t.is_empty());
        assert!(matches!(&s, Setup::Local(name, path) if name == "box" && path == "/yeda/"));
        assert_eq!(account(&s), "");
        cloud.values[2].clear();
        assert!(cloud.section().unwrap_err().to_string().contains("path"));

        let saved = Library::parse(Some("[locations.box]\nkind = \"dropbox\"\nfolder = \"pdfs\"\n\n[locations.here]\nkind = \"local\"\npath = \"/p\"\n"), None, [], None).unwrap();
        assert_eq!(SetupForm::new(Kind::Storage, "box", &saved).values, ["box", "dropbox", "pdfs", ""]);
        assert_eq!(SetupForm::new(Kind::Storage, "here", &saved).values, ["here", "local", "/p"]);

        let lib = Library::parse(Some("[searches]\nnew = { query = \"tag:x\", sort = \"author\", descending = true }\n"), None, [], None).unwrap();
        let copy = SetupForm::duplicate("new", &lib);
        assert_eq!((copy.values.as_slice(), copy.old.as_deref()), (["new copy", "tag:x", "-author"].map(String::from).as_slice(), None));
        let mut f = SetupForm::new(Kind::Search, "new", &lib);
        assert_eq!(f.values, ["new", "tag:x", "-author"]);
        f.values[2] = "year".into();
        let Ok((_, Setup::Search(s))) = f.section() else { panic!() };
        assert_eq!((s.sort, s.descending), (Some(SortField::Year), false));
        f.values[2] = "-pages".into();
        assert!(f.section().is_err());
    }

    #[test]
    fn builds_tables_and_proxies() {
        let lib = Library::parse(Some("[tables.lit]\ncolumns = [\"a\", \"b\"]\nexamples = 2\n[tables.lit.describe]\nb = \"the b\"\n"), None, [], None).unwrap();
        let mut f = SetupForm::new(Kind::Table, "lit", &lib);
        assert_eq!(f.values, ["lit", "a, b", "", "the b"]);
        f.values[1] = "b, c".into();
        f.sync_columns();
        assert_eq!(f.values[2..], ["the b", ""]);
        f.values[3] = "the c".into();
        f.values[1] = "a, c".into();
        f.sync_columns();
        assert_eq!(f.values[2..], ["", "the c"]);
        let (t, _) = f.section().unwrap();
        assert_eq!(t.to_string(), "columns = [\"a\", \"c\"]\n\n[describe]\nc = \"the c\"\n");
        f.values[1] = "a, a".into();
        f.sync_columns();
        assert!(f.section().unwrap_err().to_string().contains("twice"));

        let list = |f: &SetupForm| f.section().unwrap().0["proxies"].as_array().unwrap().iter().map(|v| v.as_str().unwrap().to_string()).collect::<Vec<_>>();
        let mut f = SetupForm::new(Kind::Proxy, "", &lib);
        assert!(f.section().is_err(), "no proxy chosen");
        f.values = ["ltu", "", ""].map(String::from).to_vec();
        f.proxy_changed();
        assert_eq!(f.values, ["ltu", "LTU", "https://proxy.lib.ltu.se/login?url={url}"]);
        assert!(f.locked(1) && f.locked(2));
        assert_eq!(list(&f), ["LTU"]);
        f.values = ["custom", "home", "https://q.example.edu/"].map(String::from).to_vec();
        assert!(!f.locked(1) && !f.locked(2));
        assert!(f.section().unwrap_err().to_string().contains("{url}"));
        f.values[2] = "http://q.example.edu/?url={url}".into();
        assert!(f.section().is_err());
        f.values[2] = "https://q.example.edu/?url={url}".into();
        let (t, _) = f.section().unwrap();
        assert_eq!(t["proxy"]["home"].as_str(), Some("https://q.example.edu/?url={url}"));
        f.values[1] = "LTU".into();
        assert!(f.section().unwrap_err().to_string().contains("preset"));
        f.values[1] = " ".into();
        assert!(f.section().is_err());

        let cfg = "[fulltext]\nproxies = [\"LTU\", \"home\"]\n[fulltext.proxy]\nhome = \"https://p.example.edu/?url={url}\"\nspare = \"https://s.example.edu/?url={url}\"\n";
        let lib = Library::parse(Some(cfg), None, [], None).unwrap();
        assert_eq!(entries(Kind::Proxy, &lib), [("LTU".to_string(), "preset · https://proxy.lib.ltu.se/login?url={url}".to_string()), ("home".into(), "https://p.example.edu/?url={url}".into())]);
        let mut f = SetupForm::new(Kind::Proxy, "home", &lib);
        assert_eq!(f.values, ["custom", "home", "https://p.example.edu/?url={url}"]);
        f.values[1] = "campus".into();
        f.values[2] = "https://r.example.edu/?url={url}".into();
        let (t, _) = f.section().unwrap();
        let names: Vec<_> = t["proxy"].as_table().unwrap().keys().collect();
        assert_eq!(names, ["campus", "spare"], "a rename keeps the other proxies and drops the old name");
        assert_eq!(list(&f), ["LTU", "campus"]);
        let mut dup = SetupForm::new(Kind::Proxy, "", &lib);
        dup.values = ["ltu", "", ""].map(String::from).to_vec();
        dup.proxy_changed();
        assert!(dup.section().unwrap_err().to_string().contains("already"));
        let yeda_core::Effect::Write { bytes, .. } = lib.remove_config_entry(yeda_core::library::ConfigEntry::Proxy, "home").unwrap() else { panic!() };
        let left = Library::parse(Some(std::str::from_utf8(&bytes).unwrap()), None, [], None).unwrap();
        assert_eq!((left.fulltext.proxies, left.fulltext.proxy.keys().cloned().collect::<Vec<_>>()), (vec!["LTU".to_string()], vec!["spare".to_string()]));
        assert!(lib.remove_config_entry(yeda_core::library::ConfigEntry::Proxy, "nowhere").is_err());
    }

    #[test]
    fn builds_references() {
        let lib = Library::parse(None, None, [("paper".into(), "title = \"Paper\"\ntags = [\"a\", \"b\"]\n".into())], None).unwrap();
        assert_eq!(SetupForm::new(Kind::Reference, "paper", &lib).values[9], "a; b");
        let mut f = SetupForm::new(Kind::Reference, "", &lib);
        assert_eq!((f.values[0].as_str(), f.old.as_deref(), f.secret()), ("article", None, None));
        assert!(f.section().is_err());
        f.values[..5].clone_from_slice(&["Report".into(), " Swarms ".into(), "Doe, J.; ; Roe, R.".into(), "20x".into(), "".into()]);
        assert!(f.section().unwrap_err().to_string().contains("year"));
        f.values[3] = "2021".into();
        f.values[5] = "https://example.com".into();
        f.values[9] = "ml; ; cv".into();
        let Ok((_, Setup::Reference(r))) = f.section() else { panic!() };
        assert_eq!((r.kind.as_str(), r.title.as_str(), r.authors.len(), r.year, r.doi), ("report", "Swarms", 2, Some(2021), None));
        assert_eq!(r.extra.keys().collect::<Vec<_>>(), ["url"]);
        assert_eq!(r.status, "New");
        assert_eq!(r.tags, ["ml", "cv"]);
    }
}
