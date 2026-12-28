//! A page's network log and console, and what an agent reads of them
//! (Swift's `BrowserNetworkLog`, `BrowserNetworkFilter`, `BrowserNetworkText`
//! and the console of `BrowserSession`): the requests its page made, as the
//! engine reported them — memory only, capped, dropped with the page — and
//! every credential-shaped thing masked where an agent reads it. Pure.

use overterm_masking::names::{is_secret, mask, mask_url};
use overterm_masking::scrub;
use overterm_masking::tokens::mask_tokens;

use crate::agent_data::iso8601;
use crate::url::percent_decode;

/// Requests kept a page.
pub const LIMIT: usize = 1_000;
/// A request body kept for the detail, at most.
pub const BODY_LIMIT: usize = 64 * 1024;
/// Every body of the log together, at most: older ones let go first.
pub const BODY_BUDGET: usize = 2 * 1024 * 1024;
/// Console lines kept a page.
pub const CONSOLE_LIMIT: usize = 500;

pub const UNAVAILABLE: &str = "Network log unavailable on this macOS: WebKit's resource-load delegate isn't there. The Web Inspector's Network tab shows the page's requests.";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Header {
    pub name: String,
    pub value: String,
}

impl Header {
    pub fn new(name: &str, value: &str) -> Header {
        Header { name: name.to_owned(), value: value.to_owned() }
    }
}

/// What a request was for, as WebKit's resource type says it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Manifest,
    Beacon,
    CspReport,
    Document,
    Image,
    Fetch,
    Font,
    Media,
    Object,
    Ping,
    Script,
    Stylesheet,
    Xhr,
    Xslt,
    Other,
}

const KINDS: [Kind; 14] = [
    Kind::Manifest,
    Kind::Beacon,
    Kind::CspReport,
    Kind::Document,
    Kind::Image,
    Kind::Fetch,
    Kind::Font,
    Kind::Media,
    Kind::Object,
    Kind::Ping,
    Kind::Script,
    Kind::Stylesheet,
    Kind::Xhr,
    Kind::Xslt,
];

impl Kind {
    /// WebKit's raw `resourceType`.
    pub fn from_raw(raw: i64) -> Kind {
        usize::try_from(raw).ok().and_then(|it| KINDS.get(it).copied()).unwrap_or(Kind::Other)
    }

