//! Sends plans over the network (Swift's `APIClient.send`): HTTP/1.1 over
//! `overterm-net`, the collection's cookies kept and sent, redirects
//! followed as a browser follows them, the timeout the request asks, an
//! event stream's events handed over as they come.

use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use overterm_api::cookies::Jar;
use overterm_api::plan::Plan;
use overterm_api::response::{EventParser, Options, StreamEvent, is_event_stream};
use overterm_api::url;
use overterm_net::{Address, Cancel, Limits, Method, Net, Request};

use crate::ScriptResponse;
use crate::execution::Sender;

/// How many redirects are followed before giving up, as URLSession does.
pub const MOST_REDIRECTS: usize = 16;
/// The most of a body kept.
pub const LARGEST_BODY: usize = 512 << 20;

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|it| it.as_secs_f64()).unwrap_or_default()
}

/// What is told each event of a stream.
pub type OnEvent = Box<dyn Fn(&StreamEvent) + Send + Sync>;

/// One collection's client: its cookies stay together while the app runs.
pub struct Client {
    net: Net,
    jar: Mutex<Jar>,
    /// `Overterm/<version>`, sent unless a request names its own.
    pub user_agent: String,
    /// The request being sent's: a stream closed cancels its own, so each
    /// request has one.
    current: Mutex<Cancel>,
    /// Each event of a `text/event-stream` answer, as it comes.
    pub on_event: Option<OnEvent>,
}

pub(crate) struct Target {
    pub(crate) address: Address,
    pub(crate) host_header: String,
    pub(crate) path: String,
}

pub(crate) fn target(address: &str, options: &Options) -> Result<Target, String> {
    let parts = url::components(address).ok_or_else(|| format!("{address} isn't a URL."))?;
    let scheme = parts.scheme.clone().unwrap_or_default().to_lowercase();
    let host = parts.bare_host().unwrap_or_default().to_owned();
    if host.is_empty() {
        return Err(format!("{address} names no host."));
    }
    let default = match scheme.as_str() {
        "http" => 80,
        "https" => 443,
        other => return Err(format!("{other}: isn't sent here — only http and https.")),
    };
    let port = match &parts.port {
        Some(port) if !port.is_empty() => {
            port.parse::<u16>().map_err(|_| format!("{port} isn't a port."))?
        }
        _ => default,
    };
    let host_header = if port == default {
        parts.host.clone().unwrap_or_default()
    } else {
        format!("{}:{port}", parts.host.clone().unwrap_or_default())
    };
    let mut path = if parts.path.is_empty() { "/".to_owned() } else { parts.path.clone() };
    if let Some(query) = &parts.query {
        path.push('?');
        path.push_str(query);
    }
    let address = if scheme != "https" {
        Address::Tcp { host, port }
    } else if options.trusts(&host) {
        // Taken as it is: Settings checks no certificate, or the collection
        // made this host an exception. Encrypted still.
        let config =
            overterm_database_tls::client(&overterm_database_tls::Trust::Any { sni: true })?;
        Address::TlsWith { name: host.clone(), host, port, config }
    } else {
        Address::Tls { host, port }
    };
    Ok(Target { address, host_header, path })
}

/// A redirect's `Location` against the URL that answered.
pub fn resolve(base: &str, location: &str) -> String {
    if url::components(location).is_some_and(|it| it.scheme.is_some()) {
        return location.to_owned();
    }
    let Some(parts) = url::components(base) else { return location.to_owned() };
    let scheme = parts.scheme.clone().unwrap_or_else(|| "http".into());
    if let Some(rest) = location.strip_prefix("//") {
        return format!("{scheme}://{rest}");
    }
    let authority = format!(
        "{scheme}://{}{}",
        parts.host.clone().unwrap_or_default(),
        parts.port.as_ref().map(|it| format!(":{it}")).unwrap_or_default()
    );
    if location.starts_with('/') {
        return format!("{authority}{location}");
    }
    let folder = parts.path.rfind('/').map_or("/", |at| &parts.path[..=at]);
    format!("{authority}{folder}{location}")
}

/// What a redirect asks next: 303, and 301/302 after a POST, as a GET
/// without its body; 307 and 308 as they were.
pub fn redirected_method(status: u16, method: &str) -> (String, bool) {
    match status {
        303 if method != "HEAD" => ("GET".into(), true),
        301 | 302 if method == "POST" => ("GET".into(), true),
        _ => (method.to_owned(), false),
    }
}

