//! `:setup web-search`: the provider groups and the two discover limits, as one staged popup.

use crate::nav::{self, Nav};
use std::collections::HashMap;
use yeda_core::library::Library;
use yeda_core::web_search::{Provider, Settings};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Row {
    Header(&'static str),
    Provider(Provider),
    Queries,
    Results,
}

pub struct WebSearchForm {
    pub settings: Settings,
    pub sel: usize,
    key_set: HashMap<Provider, bool>,
    pub store_unavailable: bool,
}

impl WebSearchForm {
    pub fn new(lib: &Library) -> Self {
        let mut form = WebSearchForm { settings: lib.web_search.clone(), sel: 0, key_set: HashMap::new(), store_unavailable: false };
        form.sel = form.first_selectable();
        form
    }

    /// Takes the key state `stored_keys` read.
    pub fn apply_keys(&mut self, keys: Vec<(Provider, Option<bool>)>) {
        self.key_set.clear();
        self.store_unavailable = false;
        for (provider, set) in keys {
            match set {
                Some(set) => {
                    self.key_set.insert(provider, set);
                }
                None => self.store_unavailable = true,
            }
        }
    }

    pub fn rows(&self) -> Vec<Row> {
        let mut rows = vec![Row::Header("Always · all queried, results merged")];
        rows.extend(self.settings.always.iter().map(|&p| Row::Provider(p)));
        rows.push(Row::Header("Fallback · only if every \"always\" provider fails"));
        rows.extend(self.settings.fallback.iter().map(|&p| Row::Provider(p)));
        rows.push(Row::Header("Disabled"));
        rows.extend(self.settings.disabled.iter().map(|&p| Row::Provider(p)));
        rows.push(Row::Header("Discover"));
        rows.push(Row::Queries);
        rows.push(Row::Results);
        rows
    }

    fn first_selectable(&self) -> usize {
        self.rows().iter().position(|r| !matches!(r, Row::Header(_))).unwrap_or(0)
    }

    pub fn move_cursor(&mut self, nav: &Nav, page: usize) {
        self.sel = nav::step_selectable(self.sel, &self.rows(), nav, page, |r| !matches!(r, Row::Header(_)));
    }

    pub fn selected(&self) -> Option<Row> {
        self.rows().get(self.sel).copied().filter(|r| !matches!(r, Row::Header(_)))
    }

    pub fn group(&self, p: Provider) -> usize {
        if self.settings.always.contains(&p) { 0 } else if self.settings.fallback.contains(&p) { 1 } else { 2 }
    }

    /// Puts the selected provider in a group; the cursor follows it.
    pub fn set_group(&mut self, group: usize) -> bool {
        let Some(Row::Provider(p)) = self.selected() else { return false };
        if group == self.group(p) { return false; }
        let was_on = self.settings.is_enabled(p);
        for list in [&mut self.settings.always, &mut self.settings.fallback, &mut self.settings.disabled] {
            list.retain(|q| *q != p);
        }
        match group {
            0 => self.settings.always.push(p),
            1 => self.settings.fallback.push(p),
            _ => self.settings.disabled.push(p),
        }
        self.follow(p);
        !was_on && self.settings.is_enabled(p) && p == Provider::ModelProviderWebSearch
    }

    fn follow(&mut self, p: Provider) {
        if let Some(i) = self.rows().iter().position(|r| *r == Row::Provider(p)) {
            self.sel = i;
        }
    }

    /// What the state column shows, never the URL or a mode's endpoint.
    pub fn state(&self, p: Provider) -> String {
        if crate::discover::down(p).is_some() {
            return "down until restart".into();
        }
        match p {
            Provider::Searxng => self.settings.searxng_url.as_deref().and_then(yeda_core::web_search::searxng_host).unwrap_or_else(|| "needs URL".into()),
            Provider::ModelProviderWebSearch => "LLM's own search".into(),
            _ => if self.key_set.get(&p).copied().unwrap_or(false) { "key set" } else { "keyless" }.into(),
        }
    }

    pub fn hint(&self, edit: &str) -> String {
        match self.selected() {
            Some(Row::Provider(p)) => {
                let down = crate::discover::down(p);
                if let Some(reason) = down {
                    return match p {
                        Provider::Searxng => format!("down ({reason}), disabled until restart; {edit} edits the URL, and saving it clears this"),
                        Provider::ModelProviderWebSearch => format!("down ({reason}), disabled until restart; no form here, only a restart clears it"),
                        _ => format!("down ({reason}), disabled until restart; {edit} sets a new key and clears it"),
                    };
                }
                match p {
                    Provider::Keenable if self.key_set.get(&p).copied().unwrap_or(false) => format!("own key, no hourly limit; {edit} replaces it"),
                    Provider::Keenable => format!("shared public tier, limits per IP; {edit} sets an API key"),
                    Provider::Exa if self.key_set.get(&p).copied().unwrap_or(false) => format!("own key, billed by Exa; {edit} replaces it"),
                    Provider::Exa => format!("shared free tier; needs a direct IPv4 connection; {edit} sets an API key"),
                    Provider::Parallel if self.key_set.get(&p).copied().unwrap_or(false) => format!("own key, billed by Parallel after any free usage; {edit} replaces it"),
                    Provider::Parallel => format!("shared free tier, lower limits; {edit} sets an API key"),
                    Provider::Firecrawl if self.key_set.get(&p).copied().unwrap_or(false) => format!("own key, higher limits; {edit} replaces it"),
                    Provider::Firecrawl => format!("shared free tier, lower limits; {edit} sets an API key"),
                    Provider::Searxng => format!("your own instance; https only; {edit} edits the URL and its basic-auth login"),
                    Provider::ModelProviderWebSearch => "the LLM profile's answer from what the model knows, without web search; uses the LLM key".into(),
                }
            }
            Some(Row::Queries) => "queries the model writes per :discover; each is one search".into(),
            Some(Row::Results) => "papers shown".into(),
            _ => String::new(),
        }
    }

    /// Whether any enabled provider is keyless, so the shared-tier footer belongs on screen.
    pub fn keyless(&self) -> bool {
        self.settings.always.iter().chain(&self.settings.fallback).any(|p| p.has_key() && !self.key_set.get(p).copied().unwrap_or(false))
    }

    pub fn searxng_in_use(&self) -> bool {
        self.settings.always.contains(&Provider::Searxng) || self.settings.fallback.contains(&Provider::Searxng)
    }

    /// The five keys `:setup web-search` writes.
    pub fn section(&self) -> toml::Table {
        let names = |list: &[Provider]| toml::Value::Array(list.iter().map(|p| toml::Value::String(p.name().into())).collect());
        let mut t = toml::Table::new();
        t.insert("always_search_providers".into(), names(&self.settings.always));
        t.insert("fallback_search_providers".into(), names(&self.settings.fallback));
        t.insert("disabled_search_providers".into(), names(&self.settings.disabled));
        t.insert("discover_queries".into(), (self.settings.discover_queries as i64).into());
        t.insert("discover_results".into(), (self.settings.discover_results as i64).into());
        t
    }
}

/// The secret-store account of a provider's optional key.
pub fn account(provider: Provider) -> &'static str {
    match provider {
        Provider::Keenable => yeda_secrets::KEENABLE,
        Provider::Exa => yeda_secrets::EXA,
        Provider::Parallel => yeda_secrets::PARALLEL,
        Provider::Firecrawl => yeda_secrets::FIRECRAWL,
        _ => "",
    }
}

