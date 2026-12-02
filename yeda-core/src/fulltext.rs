//! Finding a reference's PDF: candidate URLs, the library proxy, and checking a download is the paper.

use crate::library::Ref;
use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::path::PathBuf;
use std::sync::LazyLock;

/// `[fulltext]` in yeda.toml.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// Library proxies by name, tried in order: a preset's or one of `proxy`.
    pub proxies: Vec<String>,
    /// Proxies of your own: name → URL with `{url}` for the address to open through it.
    pub proxy: BTreeMap<String, String>,
    /// The `[locations]` entry fetched PDFs are attached to.
    pub location: Option<String>,
    /// Where the bundled browser saves downloads; clients have a default.
    pub downloads: Option<PathBuf>,
    /// DOI prefix → PDF URL template with `{doi}`, tried before the built-in rules.
    pub patterns: BTreeMap<String, String>,
}

impl Settings {
    /// `proxies` as URLs with `{url}`; every `[fulltext.proxy]` entry is checked too.
    pub fn proxy_urls(&self) -> Result<Vec<String>> {
        for (name, url) in &self.proxy {
            anyhow::ensure!(proxy_preset(name).is_none(), "proxy '{name}' is a preset; give yours another name");
            check_proxy_url(url).with_context(|| format!("fulltext.proxy.{name}"))?;
        }
        self.proxies.iter().map(|name| self.proxy_url(name)).collect()
    }

    /// The URL of the proxy `name`: one of `[fulltext.proxy]`, else a preset.
    pub fn proxy_url(&self, name: &str) -> Result<String> {
        let url = self.proxy.get(name).map(String::as_str).or_else(|| proxy_preset(name));
        url.map(String::from).with_context(|| format!("no proxy '{name}'; the presets are {}, or define it under [fulltext.proxy]", proxy_preset_names().collect::<Vec<_>>().join(", ")))
    }
}

const PROXY_PRESETS: &str = include_str!("proxies.toml");

fn proxy_presets() -> &'static BTreeMap<String, String> {
    static PARSED: LazyLock<BTreeMap<String, String>> = LazyLock::new(|| toml::from_str(PROXY_PRESETS).expect("proxies.toml is valid, which a test checks"));
    &PARSED
}

/// The preset proxies' names, sorted.
pub fn proxy_preset_names() -> impl Iterator<Item = &'static str> {
    proxy_presets().keys().map(String::as_str)
}

/// The URL of the preset proxy `name`.
pub fn proxy_preset(name: &str) -> Option<&'static str> {
    proxy_presets().get(name).map(String::as_str)
}

/// Refuses a proxy URL without `{url}` for the paper's address, or one that is not https: you log in to the proxy in the fetch window.
pub fn check_proxy_url(url: &str) -> Result<()> {
    anyhow::ensure!(url.contains("{url}"), "{url}: a proxy has {{url}} where the paper's address goes");
    crate::require_https(url)
}

const PUBLISHERS: &str = include_str!("publishers.toml");

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Publisher {
    doi_prefix: Option<String>,
    pdf: Option<String>,
    host: Option<String>,
    #[serde(default)]
    pages: Vec<PageRule>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PageRule {
    path: String,
    id_param: Option<String>,
    open: Option<String>,
    download: Option<String>,
}

fn parse_publishers() -> Result<BTreeMap<String, Publisher>> {
    let publishers: BTreeMap<String, Publisher> = toml::from_str(PUBLISHERS).context("publishers.toml")?;
    for (name, publisher) in &publishers {
        if publisher.doi_prefix.is_some() != publisher.pdf.is_some() {
            anyhow::bail!("publishers.toml: {name}: doi_prefix and pdf go together");
        }
        if !publisher.pages.is_empty() && publisher.host.is_none() {
            anyhow::bail!("publishers.toml: {name}: pages need host");
        }
        for rule in &publisher.pages {
            let path = &rule.path;
            if rule.open.is_some() == rule.download.is_some() {
                anyhow::bail!("publishers.toml: {name}: a page has either open or download");
            }
            if path.contains("{id}") == rule.id_param.is_some() {
                anyhow::bail!("publishers.toml: {name}: {path}: the id comes from {{id}} in the path or from id_param, one of them");
            }
            if !path.starts_with('/') {
                anyhow::bail!("publishers.toml: {name}: {path}: a path starts with /");
            }
        }
    }
    Ok(publishers)
}

fn publishers() -> &'static BTreeMap<String, Publisher> {
    static PARSED: LazyLock<BTreeMap<String, Publisher>> = LazyLock::new(|| parse_publishers().expect("publishers.toml is valid, which a test checks"));
    &PARSED
}

