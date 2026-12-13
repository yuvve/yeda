use anyhow::{Context, Result};
use ratatui::crossterm::event::{KeyCode, KeyEvent, KeyModifiers};

pub const DEFAULTS: &str = include_str!("keys.toml");
pub const NON_VIM: &str = include_str!("keys-non-vim.toml");
pub const CONTEXTS: [&str; 6] = ["normal", "library", "graph", "cluster", "table", "annotations"];
pub const DEFAULT_SCHEME_KEY: &str = "default_key_scheme";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scheme {
    #[default]
    Vim,
    NonVim,
}

pub struct Labels {
    pub yes: &'static str,
    pub yes_no: &'static str,
    pub delete: &'static str,
    pub filter: &'static str,
    pub close: &'static str,
    pub mark: &'static str,
    pub open: &'static str,
    pub edit: &'static str,
    pub default: &'static str,
    pub fresh: &'static str,
    pub next_prev: &'static str,
    pub scroll: &'static str,
    pub half: &'static str,
}

static VIM_LABELS: Labels = Labels {
    yes: "y", yes_no: "y/n", delete: "dd", filter: "/", close: "q", mark: "v", open: "o",
    edit: "e", default: "*", fresh: "!", next_prev: "n/N", scroll: "j/k", half: "Ctrl-d/u",
};

static NON_VIM_LABELS: Labels = Labels {
    yes: "Enter", yes_no: "Enter/Esc", delete: "Delete", filter: "Ctrl-F", close: "Esc", mark: "Space",
    open: "Ctrl-O", edit: "F2", default: "Alt-D", fresh: "F5", next_prev: "F3/F4",
    scroll: "Up/Down", half: "PageDown/PageUp",
};

impl Scheme {
    pub fn name(self) -> &'static str {
        match self {
            Self::Vim => "vim",
            Self::NonVim => "non-vim",
        }
    }

    pub fn labels(self) -> &'static Labels {
        match self {
            Self::Vim => &VIM_LABELS,
            Self::NonVim => &NON_VIM_LABELS,
        }
    }
}

fn device_config(device: Option<&str>) -> Result<toml::Table> {
    Ok(device.map(toml::from_str).transpose().context("config.toml")?.unwrap_or_default())
}

pub fn default_scheme(device: Option<&str>) -> Result<Scheme> {
    scheme_from_config(&device_config(device)?)
}

fn scheme_from_config(config: &toml::Table) -> Result<Scheme> {
    let Some(value) = config.get(DEFAULT_SCHEME_KEY) else { return Ok(Scheme::default()) };
    match value.as_str() {
        Some("vim") => Ok(Scheme::Vim),
        Some("non-vim") => Ok(Scheme::NonVim),
        _ => anyhow::bail!("{DEFAULT_SCHEME_KEY} in config.toml must be \"vim\" or \"non-vim\""),
    }
}

/// A key sequence and the command line it runs.
pub type Binding = (Vec<String>, String);

type Contexts = [Vec<Binding>; CONTEXTS.len()];

/// The bindings of each context, in the order they were defined.
pub struct Keymap {
    scheme: Scheme,
    vim: Contexts,
    non_vim: Contexts,
}

pub enum Lookup {
    Run(String),
    /// The keys so far start a longer binding.
    Prefix,
    None,
}

impl Keymap {
    pub fn load(user: Option<&str>) -> Result<Self> {
        let config = device_config(user)?;
        Ok(Self {
            scheme: scheme_from_config(&config)?,
            vim: Self::load_contexts(DEFAULTS, &config, "vim_keys")?,
            non_vim: Self::load_contexts(NON_VIM, &config, "non_vim_keys")?,
        })
    }

    pub fn scheme(&self) -> Scheme {
        self.scheme
    }

    pub fn toggle_scheme(&mut self) -> Scheme {
        self.scheme = match self.scheme {
            Scheme::Vim => Scheme::NonVim,
            Scheme::NonVim => Scheme::Vim,
        };
        self.scheme
    }

    pub fn key_for(&self, context: &str, command: &str) -> String {
        let local = self.bindings(context);
        let binding = local.iter().find(|(_, c)| c == command).or_else(|| {
            self.bindings("normal").iter().find(|(seq, c)| c == command && !local.iter().any(|(s, _)| s == seq))
        });
        if let Some((seq, _)) = binding {
            let separator = if seq.iter().all(|k| k.chars().count() == 1) { "" } else { " " };
            seq.join(separator)
        } else {
            format!(":{command}")
        }
    }

