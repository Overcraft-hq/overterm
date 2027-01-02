//! An address read as Foundation reads it for the Swift app (`URL(string:)`
//! and its `scheme`, `host`, `port`, `path`…): RFC 3986's parts, a character
//! a part can't hold percent-encoded, a host that holds one refused. Every
//! browser rule stands on this reading (`Tests/Answers/browser/url.jsonl`).
//! `overterm-api` reads a request's address the same way, for its own needs.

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

/// `text` with every character `allowed` refuses percent-encoded, byte by byte.
pub(crate) fn encode(text: &str, allowed: impl Fn(char) -> bool) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if allowed(c) {
            out.push(c);
        } else {
            let mut buffer = [0; 4];
            for byte in c.encode_utf8(&mut buffer).bytes() {
                out.push_str(&format!("%{byte:02X}"));
            }
        }
    }
    out
}

/// Whether `%` at `at` starts an escape: two hex digits after it.
fn escape_at(bytes: &[u8], at: usize) -> bool {
    bytes.len() > at + 2 && bytes[at + 1].is_ascii_hexdigit() && bytes[at + 2].is_ascii_hexdigit()
}

/// A part as `URL(string:)` takes it: as written when every character is one
/// it may hold or an escape; else the whole part encoded, its `%`s too.
fn foundation_part(text: &str, allowed: impl Fn(char) -> bool + Copy) -> String {
    let bytes = text.as_bytes();
    let valid =
        text.char_indices().all(|(at, c)| if c == '%' { escape_at(bytes, at) } else { allowed(c) });
    if valid { text.to_owned() } else { encode(text, allowed) }
}

/// `%XX` escapes decoded; none when one isn't, or the bytes aren't UTF-8.
pub(crate) fn percent_decode(text: &str) -> Option<String> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut at = 0;
    while at < bytes.len() {
        if bytes[at] == b'%' {
            let hex = std::str::from_utf8(bytes.get(at + 1..at + 3)?).ok()?;
            out.push(u8::from_str_radix(hex, 16).ok()?);
            at += 3;
        } else {
            out.push(bytes[at]);
            at += 1;
        }
    }
    String::from_utf8(out).ok()
}

/// A host in its own letters as IDNA writes it in ASCII: each label with a
/// letter outside ASCII lowercased and Punycode-encoded (RFC 3492), the
/// rest as written. Not all of UTS 46: what a typed name needs.
fn ascii_host(host: &str) -> Option<String> {
    let labels: Option<Vec<String>> = host
        .split('.')
        .map(|label| {
            if label.is_ascii() {
                Some(label.to_owned())
            } else {
                punycode(&label.to_lowercase()).map(|it| format!("xn--{it}"))
            }
        })
        .collect();
    labels.map(|it| it.join("."))
}

/// `label` Punycode-encoded (RFC 3492), without its `xn--`.
pub(crate) fn punycode(label: &str) -> Option<String> {
    const BASE: u32 = 36;
    const T_MIN: u32 = 1;
    const T_MAX: u32 = 26;
    const SKEW: u32 = 38;
    const DAMP: u32 = 700;
    let adapt = |delta: u32, points: u32, first: bool| -> u32 {
        let mut delta = if first { delta / DAMP } else { delta / 2 };
        delta += delta / points;
        let mut k = 0;
        while delta > ((BASE - T_MIN) * T_MAX) / 2 {
            delta /= BASE - T_MIN;
            k += BASE;
        }
        k + (BASE - T_MIN + 1) * delta / (delta + SKEW)
    };
    let digit = |d: u32| -> char {
        char::from_u32(if d < 26 { 'a' as u32 + d } else { '0' as u32 + d - 26 }).unwrap_or('a')
    };
    let input: Vec<u32> = label.chars().map(|c| c as u32).collect();
    let mut output: String = label.chars().filter(char::is_ascii).collect();
    let basic = output.chars().count() as u32;
    let mut handled = basic;
    if basic > 0 {
        output.push('-');
    }
    let (mut n, mut delta, mut bias) = (128_u32, 0_u32, 72_u32);
    while (handled as usize) < input.len() {
        let m = input.iter().copied().filter(|c| *c >= n).min()?;
        delta = delta.checked_add((m - n).checked_mul(handled + 1)?)?;
        n = m;
        for c in &input {
            if *c < n {
                delta = delta.checked_add(1)?;
            }
            if *c == n {
                let mut q = delta;
                let mut k = BASE;
                loop {
                    let t = if k <= bias {
                        T_MIN
                    } else if k >= bias + T_MAX {
                        T_MAX
                    } else {
                        k - bias
                    };
                    if q < t {
                        break;
                    }
                    output.push(digit(t + (q - t) % (BASE - t)));
                    q = (q - t) / (BASE - t);
                    k += BASE;
                }
                output.push(digit(q));
                bias = adapt(delta, handled + 1, handled == basic);
                delta = 0;
                handled += 1;
            }
        }
        delta += 1;
        n += 1;
    }
    Some(output)
}

/// An address Foundation took: its text as `absoluteString` says it, and
/// its parts as written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Url {
    text: String,
    scheme: Option<String>,
    user_info: Option<String>,
    /// As written, an IPv6 address in its brackets; none without `//`.
    host: Option<String>,
    port: Option<String>,
    path: String,
    query: Option<String>,
    fragment: Option<String>,
}