/// The publisher PDF URLs to try for `doi`, configured ones first.
pub fn publisher_urls(doi: &str, settings: &Settings) -> Vec<String> {
    let prefix = doi.split('/').next().unwrap_or_default();
    let configured = settings.patterns.iter().map(|(p, t)| (p.as_str(), t.as_str()));
    let built_in = publishers().values().filter_map(|p| Some((p.doi_prefix.as_deref()?, p.pdf.as_deref()?)));
    configured.chain(built_in).filter(|(p, _)| *p == prefix).map(|(_, t)| t.replace("{doi}", doi)).collect()
}

/// `url` opened through `proxy`.
pub fn proxied(url: &str, proxy: &str) -> String {
    proxy.replace("{url}", url)
}

/// The proxy's host, such as `proxy.lib.ltu.se`; EZproxy serves proxied sites under it.
pub fn proxy_host(proxy: &str) -> Option<String> {
    let rest = proxy.split("://").nth(1)?;
    let host = rest.split(['/', '?', ':']).next()?;
    // `login.proxy.example.edu` and `proxy.example.edu` serve the same proxied names.
    Some(host.strip_prefix("login.").unwrap_or(host).to_string())
}

/// `url` on EZproxy's proxied host name: `https://link.springer.com/x` → `https://link-springer-com.<proxy_host>/x`.
pub fn proxied_host(url: &str, proxy_host: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let (host, path) = rest.split_at(rest.find('/').unwrap_or(rest.len()));
    let host = ezproxy_label(host);
    Some(format!("{scheme}://{host}.{proxy_host}{path}"))
}

fn ezproxy_label(host: &str) -> String {
    // EZproxy doubles existing hyphens so the dots it turns into hyphens stay unambiguous.
    host.replace('-', "--").replace('.', "-")
}

/// What an HTML page says, for a log line: its title, else the start of its visible text.
pub fn page_gist(html: &str) -> String {
    let lower = html.to_ascii_lowercase();
    let title = lower.find("<title").and_then(|i| {
        let start = i + lower[i..].find('>')? + 1;
        Some(html[start..start + lower[start..].find("</title")?].to_string())
    });
    let squeeze = |s: &str| s.split_whitespace().collect::<Vec<_>>().join(" ");
    if let Some(t) = title.map(|t| squeeze(&t)).filter(|t| !t.is_empty()) {
        return t;
    }
    let mut text = String::new();
    let mut rest = html;
    while let Some(i) = rest.find('<') {
        text.push_str(&rest[..i]);
        text.push(' ');
        let tag = rest[i..].to_ascii_lowercase();
        // A script or style element's content isn't text on the page.
        let skip_to = ["<script", "<style"].iter().find(|t| tag.starts_with(**t)).and_then(|t| tag.find(&format!("</{}", &t[1..])));
        let after = skip_to.unwrap_or(0) + i;
        rest = match rest[after..].find('>') {
            Some(j) => &rest[after + j + 1..],
            None => "",
        };
    }
    text.push_str(rest);
    squeeze(&text).chars().take(200).collect()
}

/// What the fetch window does on a publisher page.
#[derive(Debug, PartialEq)]
pub enum PageAction {
    Open(String),
    Download(String),
}

/// The action the publisher rules give `page`, directly or through an EZproxy host.
pub fn page_action(page: &str) -> Option<PageAction> {
    let (scheme, rest) = page.split_once("://")?;
    let rest = rest.split('#').next()?;
    let (rest, query) = rest.split_once('?').unwrap_or((rest, ""));
    let (host, path) = rest.split_at(rest.find('/')?);
    publishers().values()
        .filter(|p| p.host.as_deref().is_some_and(|publisher| serves(publisher, host)))
        .flat_map(|p| &p.pages)
        .find_map(|rule| {
            let id = rule_id(rule, path, query)?;
            let url = |template: &str| format!("{scheme}://{host}{}", template.replace("{id}", id));
            if let Some(open) = &rule.open {
                Some(PageAction::Open(url(open)))
            } else {
                rule.download.as_deref().map(|download| PageAction::Download(url(download)))
            }
        })
}

