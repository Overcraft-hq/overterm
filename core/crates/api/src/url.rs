//! A request's address made into a URL as Foundation makes one for the
//! Swift app (`URL(string:)`, `addingPercentEncoding`, `URLComponents`):
//! RFC 3986's parts, a character a part can't hold percent-encoded.

/// RFC 3986's unreserved characters.
fn unreserved(c: char) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, '-' | '.' | '_' | '~')
}

fn sub_delim(c: char) -> bool {
    matches!(c, '!' | '$' | '&' | '\'' | '(' | ')' | '*' | '+' | ',' | ';' | '=')
}

fn pchar(c: char) -> bool {
    unreserved(c) || sub_delim(c) || matches!(c, ':' | '@')
}

fn encode_byte(out: &mut String, byte: u8) {
    out.push_str(&format!("%{byte:02X}"));
}

/// `text` with every character `allowed` refuses percent-encoded, byte by
/// byte; a `%` that starts a percent sign followed by two hex digits kept
/// when `keep_escapes`.
fn encode(text: &str, allowed: impl Fn(char) -> bool, keep_escapes: bool) -> String {
    let mut out = String::new();
    let bytes = text.as_bytes();
    for (at, c) in text.char_indices() {
        let escape = c == '%'
            && keep_escapes
            && bytes.len() > at + 2
            && bytes[at + 1].is_ascii_hexdigit()
            && bytes[at + 2].is_ascii_hexdigit();
        if escape || ((c != '%' || !keep_escapes) && allowed(c)) {
            out.push(c);
        } else {
            let mut buffer = [0; 4];
            for byte in c.encode_utf8(&mut buffer).bytes() {
                encode_byte(&mut out, byte);
            }
        }
    }
    out
}

/// A part as `URL(string:)` takes it: as written when every character is
/// one it may hold or a `%XX` escape; else the whole part encoded, its `%`s
/// too — Foundation encodes a part with an invalid character from scratch.
fn foundation_part(text: &str, allowed: impl Fn(char) -> bool) -> String {
    let bytes = text.as_bytes();
    let valid = text.char_indices().all(|(at, c)| {
        if c == '%' {
            bytes.len() > at + 2
                && bytes[at + 1].is_ascii_hexdigit()
                && bytes[at + 2].is_ascii_hexdigit()
        } else {
            allowed(c)
        }
    });
    if valid { text.to_owned() } else { encode(text, allowed, false) }
}

/// A URL's parts, as RFC 3986 reads them.
struct Parts<'a> {
    scheme: Option<&'a str>,
    authority: Option<&'a str>,
    path: &'a str,
    query: Option<&'a str>,
    fragment: Option<&'a str>,
}

fn split(text: &str) -> Parts<'_> {
    let (rest, fragment) = match text.find('#') {
        Some(at) => (&text[..at], Some(&text[at + 1..])),
        None => (text, None),
    };
    let (rest, query) = match rest.find('?') {
        Some(at) => (&rest[..at], Some(&rest[at + 1..])),
        None => (rest, None),
    };
    let scheme_end = rest.find(':').filter(|at| {
        let scheme = &rest[..*at];
        scheme.chars().next().is_some_and(|c| c.is_ascii_alphabetic())
            && scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
            && !rest[..*at].contains('/')
    });
    let (scheme, rest) = match scheme_end {
        Some(at) => (Some(&rest[..at]), &rest[at + 1..]),
        None => (None, rest),
    };
    let (authority, path) = match rest.strip_prefix("//") {
        Some(after) => {
            let end = after.find('/').unwrap_or(after.len());
            (Some(&after[..end]), &after[end..])
        }
        None => (None, rest),
    };
    Parts { scheme, authority, path, query, fragment }
}

/// `URL(string:)`: the text with what its parts can't hold encoded, and
/// whether it has a scheme and a host; `None` where Foundation refuses it.
fn parse(text: &str) -> Option<(String, bool, bool)> {
    let parts = split(text);
    let mut out = String::new();
    let mut has_host = false;
    if let Some(scheme) = parts.scheme {
        out.push_str(scheme);
        out.push(':');
    }
    if let Some(authority) = parts.authority {
        out.push_str("//");
        let (userinfo, host_port) = match authority.rfind('@') {
            Some(at) => (Some(&authority[..at]), &authority[at + 1..]),
            None => (None, authority),
        };
        if let Some(userinfo) = userinfo {
            out.push_str(&foundation_part(userinfo, |c| unreserved(c) || sub_delim(c) || c == ':'));
            out.push('@');
        }
        let (host, port) = if host_port.starts_with('[') {
            let close = host_port.find(']')?;
            let after = &host_port[close + 1..];
            match after.strip_prefix(':') {
                Some(port) => (&host_port[..=close], Some(port)),
                None if after.is_empty() => (&host_port[..=close], None),
                None => return None,
            }
        } else {
            match host_port.rfind(':') {
                Some(at) => (&host_port[..at], Some(&host_port[at + 1..])),
                None => (host_port, None),
            }
        };
        if let Some(port) = port
            && !port.bytes().all(|b| b.is_ascii_digit())
        {
            return None;
        }
        // A host takes no character it can't hold: Foundation refuses the
        // URL rather than encode one there; an escape already made stays.
        let host_char = |c: char| unreserved(c) || sub_delim(c) || c == '%';
        if !host.starts_with('[') && !host.chars().all(host_char) {
            return None;
        }
        out.push_str(host);
        has_host = !host.is_empty();
        if let Some(port) = port {
            out.push(':');
            out.push_str(port);
        }
    }
    out.push_str(&foundation_part(parts.path, |c| pchar(c) || c == '/'));
    if let Some(query) = parts.query {
        out.push('?');
        out.push_str(&foundation_part(query, |c| pchar(c) || matches!(c, '/' | '?')));
    }
    if let Some(fragment) = parts.fragment {
        out.push('#');
        out.push_str(&foundation_part(fragment, |c| pchar(c) || matches!(c, '/' | '?')));
    }
    Some((out, parts.scheme.is_some(), has_host))
}