    pub fn name(self) -> &'static str {
        match self {
            Kind::Manifest => "manifest",
            Kind::Beacon => "beacon",
            Kind::CspReport => "csp-report",
            Kind::Document => "document",
            Kind::Image => "image",
            Kind::Fetch => "fetch",
            Kind::Font => "font",
            Kind::Media => "media",
            Kind::Object => "object",
            Kind::Ping => "ping",
            Kind::Script => "script",
            Kind::Stylesheet => "stylesheet",
            Kind::Xhr => "xhr",
            Kind::Xslt => "xslt",
            Kind::Other => "other",
        }
    }

    pub fn from_name(name: &str) -> Kind {
        KINDS.into_iter().find(|it| it.name() == name).unwrap_or(Kind::Other)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Request {
    /// Its place in this log, in the order the page sent them.
    pub id: usize,
    /// The engine's id for the load; a redirect's next request keeps it.
    pub load_id: u64,
    pub url: String,
    pub method: String,
    pub kind: Kind,
    pub main_frame: bool,
    pub request_headers: Vec<Header>,
    /// The body, up to [`BODY_LIMIT`]: the person's, never an agent's.
    pub body: Option<Vec<u8>>,
    /// The body's whole size: 0 without one, -1 sent as a stream.
    pub body_size: i64,
    pub status: Option<i64>,
    pub response_headers: Vec<Header>,
    pub mime_type: Option<String>,
    pub error: Option<String>,
    pub from_cache: bool,
    /// Seconds since 1970.
    pub started: f64,
    pub responded: Option<f64>,
    pub finished: Option<f64>,
    pub redirected_to: Option<String>,
}

impl Request {
    pub fn is_finished(&self) -> bool {
        self.finished.is_some()
    }

    /// What the strip counts: a load that failed, or a 4xx or 5xx.
    pub fn is_failed(&self) -> bool {
        self.error.is_some() || self.status.unwrap_or(0) >= 400
    }

    pub fn duration(&self) -> Option<f64> {
        self.finished.map(|it| it - self.started)
    }

    pub fn request_header(&self, name: &str) -> Option<&str> {
        let found = self.request_headers.iter().find(|it| it.name.eq_ignore_ascii_case(name));
        found.map(|it| it.value.as_str())
    }
}

/// What the engine reports, as values.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    Sent {
        load_id: u64,
        url: String,
        method: String,
        kind: Kind,
        main_frame: bool,
        headers: Vec<Header>,
        body: Option<Vec<u8>>,
        body_size: i64,
        from_cache: bool,
        at: f64,
    },
    Redirected {
        load_id: u64,
        status: i64,
        headers: Vec<Header>,
        to: String,
        method: String,
        new_headers: Vec<Header>,
        at: f64,
    },
    Responded {
        load_id: u64,
        status: Option<i64>,
        headers: Vec<Header>,
        mime_type: Option<String>,
        from_cache: bool,
        at: f64,
    },
    Completed {
        load_id: u64,
        error: Option<String>,
        status: Option<i64>,
        headers: Vec<Header>,
        mime_type: Option<String>,
        at: f64,
    },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct NetworkLog {
    requests: Vec<Request>,
    dropped: usize,
    next_id: usize,
    body_bytes: usize,
}

struct Sending {
    load_id: u64,
    url: String,
    method: String,
    kind: Kind,
    main_frame: bool,
    headers: Vec<Header>,
    body: Option<Vec<u8>>,
    body_size: i64,
    from_cache: bool,
    at: f64,
}

impl NetworkLog {
    pub fn requests(&self) -> &[Request] {
        &self.requests
    }

    /// How many the cap let go since the page's log began.
    pub fn dropped(&self) -> usize {
        self.dropped
    }

    pub fn failed_count(&self) -> usize {
        self.requests.iter().filter(|it| it.is_failed()).count()
    }

    pub fn in_flight(&self) -> usize {
        self.requests.iter().filter(|it| !it.is_finished()).count()
    }

    pub fn clear(&mut self) {
        self.requests.clear();
        self.dropped = 0;
        self.body_bytes = 0;
    }

    /// `event` into the log. A main-frame document starts a new page's log
    /// unless `preserve`.
    pub fn apply(&mut self, event: Event, preserve: bool) {
        match event {
            Event::Sent {
                load_id,
                url,
                method,
                kind,
                main_frame,
                headers,
                body,
                body_size,
                from_cache,
                at,
            } => {
                if kind == Kind::Document && main_frame && !preserve {
                    self.clear();
                }
                self.append(Sending {
                    load_id,
                    url,
                    method,
                    kind,
                    main_frame,
                    headers,
                    body,
                    body_size,
                    from_cache,
                    at,
                });
            }
            Event::Redirected { load_id, status, headers, to, method, new_headers, at } => {
                let Some(index) = self.open_index(load_id) else { return };
                let first = &mut self.requests[index];
                first.status = Some(status);
                first.response_headers = headers;
                first.responded = first.responded.or(Some(at));
                first.finished = Some(at);
                first.redirected_to = Some(to.clone());
                // A 307/308 sends the body again; any other redirect drops it.
                let keeps = status == 307 || status == 308;
                let (kind, main_frame) = (first.kind, first.main_frame);
                let body = if keeps { first.body.clone() } else { None };
                let body_size = if keeps { first.body_size } else { 0 };
                self.append(Sending {
                    load_id,
                    url: to,
                    method,
                    kind,
                    main_frame,
                    headers: new_headers,
                    body,
                    body_size,
                    from_cache: false,
                    at,
                });
            }
            Event::Responded { load_id, status, headers, mime_type, from_cache, at } => {
                let Some(index) = self.open_index(load_id) else { return };
                let request = &mut self.requests[index];
                request.status = status;
                request.response_headers = headers;
                request.mime_type = mime_type;
                request.from_cache = request.from_cache || from_cache;
                request.responded = Some(at);
            }
            Event::Completed { load_id, error, status, headers, mime_type, at } => {
                let Some(index) = self.open_index(load_id) else { return };
                let request = &mut self.requests[index];
                if status.is_some() && request.status.is_none() {
                    request.status = status;
                }
                if !headers.is_empty() && request.response_headers.is_empty() {
                    request.response_headers = headers;
                }
                if request.mime_type.is_none() {
                    request.mime_type = mime_type;
                }
                request.error = error;
                request.finished = Some(at);
            }
        }
    }

