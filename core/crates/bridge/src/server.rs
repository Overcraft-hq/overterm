//! What carries the messages: HTTP on 127.0.0.1, a request a connection, on a
//! runtime of its own.
//!
//! Any program of this computer may connect, and none is trusted before its key
//! was read. So whatever is read has a size and a time, and a connection that is
//! silent, slow or takes no answer is cut.

use std::convert::Infallible;
use std::io;
use std::net::{Ipv4Addr, TcpListener};
use std::pin::{Pin, pin};
use std::sync::{Arc, Mutex, mpsc as std_mpsc};
use std::task::{Context, Poll};
use std::time::Duration;

use bytes::{Bytes, BytesMut};
use http::header::{ALLOW, CACHE_CONTROL, CONTENT_TYPE, X_CONTENT_TYPE_OPTIONS};
use http::request::Parts;
use http::{HeaderName, HeaderValue, Method, Response, StatusCode};
use http_body_util::BodyExt;
use hyper::body::{Body, Frame, Incoming, SizeHint};
use hyper::server::conn::http1;
use hyper::service::service_fn;
use hyper_util::rt::{TokioIo, TokioTimer};
use serde_json::Value;
use tokio::net::TcpStream;
use tokio::runtime::{Builder, Runtime};
use tokio::sync::{Notify, OwnedSemaphorePermit, Semaphore, mpsc, oneshot, watch};
use tokio::time::{Instant, Interval, MissedTickBehavior, interval, interval_at, sleep, timeout};

use crate::core::Core;
use crate::lock;
use crate::protocol::{self, INVALID_REQUEST, Message, VERSIONS, failure};
use crate::route::{Route, route, the_only};
use crate::sessions::Cut;
use crate::stop::Stop;

const SESSION: HeaderName = HeaderName::from_static("mcp-session-id");
const VERSION: HeaderName = HeaderName::from_static("mcp-protocol-version");

/// How much is read, and how long anything may take but a call.
#[derive(Debug, Clone)]
pub(crate) struct Limits {
    /// Connections whose request hasn't been read whole.
    pub(crate) reading: usize,
    pub(crate) head: Duration,
    pub(crate) message: usize,
    pub(crate) hook: usize,
    /// Between two pieces of a body, and for all of it.
    pub(crate) silence: Duration,
    pub(crate) body: Duration,
    /// Until the answer has been taken.
    pub(crate) answer: Duration,
    /// What an idle stream says something after: some clients give one up that
    /// says nothing for five minutes.
    pub(crate) alive: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            reading: 256,
            head: Duration::from_secs(10),
            message: 16 << 20,
            hook: 1 << 20,
            silence: Duration::from_secs(10),
            body: Duration::from_secs(60),
            answer: Duration::from_secs(30),
            alive: Duration::from_secs(30),
        }
    }
}

struct Shared {
    core: Arc<Core>,
    port: u16,
    limits: Limits,
    /// Some pane may be given other tools than its agent has read.
    lists: Notify,
}

/// Listens from its start to its drop.
pub(crate) struct Server {
    shared: Arc<Shared>,
    runtime: Option<Runtime>,
    stop: Option<oneshot::Sender<()>>,
    /// Ends when nothing listens any more.
    listens: std_mpsc::Receiver<Infallible>,
}