fn error_text(error: overterm_net::Error) -> String {
    match error {
        overterm_net::Error::Cancelled => "Cancelled.".into(),
        overterm_net::Error::TimedOut => "The request timed out.".into(),
        other => {
            let text = other.to_string();
            let mut chars = text.chars();
            match chars.next() {
                Some(first) => format!("{}{}", first.to_uppercase(), chars.as_str()),
                None => text,
            }
        }
    }
}

impl Client {
    pub fn new(net: Net) -> Client {
        Client {
            net,
            jar: Mutex::new(Jar::default()),
            user_agent: "Overterm/dev".into(),
            current: Mutex::new(Cancel::new()),
            on_event: None,
        }
    }

    /// Gives up what is being sent; an event stream that began ends with what came.
    pub fn stop(&self) {
        if let Ok(current) = self.current.lock() {
            current.cancel();
        }
    }

    fn fresh_cancel(&self) -> Cancel {
        let cancel = Cancel::new();
        if let Ok(mut current) = self.current.lock() {
            *current = cancel.clone();
        }
        cancel
    }

    /// The `Cookie` header the client adds to a request for `address`.
    pub fn cookie_header(&self, address: &str) -> Option<String> {
        self.jar.lock().ok()?.header(address, now())
    }

    pub fn clear_cookies(&self) {
        if let Ok(mut jar) = self.jar.lock() {
            jar.clear();
        }
    }

    fn take_cookies(&self, address: &str, headers: &[(String, String)]) {
        let Ok(mut jar) = self.jar.lock() else { return };
        for (name, value) in headers {
            if name.eq_ignore_ascii_case("set-cookie") {
                jar.take(address, value, now());
            }
        }
    }
}

/// One send's client, its stream's events told to its own listener: a
/// collection's client is shared by every request of it, so a page following
/// one request's stream can't set the client's own `on_event`.
pub struct Telling<'a> {
    pub client: &'a Client,
    pub on_event: OnEvent,
}

impl Sender for Telling<'_> {
    fn send(&self, plan: &Plan, options: &Options) -> Result<ScriptResponse, String> {
        self.client.send_telling(plan, options, Some(&self.on_event))
    }
}

impl Sender for Client {
    fn send(&self, plan: &Plan, options: &Options) -> Result<ScriptResponse, String> {
        self.send_telling(plan, options, self.on_event.as_ref())
    }
}

