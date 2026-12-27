//! What came back, as the response pane shows it (Swift's `APIResponse`'s
//! pure parts), an event stream read line by line (`APIEventParser`), and
//! the client's trust in certificates (`APIClient.Options`, `TrustLedger`).

use std::collections::BTreeSet;

use crate::import::parse_json_fragment;

/// What the pane shows of a body at most; Copy takes all of it.
pub const DISPLAY_LIMIT: usize = 4_000_000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    pub name: String,
    pub value: String,
}

/// The body as the pane shows it (JSON indented, else its text) and as
/// sent, each cut at [`DISPLAY_LIMIT`]; and whether it is JSON.
pub fn format(body: &[u8]) -> (String, String, bool) {
    let text = String::from_utf8_lossy(body).into_owned();
    let is_json = !body.is_empty() && parse_json_fragment(&text).is_some();
    let cut = |text: String| {
        if text.len() <= DISPLAY_LIMIT {
            return text;
        }
        let mut end = DISPLAY_LIMIT;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        format!(
            "{}\n\n… {} in all — Copy takes the whole body.",
            &text[..end],
            format_size(body.len())
        )
    };
    let shown = if is_json { indent_json(&text) } else { text.clone() };
    (cut(shown), cut(text), is_json)
}

/// Re-indents JSON text by two spaces, touching only the whitespace between
/// tokens: parsing it into a map would lose its key order.
pub fn indent_json(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + text.len() / 4);
    let mut depth: usize = 0;
    let mut in_string = false;
    let mut escaped = false;
    let mut pending_newline = false;
    let newline = |out: &mut String, depth: usize| {
        out.push('\n');
        out.push_str(&"  ".repeat(depth));
    };
    for c in text.chars() {
        if in_string {
            out.push(c);
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == '"' {
                in_string = false;
            }
            continue;
        }
        if c.is_whitespace() {
            continue;
        }
        if pending_newline {
            pending_newline = false;
            if c == '}' || c == ']' {
                // An empty object or array stays {} or [].
                depth = depth.saturating_sub(1);
                out.push(c);
                continue;
            }
            newline(&mut out, depth);
        }
        match c {
            '{' | '[' => {
                out.push(c);
                depth += 1;
                pending_newline = true;
            }
            '}' | ']' => {
                depth = depth.saturating_sub(1);
                newline(&mut out, depth);
                out.push(c);
            }
            ',' => {
                out.push(c);
                newline(&mut out, depth);
            }
            ':' => out.push_str(": "),
            '"' => {
                in_string = true;
                out.push(c);
            }
            other => out.push(other),
        }
    }
    out
}

/// The reason phrase, as RFC 9110 words it.
pub fn reason(status: u16) -> Option<&'static str> {
    Some(match status {
        100 => "Continue",
        101 => "Switching Protocols",
        200 => "OK",
        201 => "Created",
        202 => "Accepted",
        203 => "Non-Authoritative Information",
        204 => "No Content",
        205 => "Reset Content",
        206 => "Partial Content",
        300 => "Multiple Choices",
        301 => "Moved Permanently",
        302 => "Found",
        303 => "See Other",
        304 => "Not Modified",
        307 => "Temporary Redirect",
        308 => "Permanent Redirect",
        400 => "Bad Request",
        401 => "Unauthorized",
        402 => "Payment Required",
        403 => "Forbidden",
        404 => "Not Found",
        405 => "Method Not Allowed",
        406 => "Not Acceptable",
        408 => "Request Timeout",
        409 => "Conflict",
        410 => "Gone",
        411 => "Length Required",
        412 => "Precondition Failed",
        413 => "Content Too Large",
        414 => "URI Too Long",
        415 => "Unsupported Media Type",
        416 => "Range Not Satisfiable",
        418 => "I'm a teapot",
        422 => "Unprocessable Content",
        423 => "Locked",
        425 => "Too Early",
        426 => "Upgrade Required",
        428 => "Precondition Required",
        429 => "Too Many Requests",
        431 => "Request Header Fields Too Large",
        451 => "Unavailable For Legal Reasons",
        500 => "Internal Server Error",
        501 => "Not Implemented",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        504 => "Gateway Timeout",
        505 => "HTTP Version Not Supported",
        _ => return None,
    })
}

/// The status as the pane says it: RFC 9110's phrase, else its class.
pub fn status_text(status: u16) -> &'static str {
    reason(status).unwrap_or(match status / 100 {
        1 => "Informational",
        2 => "Success",
        3 => "Redirected",
        4 => "Client Error",
        5 => "Server Error",
        _ => "Unknown",
    })
}

/// A header's value by its name, whatever its case: the first.
pub fn header<'h>(headers: &'h [Header], name: &str) -> Option<&'h str> {
    let name = name.to_lowercase();
    headers.iter().find(|it| it.name.to_lowercase() == name).map(|it| it.value.as_str())
}

/// `2.35 s`, `120 ms`.
pub fn format_duration(milliseconds: f64) -> String {
    if milliseconds >= 1000.0 {
        format!("{:.2} s", milliseconds / 1000.0)
    } else {
        format!("{} ms", round_half_even(milliseconds))
    }
}

/// `printf`'s `%.0f`: a half to the even neighbour.
fn round_half_even(value: f64) -> i64 {
    let floor = value.floor();
    let fraction = value - floor;
    let floor = floor as i64;
    if fraction > 0.5 || (fraction == 0.5 && floor % 2 != 0) { floor + 1 } else { floor }
}

