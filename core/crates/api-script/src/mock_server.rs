//! A collection's mock, served (Swift's `APIMockServer`): HTTP/1.1 on
//! 127.0.0.1 only — never 0.0.0.0, nothing on the network reaches it — at a
//! port of the system's unless one is asked for, on a runtime of its own.
//! What it answers is `overterm_api::mock::answer`'s; it keeps a log of what
//! it was sent and what it chose. Stopped by its owner, and when dropped.

use std::convert::Infallible;
use std::io;
use std::net::{Ipv4Addr, SocketAddr};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, SystemTime};

use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use overterm_api::mock::{self, Answer, Request, Route};
use tokio::net::TcpListener;
use tokio::runtime::{Builder, Runtime};

/// The address every mock listens on.
pub const HOST: &str = "127.0.0.1";
/// The log keeps this many, newest last.
pub const LOG_LIMIT: usize = 500;
/// A request body past this is refused (413).
pub const BODY_LIMIT: usize = 10 << 20;

/// One request, as the log lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LogEntry {
    pub id: usize,
    pub time: SystemTime,
    pub method: String,
    pub target: String,
    pub status: i64,
    pub route: Option<String>,
    pub example: Option<String>,
    pub reason: String,
    pub delay: i64,
}

impl LogEntry {
    /// Why it answered so, as the log says it: the route, the example, the
    /// reason, the delay.
    pub fn why(&self) -> String {
        let mut parts = Vec::new();
        parts.extend(self.route.clone());
        parts.extend(self.example.as_ref().map(|it| format!("“{it}”")));
        parts.push(self.reason.clone());
        if self.delay > 0 {
            parts.push(format!("after {} ms", self.delay));
        }
        parts.join(" — ")
    }
}

type Told = Box<dyn Fn(&LogEntry) + Send + Sync>;

struct Shared {
    routes: Mutex<Vec<Route>>,
    log: Mutex<(Vec<LogEntry>, usize)>,
    told: Told,
}

impl Shared {
    /// The answer to one request, logged.
    fn respond(&self, request: &Request) -> Answer {
        let routes = self.routes.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let answer = mock::answer(request, &routes);
        let entry = {
            let mut log = self.log.lock().unwrap_or_else(PoisonError::into_inner);
            log.1 += 1;
            let entry = LogEntry {
                id: log.1,
                time: SystemTime::now(),
                method: request.method.clone(),
                target: request.target.clone(),
                status: answer.status,
                route: answer.route.clone(),
                example: answer.example.clone(),
                reason: answer.reason.clone(),
                delay: answer.delay,
            };
            log.0.push(entry.clone());
            let over = log.0.len().saturating_sub(LOG_LIMIT);
            log.0.drain(..over);
            entry
        };
        (self.told)(&entry);
        answer
    }
}

pub struct MockServer {
    shared: Arc<Shared>,
    port: u16,
    runtime: Option<Runtime>,
}