    /// The load's request still going: its newest row not yet finished.
    fn open_index(&self, load_id: u64) -> Option<usize> {
        self.requests.iter().rposition(|it| it.load_id == load_id && it.finished.is_none())
    }

    fn append(&mut self, it: Sending) {
        self.next_id += 1;
        let kept = it.body.map(|body| body.into_iter().take(BODY_LIMIT).collect::<Vec<u8>>());
        self.body_bytes += kept.as_ref().map_or(0, Vec::len);
        self.requests.push(Request {
            id: self.next_id,
            load_id: it.load_id,
            url: it.url,
            method: it.method.to_uppercase(),
            kind: it.kind,
            main_frame: it.main_frame,
            request_headers: it.headers,
            body: kept,
            body_size: it.body_size,
            status: None,
            response_headers: Vec::new(),
            mime_type: None,
            error: None,
            from_cache: it.from_cache,
            started: it.at,
            responded: None,
            finished: None,
            redirected_to: None,
        });
        // Older bodies first, past the budget: the rows stay.
        let mut index = 0;
        while self.body_bytes > BODY_BUDGET && index + 1 < self.requests.len() {
            if let Some(gone) = self.requests[index].body.take() {
                self.body_bytes -= gone.len();
            }
            index += 1;
        }
        while self.requests.len() > LIMIT {
            self.evict_one();
        }
    }

    /// Past the cap, the oldest request that finished well goes first;
    /// failed ones outlive them, then the oldest of all.
    fn evict_one(&mut self) {
        let index = self
            .requests
            .iter()
            .position(|it| it.is_finished() && !it.is_failed())
            .or_else(|| self.requests.iter().position(Request::is_finished))
            .unwrap_or(0);
        let gone = self.requests.remove(index);
        self.body_bytes -= gone.body.map_or(0, |it| it.len());
        self.dropped += 1;
    }
}

/// What the Network tab shows: the requests whose address, method, status or
/// type says the text typed (case aside), only the failed ones when asked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Filter {
    pub text: String,
    pub failed_only: bool,
}

impl Filter {
    pub fn passes(&self, request: &Request) -> bool {
        if self.failed_only && !request.is_failed() {
            return false;
        }
        let needle = self.text.trim_matches(' ').to_lowercase();
        if needle.is_empty() {
            return true;
        }
        let status = request.status.map(|it| it.to_string()).unwrap_or_default();
        let said = [
            request.url.as_str(),
            request.method.as_str(),
            status.as_str(),
            request.kind.name(),
            request.error.as_deref().unwrap_or_default(),
        ];
        said.iter().any(|it| it.to_lowercase().contains(&needle))
    }

    pub fn shown<'a>(&self, log: &'a NetworkLog) -> Vec<&'a Request> {
        log.requests.iter().filter(|it| self.passes(it)).collect()
    }
}

// The log as text.