impl Server {
    /// At `port` if that is free, which is where the running panes look for it.
    pub(crate) fn start(core: Arc<Core>, port: Option<u16>, limits: Limits) -> io::Result<Self> {
        let at = |port| TcpListener::bind((Ipv4Addr::LOCALHOST, port));
        let listener = match port.map(at) {
            Some(Ok(listener)) => listener,
            _ => at(0)?,
        };
        listener.set_nonblocking(true)?;
        let port = listener.local_addr()?.port();
        // One thread for the connections. The calls have theirs, more than ever
        // run at once (`calls`), and may keep them.
        let runtime = Builder::new_multi_thread()
            .worker_threads(1)
            .max_blocking_threads(512)
            .thread_name("overterm-bridge")
            .enable_all()
            .build()?;
        let shared = Arc::new(Shared { core, port, limits, lists: Notify::new() });
        let (stop, stopped) = oneshot::channel();
        let (listening, listens) = std_mpsc::channel();
        let listener = {
            let _inside = runtime.enter();
            tokio::net::TcpListener::from_std(listener)?
        };
        runtime.spawn(accept(listener, shared.clone(), stopped, listening));
        runtime.spawn(look_after(shared.clone()));
        Ok(Self { shared, runtime: Some(runtime), stop: Some(stop), listens })
    }

    pub(crate) fn port(&self) -> u16 {
        self.shared.port
    }