impl Url {
    /// `URL(string:)`: none where Foundation refuses the text.
    pub fn parse(text: &str) -> Option<Url> {
        if text.is_empty() {
            return None;
        }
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
        let mut url = Url {
            text: String::new(),
            scheme: scheme.map(str::to_owned),
            user_info: None,
            host: None,
            port: None,
            path: foundation_part(path, |c| pchar(c) || c == '/'),
            query: query.map(|it| foundation_part(it, |c| pchar(c) || matches!(c, '/' | '?'))),
            fragment: fragment
                .map(|it| foundation_part(it, |c| pchar(c) || matches!(c, '/' | '?'))),
        };
        if scheme.is_none() && authority.is_none() {
            // A relative path's first segment holds no colon (RFC 3986's path-noscheme).
            let first = path.split('/').next().unwrap_or("");
            if first.contains(':') {
                return None;
            }
        }
        if let Some(authority) = authority {
            let (user_info, host_port) = match authority.rfind('@') {
                Some(at) => (Some(&authority[..at]), &authority[at + 1..]),
                None => (None, authority),
            };
            url.user_info = user_info
                .map(|it| foundation_part(it, |c| unreserved(c) || sub_delim(c) || c == ':'));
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
            // A host takes no character it can't hold: Foundation refuses
            // the URL rather than encode one there.
            let host_char = |c: char| unreserved(c) || sub_delim(c) || c == '%';
            let host = if host.starts_with('[') || host.chars().all(host_char) {
                host.to_owned()
            } else if host.chars().all(|c| host_char(c) || (!c.is_ascii() && c.is_alphanumeric())) {
                // A name in its own letters goes as IDNA's ASCII: each label
                // lowercased and Punycode-encoded (`xn--caf-dma` for `café`).
                ascii_host(host)?
            } else {
                return None;
            };
            url.host = Some(host);
            url.port = port.map(str::to_owned);
        }
        url.text = url.written();
        Some(url)
    }

    /// The parts written back as one text.
    fn written(&self) -> String {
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

    /// `absoluteString`.
    pub fn as_str(&self) -> &str {
        &self.text
    }

    /// `scheme`, as written.
    pub fn scheme(&self) -> Option<&str> {
        self.scheme.as_deref()
    }

    /// `scheme`, lowercased: what every rule compares.
    pub fn scheme_lowercased(&self) -> Option<String> {
        self.scheme.as_deref().map(str::to_ascii_lowercase)
    }

    /// `host`: decoded, an IPv6 address without its brackets; none for an
    /// empty one or none at all.
    pub fn host(&self) -> Option<String> {
        let host = self.host.as_deref().filter(|it| !it.is_empty())?;
        let bare = host.strip_prefix('[').and_then(|it| it.strip_suffix(']')).unwrap_or(host);
        Some(percent_decode(bare).unwrap_or_else(|| bare.to_owned()))
    }

    /// `percentEncodedHost`: as written, an IPv6 address in its brackets;
    /// none without `//`.
    pub fn encoded_host(&self) -> Option<&str> {
        self.host.as_deref()
    }

    /// The same address with `port` in place of its own, as `URLComponents`
    /// writes it once its `port` is set.
    pub fn with_port(&self, port: i64) -> Url {
        let mut url = Url { port: Some(port.to_string()), ..self.clone() };
        url.text = url.written();
        url
    }

    /// `port`: none when not written, or empty.
    pub fn port(&self) -> Option<i64> {
        self.port.as_deref().and_then(|it| it.parse().ok())
    }

    /// The user name and password as written, with no `@`.
    pub fn user_info(&self) -> Option<&str> {
        self.user_info.as_deref()
    }

    /// `path`, decoded.
    pub fn path(&self) -> String {
        percent_decode(&self.path).unwrap_or_else(|| self.path.clone())
    }

    /// The path as written, encoded.
    pub fn encoded_path(&self) -> &str {
        &self.path
    }

    /// `query`, as written.
    pub fn query(&self) -> Option<&str> {
        self.query.as_deref()
    }

    /// `fragment`, as written.
    pub fn fragment(&self) -> Option<&str> {
        self.fragment.as_deref()
    }

    /// `isFileURL`.
    pub fn is_file(&self) -> bool {
        self.scheme.as_deref().is_some_and(|it| it.eq_ignore_ascii_case("file"))
    }

    /// `lastPathComponent`: the path's last name, `/` for the root — found
    /// in the encoded path, then decoded, so `c%2Fd` is one name.
    pub fn last_path_component(&self) -> String {
        if self.path == "/" {
            return self.path.clone();
        }
        let last = self.path.trim_end_matches('/').rsplit('/').next().unwrap_or("");
        percent_decode(last).unwrap_or_else(|| last.to_owned())
    }

    /// The address with no user or password, as `URLComponents` writes it
    /// once those are taken out.
    pub fn without_credentials(&self) -> String {
        Url { user_info: None, ..self.clone() }.written()
    }

    /// The address with no user, password, query or fragment, as
    /// `URLComponents` writes it once those are taken out.
    pub fn without_credentials_query_fragment(&self) -> String {
        Url { user_info: None, query: None, fragment: None, ..self.clone() }.written()
    }
}
