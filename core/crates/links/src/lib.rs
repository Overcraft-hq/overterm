//! An `overterm://` link, read (Swift's `OvertermLink`). Any page, message or
//! document can hold one, so it is untrusted text: a link only selects or
//! opens — never runs, types or changes anything —, the ones that open a
//! folder or a review are asked about by the window, and whatever isn't
//! exactly one of the four forms is no link at all.
//!
//! ```text
//! overterm://tab?id=<uuid>  or  overterm://tab?name=<its name>  (or both)
//! overterm://open?path=/an/absolute/folder
//! overterm://settings  or  overterm://settings/<key or section>
//! overterm://review?repo=<owner>/<name>&number=<n>
//! ```
//!
//! Read as Foundation's `URLComponents` reads one, for the only text a link
//! may be: printable ASCII.

use icu_properties::CodePointMapData;
use icu_properties::props::GeneralCategory;
use overterm_git::remote::RemoteUrl;
use unicode_segmentation::UnicodeSegmentation;

/// A link's scheme.
pub const SCHEME: &str = "overterm";
/// The longest link read, in bytes.
pub const LONGEST: usize = 2048;

/// What a link asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Link {
    /// By its id (upper-case, as `UUID.uuidString`), else by its name.
    Tab {
        id: Option<String>,
        name: Option<String>,
    },
    Folder(String),
    /// A setting's key or a section's name; none for the page as it was.
    Setting(Option<String>),
    Review {
        repository: String,
        number: i64,
    },
}

/// Why a link isn't one, in words a person can read. Never quotes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    Malformed,
    Unknown,
    Parameter(String),
}

impl Problem {
    pub fn text(&self) -> String {
        match self {
            Problem::Malformed => "It isn't written as an Overterm link is.".to_owned(),
            Problem::Unknown => "Overterm has no link of that kind.".to_owned(),
            Problem::Parameter(name) => format!("Its “{name}” is missing or can't be used."),
        }
    }
}

/// Whether an address is of Overterm's scheme, whatever it asks.
pub fn is_one(address: &str) -> bool {
    address.split_once(':').is_some_and(|(scheme, _)| scheme.eq_ignore_ascii_case(SCHEME))
}

/// The parts of a link, as `URLComponents` holds them.
struct Parts<'a> {
    /// Decoded and lower-cased.
    kind: String,
    /// Still percent-encoded; "" for `/` alone.
    path: &'a str,
    query: Option<&'a str>,
}

/// A link read, or why it is none.
pub fn parse(text: &str) -> Result<Link, Problem> {
    let parts = components(text).ok_or(Problem::Malformed)?;
    match parts.kind.as_str() {
        "tab" => {
            let given = parameters(&parts, &["id", "name"])?;
            let id = match given.get("id") {
                Some(text) => Some(uuid(&text).ok_or_else(|| Problem::Parameter("id".into()))?),
                None => None,
            };
            let name = given.get("name");
            if id.is_none() && name.is_none() {
                return Err(Problem::Parameter("name".into()));
            }
            Ok(Link::Tab { id, name })
        }
        "open" => {
            let given = parameters(&parts, &["path"])?;
            let path = given.get("path").and_then(|it| folder(&it));
            path.map(Link::Folder).ok_or_else(|| Problem::Parameter("path".into()))
        }
        "settings" => {
            if parts.query.is_some() {
                return Err(Problem::Malformed);
            }
            if parts.path.is_empty() {
                return Ok(Link::Setting(None));
            }
            let key = &parts.path[1..];
            if key.len() > 80 || !key.bytes().all(|it| is_word(it) || it == b'.') {
                return Err(Problem::Parameter("setting".into()));
            }
            Ok(Link::Setting(Some(key.to_owned())))
        }
        "review" => {
            let given = parameters(&parts, &["repo", "number"])?;
            let repository = given
                .get("repo")
                .filter(|it| is_repository(it))
                .ok_or_else(|| Problem::Parameter("repo".into()))?;
            let number = given
                .get("number")
                .filter(|it| (1..=9).contains(&it.len()) && it.bytes().all(|b| b.is_ascii_digit()))
                .and_then(|it| it.parse::<i64>().ok())
                .filter(|it| *it > 0)
                .ok_or_else(|| Problem::Parameter("number".into()))?;
            Ok(Link::Review { repository, number })
        }
        _ => Err(Problem::Unknown),
    }
}