/// The SearXNG instance's `user:password`, keyed for the search input, when the instance has one.
pub fn searxng_login(settings: &yeda_core::web_search::Settings) -> Option<(Provider, String)> {
    let url = settings.searxng_url.as_deref()?;
    let login = yeda_secrets::get(&yeda_secrets::searxng_account(url)).ok().flatten()?;
    Some((Provider::Searxng, login))
}

/// Whether each provider has a key stored, `None` when the secret store cannot be read. Each read
/// can wait on the secret store's unlock prompt, so call this from a worker thread.
pub fn stored_keys() -> Vec<(Provider, Option<bool>)> {
    [Provider::Keenable, Provider::Exa, Provider::Parallel, Provider::Firecrawl]
        .into_iter()
        .map(|p| (p, yeda_secrets::get(account(p)).ok().map(|secret| secret.is_some_and(|s| !s.is_empty()))))
        .collect()
}

/// Every stored provider key and the SearXNG login. Each read can wait on the secret store's
/// unlock prompt, so call this from a worker thread.
pub fn provider_keys(settings: &yeda_core::web_search::Settings) -> std::collections::HashMap<Provider, String> {
    let mut keys = std::collections::HashMap::new();
    for provider in [Provider::Keenable, Provider::Exa, Provider::Parallel, Provider::Firecrawl] {
        if let Ok(Some(key)) = yeda_secrets::get(account(provider)) {
            keys.insert(provider, key);
        }
    }
    keys.extend(searxng_login(settings));
    keys
}

/// The provider whose key is kept under `account`, if any.
pub fn provider_of_account(account: &str) -> Option<Provider> {
    [Provider::Keenable, Provider::Exa, Provider::Parallel, Provider::Firecrawl].into_iter().find(|p| self::account(*p) == account)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn form() -> WebSearchForm {
        let lib = Library::parse(Some("[web_search]\nalways_search_providers = [\"keenable\", \"searxng\"]\nfallback_search_providers = [\"exa\"]\ndisabled_search_providers = [\"parallel\", \"firecrawl\", \"model_provider_web_search\"]\nsearxng_url = \"https://searx.example.org\"\n"), None, [], None).unwrap();
        let mut form = WebSearchForm { settings: lib.web_search.clone(), sel: 0, key_set: HashMap::new(), store_unavailable: false };
        form.sel = form.first_selectable();
        form
    }

    #[test]
    fn groups_move_and_cursor_skips_headers() {
        let mut f = form();
        assert!(matches!(f.selected(), Some(Row::Provider(Provider::Keenable))));
        f.move_cursor(&Nav::Down, 10);
        f.move_cursor(&Nav::Down, 10);
        assert_eq!(f.selected(), Some(Row::Provider(Provider::Exa)));
        assert!(!f.set_group(0));
        assert_eq!(f.settings.always, [Provider::Keenable, Provider::Searxng, Provider::Exa]);
        assert_eq!(f.selected(), Some(Row::Provider(Provider::Exa)));
        f.set_group(2);
        assert!(!f.settings.always.contains(&Provider::Exa));
        assert!(f.settings.disabled.contains(&Provider::Exa));
        f.move_cursor(&Nav::HalfDown, 100);
        assert_eq!(f.selected(), Some(Row::Results));
        f.move_cursor(&Nav::HalfUp, 100);
        assert_eq!(f.selected(), Some(Row::Provider(Provider::Keenable)));
        assert_eq!(f.state(Provider::Searxng), "searx.example.org");
        assert!(f.searxng_in_use());
        assert_eq!(f.section()["discover_queries"].as_integer(), Some(3));
    }
}