/// Foundation's `urlQueryAllowed`, with `%` and `#` added as the Swift app adds them.
fn query_allowed(c: char) -> bool {
    pchar(c) || matches!(c, '/' | '?' | '%' | '#')
}

/// Parsed as given when it already is a URL; else with what isn't allowed
/// in one percent-encoded (spaces, non-ASCII), as Bruno's encodeUrl does.
pub fn make(address: &str, encode_url: bool) -> Option<String> {
    if address.is_empty() {
        return None;
    }
    if let Some((url, true, true)) = parse(address) {
        return Some(url);
    }
    if !encode_url {
        return None;
    }
    parse(&encode(address, query_allowed, false)).map(|(url, _, _)| url)
}

/// `addingPercentEncoding(withAllowedCharacters: .urlQueryAllowed)`.
pub fn query_encode(text: &str) -> String {
    encode(text, |c| pchar(c) || matches!(c, '/' | '?'), false)
}

/// application/x-www-form-urlencoded, as Bruno's (qs) writes it.
pub fn form_encode(text: &str) -> String {
    encode(text, unreserved, false)
}

/// `url` with `name=value` added to its query, as `URLComponents` adds one.
pub fn with_query_item(url: &str, name: &str, value: &str) -> String {
    let allowed = |c: char| (pchar(c) || matches!(c, '/' | '?')) && !matches!(c, '&' | '=' | '+');
    let item = format!("{}={}", encode(name, allowed, false), encode(value, allowed, false));
    let (before, fragment) = match url.find('#') {
        Some(at) => (&url[..at], &url[at..]),
        None => (url, ""),
    };
    let joined = match before.find('?') {
        Some(at) if at + 1 < before.len() => format!("{before}&{item}"),
        Some(_) => format!("{before}{item}"),
        None => format!("{before}?{item}"),
    };
    joined + fragment
}

/// `URL(string:)`'s `host` and `path` (decoded), the address taken as
/// Foundation takes it — relative too; `None` where Foundation refuses it.
pub fn host_and_path(address: &str) -> Option<(Option<String>, String)> {
    let (url, _, _) = parse(address)?;
    let parts = split(&url);
    let host = parts.authority.map(|authority| {
        let host_port = authority.rsplit_once('@').map_or(authority, |(_, it)| it);
        let host = if host_port.starts_with('[') {
            host_port.split_once(']').map_or(host_port, |(it, _)| it).trim_start_matches('[')
        } else {
            host_port.rsplit_once(':').map_or(host_port, |(it, _)| it)
        };
        crate::import::percent_decode(host).unwrap_or_else(|| host.to_owned())
    });
    let path = crate::import::percent_decode(parts.path).unwrap_or_default();
    Some((host.filter(|it| !it.is_empty()), path))
}

/// `&`, `#` and (in a key) `=` escaped so a query pair reads back whole.
pub fn escape_delimiters(text: &str, in_key: bool) -> String {
    let out = text.replace('&', "%26").replace('#', "%23");
    if in_key { out.replace('=', "%3D") } else { out }
}

pub fn unescape_delimiters(text: &str) -> String {
    text.replace("%26", "&").replace("%23", "#").replace("%3D", "=")
}

/// The pairs of an address's query, as the request's `params:query` holds them.
pub fn query_pairs(address: &str) -> Vec<crate::bru::Pair> {
    let Some(question) = address.find('?') else { return Vec::new() };
    let mut query = &address[question + 1..];
    if let Some(hash) = query.find('#') {
        query = &query[..hash];
    }
    query
        .split('&')
        .filter(|it| !it.is_empty())
        .map(|part| match part.split_once('=') {
            Some((key, value)) => {
                crate::bru::Pair::new(unescape_delimiters(key), unescape_delimiters(value))
            }
            None => crate::bru::Pair::new(unescape_delimiters(part), ""),
        })
        .collect()
}