/// The text cut into its parts, where it is written as a link is: printable
/// ASCII, Overterm's scheme, a host, no user, password, port or fragment,
/// no half an escape.
fn components(text: &str) -> Option<Parts<'_>> {
    if text.len() > LONGEST
        || !text.bytes().all(|it| it > 0x20 && it < 0x7F)
        || has_half_escape(text)
    {
        return None;
    }
    let (scheme, rest) = text.split_once(':')?;
    let mut scheme_chars = scheme.chars();
    let scheme_ok = scheme_chars.next().is_some_and(|it| it.is_ascii_alphabetic())
        && scheme_chars.all(|it| it.is_ascii_alphanumeric() || "+-.".contains(it));
    if !scheme_ok || !scheme.eq_ignore_ascii_case(SCHEME) || text.contains('#') {
        return None;
    }
    let rest = rest.strip_prefix("//")?;
    let authority_end = rest.find(['/', '?']).unwrap_or(rest.len());
    let (authority, rest) = rest.split_at(authority_end);
    if authority.contains('@') {
        return None;
    }
    let host = if authority.starts_with('[') {
        // An IP literal: never one of the kinds.
        let close = authority.find(']')?;
        port_is_none(&authority[close + 1..])?;
        &authority[..=close]
    } else {
        match authority.rsplit_once(':') {
            Some((host, port)) => {
                port_is_none(&format!(":{port}"))?;
                host
            }
            None => authority,
        }
    };
    let kind = String::from_utf8(decoded(host)?).ok()?.to_lowercase();
    if kind.is_empty() {
        return None;
    }
    let (path, query) = match rest.split_once('?') {
        Some((path, query)) => (path, Some(query)),
        None => (rest, None),
    };
    Some(Parts { kind, path: if path == "/" { "" } else { path }, query })
}

/// `:` with nothing after it is no port; any port, or what isn't one, refuses.
fn port_is_none(text: &str) -> Option<()> {
    (text.is_empty() || text == ":").then_some(())
}

/// A `%` not followed by two hex digits.
fn has_half_escape(text: &str) -> bool {
    let bytes = text.as_bytes();
    bytes.iter().enumerate().any(|(at, &byte)| {
        byte == b'%'
            && !(bytes.get(at + 1).is_some_and(u8::is_ascii_hexdigit)
                && bytes.get(at + 2).is_some_and(u8::is_ascii_hexdigit))
    })
}

/// `%XX` escapes decoded into bytes.
fn decoded(text: &str) -> Option<Vec<u8>> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            let hex = text.get(at + 1..at + 3)?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    Some(out)
}

/// The query's parameters, each once, each one this kind takes, decoded and
/// safe to show.
struct Given(Vec<(String, String)>);

impl Given {
    fn get(&self, name: &str) -> Option<String> {
        self.0.iter().find(|(key, _)| key == name).map(|(_, value)| value.clone())
    }
}

fn parameters(parts: &Parts<'_>, allowed: &[&str]) -> Result<Given, Problem> {
    if !parts.path.is_empty() {
        return Err(Problem::Malformed);
    }
    let mut given: Vec<(String, String)> = Vec::new();
    let items: Vec<&str> = match parts.query {
        None | Some("") => Vec::new(),
        Some(query) => query.split('&').collect(),
    };
    for item in items {
        let (name, value) = match item.split_once('=') {
            Some((name, value)) => (name, Some(value)),
            None => (item, None),
        };
        if !allowed.contains(&name) || given.iter().any(|(key, _)| key == name) {
            return Err(Problem::Malformed);
        }
        let value = value
            .and_then(decoded)
            .and_then(|it| String::from_utf8(it).ok())
            .filter(|it| is_showable(it))
            .ok_or_else(|| Problem::Parameter(name.to_owned()))?;
        given.push((name.to_owned(), value));
    }
    Ok(Given(given))
}

/// `UUID(uuidString:)`: five groups of hex digits, 8-4-4-4-12; upper-cased.
fn uuid(text: &str) -> Option<String> {
    let groups: Vec<&str> = text.split('-').collect();
    let lengths = [8, 4, 4, 4, 12];
    let fits = groups.len() == 5
        && groups.iter().zip(lengths).all(|(group, length)| {
            group.len() == length && group.bytes().all(|it| it.is_ascii_hexdigit())
        });
    fits.then(|| text.to_ascii_uppercase())
}