    pub(crate) fn lists_changed(&self) {
        self.shared.lists.notify_one();
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        // Nobody comes in any more, and the port is free again.
        drop(self.stop.take());
        let _ = self.listens.recv_timeout(Duration::from_secs(1));
        self.shared.core.end_all();
        // A call that doesn't hear that it is given up keeps nobody waiting.
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}

async fn accept(
    listener: tokio::net::TcpListener,
    shared: Arc<Shared>,
    mut stopped: oneshot::Receiver<()>,
    listening: std_mpsc::Sender<Infallible>,
) {
    let room = Arc::new(Semaphore::new(shared.limits.reading));
    loop {
        // Who finds no room waits in the system's line.
        let next = async {
            let place = room.clone().acquire_owned().await.ok()?;
            Some((place, listener.accept().await))
        };
        let next = tokio::select! {
            _ = &mut stopped => break,
            next = next => next,
        };
        match next {
            Some((place, Ok((stream, _)))) => {
                tokio::spawn(connection(stream, place, shared.clone()));
            }
            // No descriptor left, or the client is gone already.
            Some((_, Err(_))) => sleep(Duration::from_millis(100)).await,
            None => break,
        }
    }
    // The port is free before that is said.
    drop(listener);
    drop(listening);
}

/// What has to be looked at now and then: whose tools changed, and questions
/// that nobody waits for.
async fn look_after(shared: Arc<Shared>) {
    let mut ticks = interval(Duration::from_secs(5));
    ticks.set_missed_tick_behavior(MissedTickBehavior::Delay);
    loop {
        // Changes that come while it looks are one more look.
        let lists = tokio::select! {
            () = shared.lists.notified() => true,
            _ = ticks.tick() => false,
        };
        let core = shared.core.clone();
        // A feature is asked what it gives, and the app is told.
        let look = move || match lists {
            true => core.tell_lists(),
            false => core.approvals.expire(std::time::Instant::now()),
        };
        let _ = tokio::task::spawn_blocking(look).await;
    }
}

async fn connection(stream: TcpStream, place: OwnedSemaphorePermit, shared: Arc<Shared>) {
    let _ = stream.set_nodelay(true);
    let (cut, mut cuts) = watch::channel(None::<Instant>);
    let place = Mutex::new(Some(place));
    let service = service_fn(|request: http::Request<Incoming>| {
        let (shared, cut) = (shared.clone(), cut.clone());
        let place = lock(&place).take();
        async move {
            let (head, body) = request.into_parts();
            Ok::<_, Infallible>(serve(&shared, &head, body, place, cut).await)
        }
    });
    let mut http = http1::Builder::new();
    http.timer(TokioTimer::new())
        .header_read_timeout(shared.limits.head)
        .max_buf_size(64 << 10)
        .keep_alive(false);
    let mut served = pin!(http.serve_connection(TokioIo::new(stream), service));
    loop {
        let at = *cuts.borrow_and_update();
        let is_time = async {
            match at {
                Some(at) => tokio::time::sleep_until(at).await,
                None => std::future::pending().await,
            }
        };
        tokio::select! {
            _ = served.as_mut() => return,
            () = is_time => return,
            _ = cuts.changed() => {}
        }
    }
}

type Refused = Response<Carried>;

fn status(status: StatusCode) -> Response<Carried> {
    let mut response = Response::new(Carried::Whole(Bytes::new()));
    *response.status_mut() = status;
    response
}

/// The methods that there are, for one there isn't.
fn no_method(allowed: &'static str) -> Refused {
    let mut response = status(StatusCode::METHOD_NOT_ALLOWED);
    response.headers_mut().insert(ALLOW, HeaderValue::from_static(allowed));
    response
}

fn said(code: StatusCode, body: &Value) -> Response<Carried> {
    let mut response = status(code);
    let headers = response.headers_mut();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-store"));
    headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    *response.body_mut() = Carried::Whole(Bytes::from(body.to_string()));
    response
}

async fn serve(
    shared: &Arc<Shared>,
    head: &Parts,
    mut body: Incoming,
    place: Option<OwnedSemaphorePermit>,
    cut: Cut,
) -> Response<Carried> {
    let answered = match route(head, shared.port, &shared.core.panes) {
        Err(refused) => Err(status(refused)),
        Ok(Route::Hook(pane)) => hook(shared, pane, head, &mut body).await,
        Ok(Route::Tools(pane)) => match head.method {
            Method::POST => message(shared, pane, head, &mut body, place).await,
            Method::GET => match stream(shared, &pane, head, cut.clone()) {
                Ok(stream) => return stream,
                Err(refused) => Err(refused),
            },
            Method::DELETE => end_session(shared, &pane, head),
            _ => Err(no_method("POST, GET, DELETE")),
        },
    };
    let answered = match answered {
        Ok(answered) => answered,
        Err(refused) => {
            // What it still sends is thrown away, or it might never read why.
            let rest = async {
                let mut left = 64 << 10;
                while let Some(Ok(frame)) = body.frame().await {
                    match frame.data_ref().map_or(0, Bytes::len) {
                        size if size <= left => left -= size,
                        _ => return,
                    }
                }
            };
            let _ = timeout(Duration::from_secs(1), rest).await;
            refused
        }
    };
    cut.send_replace(Some(Instant::now() + shared.limits.answer));
    answered
}

/// All of a body, if it isn't too much and comes in time.
async fn read(body: &mut Incoming, most: usize, limits: &Limits) -> Result<Bytes, Refused> {
    let too_much = || status(StatusCode::PAYLOAD_TOO_LARGE);
    if body.size_hint().lower() > most as u64 {
        return Err(too_much());
    }
    let all = async {
        let mut all = BytesMut::new();
        loop {
            let Ok(next) = timeout(limits.silence, body.frame()).await else {
                return Err(status(StatusCode::REQUEST_TIMEOUT));
            };
            match next {
                None => return Ok(all.freeze()),
                Some(Err(_)) => return Err(status(StatusCode::BAD_REQUEST)),
                Some(Ok(frame)) => {
                    let Some(data) = frame.data_ref() else { continue };
                    if all.len() + data.len() > most {
                        return Err(too_much());
                    }
                    all.extend_from_slice(data);
                }
            }
        }
    };
    let late = |_| Err(status(StatusCode::REQUEST_TIMEOUT));
    timeout(limits.body, all).await.unwrap_or_else(late)
}

async fn hook(
    shared: &Arc<Shared>,
    pane: String,
    head: &Parts,
    body: &mut Incoming,
) -> Result<Response<Carried>, Refused> {
    if head.method != Method::POST {
        return Err(no_method("POST"));
    }
    let event = read(body, shared.limits.hook, &shared.limits).await?;
    let core = shared.core.clone();
    let told = tokio::task::spawn_blocking(move || core.host.hook(&pane, &event));
    // An agent that waits for this tells the next thing after it, so they stay in
    // order; it doesn't wait for long.
    let _ = timeout(Duration::from_secs(1), told).await;
    Ok(status(StatusCode::ACCEPTED))
}

/// The session a request names; an error where its pane doesn't have it. The
/// client begins a new one then.
fn session(shared: &Shared, pane: &str, head: &Parts) -> Result<Option<String>, Refused> {
    if !head.headers.contains_key(&SESSION) {
        return Ok(None);
    }
    let named = the_only(&head.headers, &SESSION).and_then(|id| std::str::from_utf8(id).ok());
    let has = |id: &&str| shared.core.panes.with(pane, |pane| pane.sessions.has(id)) == Some(true);
    let named = named.filter(has).ok_or_else(|| status(StatusCode::NOT_FOUND))?;
    Ok(Some(named.to_owned()))
}

async fn message(
    shared: &Arc<Shared>,
    pane: String,
    head: &Parts,
    body: &mut Incoming,
    place: Option<OwnedSemaphorePermit>,
) -> Result<Response<Carried>, Refused> {
    let body = read(body, shared.limits.message, &shared.limits).await?;
    drop(place);
    let session = session(shared, &pane, head);
    let version = head.headers.get(&VERSION).cloned();
    let (core, stop) = (shared.core.clone(), Stop::default());
    let (tell, told) = oneshot::channel();
    let stops = stop.clone();
    // Reading a long message takes a while too.
    tokio::task::spawn_blocking(move || {
        let _ = tell.send(speak(&core, &pane, session, version.as_ref(), &body, &stops));
    });
    // A client that goes leaves its call to run: it may have lost only the
    // connection. One that gives it up says so, and hears nothing more of it.
    let told = tokio::select! {
        told = told => told,
        () = stop.pressed() => return Ok(status(StatusCode::ACCEPTED)),
    };
    // It may have ended by being given up.
    match stop.is_pressed() {
        true => Ok(status(StatusCode::ACCEPTED)),
        false => told.unwrap_or_else(|_| Err(status(StatusCode::INTERNAL_SERVER_ERROR))),
    }
}

fn speak(
    core: &Arc<Core>,
    pane: &str,
    session: Result<Option<String>, Refused>,
    version: Option<&HeaderValue>,
    body: &Bytes,
    stop: &Stop,
) -> Result<Response<Carried>, Refused> {
    let message = protocol::read(body).map_err(|why| said(StatusCode::BAD_REQUEST, &why))?;
    // What begins a session comes before there is one, and before a version.
    let begins = matches!(&message, Message::Asks { method, .. } if method == "initialize");
    let session = if begins { None } else { session? };
    let is_spoken = |it: &HeaderValue| VERSIONS.iter().any(|version| it == version);
    if !begins && !version.is_none_or(is_spoken) {
        let why = format!("Unsupported protocol version. Spoken here: {}", VERSIONS.join(", "));
        let why = failure(&Value::Null, INVALID_REQUEST, &why);
        return Err(said(StatusCode::BAD_REQUEST, &why));
    }
    let answer = core.answer(pane, session.as_deref(), message, stop);
    let mut response = match &answer.body {
        Some(body) => said(StatusCode::OK, body),
        None => status(StatusCode::ACCEPTED),
    };
    if let Some(id) = answer.session.and_then(|id| HeaderValue::try_from(id).ok()) {
        response.headers_mut().insert(SESSION, id);
    }
    Ok(response)
}

fn end_session(shared: &Shared, pane: &str, head: &Parts) -> Result<Response<Carried>, Refused> {
    if let Some(id) = session(shared, pane, head)? {
        shared.core.panes.with(pane, |pane| pane.sessions.close(&id));
    }
    Ok(status(StatusCode::OK))
}

/// The stream on which a session hears that its tools changed, and nothing else.
fn stream(
    shared: &Shared,
    pane: &str,
    head: &Parts,
    cut: Cut,
) -> Result<Response<Carried>, Refused> {
    // Without a session there is none to offer.
    let id = session(shared, pane, head)?.ok_or_else(|| no_method("POST, DELETE"))?;
    let events = shared.core.panes.with(pane, |pane| pane.sessions.stream(&id, cut)).flatten();
    let events = events.ok_or_else(|| status(StatusCode::NOT_FOUND))?;
    let every = shared.limits.alive;
    let mut alive = interval_at(Instant::now() + every, every);
    alive.set_missed_tick_behavior(MissedTickBehavior::Delay);
    // Some clients wait for a first byte.
    let first = Some(Bytes::from_static(b": open\n\n"));
    let mut response = Response::new(Carried::Events(Box::new(Events { first, events, alive })));
    let headers = response.headers_mut();
    headers.insert(CONTENT_TYPE, HeaderValue::from_static("text/event-stream"));
    headers.insert(CACHE_CONTROL, HeaderValue::from_static("no-cache"));
    headers.insert(X_CONTENT_TYPE_OPTIONS, HeaderValue::from_static("nosniff"));
    if let Ok(id) = HeaderValue::try_from(id) {
        headers.insert(SESSION, id);
    }
    // Its tools may have changed while it had none.
    shared.lists.notify_one();
    Ok(response)
}

/// So much of an answer is handed to the system at once.
///
/// Windows takes one send whole, whatever its size, as long as its buffer isn't full:
/// 16 MB in one would be in its memory at once, and nobody could tell a client that
/// reads from one that doesn't. In pieces the next one waits until there is room.
const PIECE: usize = 64 << 10;

/// An answer's body.
enum Carried {
    /// What is left of it.
    Whole(Bytes),
    /// Small ones, and few: as many wait as [`Sessions`](crate::sessions::Sessions)
    /// lets, and a client that takes none is let go.
    Events(Box<Events>),
}

struct Events {
    first: Option<Bytes>,
    events: mpsc::Receiver<Bytes>,
    alive: Interval,
}

impl Body for Carried {
    type Data = Bytes;
    type Error = Infallible;

    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Infallible>>> {
        let next = match self.get_mut() {
            Self::Whole(left) if left.is_empty() => None,
            Self::Whole(left) => Some(left.split_to(left.len().min(PIECE))),
            Self::Events(stream) => match stream.first.take() {
                Some(first) => Some(first),
                None => match stream.events.poll_recv(cx) {
                    Poll::Ready(event) => event,
                    Poll::Pending => {
                        std::task::ready!(stream.alive.poll_tick(cx));
                        Some(Bytes::from_static(b": keep-alive\n\n"))
                    }
                },
            },
        };
        Poll::Ready(next.map(|bytes| Ok(Frame::data(bytes))))
    }

    fn is_end_stream(&self) -> bool {
        matches!(self, Self::Whole(left) if left.is_empty())
    }

    fn size_hint(&self) -> SizeHint {
        match self {
            Self::Whole(left) => SizeHint::with_exact(left.len() as u64),
            Self::Events(_) => SizeHint::default(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_answer_is_handed_over_in_pieces() {
        let whole: Vec<u8> = (0..PIECE * 2 + 1).map(|it| (it % 251) as u8).collect();
        let mut body = Carried::Whole(Bytes::from(whole.clone()));
        let mut pieces: Vec<Bytes> = Vec::new();
        while !body.is_end_stream() {
            let left = whole.len() - pieces.concat().len();
            assert_eq!(body.size_hint().exact(), Some(left as u64));
            let piece = futures::executor::block_on(body.frame()).unwrap().unwrap();
            pieces.push(piece.into_data().unwrap());
        }
        let sizes: Vec<_> = pieces.iter().map(Bytes::len).collect();
        assert_eq!(sizes, [PIECE, PIECE, 1]);
        assert_eq!(pieces.concat(), whole);
        assert!(futures::executor::block_on(body.frame()).is_none());
    }
}