    fn load_contexts(defaults: &str, config: &toml::Table, overrides: &str) -> Result<Contexts> {
        let defaults = toml::from_str(defaults).context("built-in key bindings")?;
        let mut contexts = Contexts::default();
        Self::apply(&mut contexts, &defaults, "keys").context("built-in key bindings")?;
        Self::apply(&mut contexts, config, overrides).context("config.toml")?;
        Ok(contexts)
    }

    fn apply(contexts: &mut Contexts, config: &toml::Table, table: &str) -> Result<()> {
        let Some(keys) = config.get(table) else { return Ok(()) };
        let keys = keys.as_table().with_context(|| format!("[{table}] must be a table"))?;
        for (context, bindings) in keys {
            let Some(i) = CONTEXTS.iter().position(|&c| c == context) else {
                anyhow::bail!("unknown context [{table}.{context}]; use one of {}", CONTEXTS.join(", "));
            };
            let list = &mut contexts[i];
            for (keys, command) in bindings.as_table().with_context(|| format!("[{table}.{context}] must be a table"))? {
                let command = command.as_str().with_context(|| format!("{keys}: a binding is a command line in quotes"))?;
                let seq: Vec<String> = keys.split_whitespace().map(normalize).collect();
                list.retain(|(s, _)| *s != seq);
                if !command.is_empty() {
                    list.push((seq, command.to_string()));
                }
            }
        }
        Ok(())
    }

    /// What `seq` does in `context`, which falls back to `normal`.
    pub fn lookup(&self, context: &str, seq: &[String]) -> Lookup {
        let mut prefix = false;
        for c in [context, "normal"] {
            for (s, command) in self.bindings(c) {
                if s.as_slice() == seq {
                    return Lookup::Run(command.clone());
                }
                prefix |= s.len() > seq.len() && s.starts_with(seq);
            }
        }
        if prefix { Lookup::Prefix } else { Lookup::None }
    }

    pub fn bindings(&self, context: &str) -> &[Binding] {
        let Some(i) = CONTEXTS.iter().position(|&c| c == context) else { return &[] };
        let contexts = match self.scheme {
            Scheme::Vim => &self.vim,
            Scheme::NonVim => &self.non_vim,
        };
        &contexts[i]
    }
}

/// `Ctrl-D` and `ctrl-d` are the same key; letters keep their case, which is the shift.
fn normalize(key: &str) -> String {
    let mut rest = key;
    let mut out = String::new();
    for m in ["ctrl-", "alt-"] {
        if rest.len() > m.len() && rest[..m.len()].eq_ignore_ascii_case(m) {
            out += m;
            rest = &rest[m.len()..];
        }
    }
    out + rest
}