/// Text a question can show as it is: no control character, nothing that
/// hides or turns what is around it (a bidirectional override, a zero-width
/// space), nor anything unassigned.
pub fn is_showable(text: &str) -> bool {
    let categories = CodePointMapData::<GeneralCategory>::new();
    !text.trim_matches(char::is_whitespace).is_empty()
        && text.chars().all(|c| {
            !matches!(
                categories.get(c),
                GeneralCategory::Control
                    | GeneralCategory::Format
                    | GeneralCategory::LineSeparator
                    | GeneralCategory::ParagraphSeparator
                    | GeneralCategory::Surrogate
                    | GeneralCategory::PrivateUse
                    | GeneralCategory::Unassigned
            )
        })
}

/// An absolute path to a local folder, spelled plainly. Those macOS mounts a
/// server at the moment one is looked at are refused.
pub fn folder(path: &str) -> Option<String> {
    let mut path = path;
    while path.graphemes(true).nth(1).is_some() && path.ends_with('/') {
        path = &path[..path.len() - 1];
    }
    if !path.starts_with('/') || path.graphemes(true).nth(1).is_none() || path.len() > 1024 {
        return None;
    }
    let parts: Vec<&str> = path[1..].split('/').collect();
    if !parts.iter().all(|it| !it.is_empty() && *it != "." && *it != "..") {
        return None;
    }
    if ["net", "network"].contains(&parts[0].to_lowercase().as_str()) {
        return None;
    }
    Some(path.to_owned())
}

/// GitHub's own rule for an owner and a repository's name.
fn is_repository(text: &str) -> bool {
    let parts: Vec<&str> = text.split('/').collect();
    if parts.len() != 2
        || !(1..=39).contains(&parts[0].len())
        || !(1..=100).contains(&parts[1].len())
    {
        return false;
    }
    let owner = parts[0].bytes().all(|it| (is_word(it) && it != b'_') || it == b'-')
        && !parts[0].starts_with('-');
    let name = parts[1].bytes().all(|it| is_word(it) || it == b'-' || it == b'.');
    owner && name && parts[1] != "." && parts[1] != ".."
}

fn is_word(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

/// What `URLComponents.queryItems` leaves as it is in a value: the query's
/// characters but `&` and `=`.
fn is_query_kept(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || b"-._~!$'()*+,;:@/?".contains(&byte)
}

/// The link to a tab: its id (upper-case) while Overterm runs, its name after.
pub fn to_tab(id: &str, name: &str) -> String {
    let mut link = format!("{SCHEME}://tab?id={}", id.to_ascii_uppercase());
    if is_showable(name) && name.len() <= 200 {
        link.push_str("&name=");
        for byte in name.bytes() {
            if is_query_kept(byte) {
                link.push(char::from(byte));
            } else {
                link.push_str(&format!("%{byte:02X}"));
            }
        }
    }
    link
}

/// The repository `gh` reads pull requests of in a checkout, from `git config
/// --get-regexp ^remote\.`: the remote gh was told is the base, else
/// `upstream`, `github`, `origin`, else the first — gh's own order.
pub fn reviewed(config: &str) -> Option<RemoteUrl> {
    let mut urls: Vec<(String, RemoteUrl)> = Vec::new();
    let mut base: Option<String> = None;
    let newline = |c: char| {
        matches!(c, '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}')
    };
    for line in config.split(newline).filter(|it| !it.is_empty()) {
        let Some((key, value)) = line.split_once(' ') else { continue };
        let Some(rest) = key.strip_prefix("remote.") else { continue };
        if key.ends_with(".url") {
            if let Some(url) = RemoteUrl::parse(value) {
                let name = rest.get(..rest.len().saturating_sub(4)).unwrap_or("").to_owned();
                if !urls.iter().any(|(known, _)| *known == name) {
                    urls.push((name, url));
                }
            }
        } else if key.ends_with(".gh-resolved") {
            if value == "base" {
                base = Some(rest.get(..rest.len().saturating_sub(12)).unwrap_or("").to_owned());
            } else {
                return RemoteUrl::parse(&format!("https://github.com/{value}"));
            }
        }
    }
    for name in base.iter().map(String::as_str).chain(["upstream", "github", "origin"]) {
        if let Some((_, url)) = urls.iter().find(|(known, _)| known == name) {
            return Some(url.clone());
        }
    }
    urls.into_iter().next().map(|(_, url)| url)
}