/// `:id` in `/users/:id/posts`: whole path segments only, and not a port
/// (`localhost:3000`) nor a variable's braces.
pub fn path_param_names(address: &str) -> Vec<String> {
    let mut path = address;
    if let Some(end) = path.find(['?', '#']) {
        path = &path[..end];
    }
    if let Some(scheme) = path.find("://") {
        path = &path[scheme + 3..];
    }
    let mut names: Vec<String> = Vec::new();
    for segment in path.split('/').filter(|it| !it.is_empty()).skip(1) {
        let Some(name) = segment.strip_prefix(':') else { continue };
        if name.is_empty() || names.iter().any(|it| it == name) {
            continue;
        }
        if name.chars().all(|c| c.is_alphabetic() || c.is_numeric() || c == '_' || c == '-') {
            names.push(name.to_owned());
        }
    }
    names
}

/// The address with its query replaced by `pairs` (Swift's
/// `APIRequestModel.url(_:withQuery:)`), its fragment kept.
pub fn with_query(address: &str, pairs: &[crate::bru::Pair]) -> String {
    let (base, fragment) = match address.find('#') {
        Some(at) => (&address[..at], &address[at..]),
        None => (address, ""),
    };
    let base = base.find('?').map_or(base, |at| &base[..at]);
    let query = pairs
        .iter()
        .map(|it| {
            format!("{}={}", escape_delimiters(&it.key, true), escape_delimiters(&it.value, false))
        })
        .collect::<Vec<_>>()
        .join("&");
    let question = if query.is_empty() { String::new() } else { format!("?{query}") };
    format!("{base}{question}{fragment}")
}

/// A URL's parts as `URLComponents` holds them, after `URL(string:)`'s
/// encoding: the path, query and fragment as written (encoded).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Components {
    pub scheme: Option<String>,
    pub user_info: Option<String>,
    /// As written, an IPv6 address in its brackets.
    pub host: Option<String>,
    pub port: Option<String>,
    pub path: String,
    pub query: Option<String>,
    pub fragment: Option<String>,
}

/// `URLComponents(url: URL(string: text))`; `None` where Foundation refuses the text.
pub fn components(text: &str) -> Option<Components> {
    let (url, _, _) = parse(text)?;
    let parts = split(&url);
    let mut out = Components {
        scheme: parts.scheme.map(str::to_owned),
        path: parts.path.to_owned(),
        query: parts.query.map(str::to_owned),
        fragment: parts.fragment.map(str::to_owned),
        ..Components::default()
    };
    if let Some(authority) = parts.authority {
        let (user_info, host_port) = match authority.rfind('@') {
            Some(at) => (Some(&authority[..at]), &authority[at + 1..]),
            None => (None, authority),
        };
        out.user_info = user_info.map(str::to_owned);
        let (host, port) = if host_port.starts_with('[') {
            match host_port.find(']') {
                Some(close) => (&host_port[..=close], host_port[close + 1..].strip_prefix(':')),
                None => (host_port, None),
            }
        } else {
            match host_port.rfind(':') {
                Some(at) => (&host_port[..at], Some(&host_port[at + 1..])),
                None => (host_port, None),
            }
        };
        out.host = Some(host.to_owned());
        out.port = port.map(str::to_owned);
    }
    Some(out)
}

impl Components {
    /// The path decoded, as `URLComponents.path` gives it.
    pub fn decoded_path(&self) -> String {
        crate::import::percent_decode(&self.path).unwrap_or_else(|| self.path.clone())
    }

    /// The path set from decoded text, encoded as `URLComponents.path`'s setter does.
    pub fn set_path(&mut self, path: &str) {
        self.path = encode(path, |c| pchar(c) || c == '/', false);
    }

    /// The host without an IPv6 address's brackets, as `URL.host` gives it.
    pub fn bare_host(&self) -> Option<&str> {
        self.host
            .as_deref()
            .map(|it| it.strip_prefix('[').and_then(|it| it.strip_suffix(']')).unwrap_or(it))
    }

    /// `URLComponents.string`.
    pub fn string(&self) -> String {
        let mut out = String::new();
        if let Some(scheme) = &self.scheme {
            out.push_str(scheme);
            out.push(':');
        }
        if let Some(host) = &self.host {
            out.push_str("//");
            if let Some(user_info) = &self.user_info {
                out.push_str(user_info);
                out.push('@');
            }
            out.push_str(host);
            if let Some(port) = &self.port {
                out.push(':');
                out.push_str(port);
            }
        }
        out.push_str(&self.path);
        if let Some(query) = &self.query {
            out.push('?');
            out.push_str(query);
        }
        if let Some(fragment) = &self.fragment {
            out.push('#');
            out.push_str(fragment);
        }
        out
    }

    /// `URLComponents.url`: none where a host is followed by a path that
    /// doesn't start with `/`.
    pub fn url(&self) -> Option<String> {
        if self.host.is_some() && !self.path.is_empty() && !self.path.starts_with('/') {
            return None;
        }
        Some(self.string())
    }
}

/// `URL(string:)`'s `absoluteString`: the text with what its parts can't
/// hold encoded; `None` where Foundation refuses it.
pub fn foundation(text: &str) -> Option<String> {
    parse(text).map(|(url, _, _)| url)
}
