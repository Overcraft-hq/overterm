//! Which links Overterm's browser takes (Swift's `BrowserLinks`; Settings ▸
//! Browser ▸ Open links): what you are building — localhost and the like —
//! by default; the rest of the web stays in your own browser, with your
//! logins and extensions. And where the address searches what isn't an
//! address (`BrowserSearchEngine`).

use crate::url::{Url, encode};

/// `browser.openLinks`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Policy {
    Local,
    All,
    None,
}

impl Policy {
    pub const ALL: [Policy; 3] = [Policy::Local, Policy::All, Policy::None];

    pub fn name(self) -> &'static str {
        match self {
            Policy::Local => "local",
            Policy::All => "all",
            Policy::None => "none",
        }
    }
}

fn is_web(url: &Url) -> bool {
    matches!(url.scheme_lowercased().as_deref(), Some("http" | "https"))
}

/// Whether `url` opens in Overterm's browser under `policy`.
pub fn opens_inside(url: &Url, policy: Policy) -> bool {
    if !is_web(url) {
        return false;
    }
    match policy {
        Policy::All => true,
        Policy::None => false,
        Policy::Local => is_local(url),
    }
}

/// A server on this machine or its network: what a dev server prints.
pub fn is_local(url: &Url) -> bool {
    let Some(host) = url.host() else { return false };
    let mut host = host.to_lowercase();
    if host.starts_with('[') {
        host = host.chars().skip(1).collect();
        host.pop();
    }
    if ["localhost", "127.0.0.1", "0.0.0.0", "::1", "::"].contains(&host.as_str()) {
        return true;
    }
    if host.ends_with(".localhost") || host.ends_with(".local") || host.ends_with(".test") {
        return true;
    }
    // Private IPv4: 10/8, 172.16/12, 192.168/16, and loopback 127/8.
    let pieces: Vec<&str> = host.split('.').filter(|it| !it.is_empty()).collect();
    let parts: Vec<i64> = pieces.iter().filter_map(|it| it.parse().ok()).collect();
    if parts.len() != 4 || pieces.len() != 4 {
        return false;
    }
    matches!((parts[0], parts[1]), (10, _) | (127, _) | (192, 168) | (172, 16..=31))
}

/// What was typed in the address bar, as a URL: a URL as it is, a
/// host[:port][/path] with http:// (https:// for a dotted public name),
/// anything else a search.
pub fn url_from_typed(typed: &str, engine: SearchEngine) -> Option<Url> {
    let text = typed.trim_matches(char::is_whitespace);
    if text.is_empty() {
        return None;
    }
    if let Some(url) = Url::parse(text)
        && matches!(url.scheme_lowercased().as_deref(), Some("http" | "https" | "file" | "about"))
    {
        return Some(url);
    }
    // ":3000" — a port on this machine, as Tab Info lists them.
    if let Some(port) = text.strip_prefix(':')
        && port.parse::<i64>().is_ok()
    {
        return Url::parse(&format!("http://localhost{text}"));
    }
    let looks_like_host = !text.contains(' ')
        && (text.contains('.') || text.contains(':') || text.starts_with("localhost"));
    if looks_like_host
        && let Some(url) = Url::parse(&format!("http://{text}"))
        && url.host().is_some()
    {
        let secure = !is_local(&url) && url.port().is_none();
        return Url::parse(&format!("{}{text}", if secure { "https://" } else { "http://" }));
    }
    engine.url_for(text)
}

/// Where a link opened from outside the browser — the terminal, Tab Info, a
/// port — goes among a tab's pages, so a docs link doesn't take the place
/// of the app you were looking at.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Placement {
    /// Loaded in that page, which shows.
    Load(usize),
    /// That page is already at the address: it shows, as it is.
    Show(usize),
    /// A page of its own.
    New,
}

/// The page showing when it is on the link's site (or blank); else a page
/// already on that site — as it is when at that very address —; else a new
/// one. `pages` are each page's address, `active` the one showing.
pub fn placement(url: &Url, pages: &[Option<Url>], active: i64) -> Placement {
    if let Some(shown) =
        usize::try_from(active).ok().and_then(|at| pages.get(at).map(|it| (at, it)))
    {
        match shown.1 {
            None => return Placement::Load(shown.0),
            Some(page) if same_site(page, url) => return Placement::Load(shown.0),
            Some(_) => {}
        }
    }
    let found = pages.iter().position(|it| it.as_ref().is_some_and(|page| same_site(page, url)));
    match found {
        None => Placement::New,
        Some(index) if pages[index].as_ref().is_some_and(|it| it.as_str() == url.as_str()) => {
            Placement::Show(index)
        }
        Some(index) => Placement::Load(index),
    }
}

/// One scheme, host and port — the port a scheme implies when none is
/// written. file: pages are one site.
pub fn same_site(a: &Url, b: &Url) -> bool {
    let (scheme_a, scheme_b) = (a.scheme_lowercased(), b.scheme_lowercased());
    if scheme_a != scheme_b {
        return false;
    }
    let port = |url: &Url, scheme: &Option<String>| {
        url.port().or(match scheme.as_deref() {
            Some("https") => Some(443),
            Some("http") => Some(80),
            _ => None,
        })
    };
    a.host().map(|it| it.to_lowercase()) == b.host().map(|it| it.to_lowercase())
        && port(a, &scheme_a) == port(b, &scheme_b)
}

/// Where the address field searches what isn't an address (`browser.searchEngine`).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub enum SearchEngine {
    #[default]
    DuckDuckGo,
    Google,
    Bing,
    Kagi,
    Startpage,
    Brave,
}

impl SearchEngine {
    pub const ALL: [SearchEngine; 6] = [
        SearchEngine::DuckDuckGo,
        SearchEngine::Google,
        SearchEngine::Bing,
        SearchEngine::Kagi,
        SearchEngine::Startpage,
        SearchEngine::Brave,
    ];

    /// Its name in settings.json.
    pub fn name(self) -> &'static str {
        match self {
            SearchEngine::DuckDuckGo => "duckduckgo",
            SearchEngine::Google => "google",
            SearchEngine::Bing => "bing",
            SearchEngine::Kagi => "kagi",
            SearchEngine::Startpage => "startpage",
            SearchEngine::Brave => "brave",
        }
    }

    pub fn from_name(name: &str) -> Option<SearchEngine> {
        SearchEngine::ALL.into_iter().find(|it| it.name() == name)
    }

    pub fn label(self) -> &'static str {
        match self {
            SearchEngine::DuckDuckGo => "DuckDuckGo",
            SearchEngine::Google => "Google",
            SearchEngine::Bing => "Bing",
            SearchEngine::Kagi => "Kagi",
            SearchEngine::Startpage => "Startpage",
            SearchEngine::Brave => "Brave Search",
        }
    }

    /// The search's address for `query`: Foundation's `urlQueryAllowed`
    /// without `&+=?#`, so the query is one value.
    pub fn url_for(self, query: &str) -> Option<Url> {
        let allowed = |c: char| c.is_ascii_alphanumeric() || "!$'()*,-./:;@_~".contains(c);
        let base = match self {
            SearchEngine::DuckDuckGo => "https://duckduckgo.com/?q=",
            SearchEngine::Google => "https://www.google.com/search?q=",
            SearchEngine::Bing => "https://www.bing.com/search?q=",
            SearchEngine::Kagi => "https://kagi.com/search?q=",
            SearchEngine::Startpage => "https://www.startpage.com/do/search?q=",
            SearchEngine::Brave => "https://search.brave.com/search?q=",
        };
        Url::parse(&(base.to_owned() + &encode(query, allowed)))
    }
}
