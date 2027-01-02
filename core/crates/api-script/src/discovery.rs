//! An API a tab is serving, found by asking its ports where frameworks
//! publish their OpenAPI document (Swift's `APIDiscovery.probe`): every
//! usual path at once, each for a second and a half, three seconds in all,
//! the first of [`SPEC_PATHS`] that answers with one winning. Nothing is
//! imported: it is offered. The checkout's files are
//! [`overterm_api::discovery`]'s.

use std::time::Duration;

use futures::executor::block_on;
use futures::future::join_all;
use overterm_api::discovery::{SPEC_PATHS, Source};
use overterm_api::import::{Json, parse_document};
use overterm_api::openapi::is_openapi;
use overterm_net::{Address, Cancel, Limits, Net, Request};

/// How long each path is waited for.
const EACH: Duration = Duration::from_millis(1500);
/// How long a server is waited for, every path together.
const ALL: Duration = Duration::from_secs(3);
/// The largest document read.
const LARGEST: usize = 16 << 20;
/// The most ports asked at once.
const MOST_PORTS: usize = 12;

/// One server's OpenAPI document, `base` being `http://host:port` (a path
/// after it is kept before each of [`SPEC_PATHS`]). `title` names it, else
/// the document's own title does.
pub fn probe(net: &Net, base: &str, title: Option<&str>) -> Option<Source> {
    let root = base.strip_suffix('/').unwrap_or(base).to_owned();
    let parts = overterm_api::url::components(&root)?;
    if parts.scheme.as_deref().map(str::to_lowercase).as_deref() != Some("http") {
        return None;
    }
    let host = parts.bare_host()?.to_owned();
    let port = match parts.port.as_deref() {
        Some(digits) => digits.parse().ok()?,
        None => 80,
    };
    let header = match &parts.port {
        Some(port) => format!("{}:{port}", parts.host.clone().unwrap_or_default()),
        None => parts.host.clone().unwrap_or_default(),
    };
    let prefix = parts.path.trim_end_matches('/').to_owned();
    let transport = net
        .transport(Address::Tcp { host, port }, header)
        .limits(Limits { body: LARGEST, timeout: EACH });
    let cancel = Cancel::new();
    let asked = SPEC_PATHS.iter().map(|path| {
        let answer = transport.send(Request::get(format!("{prefix}{path}")), &cancel);
        async move {
            let response = answer.await.ok()?;
            if response.status != 200 {
                return None;
            }
            let document = parse_document(&String::from_utf8_lossy(&response.body))?;
            if !is_openapi(&document) {
                return None;
            }
            let title = document
                .get("info")
                .and_then(|it| it.get("title"))
                .and_then(Json::as_str)
                .unwrap_or("An API")
                .to_owned();
            Some(title)
        }
    });
    // Three seconds in all: what hasn't answered by then is stopped.
    let (stopper, (done, finished)) = (cancel.clone(), std::sync::mpsc::channel::<()>());
    let watchdog = std::thread::Builder::new().name("overterm-api-probe".into()).spawn(move || {
        if finished.recv_timeout(ALL) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
            stopper.cancel();
        }
    });
    let answers = block_on(join_all(asked));
    let _ = done.send(());
    if let Ok(watchdog) = watchdog {
        let _ = watchdog.join();
    }
    let (index, document_title) =
        answers.into_iter().enumerate().find_map(|(index, it)| it.map(|title| (index, title)))?;
    Some(Source::Server {
        base: root.clone(),
        spec: format!("{root}{}", SPEC_PATHS[index]),
        title: title.map_or(document_title, str::to_owned),
    })
}

/// Each port asked at the usual paths, all at once — twelve ports at most,
/// the lowest — on `host` (Swift's is `localhost`).
pub fn probe_servers(net: &Net, host: &str, ports: &[u16]) -> Vec<Source> {
    let mut unique: Vec<u16> = ports.to_vec();
    unique.sort_unstable();
    unique.dedup();
    unique.truncate(MOST_PORTS);
    let mut found: Vec<Source> = std::thread::scope(|scope| {
        let asked: Vec<_> = unique
            .iter()
            .map(|port| {
                let base = format!("http://{host}:{port}");
                scope.spawn(move || probe(net, &base, None))
            })
            .collect();
        asked.into_iter().filter_map(|it| it.join().ok().flatten()).collect()
    });
    found.sort_by_key(Source::id);
    found
}

/// The OpenAPI document a found server serves at `spec`
/// (`http://host:port/path`), read for its import; why not, said.
pub fn fetch(net: &Net, spec: &str) -> Result<Json, String> {
    let unreadable = || format!("Couldn't read the document at {spec}.");
    let parts = overterm_api::url::components(spec).ok_or_else(unreadable)?;
    if parts.scheme.as_deref().map(str::to_lowercase).as_deref() != Some("http") {
        return Err(unreadable());
    }
    let host = parts.bare_host().ok_or_else(unreadable)?.to_owned();
    let port = match parts.port.as_deref() {
        Some(digits) => digits.parse().map_err(|_| unreadable())?,
        None => 80,
    };
    let header = match &parts.port {
        Some(port) => format!("{}:{port}", parts.host.clone().unwrap_or_default()),
        None => parts.host.clone().unwrap_or_default(),
    };
    let mut path = if parts.path.is_empty() { "/".to_owned() } else { parts.path.clone() };
    if let Some(query) = &parts.query {
        path = format!("{path}?{query}");
    }
    let transport = net
        .transport(Address::Tcp { host, port }, header)
        .limits(Limits { body: LARGEST, timeout: ALL });
    let response = transport
        .send_blocking(Request::get(path), &Cancel::new())
        .map_err(|why| format!("Couldn't read the document at {spec}: {why}."))?;
    if response.status != 200 {
        return Err(format!("The server answered {} for {spec}.", response.status));
    }
    parse_document(&String::from_utf8_lossy(&response.body))
        .filter(is_openapi)
        .ok_or_else(|| format!("{spec} isn't an OpenAPI document."))
}