impl MockServer {
    /// Listens on 127.0.0.1 at `port` (0: one of the system's), answering
    /// from `routes`; `told` hears each request once answered, on the
    /// server's thread.
    pub fn start(
        routes: Vec<Route>,
        port: u16,
        told: impl Fn(&LogEntry) + Send + Sync + 'static,
    ) -> io::Result<MockServer> {
        let runtime = Builder::new_multi_thread()
            .worker_threads(1)
            .thread_name("overterm-api-mock")
            .enable_all()
            .build()?;
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, port));
        let listener = runtime.block_on(TcpListener::bind(address))?;
        let port = listener.local_addr()?.port();
        let shared = Arc::new(Shared {
            routes: Mutex::new(routes),
            log: Mutex::new((Vec::new(), 0)),
            told: Box::new(told),
        });
        let serving = shared.clone();
        runtime.spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let shared = serving.clone();
                tokio::spawn(async move {
                    let service = service_fn(move |request| answer(shared.clone(), request));
                    let _ =
                        http1::Builder::new().serve_connection(TokioIo::new(stream), service).await;
                });
            }
        });
        Ok(MockServer { shared, port, runtime: Some(runtime) })
    }

    /// The port it listens on; 0 once stopped.
    pub fn port(&self) -> u16 {
        if self.runtime.is_some() { self.port } else { 0 }
    }

    pub fn is_running(&self) -> bool {
        self.runtime.is_some()
    }

    /// `http://127.0.0.1:<port>`.
    pub fn url(&self) -> String {
        format!("http://{HOST}:{}", self.port())
    }

    pub fn routes(&self) -> Vec<Route> {
        self.shared.routes.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    pub fn set_routes(&self, routes: Vec<Route>) {
        *self.shared.routes.lock().unwrap_or_else(PoisonError::into_inner) = routes;
    }

    pub fn log(&self) -> Vec<LogEntry> {
        self.shared.log.lock().unwrap_or_else(PoisonError::into_inner).0.clone()
    }

    pub fn clear_log(&self) {
        self.shared.log.lock().unwrap_or_else(PoisonError::into_inner).0.clear();
    }

    /// The answer to `request` as the server would give it, logged.
    pub fn respond(&self, request: &Request) -> Answer {
        self.shared.respond(request)
    }

    /// Stops listening; a request being answered is cut.
    pub fn stop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_timeout(Duration::from_secs(1));
        }
    }
}

impl Drop for MockServer {
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}

/// RFC 9110's token: what a header's name may be.
pub fn is_token(name: &str) -> bool {
    !name.is_empty()
        && name.chars().all(|c| c.is_ascii_alphanumeric() || "!#$%&'*+-.^_`|~".contains(c))
}

async fn answer(
    shared: Arc<Shared>,
    request: hyper::Request<Incoming>,
) -> Result<hyper::Response<Full<Bytes>>, Infallible> {
    let method = request.method().as_str().to_owned();
    let target = request.uri().path_and_query().map_or("/", |it| it.as_str()).to_owned();
    let headers: Vec<(String, String)> = request
        .headers()
        .iter()
        .map(|(name, value)| {
            (name.as_str().to_owned(), String::from_utf8_lossy(value.as_bytes()).into_owned())
        })
        .collect();
    let mut body = request.into_body();
    let mut read = Vec::new();
    let mut too_large = false;
    while let Some(piece) = body.frame().await {
        let Ok(piece) = piece else { break };
        let Ok(data) = piece.into_data() else { continue };
        if read.len() + data.len() > BODY_LIMIT {
            too_large = true;
        } else if !too_large {
            read.extend_from_slice(&data);
        }
    }
    let answer = if too_large {
        Answer {
            status: 413,
            headers: vec![("Content-Type".into(), "application/json".into())],
            body: br#"{"error": "The request's body is larger than the mock takes (10 MB)."}"#
                .to_vec(),
            delay: 0,
            route: None,
            example: None,
            reason: "body too large".into(),
        }
    } else {
        shared.respond(&Request::new(&method, &target, headers, read))
    };
    if answer.delay > 0 {
        tokio::time::sleep(Duration::from_millis(answer.delay.unsigned_abs())).await;
    }
    let status = u16::try_from(answer.status)
        .ok()
        .and_then(|it| http::StatusCode::from_u16(it).ok())
        .unwrap_or(http::StatusCode::INTERNAL_SERVER_ERROR);
    let mut response = hyper::Response::builder().status(status);
    // A header an example holds that HTTP can't carry (a space in its name,
    // a newline in its value) is left out: it would refuse the whole answer.
    for (name, value) in &answer.headers {
        let lower = name.to_lowercase();
        if ["content-length", "connection", "transfer-encoding"].contains(&lower.as_str())
            || !is_token(name)
            || value.contains(['\r', '\n'])
        {
            continue;
        }
        if let (Ok(name), Ok(value)) =
            (http::HeaderName::from_bytes(name.as_bytes()), http::HeaderValue::from_str(value))
        {
            response = response.header(name, value);
        }
    }
    let body = Full::new(Bytes::from(answer.body));
    Ok(response.body(body.clone()).unwrap_or_else(|_| hyper::Response::new(body)))
}