fn serves(publisher: &str, host: &str) -> bool {
    host == publisher || host.split_once('.').is_some_and(|(label, _)| label == ezproxy_label(publisher))
}

fn rule_id<'a>(rule: &PageRule, path: &'a str, query: &'a str) -> Option<&'a str> {
    let id = if let Some(param) = rule.id_param.as_deref() {
        if path != rule.path {
            return None;
        }
        query.split('&').filter_map(|pair| pair.split_once('=')).find_map(|(name, value)| (name == param).then_some(value))?
    } else {
        let (before, after) = rule.path.split_once("{id}")?;
        let rest = path.strip_prefix(before)?;
        rest.strip_suffix('/').unwrap_or(rest).strip_suffix(after)?
    };
    (!id.is_empty() && id.bytes().all(|b| b.is_ascii_alphanumeric())).then_some(id)
}

/// `url` as a direct download may fetch it: over `https://` (a plain `http://` one is upgraded),
/// to a public host. The URLs come from OpenAlex and the shared `[fulltext]`, so whoever writes
/// either mustn't make a collaborator's machine request `localhost` or the LAN.
// ponytail: a name that resolves to a private address still gets through; only literals are refused.
pub fn direct_url(url: &str) -> anyhow::Result<String> {
    let refuse = |why: &str| anyhow::anyhow!("{url}: {why}");
    let (scheme, rest) = url.split_once("://").ok_or_else(|| refuse("not a URL"))?;
    if !matches!(scheme.to_ascii_lowercase().as_str(), "https" | "http") {
        return Err(refuse("only https:// downloads"));
    }
    if url.contains(|c: char| c == '\\' || c.is_whitespace() || c.is_control()) {
        return Err(refuse("not a plain URL"));
    }
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    if authority.contains('@') {
        return Err(refuse("a user name in the URL"));
    }
    if !public_host(authority) {
        return Err(refuse("not a public host"));
    }
    Ok(format!("https://{rest}"))
}

/// Whether `authority` (a host and maybe a port) names a host on the internet.
pub fn public_host(authority: &str) -> bool {
    if let Some(v6) = authority.strip_prefix('[') {
        let Some((ip, port)) = v6.split_once(']') else { return false };
        return (port.is_empty() || port.starts_with(':')) && ip.parse::<Ipv6Addr>().is_ok_and(public_v6);
    }
    let host = authority.split(':').next().unwrap_or_default().to_ascii_lowercase();
    let host = host.strip_suffix('.').unwrap_or(&host);
    let last = host.rsplit('.').next().unwrap_or_default();
    // Resolvers read 2130706433, 127.1 and 0x7f.0.0.1 as IPv4 too, and no top-level domain is a number.
    if last.bytes().all(|b| b.is_ascii_digit()) || last.starts_with("0x") {
        return host.parse::<Ipv4Addr>().is_ok_and(public_v4);
    }
    // Only a local search domain resolves a dotless name.
    let local = [".localhost", ".local", ".internal", ".home.arpa"].iter().any(|s| format!(".{host}").ends_with(s));
    host.contains('.') && !local
}

/// Whether a resolved address can be used for a public request.
pub fn public_ip(ip: std::net::IpAddr) -> bool {
    match ip {
        std::net::IpAddr::V4(ip) => public_v4(ip),
        std::net::IpAddr::V6(ip) => public_v6(ip),
    }
}

fn public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    // 100.64/10 is carrier-grade NAT and Tailscale; 192.0.0/24, 198.18/15 and 240/4 are reserved.
    let reserved = a == 0 || (a == 100 && b & 0xc0 == 64) || (a, b, c) == (192, 0, 0) || (a == 198 && b & 0xfe == 18) || a >= 240;
    !(reserved || ip.is_loopback() || ip.is_private() || ip.is_link_local() || ip.is_documentation() || ip.is_multicast())
}