const CREDENTIAL_HEADERS: [&str; 6] =
    ["authorization", "proxy-authorization", "cookie", "set-cookie", "cookie2", "set-cookie2"];

/// Whether a header's value is masked whole.
pub fn is_credential_header(name: &str) -> bool {
    CREDENTIAL_HEADERS.contains(&name.to_lowercase().as_str()) || is_secret(name)
}

pub fn masked_value(value: &str) -> String {
    scrub(&mask_tokens(value).0).into_owned()
}

pub fn masked(header: &Header) -> Header {
    let value = if is_credential_header(&header.name) {
        mask(&header.value)
    } else {
        masked_value(&header.value)
    };
    Header { name: header.name.clone(), value }
}

/// An address with what looks secret in it masked.
pub fn masked_url(text: &str) -> String {
    let mut rest = mask_url(text);
    let mut fragment = None;
    if let Some(at) = rest.find('#') {
        fragment = Some(rest[at + 1..].to_owned());
        rest.truncate(at);
    }
    let mut query = None;
    if let Some(at) = rest.find('?') {
        query = Some(rest[at + 1..].to_owned());
        rest.truncate(at);
    }
    let mut out = masked_value(&rest);
    if let Some(query) = query {
        out.push('?');
        out.push_str(&masked_parameters(&query));
    }
    if let Some(fragment) = fragment {
        out.push('#');
        out.push_str(&masked_parameters(&fragment));
    }
    out
}

/// `a=1&token=xyz`: a value whose name says secret masked whole, the rest
/// through the token shapes.
pub fn masked_parameters(text: &str) -> String {
    let pairs = text.split('&').map(|pair| {
        let Some(equals) = pair.find('=') else { return masked_value(pair) };
        let (name, value) = (&pair[..equals], &pair[equals + 1..]);
        let decoded = percent_decode(name).unwrap_or_else(|| name.to_owned());
        let value = if is_secret(&decoded) { mask(value) } else { masked_value(value) };
        format!("{name}={value}")
    });
    pairs.collect::<Vec<_>>().join("&")
}

/// `text` in single quotes for a shell.
pub fn quoted(text: &str) -> String {
    format!("'{}'", text.replace('\'', "'\\''"))
}

/// The request as a `curl` command, masked unless `with_credentials`.
pub fn curl(request: &Request, with_credentials: bool) -> String {
    let url = if with_credentials { request.url.clone() } else { masked_url(&request.url) };
    let mut lines = vec![format!("curl {}", quoted(&url))];
    let has_body = request.body_size != 0;
    if request.method != "GET" || has_body {
        lines.push(format!("-X {}", quoted(&request.method)));
    }
    for header in &request.request_headers {
        if header.name.eq_ignore_ascii_case("Content-Length") {
            continue;
        }
        let shown = if with_credentials { header.clone() } else { masked(header) };
        lines.push(format!("-H {}", quoted(&format!("{}: {}", shown.name, shown.value))));
    }
    let mut notes = Vec::new();
    if request.body_size < 0 {
        notes.push("# The body was sent as a stream WebKit doesn't show: left out.".to_owned());
    } else if has_body {
        let size = request.body_size;
        match &request.body {
            Some(body) if body.len() as i64 == size && std::str::from_utf8(body).is_ok() => {
                let text = std::str::from_utf8(body).unwrap_or_default();
                let text = if with_credentials { text.to_owned() } else { masked_value(text) };
                lines.push(format!("--data-raw {}", quoted(&text)));
            }
            None => notes.push(format!("# The body ({size} bytes) is no longer kept: left out.")),
            Some(body) if (body.len() as i64) < size => notes.push(format!(
                "# The body ({size} bytes) was longer than the log keeps: left out."
            )),
            Some(_) => notes.push(format!("# The body ({size} bytes) isn't text: left out.")),
        }
    }
    notes.push(lines.join(" \\\n  "));
    notes.join("\n")
}

