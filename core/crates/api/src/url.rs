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
            out.push_str(&encode(userinfo, |c| unreserved(c) || sub_delim(c) || c == ':', true));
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
    out.push_str(&encode(parts.path, |c| pchar(c) || c == '/', true));
    if let Some(query) = parts.query {
        out.push('?');
        out.push_str(&encode(query, |c| pchar(c) || matches!(c, '/' | '?'), true));
    }
    if let Some(fragment) = parts.fragment {
        out.push('#');
        out.push_str(&encode(fragment, |c| pchar(c) || matches!(c, '/' | '?'), true));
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