fn public_v6(ip: Ipv6Addr) -> bool {
    let s = ip.segments();
    // An IPv4 address inside IPv6: mapped, compatible or NAT64.
    if let Some(v4) = ip.to_ipv4().or_else(|| (s[..6] == [0x64, 0xff9b, 0, 0, 0, 0]).then(|| Ipv4Addr::from(ip.to_bits() as u32))) {
        return public_v4(v4) && !ip.is_loopback() && !ip.is_unspecified();
    }
    // fc00::/7 unique local, fe80::/10 link-local, fec0::/10 site-local, 2001:db8::/32 documentation.
    let local = s[0] & 0xfe00 == 0xfc00 || s[0] & 0xffc0 == 0xfe80 || s[0] & 0xffc0 == 0xfec0 || s[..2] == [0x2001, 0xdb8];
    !(local || ip.is_multicast())
}

/// Where a redirect from `url` to `location` goes; `None` for one that isn't a URL.
pub fn redirect(url: &str, location: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let split = rest.find(['/', '?', '#']).unwrap_or(rest.len());
    let (origin, path) = (&url[..scheme.len() + 3 + split], &rest[split..]);
    if location.split_once("://").is_some_and(|(s, _)| !s.is_empty() && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"+-.".contains(&b))) {
        return Some(location.to_string());
    }
    Some(match location {
        "" => return None,
        l if l.starts_with("//") => format!("{scheme}:{l}"),
        l if l.starts_with('/') => format!("{origin}{l}"),
        l => {
            let path = path.split(['?', '#']).next().unwrap_or_default();
            format!("{origin}{}/{l}", &path[..path.rfind('/').unwrap_or(0)])
        }
    })
}

pub fn is_pdf(bytes: &[u8]) -> bool {
    bytes.trim_ascii_start().starts_with(b"%PDF-")
}

/// A file name like Zotero's: `Author - 2020 - Title.pdf`.
pub fn file_name(r: &Ref) -> String {
    let author = r.authors.first().and_then(|a| a.split(',').next()).unwrap_or(&r.key);
    let year = r.year.map(|y| format!(" - {y}")).unwrap_or_default();
    let title: String = r.title.chars().take(80).collect();
    let name = format!("{author}{year} - {title}");
    let clean: String = name.chars().map(|c| if c.is_alphanumeric() || " -.,()'".contains(c) { c } else { ' ' }).collect();
    format!("{}.pdf", clean.split_whitespace().collect::<Vec<_>>().join(" "))
}