/// How long it took, as a person reads it.
pub fn duration(request: &Request) -> String {
    match request.duration() {
        None => "pending".to_owned(),
        Some(seconds) if seconds < 1.0 => format!("{} ms", (seconds * 1000.0).round() as i64),
        Some(seconds) => format!("{seconds:.2} s"),
    }
}

/// A row's status: the code, the error, or still going.
pub fn status(request: &Request) -> String {
    if request.error.is_some() {
        return request.status.map_or("failed".to_owned(), |it| format!("{it} failed"));
    }
    match request.status {
        Some(status) => status.to_string(),
        None if request.is_finished() => "—".to_owned(),
        None => "pending".to_owned(),
    }
}

fn line(request: &Request, shown: &dyn Fn(&str) -> String) -> String {
    let mut line = format!(
        "#{} {} {} {} {} {}",
        request.id,
        request.method,
        status(request),
        request.kind.name(),
        duration(request),
        masked_url(&shown(&request.url))
    );
    if let Some(error) = &request.error {
        line.push_str(&format!(" — {}", masked_value(error)));
    }
    if request.from_cache {
        line.push_str(" (cache)");
    }
    if let Some(to) = &request.redirected_to {
        line.push_str(&format!(" → {}", masked_url(&shown(to))));
    }
    line
}

/// `browser_network`'s list: the failed first, then the rest, each oldest
/// first, the newest `limit` of each kept; every address as `shown` gives
/// it, then masked; headers only in a request's detail; bodies never.
pub fn agent_list(
    log: &NetworkLog,
    page: &str,
    filter: &Filter,
    limit: usize,
    shown: &dyn Fn(&str) -> String,
) -> String {
    let matching = filter.shown(log);
    let count = log.requests.len();
    let mut head = format!(
        "Network log of {page}: {count} request{}, {} failed",
        if count == 1 { "" } else { "s" },
        log.failed_count()
    );
    if log.dropped > 0 {
        head.push_str(&format!(" ({} older let go; the log keeps {LIMIT})", log.dropped));
    }
    head.push_str(". Credentials masked; bodies never included. browser_network with an id gives one request's headers; browser_network_request its body (asked).");
    if matching.is_empty() {
        let end = if *filter == Filter::default() { ")" } else { " match)" };
        return format!("{head}\n\n(no requests{end}");
    }
    let failed: Vec<&&Request> = matching.iter().filter(|it| it.is_failed()).collect();
    let rest: Vec<&&Request> = matching.iter().filter(|it| !it.is_failed()).collect();
    let newest = |all: &[&&Request]| -> String {
        let from = all.len().saturating_sub(limit);
        all[from..].iter().map(|it| line(it, shown)).collect::<Vec<_>>().join("\n")
    };
    let mut out = head;
    if !failed.is_empty() {
        out.push_str(&format!("\n\nFailed ({}):\n{}", failed.len(), newest(&failed)));
    }
    if !rest.is_empty() && !filter.failed_only {
        let title =
            if failed.is_empty() { String::new() } else { format!("Others ({}):\n", rest.len()) };
        out.push_str(&format!("\n\n{title}{}", newest(&rest)));
    }
    out
}

/// One request for an agent: its line, timing, headers masked, the body's
/// size only.
pub fn agent_detail(
    request: &Request,
    shown: &dyn Fn(&str) -> String,
    with_body_line: bool,
) -> String {
    let mut out = line(request, shown);
    out.push_str(&format!("\nStarted: {}", iso8601(request.started)));
    if let Some(responded) = request.responded {
        let after = ((responded - request.started) * 1000.0).round() as i64;
        out.push_str(&format!(", first byte after {after} ms"));
    }
    if let Some(mime) = &request.mime_type {
        out.push_str(&format!("\nType: {mime}"));
    }
    let block = |title: &str, headers: &[Header]| {
        if headers.is_empty() {
            return format!("\n{title}: none seen");
        }
        let lines: Vec<String> =
            headers.iter().map(masked).map(|it| format!("  {}: {}", it.name, it.value)).collect();
        format!("\n{title}:\n{}", lines.join("\n"))
    };
    out.push_str(&block("Request headers", &request.request_headers));
    out.push_str(&block("Response headers", &request.response_headers));
    if with_body_line && request.body_size != 0 {
        let size = if request.body_size < 0 {
            "a stream".to_owned()
        } else {
            format!("{} bytes", request.body_size)
        };
        out.push_str(&format!("\nRequest body: {size} (not included)"));
    }
    out
}