/// The name a key has in bindings, such as `j`, `G`, `ctrl-d`, `Enter` or `Space`.
pub fn name(k: &KeyEvent) -> Option<String> {
    let base = match k.code {
        KeyCode::Char(' ') => "Space".to_string(),
        KeyCode::Char(c) => c.to_string(),
        KeyCode::Enter => "Enter".into(),
        KeyCode::Esc => "Esc".into(),
        KeyCode::Tab => "Tab".into(),
        KeyCode::BackTab => "shift-Tab".into(),
        KeyCode::Backspace => "Backspace".into(),
        KeyCode::Delete => "Delete".into(),
        KeyCode::Up => "Up".into(),
        KeyCode::Down => "Down".into(),
        KeyCode::Left => "Left".into(),
        KeyCode::Right => "Right".into(),
        KeyCode::Home => "Home".into(),
        KeyCode::End => "End".into(),
        KeyCode::PageUp => "PageUp".into(),
        KeyCode::PageDown => "PageDown".into(),
        KeyCode::F(n) => format!("F{n}"),
        _ => return None,
    };
    let mut out = String::new();
    if k.modifiers.contains(KeyModifiers::CONTROL) {
        out += "ctrl-";
    }
    if k.modifiers.contains(KeyModifiers::ALT) {
        out += "alt-";
    }
    Some(out + &base)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seq(s: &str) -> Vec<String> {
        s.split_whitespace().map(String::from).collect()
    }

    #[test]
    fn overrides_unbinds_and_falls_back() {
        let map = Keymap::load(Some("[vim_keys.normal]\n\"x\" = \"\"\n\"Ctrl-G\" = \"cite ieee\"\n[vim_keys.graph]\n\"j\" = \"graph-scroll-down\"")).unwrap();
        assert!(matches!(map.lookup("normal", &seq("x")), Lookup::None));
        assert!(matches!(map.lookup("normal", &seq("ctrl-G")), Lookup::Run(c) if c == "cite ieee"));
        assert!(matches!(map.lookup("graph", &seq("j")), Lookup::Run(c) if c == "graph-scroll-down"));
        assert!(matches!(map.lookup("graph", &seq("k")), Lookup::Run(c) if c == "up"));
        assert!(matches!(map.lookup("library", &seq("g")), Lookup::Prefix));
        assert!(matches!(map.lookup("library", &seq("g g")), Lookup::Run(c) if c == "top"));
        assert!(Keymap::load(Some("[vim_keys.nowhere]\n")).is_err());
        assert!(Keymap::load(Some("[non_vim_keys.nowhere]\n")).is_err());
    }

    #[test]
    fn live_switch_uses_only_the_active_schemes_overrides() {
        let mut map = Keymap::load(Some(r#"
default_key_scheme = "non-vim"
[vim_keys.normal]
F2 = "open"
[non_vim_keys.normal]
F2 = ""
"Ctrl-G" = "keys"
[non_vim_keys.graph]
F2 = "neighbourhood"
"#)).unwrap();
        assert!(matches!(map.lookup("normal", &seq("F2")), Lookup::None));
        assert!(matches!(map.lookup("graph", &seq("F2")), Lookup::Run(c) if c == "neighbourhood"));
        assert!(matches!(map.lookup("normal", &seq("ctrl-G")), Lookup::Run(c) if c == "keys"));

        map.toggle_scheme();
        assert!(matches!(map.lookup("graph", &seq("F2")), Lookup::Run(c) if c == "open"));
        assert!(matches!(map.lookup("normal", &seq("ctrl-G")), Lookup::None));

        map.toggle_scheme();
        assert!(matches!(map.lookup("normal", &seq("F2")), Lookup::None));
    }

    #[test]
    fn defaults_run_known_commands() {
        let commands: Vec<&str> = crate::app::COMMANDS.iter().filter_map(|(c, _)| c.trim_start_matches(':').split([' ', '[', '!']).next()).collect();
        for config in [None, Some("default_key_scheme = \"non-vim\"")] {
            let map = Keymap::load(config).unwrap();
            for context in CONTEXTS {
                for (seq, command) in map.bindings(context) {
                    let name = command.split_whitespace().next().unwrap();
                    let known = crate::app::ACTIONS.iter().any(|(a, _)| *a == name) || commands.contains(&name) || name == "quit";
                    assert!(known, "{seq:?} in {context} runs unknown {command}");
                }
            }
        }
    }

    #[test]
    fn non_vim_scheme_binds_every_vim_command_without_single_keys() {
        let vim = Keymap::load(None).unwrap();
        let non_vim = Keymap::load(Some("default_key_scheme = \"non-vim\"")).unwrap();
        fn commands(map: &Keymap, context: &str) -> std::collections::BTreeSet<String> {
            map.bindings(context).iter().map(|(_, c)| c.clone()).collect()
        }
        for context in CONTEXTS {
            assert_eq!(commands(&vim, context), commands(&non_vim, context), "{context}");
            assert!(non_vim.bindings(context).iter().all(|(seq, _)| seq.iter().all(|k| k.chars().count() > 1)));
        }
        assert!(matches!(non_vim.lookup("normal", &seq("ctrl-z")), Lookup::Run(c) if c == "undo"));
        assert!(matches!(non_vim.lookup("normal", &seq("j")), Lookup::None));
        assert!(Keymap::load(Some("default_key_scheme = \"emacs\"")).is_err());
        assert!(Keymap::load(Some("default_key_scheme = 1")).is_err());
    }

    #[test]
    fn hints_only_show_bindings_that_run_in_the_given_context() {
        let map = Keymap::load(Some("[vim_keys.graph]\n\"x\" = \"graph-open\"\n[vim_keys.normal]\n\"Alt-X End\" = \"extract\"")).unwrap();
        assert_eq!(map.key_for("graph", "extract"), "alt-X End");
        assert_eq!(map.key_for("graph", "top"), "gg");
        assert_eq!(map.key_for("graph", "not-bound"), ":not-bound");
    }

    #[test]
    fn names_keys() {
        let k = |code, m| name(&KeyEvent::new(code, m)).unwrap();
        assert_eq!(k(KeyCode::Char('d'), KeyModifiers::CONTROL), "ctrl-d");
        assert_eq!(k(KeyCode::Char('G'), KeyModifiers::SHIFT), "G");
        assert_eq!(k(KeyCode::Char(' '), KeyModifiers::NONE), "Space");
    }
}