pub(crate) fn letters(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Whether a PDF's text is `r`: its DOI appears, or the start of its title does.
pub fn looks_like(text: &str, r: &Ref) -> bool {
    let text = letters(text);
    let doi = r.doi.as_deref().map(letters).filter(|d| d.len() > 6);
    // Line breaks, hyphenation and ligatures garble long titles, so only the first words are compared.
    let title: String = r.title.split_whitespace().take(6).map(letters).collect();
    doi.is_some_and(|d| text.contains(&d)) || (title.len() >= 12 && text.contains(&title))
}

/// The most pages a PDF of `r` should have, or `None` for books and theses: a whole journal
/// issue passes `looks_like`, since it contains the article.
pub fn max_pages(r: &Ref) -> Option<u32> {
    if matches!(r.kind.as_str(), "book" | "phdthesis" | "mastersthesis" | "thesis" | "techreport" | "report") {
        return None;
    }
    let range = r.extra.get("pages").and_then(|p| p.as_str()).and_then(|p| p.split_once(['-', '–']));
    let count = range.and_then(|(a, b)| Some(b.trim().parse::<u32>().ok()?.checked_sub(a.trim().parse::<u32>().ok()?)? + 1));
    // ponytail: 100 pages for an article of unknown length; [fulltext] could set it if surveys hit it.
    Some(count.map_or(100, |n| (2 * n).max(n + 10)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sums_up_pages() {
        assert_eq!(page_gist("<html><head><TITLE> Access\n denied </TITLE></head><body>x</body></html>"), "Access denied");
        let challenge = "<html><head><title></title><script>var a = '<b>';</script><style>p{}</style></head><body><div>Max challenge attempts exceeded.</div> <p>Please refresh the page to try again!</p></body></html>";
        assert_eq!(page_gist("<title>K İstanbul</title>"), "K İstanbul");
        assert_eq!(page_gist("<p>İİİ<SCRIPT>x</SCRIPT>ok</p>"), "İİİ ok");
        assert_eq!(page_gist(challenge), "Max challenge attempts exceeded. Please refresh the page to try again!");
    }

    #[test]
    fn limits_pages() {
        let r = |kind: &str, pages: Option<&str>| {
            let mut r = Ref { kind: kind.into(), ..Default::default() };
            if let Some(p) = pages {
                r.extra.insert("pages".into(), p.into());
            }
            r
        };
        assert_eq!(max_pages(&r("article", Some("0074-0081"))), Some(18));
        assert_eq!(max_pages(&r("article", Some("3897-3935"))), Some(78));
        assert_eq!(max_pages(&r("article", Some("9042"))), Some(100));
        assert_eq!(max_pages(&r("inproceedings", None)), Some(100));
        assert_eq!(max_pages(&r("book", Some("1-20"))), None);
    }

    #[test]
    fn every_publisher_parses() {
        parse_publishers().unwrap();
    }

    #[test]
    fn opens_sciencedirect_viewer() {
        let proxied = "https://www-sciencedirect-com.proxy.lib.ltu.se/science/article/pii/S092523121400808X";
        assert_eq!(page_action(proxied), Some(PageAction::Open(format!("{proxied}/pdfft"))));
        assert_eq!(
            page_action("https://www.sciencedirect.com/science/article/pii/S0925?via%3Dihub"),
            Some(PageAction::Open("https://www.sciencedirect.com/science/article/pii/S0925/pdfft".into()))
        );
        assert_eq!(page_action(&format!("{proxied}/pdfft")), None);
        assert_eq!(page_action("https://www.sciencedirect.com/journal/x"), None);
    }

    #[test]
    fn finds_ieee_pages() {
        let proxied = "ieeexplore-ieee-org.proxy.lib.ltu.se";
        let stamp = |n: &str, host: &str| Some(PageAction::Open(format!("https://{host}/stamp/stamp.jsp?tp=&arnumber={n}")));
        assert_eq!(page_action("https://ieeexplore-ieee-org.proxy.lib.ltu.se/document/10015635/"), stamp("10015635", proxied));
        assert_eq!(page_action("https://ieeexplore.ieee.org/document/8993024"), stamp("8993024", "ieeexplore.ieee.org"));
        let pdf = Some(PageAction::Download(format!("https://{proxied}/stampPDF/getPDF.jsp?tp=&arnumber=10015635&ref=")));
        assert_eq!(page_action("https://ieeexplore-ieee-org.proxy.lib.ltu.se/stamp/stamp.jsp?tp=&arnumber=10015635#pdf"), pdf);
        assert_eq!(page_action("https://ieeexplore.ieee.org/search/x"), None);
        assert_eq!(page_action("https://link.springer.com/document/123"), None);
    }

    #[test]
    fn downloads_only_from_public_hosts() {
        assert_eq!(direct_url("https://arxiv.org/pdf/1706.03762").unwrap(), "https://arxiv.org/pdf/1706.03762");
        assert_eq!(direct_url("http://eprints.example.ac.uk/1/a.pdf").unwrap(), "https://eprints.example.ac.uk/1/a.pdf");
        for ok in ["HTTPS://Link.Springer.com/x", "https://8.8.8.8/x.pdf", "https://[2606:4700::1111]:443/x", "https://example.com.:8443/x?y=1", "https://cafe.example.cafe/"] {
            assert!(direct_url(ok).is_ok(), "{ok}");
        }
        let bad = [
            "ftp://example.com/x.pdf", "file:///etc/passwd", "example.com/x.pdf", "", "https:///x", "https://me:pw@example.com/x", "https://example.com\\@evil/",
            "http://localhost/x", "https://LOCALHOST./x", "https://a.localhost/x", "https://printer.local/x", "https://desktop:11434/x", "https://metadata.google.internal/",
            "http://127.0.0.1/x", "https://127.1/", "https://2130706433/", "https://0x7f000001/", "https://0x7f.0.0.1/", "https://017700000001/", "https://010.0.0.1/",
            "https://10.0.0.1/", "https://192.168.1.1:8080/", "https://172.16.0.1/", "https://169.254.169.254/latest/meta-data/", "https://100.96.3.100/", "https://0.0.0.0/",
            "https://[::1]/", "https://[::]/", "https://[fe80::1]/", "https://[fd00::1]/", "https://[::ffff:127.0.0.1]/", "https://[::ffff:10.0.0.1]/", "https://[64:ff9b::a00:1]/",
            "https://[::1", "https://[::1]x/",
        ];
        for bad in bad {
            assert!(direct_url(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn follows_redirects() {
        let from = "https://a.org/doi/pdf/10.1/x?y=1";
        assert_eq!(redirect(from, "https://b.org/x.pdf").as_deref(), Some("https://b.org/x.pdf"));
        assert_eq!(redirect(from, "//b.org/x.pdf").as_deref(), Some("https://b.org/x.pdf"));
        assert_eq!(redirect(from, "/x.pdf").as_deref(), Some("https://a.org/x.pdf"));
        assert_eq!(redirect(from, "x.pdf").as_deref(), Some("https://a.org/doi/pdf/10.1/x.pdf"));
        assert_eq!(redirect("https://a.org?y=/z", "x.pdf").as_deref(), Some("https://a.org/x.pdf"));
        assert_eq!(redirect(from, "http://127.0.0.1/").as_deref(), Some("http://127.0.0.1/"));
        assert_eq!(redirect(from, ""), None);
    }

    #[test]
    fn builds_urls_and_checks_pdfs() {
        let settings = Settings::default();
        let proxy = "https://login.proxy.lib.ltu.se/login?url={url}";
        assert_eq!(publisher_urls("10.1007/s10514-020-09902-z", &settings), ["https://link.springer.com/content/pdf/10.1007/s10514-020-09902-z.pdf"]);
        assert_eq!(publisher_urls("10.3389/frobt.2025.1605405", &settings), ["https://www.frontiersin.org/articles/10.3389/frobt.2025.1605405/pdf"]);
        assert!(publisher_urls("10.1109/x", &settings).is_empty());
        assert_eq!(proxied("https://doi.org/10.1/x", proxy), "https://login.proxy.lib.ltu.se/login?url=https://doi.org/10.1/x");
        assert_eq!(proxy_host(proxy).as_deref(), Some("proxy.lib.ltu.se"));
        assert_eq!(
            proxied_host("https://link.springer.com/content/pdf/10.1/x.pdf", "proxy.lib.ltu.se").as_deref(),
            Some("https://link-springer-com.proxy.lib.ltu.se/content/pdf/10.1/x.pdf")
        );

        let r = Ref { key: "k".into(), title: "Deep Learning for Robust Multi-Robot Exploration".into(), doi: Some("10.1109/TRO.2018.2853573".into()), ..Default::default() };
        assert!(looks_like("Deep learn-\ning for robust multi‐robot exploration\nAbstract", &r));
        assert!(looks_like("see doi:10.1109/tro.2018.2853573", &r));
        assert!(!looks_like("Something else entirely", &r));
        assert!(is_pdf(b"\n%PDF-1.7"));
        let r = Ref { authors: vec!["Smith, J.".into()], year: Some(2020), title: "A: B/C?".into(), ..r };
        assert_eq!(file_name(&r), "Smith - 2020 - A B C.pdf");
    }

    #[test]
    fn resolves_proxy_names() {
        for name in proxy_preset_names() {
            check_proxy_url(proxy_preset(name).unwrap()).unwrap();
        }
        let mut s = Settings { proxies: vec!["LTU".into(), "home".into()], ..Default::default() };
        s.proxy.insert("home".into(), "https://p.example.edu/login?url={url}".into());
        assert_eq!(s.proxy_urls().unwrap(), ["https://proxy.lib.ltu.se/login?url={url}", "https://p.example.edu/login?url={url}"]);
        s.proxies.push("nowhere".into());
        assert!(s.proxy_urls().unwrap_err().to_string().contains("LTU"));
        s.proxies.pop();
        s.proxy.insert("LTU".into(), "https://p.example.edu/?url={url}".into());
        assert!(s.proxy_urls().unwrap_err().to_string().contains("preset"));
        s.proxy.remove("LTU");
        s.proxy.insert("home".into(), "http://p.example.edu/?url={url}".into());
        assert!(s.proxy_urls().is_err());
        s.proxy.insert("home".into(), "https://p.example.edu/".into());
        assert!(s.proxy_urls().is_err());
    }
}