// The console.

/// Every console call, uncaught error and unhandled rejection, to the app as
/// well as to the page's own console (Swift's `consoleScript`), posted to the
/// page world's `overterm` handler.
pub const CONSOLE_SCRIPT: &str = r#"(function () {
  if (window.__overtermConsole) return;
  window.__overtermConsole = true;
  // WebKit's stack leaves the message out: both, the message first.
  const said = e => {
    const head = String(e), stack = e.stack || '';
    return stack.includes(e.message || head) ? stack : head + (stack ? '\n' + stack : '');
  };
  const send = (level, args, uncaught) => {
    try {
      const message = Array.from(args).map(a => {
        if (typeof a === 'string') return a;
        if (a instanceof Error) return said(a);
        try { return JSON.stringify(a); } catch (e) { return String(a); }
      }).join(' ');
      window.webkit.messageHandlers.overterm.postMessage({level, message, uncaught: uncaught === true});
    } catch (e) {}
  };
  for (const level of ['log', 'info', 'warn', 'error', 'debug']) {
    const original = console[level];
    console[level] = function (...args) { send(level, args); return original.apply(this, args); };
  }
  window.addEventListener('error', e => {
    const where = e.filename ? ` (${e.filename}:${e.lineno}${e.colno ? ':' + e.colno : ''})` : '';
    const stack = e.error && e.error.stack ? '\n' + e.error.stack : '';
    send('error', [e.message + where + stack], true);
  });
  window.addEventListener('unhandledrejection', e => {
    const r = e.reason;
    send('error', ['Unhandled rejection: ' + (r instanceof Error ? said(r) : r && (r.stack || r.message) || r)], true);
  });
})();"#;

#[derive(Clone, Debug, PartialEq)]
pub struct ConsoleEntry {
    pub id: u64,
    pub level: String,
    pub message: String,
    pub time: f64,
    /// An error nobody caught, or a rejection nobody handled.
    pub uncaught: bool,
}

/// A page's console lines, the newest [`CONSOLE_LIMIT`] kept.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Console {
    entries: Vec<ConsoleEntry>,
    next: u64,
    errors: usize,
}

impl Console {
    pub fn entries(&self) -> &[ConsoleEntry] {
        &self.entries
    }

    /// Errors logged since the console was last cleared.
    pub fn error_count(&self) -> usize {
        self.errors
    }

    pub fn log(&mut self, level: &str, message: &str, uncaught: bool, time: f64) {
        self.next += 1;
        let message: String = message.chars().take(4000).collect();
        self.entries.push(ConsoleEntry {
            id: self.next,
            level: level.to_owned(),
            message,
            time,
            uncaught,
        });
        if self.entries.len() > CONSOLE_LIMIT {
            let over = self.entries.len() - CONSOLE_LIMIT;
            self.entries.drain(..over);
        }
        if level == "error" {
            self.errors += 1;
        }
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.errors = 0;
    }

    /// The console as text for an agent: `[error] message`, oldest first.
    pub fn text(&self, only_errors: bool, limit: usize) -> String {
        let kept: Vec<&ConsoleEntry> = self
            .entries
            .iter()
            .filter(|it| !only_errors || it.level == "error" || it.level == "warn")
            .collect();
        let from = kept.len().saturating_sub(limit);
        let lines: Vec<String> =
            kept[from..].iter().map(|it| format!("[{}] {}", it.level, it.message)).collect();
        lines.join("\n")
    }
}