impl Client {
    /// Sends `plan`, each event of an event stream told `on_event` as it comes.
    pub fn send_telling(
        &self,
        plan: &Plan,
        options: &Options,
        on_event: Option<&OnEvent>,
    ) -> Result<ScriptResponse, String> {
        let started = Instant::now();
        let mut address = plan.url.clone();
        let mut method = plan.method.to_uppercase();
        let mut body = plan.body.clone().unwrap_or_default();
        let mut headers = plan.headers.clone();
        let own_cookie = plan.header("Cookie").is_some();
        let sent_cookie = if own_cookie { None } else { self.cookie_header(&address) };
        let mut redirects = 0;
        loop {
            let place = target(&address, options)?;
            let transport = self.net.transport(place.address, place.host_header).limits(Limits {
                body: LARGEST_BODY,
                timeout: Duration::from_secs_f64(options.timeout.max(0.001)),
            });
            let verb = Method::from_bytes(method.as_bytes())
                .map_err(|_| format!("{method} isn't a method."))?;
            let mut request = Request::new(verb, place.path);
            for (name, value) in &headers {
                request = request.header(name.clone(), value.clone());
            }
            if !headers.iter().any(|(name, _)| name.eq_ignore_ascii_case("user-agent")) {
                request = request.header("User-Agent", self.user_agent.clone());
            }
            if !own_cookie && let Some(cookie) = self.cookie_header(&address) {
                request = request.header("Cookie", cookie);
            }
            if !body.is_empty() {
                request = request.body(body.clone());
            }
            let cancel = self.fresh_cancel();
            let mut stream = transport.stream_blocking(request, &cancel).map_err(error_text)?;
            self.take_cookies(&address, &stream.headers);
            let location = stream
                .headers
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case("location"))
                .map(|(_, v)| v.clone());
            if options.follow_redirects
                && matches!(stream.status, 301 | 302 | 303 | 307 | 308)
                && let Some(location) = location
            {
                redirects += 1;
                if redirects > MOST_REDIRECTS {
                    return Err("The request was redirected too many times.".into());
                }
                let (next, drop_body) = redirected_method(stream.status, &method);
                if drop_body {
                    body.clear();
                    headers.retain(|(name, _)| {
                        !name.eq_ignore_ascii_case("content-type")
                            && !name.eq_ignore_ascii_case("content-length")
                    });
                }
                method = next;
                address = resolve(&address, &location);
                continue;
            }
            let content_type = stream
                .headers
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case("content-type"))
                .map(|(_, v)| v.clone());
            let mut data = Vec::new();
            let mut events = None;
            let mut first_event = None;
            let mut stream_end = None;
            let elapsed = |started: &Instant| started.elapsed().as_secs_f64() * 1000.0;
            if is_event_stream(content_type.as_deref().unwrap_or_default()) {
                let mut parser = EventParser::default();
                let mut found = Vec::new();
                let mut took = |event: Option<StreamEvent>, found: &mut Vec<StreamEvent>| {
                    let Some(event) = event else { return };
                    first_event.get_or_insert(event.at);
                    if let Some(callback) = on_event {
                        callback(&event);
                    }
                    found.push(event);
                };
                loop {
                    match stream.next_line_blocking() {
                        None => break,
                        Some(Ok(line)) => {
                            data.extend_from_slice(line.text.as_bytes());
                            data.push(b'\n');
                            let event = parser.feed(&line.text, elapsed(&started));
                            took(event, &mut found);
                        }
                        Some(Err(error)) => {
                            stream_end = Some(match error {
                                overterm_net::Error::Cancelled => "Stopped".into(),
                                overterm_net::Error::TimedOut => {
                                    "Ended: nothing came for the request's timeout".into()
                                }
                                other => format!("Ended: {other}"),
                            });
                            break;
                        }
                    }
                }
                // A stop closes the stream as its end would: say it was stopped.
                if stream_end.is_none() && cancel.is_cancelled() {
                    stream_end = Some("Stopped".into());
                }
                let last = parser.finish(elapsed(&started));
                took(last, &mut found);
                events = Some(found);
            } else {
                while let Some(chunk) = stream.next_blocking() {
                    let chunk = chunk.map_err(error_text)?;
                    if data.len() + chunk.len() > LARGEST_BODY {
                        return Err(format!(
                            "The answer is larger than {} MB.",
                            LARGEST_BODY >> 20
                        ));
                    }
                    data.extend_from_slice(&chunk);
                }
            }
            // As URLSession lists them: by name, one line a name.
            let mut merged: Vec<(String, String)> = Vec::new();
            for (name, value) in &stream.headers {
                match merged.iter_mut().find(|(it, _)| it.eq_ignore_ascii_case(name)) {
                    Some(slot) => {
                        slot.1.push_str(", ");
                        slot.1.push_str(value);
                    }
                    None => merged.push((name.clone(), value.clone())),
                }
            }
            merged.sort_by_key(|(name, _)| name.to_lowercase());
            return Ok(ScriptResponse {
                status: stream.status,
                headers: merged,
                body: data,
                duration: elapsed(&started),
                url: Some(address),
                events,
                first_event,
                stream_end,
                sent_cookie: sent_cookie.clone(),
                redirects,
            });
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_trusted_host_is_reached_without_its_certificate_checked() {
        let checked = Options::default();
        let place = target("https://self-signed.test:8443/x?y=1", &checked).expect("a place");
        assert!(matches!(place.address, Address::Tls { .. }));
        assert_eq!(place.host_header, "self-signed.test:8443");
        assert_eq!(place.path, "/x?y=1");
        let excepted = Options {
            unverified_hosts: ["self-signed.test".to_owned()].into(),
            ..Options::default()
        };
        assert!(matches!(
            target("https://SELF-SIGNED.test/", &excepted).expect("a place").address,
            Address::TlsWith { .. }
        ));
        assert!(matches!(
            target("https://other.test/", &excepted).expect("a place").address,
            Address::Tls { .. }
        ));
        let unchecked = Options { verify_tls: false, ..Options::default() };
        assert!(matches!(
            target("https://any.test/", &unchecked).expect("a place").address,
            Address::TlsWith { .. }
        ));
        assert!(matches!(
            target("http://plain.test/", &unchecked).expect("a place").address,
            Address::Tcp { .. }
        ));
        assert_eq!(
            target("ftp://x/y", &checked).err().as_deref(),
            Some("ftp: isn't sent here — only http and https.")
        );
    }
}