/// A size as files are counted (1000 to a kilobyte), in English.
pub fn format_size(bytes: usize) -> String {
    if bytes == 0 {
        return "Zero KB".into();
    }
    if bytes < 1000 {
        return if bytes == 1 { "1 byte".into() } else { format!("{bytes} bytes") };
    }
    let units = ["KB", "MB", "GB", "TB", "PB"];
    let mut value = bytes as f64 / 1000.0;
    let mut unit = 0;
    while value >= 1000.0 && unit + 1 < units.len() {
        value /= 1000.0;
        unit += 1;
    }
    let text = if unit == 0 { format!("{}", value.round()) } else { format!("{:.1}", value) };
    format!("{} {}", text.trim_end_matches(".0"), units[unit])
}

// MARK: Event streams

/// One event of a `text/event-stream` response: its `event:` name, its
/// `data:` lines joined by newlines, its `id:`, and when it came, in
/// milliseconds after the request left.
#[derive(Clone, Debug, PartialEq)]
pub struct StreamEvent {
    /// Its place in the stream, from 0.
    pub id: usize,
    pub name: Option<String>,
    pub data: String,
    pub event_id: Option<String>,
    pub at: f64,
}

/// Reads an event stream line by line, as the HTML standard's parser does:
/// `field: value` (one space after the colon taken off), `:` a comment, a
/// `data` field per line joined by newlines, an empty line ending the event
/// — one with no data is no event.
#[derive(Clone, Debug, Default)]
pub struct EventParser {
    name: Option<String>,
    data: Vec<String>,
    event_id: Option<String>,
    count: usize,
}

impl EventParser {
    /// Takes one line (its line end off); the event it ends, if it ends one.
    pub fn feed(&mut self, line: &str, at: f64) -> Option<StreamEvent> {
        if line.is_empty() {
            return self.dispatch(at);
        }
        if line.starts_with(':') {
            return None;
        }
        let (field, value) = match line.split_once(':') {
            Some((field, value)) => (field, value.strip_prefix(' ').unwrap_or(value)),
            None => (line, ""),
        };
        match field {
            "event" => self.name = Some(value.to_owned()),
            "data" => self.data.push(value.to_owned()),
            "id" => self.event_id = Some(value.to_owned()),
            _ => {}
        }
        None
    }

    /// What is left when the stream ends without its last empty line.
    pub fn finish(&mut self, at: f64) -> Option<StreamEvent> {
        self.dispatch(at)
    }

    fn dispatch(&mut self, at: f64) -> Option<StreamEvent> {
        let name = self.name.take();
        let data = std::mem::take(&mut self.data);
        if data.is_empty() {
            return None;
        }
        let event = StreamEvent {
            id: self.count,
            name: name.filter(|it| !it.is_empty()),
            data: data.join("\n"),
            event_id: self.event_id.clone(),
            at,
        };
        self.count += 1;
        Some(event)
    }

    /// Every event of a whole body, each timed 0.
    pub fn events(text: &str) -> Vec<StreamEvent> {
        let mut parser = EventParser::default();
        let mut events: Vec<StreamEvent> =
            lines(text).iter().filter_map(|line| parser.feed(line, 0.0)).collect();
        events.extend(parser.finish(0.0));
        events
    }
}

/// A body's lines as the standard ends them: CRLF, LF or CR.
pub fn lines(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut line = String::new();
    let mut after_cr = false;
    for c in text.chars() {
        if after_cr {
            after_cr = false;
            if c == '\n' {
                continue;
            }
        }
        match c {
            '\r' => {
                lines.push(std::mem::take(&mut line));
                after_cr = true;
            }
            '\n' => lines.push(std::mem::take(&mut line)),
            other => line.push(other),
        }
    }
    lines.push(line);
    lines
}

/// Whether a response's type is an event stream.
pub fn is_event_stream(content_type: &str) -> bool {
    content_type.to_lowercase().contains("text/event-stream")
}

// MARK: Trust

/// How requests are sent: their timeout, redirects, certificates.
#[derive(Clone, Debug, PartialEq)]
pub struct Options {
    pub timeout: f64,
    pub follow_redirects: bool,
    pub verify_tls: bool,
    /// Hosts whose certificates aren't checked though `verify_tls` is on,
    /// lower case.
    pub unverified_hosts: BTreeSet<String>,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            timeout: 30.0,
            follow_redirects: true,
            verify_tls: true,
            unverified_hosts: BTreeSet::new(),
        }
    }
}

impl Options {
    /// Whether `host`'s certificate is taken as it is.
    pub fn trusts(&self, host: &str) -> bool {
        !self.verify_tls || self.unverified_hosts.contains(&host.to_lowercase())
    }
}

/// What the requests before trusted, to tell when trust was taken back.
#[derive(Clone, Debug)]
pub struct TrustLedger {
    verify_tls: bool,
    hosts: BTreeSet<String>,
}

impl Default for TrustLedger {
    fn default() -> Self {
        TrustLedger { verify_tls: true, hosts: BTreeSet::new() }
    }
}

impl TrustLedger {
    /// Records `options`' trust; whether something trusted before — a host,
    /// or every host while certificates went unchecked — no longer is.
    pub fn revokes(&mut self, options: &Options) -> bool {
        let revoked = options.verify_tls
            && (!self.verify_tls || !self.hosts.is_subset(&options.unverified_hosts));
        self.verify_tls = options.verify_tls;
        self.hosts = options.unverified_hosts.clone();
        revoked
    }
}