// A request's body, for an agent (Swift's `BrowserRequestDetail`).

/// The most of a body an agent reads.
pub const AGENT_BODY_LIMIT: usize = 16 * 1024;

/// Said under every request's detail.
pub const RESPONSE_BODY_LINE: &str =
    "Response body: not recorded — WebKit's network log carries no response bodies.";

/// What can be said of a request's body before anything is asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum BodyState {
    None,
    Stream,
    /// Let go past the log's body budget.
    NotKept,
    NotText,
    /// The text the log kept, and whether it is all of it.
    Text(String, bool),
}

pub fn body_state(request: &Request) -> BodyState {
    if request.body_size == 0 {
        return BodyState::None;
    }
    if request.body_size < 0 {
        return BodyState::Stream;
    }
    let Some(body) = &request.body else { return BodyState::NotKept };
    match std::str::from_utf8(body) {
        Ok(text) => BodyState::Text(text.to_owned(), body.len() as i64 >= request.body_size),
        Err(_) => BodyState::NotText,
    }
}

/// The request body's line when it isn't given: why.
pub fn body_line(state: &BodyState, size: i64) -> String {
    match state {
        BodyState::None => "Request body: none".to_owned(),
        BodyState::Stream => "Request body: sent as a stream WebKit doesn't show".to_owned(),
        BodyState::NotKept => {
            format!("Request body: {size} bytes, no longer kept (the log keeps the newest bodies)")
        }
        BodyState::NotText => format!("Request body: {size} bytes, not text: not included"),
        BodyState::Text(..) => format!("Request body: {size} bytes (not included)"),
    }
}

/// `a=1&b=2`, nothing else: no spaces, no line breaks, every pair named.
fn looks_like_form(text: &str) -> bool {
    if !text.contains('=') || text.contains([' ', '\n', '{', '<']) {
        return false;
    }
    text.split('&').filter(|it| !it.is_empty()).all(|it| it.contains('=') && !it.starts_with('='))
}

fn masked_json(value: &serde_json::Value, secret: bool) -> serde_json::Value {
    use serde_json::Value;
    if secret {
        // Under a secret key: nothing of it, whatever its shape.
        return match value {
            Value::String(text) => Value::String(mask(text)),
            Value::Null => Value::Null,
            _ => Value::String(mask("x")),
        };
    }
    match value {
        Value::Object(object) => {
            let inner = object.iter().map(|(key, it)| {
                let secret = is_secret(key) || overterm_masking::arguments::names_password(key);
                (key.clone(), masked_json(it, secret))
            });
            Value::Object(inner.collect())
        }
        Value::Array(all) => Value::Array(all.iter().map(|it| masked_json(it, false)).collect()),
        Value::String(text) => Value::String(masked_value(text)),
        other => other.clone(),
    }
}

/// JSON as Foundation writes it sorted and without escaped slashes.
fn written(value: &serde_json::Value, out: &mut String) {
    use serde_json::Value;
    match value {
        Value::Object(object) => {
            let mut keys: Vec<&String> = object.keys().collect();
            keys.sort();
            out.push('{');
            for (at, key) in keys.into_iter().enumerate() {
                if at > 0 {
                    out.push(',');
                }
                out.push_str(&Value::String(key.clone()).to_string());
                out.push(':');
                written(&object[key], out);
            }
            out.push('}');
        }
        Value::Array(all) => {
            out.push('[');
            for (at, it) in all.iter().enumerate() {
                if at > 0 {
                    out.push(',');
                }
                written(it, out);
            }
            out.push(']');
        }
        Value::Number(number) => match number.as_f64() {
            Some(it) if number.is_f64() && it.fract() == 0.0 && it.abs() < 1e15 => {
                out.push_str(&(it as i64).to_string());
            }
            _ => out.push_str(&number.to_string()),
        },
        other => out.push_str(&other.to_string()),
    }
}

/// A body as an agent reads it: JSON with every value whose key looks
/// secret masked whole and the rest's strings through the token shapes; a
/// form's parameters the same; any other text through the token shapes and
/// credential pairs. At most [`AGENT_BODY_LIMIT`] characters.
pub fn agent_body(text: &str, content_type: Option<&str>) -> String {
    let kind = content_type.unwrap_or_default().to_lowercase();
    let json = serde_json::from_str::<serde_json::Value>(text)
        .ok()
        .filter(|it| it.is_object() || it.is_array());
    let out = match json {
        Some(json) => {
            let mut out = String::new();
            written(&masked_json(&json, false), &mut out);
            out
        }
        None if kind.contains("x-www-form-urlencoded") || looks_like_form(text) => {
            masked_parameters(text)
        }
        None => masked_value(text),
    };
    let out = overterm_masking::names::mask_urls(&out);
    let count = out.chars().count();
    if count > AGENT_BODY_LIMIT {
        let cut: String = out.chars().take(AGENT_BODY_LIMIT).collect();
        return format!("{cut}… ({count} characters; the first {AGENT_BODY_LIMIT} shown)");
    }
    out
}

/// One request for an agent with its body, or the line that says why not.
pub fn agent_request(
    request: &Request,
    shown: &dyn Fn(&str) -> String,
    body: Option<&str>,
) -> String {
    let mut lines = agent_detail(request, shown, false);
    let state = body_state(request);
    match body {
        Some(body) => {
            let mut head = format!("Request body ({} bytes", request.body_size);
            if let BodyState::Text(_, false) = state {
                let kept = request.body.as_ref().map_or(0, Vec::len);
                head.push_str(&format!("; the log kept the first {kept}"));
            }
            head.push_str(", masked where it looks secret):");
            lines.push_str(&format!("\n{head}\n{body}"));
        }
        None => {
            lines.push('\n');
            lines.push_str(&body_line(&state, request.body_size));
        }
    }
    format!("{lines}\n{RESPONSE_BODY_LINE}")
}

/// A request's host as the body gate keys it: name and port.
pub fn body_key(url: &str) -> String {
    let parsed = crate::url::Url::parse(url);
    let host = parsed.as_ref().and_then(|it| it.host()).map(|it| it.to_lowercase());
    let host = host.unwrap_or_else(|| url.to_owned());
    match parsed.and_then(|it| it.port()) {
        Some(port) => format!("{host}:{port}"),
        None => host,
    }
}

/// The question before an agent reads the bodies of requests sent to a host.
pub fn body_question(
    request: &Request,
    host: &str,
    page: &str,
    production: bool,
) -> crate::agent_data::Confirmation {
    let path = crate::url::Url::parse(&request.url).map(|it| it.path()).unwrap_or_default();
    let again = if production {
        " This tab is pinned to production: asked every time.".to_owned()
    } else {
        format!(" Allowed, it isn't asked again for {host} until Overterm quits.")
    };
    crate::agent_data::Confirmation {
        title: format!("Let the agent read request bodies sent to {host}?"),
        scope: host.to_owned(),
        production,
        detail: format!(
            "It wants the body of {} {} ({} bytes), sent by {page}. Bodies often hold passwords and tokens; values whose name looks secret, and token-shaped text, are masked.{again}",
            request.method,
            masked_url(&path),
            request.body_size
        ),
        button: "Allow Reading".to_owned(),
        cancel: "Don't Allow".to_owned(),
        destroys: false,
    }
}

pub fn body_declined(host: &str) -> String {
    format!(
        "The person didn't allow reading the bodies of requests sent to {host} this session: nothing was read. Its headers stay readable with browser_network_request and body: false."
    )
}
