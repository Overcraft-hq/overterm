//! Requests, streams and upgrades, done on the [`Net`]'s own threads.

use std::collections::VecDeque;
use std::convert::Infallible;
use std::future::Future;
use std::io;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use bytes::Bytes;
use futures::channel::{mpsc, oneshot};
use futures::{SinkExt, StreamExt};
use http_body_util::combinators::UnsyncBoxBody;
use http_body_util::{BodyExt, Full, StreamBody};
use hyper::body::{Frame, Incoming};
use hyper::client::conn::{http1, http2};
use hyper_util::rt::{TokioExecutor, TokioIo};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};

use crate::address::Address;
use crate::cancel::Cancel;
use crate::error::Error;
use crate::lines::{Line, Lines};
use crate::response::Response;

/// The app's network: a runtime of its own, two threads, and the TLS
/// configuration that trusts the system's certificates.
#[derive(Clone)]
pub struct Net(Arc<Shared>);

struct Shared {
    /// There until it is dropped.
    runtime: Option<tokio::runtime::Runtime>,
    /// `Err`: the system's certificates couldn't be read, and why.
    tls: Result<Arc<rustls::ClientConfig>, String>,
    /// The same, asking for HTTP/2 by ALPN.
    tls_h2: Result<Arc<rustls::ClientConfig>, String>,
}

impl Drop for Shared {
    /// The last to have it may be one of its own requests, whose asker went first: a runtime
    /// that waited there for its threads would wait for itself, and tokio panics instead.
    fn drop(&mut self) {
        let is_its_own = tokio::runtime::Handle::try_current().is_ok();
        if let Some(runtime) = self.runtime.take_if(|_| is_its_own) {
            runtime.shutdown_background();
        }
    }
}

/// Which HTTP a transport speaks.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Protocol {
    #[default]
    Http1,
    /// HTTP/2: with prior knowledge over plain TCP or a unix socket (h2c), by
    /// ALPN over TLS — a server that doesn't agree to `h2` fails the request.
    Http2,
}

/// A request's body as hyper sends it: whole, or as it is written.
type Body = UnsyncBoxBody<Bytes, Infallible>;

/// Headers as a list, in the order they came.
type Headers = Vec<(String, String)>;
/// An answer's status, headers and body still to read.
type Started = (u16, Headers, Incoming);

fn whole(bytes: Bytes) -> Body {
    Full::new(bytes).boxed_unsync()
}

impl Net {
    pub fn new() -> io::Result<Net> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("overterm-net")
            .enable_all()
            .build()?;
        let tls = tls_config();
        let tls_h2 = tls.clone().map(|config| with_alpn(&config, b"h2"));
        Ok(Net(Arc::new(Shared { runtime: Some(runtime), tls, tls_h2 })))
    }

    /// A server at `address`, its requests' `Host` header `host` (over
    /// HTTP/2, their `:authority`).
    pub fn transport(&self, address: Address, host: impl Into<String>) -> Transport {
        Transport {
            net: self.clone(),
            address,
            host: host.into(),
            limits: Limits::default(),
            protocol: Protocol::Http1,
        }
    }

    fn spawn<F: Future<Output = ()> + Send + 'static>(&self, work: F) {
        if let Some(runtime) = &self.0.runtime {
            runtime.spawn(work);
        }
    }
}

fn tls_config() -> Result<Arc<rustls::ClientConfig>, String> {
    use rustls_platform_verifier::ConfigVerifierExt;
    let mut config =
        rustls::ClientConfig::with_platform_verifier().map_err(|error| error.to_string())?;
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(Arc::new(config))
}

fn with_alpn(config: &Arc<rustls::ClientConfig>, protocol: &[u8]) -> Arc<rustls::ClientConfig> {
    let mut config = (**config).clone();
    config.alpn_protocols = vec![protocol.to_vec()];
    Arc::new(config)
}

/// How long and how much.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// The most of a whole answer kept; past it the request fails.
    pub body: usize,
    /// Until the whole answer is in, or a stream's headers.
    pub timeout: Duration,
}

impl Default for Limits {
    /// 16 MB in 30 seconds.
    fn default() -> Self {
        Limits { body: 16 << 20, timeout: Duration::from_secs(30) }
    }
}

/// One request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub method: http::Method,
    /// With its query, escaped.
    pub path: String,
    pub headers: Vec<(String, String)>,
    pub body: Bytes,
}

impl Request {
    pub fn new(method: http::Method, path: impl Into<String>) -> Request {
        Request { method, path: path.into(), headers: Vec::new(), body: Bytes::new() }
    }

    pub fn get(path: impl Into<String>) -> Request {
        Request::new(http::Method::GET, path)
    }

    #[must_use]
    pub fn header(mut self, name: impl Into<String>, value: impl Into<String>) -> Request {
        self.headers.push((name.into(), value.into()));
        self
    }

    #[must_use]
    pub fn body(mut self, body: impl Into<Bytes>) -> Request {
        self.body = body.into();
        self
    }
}

/// A server, and how requests to it are held.
#[derive(Clone)]
pub struct Transport {
    net: Net,
    address: Address,
    host: String,
    limits: Limits,
    protocol: Protocol,
}

/// A chunk at a time, as they come; fewer than this wait unread, so the
/// server waits too.
const CHUNKS_AHEAD: usize = 8;

impl Transport {
    #[must_use]
    pub fn limits(mut self, limits: Limits) -> Transport {
        self.limits = limits;
        self
    }

    /// Speaking `protocol`: HTTP/2 for gRPC.
    #[must_use]
    pub fn protocol(mut self, protocol: Protocol) -> Transport {
        self.protocol = protocol;
        self
    }

    pub fn address(&self) -> &Address {
        &self.address
    }

    /// The whole answer.
    pub fn send(
        &self,
        request: Request,
        cancel: &Cancel,
    ) -> impl Future<Output = Result<Response, Error>> + Send + 'static + use<> {
        let (answer, answered) = oneshot::channel();
        let (transport, cancel) = (self.clone(), cancel.clone());
        self.net.spawn(async move {
            let result = transport.send_here(request, &cancel).await;
            let _ = answer.send(result);
        });
        async move { answered.await.unwrap_or_else(|_| Err(stopped())) }
    }

    /// [`Transport::send`] on this thread, which waits.
    pub fn send_blocking(&self, request: Request, cancel: &Cancel) -> Result<Response, Error> {
        futures::executor::block_on(self.send(request, cancel))
    }

    async fn send_here(&self, request: Request, cancel: &Cancel) -> Result<Response, Error> {
        let work = async {
            let body = whole(request.body.clone());
            let (status, headers, body) = self.answer(request, body, cancel, false).await?;
            let body = read_bounded(body, self.limits.body).await?;
            Ok(Response { status, headers, body })
        };
        self.bounded(cancel, work).await
    }

    /// Its answer's headers, then its body as it comes, a few chunks ahead at
    /// most: open for hours, it holds no more.
    pub fn stream(
        &self,
        request: Request,
        cancel: &Cancel,
    ) -> impl Future<Output = Result<Stream, Error>> + Send + 'static + use<> {
        let (answer, answered) = oneshot::channel();
        let (transport, cancel) = (self.clone(), cancel.clone());
        self.net.spawn(async move {
            let body = whole(request.body.clone());
            let started =
                transport.bounded(&cancel, transport.answer(request, body, &cancel, false)).await;
            transport.pump(started, &cancel, answer).await;
        });
        async move { answered.await.unwrap_or_else(|_| Err(stopped())) }
    }

    /// A request whose body is written as it goes, and its answer read as it
    /// comes: a gRPC stream's both ways. The answer's headers may wait for
    /// what is written first; [`Transport::limits`]' timeout bounds that wait.
    pub fn duplex(&self, request: Request, cancel: &Cancel) -> Duplex {
        let (outgoing, sent) = mpsc::channel::<Bytes>(CHUNKS_AHEAD);
        let body = StreamBody::new(sent.map(|bytes| Ok::<_, Infallible>(Frame::data(bytes))));
        let (answer, answered) = oneshot::channel();
        let (transport, cancel) = (self.clone(), cancel.clone());
        self.net.spawn(async move {
            let started = transport
                .bounded(&cancel, transport.answer(request, body.boxed_unsync(), &cancel, false))
                .await;
            transport.pump(started, &cancel, answer).await;
        });
        Duplex {
            writer: BodyWriter { outgoing, _net: self.net.clone() },
            answer: Answer { answered, _net: self.net.clone() },
        }
    }

    /// An answer's body handed over as it comes, its trailers kept.
    async fn pump(
        &self,
        started: Result<Started, Error>,
        cancel: &Cancel,
        answer: oneshot::Sender<Result<Stream, Error>>,
    ) {
        let (status, headers, mut body) = match started {
            Ok(started) => started,
            Err(error) => {
                let _ = answer.send(Err(error));
                return;
            }
        };
        let (mut chunks, received) = mpsc::channel(CHUNKS_AHEAD);
        let trailers = Arc::new(Mutex::new(None));
        let stream = Stream {
            status,
            headers,
            chunks: received,
            cancel: cancel.clone(),
            lines: Lines::new(),
            queued: VecDeque::new(),
            ended: false,
            trailers: trailers.clone(),
            _net: self.net.clone(),
        };
        if answer.send(Ok(stream)).is_err() {
            return;
        }
        loop {
            let frame = tokio::select! {
                () = cancel.cancelled() => break,
                frame = body.frame() => frame,
            };
            let item = match frame {
                None => break,
                Some(Err(error)) => Err(Error::Broken(format!("the answer broke off: {error}"))),
                Some(Ok(frame)) => match frame.into_data() {
                    Ok(data) => Ok(data),
                    Err(frame) => {
                        if let Ok(map) = frame.into_trailers() {
                            *trailers.lock().unwrap_or_else(PoisonError::into_inner) =
                                Some(header_list(&map));
                        }
                        continue;
                    }
                },
            };
            let failed = item.is_err();
            if chunks.send(item).await.is_err() || failed {
                break;
            }
        }
    }

    /// [`Transport::stream`] on this thread, which waits for the headers.
    pub fn stream_blocking(&self, request: Request, cancel: &Cancel) -> Result<Stream, Error> {
        futures::executor::block_on(self.stream(request, cancel))
    }

    /// The connection switched to another protocol (`101`): what Docker's
    /// attach and exec speak. The request says which, `Upgrade: tcp`.
    pub fn upgrade(
        &self,
        request: Request,
        cancel: &Cancel,
    ) -> impl Future<Output = Result<Upgraded, Error>> + Send + 'static + use<> {
        let (answer, answered) = oneshot::channel();
        let (transport, cancel) = (self.clone(), cancel.clone());
        self.net.spawn(async move {
            let upgraded = transport.bounded(&cancel, transport.switch(request, &cancel)).await;
            let (headers, io) = match upgraded {
                Ok(upgraded) => upgraded,
                Err(error) => {
                    let _ = answer.send(Err(error));
                    return;
                }
            };
            let (mut reader, mut writer) = tokio::io::split(io);
            let (mut incoming, received) = mpsc::channel(CHUNKS_AHEAD);
            let (outgoing, mut sent) = mpsc::channel::<Bytes>(CHUNKS_AHEAD);
            let reading_cancel = cancel.clone();
            tokio::spawn(async move {
                let mut buffer = vec![0; 64 << 10];
                loop {
                    let read = tokio::select! {
                        () = reading_cancel.cancelled() => break,
                        read = reader.read(&mut buffer) => read,
                    };
                    let item = match read {
                        Ok(0) => break,
                        Ok(count) => Ok(Bytes::copy_from_slice(&buffer[..count])),
                        Err(error) => {
                            Err(Error::Broken(format!("the connection broke off: {error}")))
                        }
                    };
                    let failed = item.is_err();
                    if incoming.send(item).await.is_err() || failed {
                        break;
                    }
                }
            });
            tokio::spawn(async move {
                while let Some(bytes) = sent.next().await {
                    if writer.write_all(&bytes).await.is_err() || writer.flush().await.is_err() {
                        break;
                    }
                }
                let _ = writer.shutdown().await;
            });
            let _ = answer.send(Ok(Upgraded {
                headers,
                incoming: received,
                outgoing,
                cancel,
                split: false,
            }));
        });
        async move { answered.await.unwrap_or_else(|_| Err(stopped())) }
    }

    pub fn upgrade_blocking(&self, request: Request, cancel: &Cancel) -> Result<Upgraded, Error> {
        futures::executor::block_on(self.upgrade(request, cancel))
    }

    async fn switch(
        &self,
        request: Request,
        cancel: &Cancel,
    ) -> Result<(Vec<(String, String)>, TokioIo<hyper::upgrade::Upgraded>), Error> {
        if self.protocol == Protocol::Http2 {
            return Err(Error::Broken("HTTP/2 switches to no other protocol".to_owned()));
        }
        let mut sender = self.connect(true).await?;
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let body = whole(request.body.clone());
        let response = sender.send_request(self.build(request, body)?).await.map_err(broken)?;
        let status = response.status().as_u16();
        if status != 101 {
            return Err(Error::NotUpgraded { status });
        }
        let headers = header_list(response.headers());
        let upgraded = hyper::upgrade::on(response).await.map_err(broken)?;
        Ok((headers, TokioIo::new(upgraded)))
    }

    /// `work`, given up at a cancel or at the timeout.
    async fn bounded<T>(
        &self,
        cancel: &Cancel,
        work: impl Future<Output = Result<T, Error>>,
    ) -> Result<T, Error> {
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        tokio::select! {
            () = cancel.cancelled() => Err(Error::Cancelled),
            done = tokio::time::timeout(self.limits.timeout, work) => done.unwrap_or(Err(Error::TimedOut)),
        }
    }

    /// The answer's status, headers and body still to read. Nothing is sent
    /// once the request is cancelled.
    async fn answer(
        &self,
        request: Request,
        body: Body,
        cancel: &Cancel,
        upgrades: bool,
    ) -> Result<Started, Error> {
        let mut sender = self.connect(upgrades).await?;
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let response = sender.send_request(self.build(request, body)?).await.map_err(broken)?;
        let (parts, body) = response.into_parts();
        Ok((parts.status.as_u16(), header_list(&parts.headers), body))
    }

    fn build(&self, request: Request, body: Body) -> Result<http::Request<Body>, Error> {
        let mut builder = http::Request::builder().method(request.method);
        builder = match self.protocol {
            Protocol::Http1 => builder.uri(&request.path).header(http::header::HOST, &self.host),
            // HTTP/2 says the server in the request's own `:scheme` and
            // `:authority`, not a header.
            Protocol::Http2 => {
                let scheme = match self.address {
                    Address::Tls { .. } | Address::TlsWith { .. } => "https",
                    _ => "http",
                };
                builder.uri(format!("{scheme}://{}{}", self.host, request.path))
            }
        };
        for (name, value) in &request.headers {
            builder = builder.header(name, value);
        }
        builder
            .body(body)
            .map_err(|error| Error::Broken(format!("the request can't be made: {error}")))
    }

    async fn connect(&self, upgrades: bool) -> Result<Sender, Error> {
        let protocol = self.protocol;
        match &self.address {
            Address::Tcp { host, port } => {
                let stream = tcp(host, *port).await?;
                let _ = stream.set_nodelay(true);
                handshake(stream, upgrades, protocol).await
            }
            Address::Tls { host, port } => {
                let tls = match protocol {
                    Protocol::Http1 => &self.net.0.tls,
                    Protocol::Http2 => &self.net.0.tls_h2,
                };
                let config = tls.clone().map_err(|why| {
                    Error::Broken(format!("the system's certificates can't be read: {why}"))
                })?;
                let stream = tcp(host, *port).await?;
                let name =
                    rustls::pki_types::ServerName::try_from(host.clone()).map_err(|error| {
                        Error::Broken(format!("{host} can't be a TLS server's name: {error}"))
                    })?;
                let tls = tokio_rustls::TlsConnector::from(config)
                    .connect(name, stream)
                    .await
                    .map_err(|error| Error::Broken(format!("TLS with {host} failed: {error}")))?;
                agreed(&tls, host, protocol)?;
                handshake(tls, upgrades, protocol).await
            }
            Address::TlsWith { host, port, name, config } => {
                let mut config = config.clone();
                if config.alpn_protocols.is_empty() {
                    let asked: &[u8] = match protocol {
                        Protocol::Http1 => b"http/1.1",
                        Protocol::Http2 => b"h2",
                    };
                    Arc::make_mut(&mut config).alpn_protocols = vec![asked.to_vec()];
                }
                let stream = tcp(host, *port).await?;
                let _ = stream.set_nodelay(true);
                let server =
                    rustls::pki_types::ServerName::try_from(name.clone()).map_err(|error| {
                        Error::Broken(format!("{name} can't be a TLS server's name: {error}"))
                    })?;
                let tls = tokio_rustls::TlsConnector::from(config)
                    .connect(server, stream)
                    .await
                    .map_err(|error| Error::Broken(format!("TLS with {host} failed: {error}")))?;
                agreed(&tls, host, protocol)?;
                handshake(tls, upgrades, protocol).await
            }
            Address::Unix(path) => unix(path, upgrades, protocol).await,
            Address::Found(finder) => {
                // A finder may block (an ssh forward opening): never on the
                // runtime's own threads.
                let finder = finder.clone();
                let path = tokio::task::spawn_blocking(move || finder())
                    .await
                    .map_err(|_| Error::Unreachable("couldn't find the socket".to_owned()))?
                    .map_err(|error| Error::Unreachable(error.to_string()))?;
                unix(&path, upgrades, protocol).await
            }
            Address::Pipe(path) => pipe(path, upgrades, protocol).await,
        }
    }
}

/// How long a pipe whose every instance is busy is waited for.
#[cfg(windows)]
const PIPE_BUSY_WAIT: Duration = Duration::from_secs(2);

/// A named pipe's client end. Every instance busy, it is tried again for a
/// while, as Docker's own client does; told apart by the system's number,
/// never its words.
#[cfg(windows)]
async fn pipe(path: &str, upgrades: bool, protocol: Protocol) -> Result<Sender, Error> {
    use tokio::net::windows::named_pipe::ClientOptions;
    const ERROR_FILE_NOT_FOUND: i32 = 2;
    const ERROR_PIPE_BUSY: i32 = 231;
    let start = std::time::Instant::now();
    let client = loop {
        match ClientOptions::new().open(path) {
            Ok(client) => break client,
            Err(error)
                if error.raw_os_error() == Some(ERROR_PIPE_BUSY)
                    && start.elapsed() < PIPE_BUSY_WAIT =>
            {
                tokio::time::sleep(Duration::from_millis(50)).await;
            }
            Err(error) if error.raw_os_error() == Some(ERROR_FILE_NOT_FOUND) => {
                return Err(Error::Refused(format!("no server at {path}: {error}")));
            }
            Err(error) => return Err(Error::Unreachable(format!("no server at {path}: {error}"))),
        }
    };
    handshake(client, upgrades, protocol).await
}

#[cfg(not(windows))]
async fn pipe(path: &str, _: bool, _: Protocol) -> Result<Sender, Error> {
    Err(Error::Unreachable(format!(
        "{path} is a Windows named pipe: there are none on this system"
    )))
}

/// Told apart by what the system answered, never by its words: those are in
/// the person's language on Windows.
async fn tcp(host: &str, port: u16) -> Result<tokio::net::TcpStream, Error> {
    let said = |error: io::Error| format!("couldn't reach {host}:{port}: {error}");
    let found = tokio::net::lookup_host((host, port)).await;
    let addresses: Vec<_> = found.map_err(|error| Error::NoHost(said(error)))?.collect();
    let reached = first_of(addresses, tokio::net::TcpStream::connect).await;
    reached.map_err(|error| match error.kind() {
        io::ErrorKind::ConnectionRefused => Error::Refused(said(error)),
        _ => Error::Unreachable(said(error)),
    })
}

/// How long an address is tried alone before the next one is tried beside it.
const ALONE: Duration = Duration::from_millis(250);

/// The first of a host's addresses that is reached. Windows takes two seconds to say that
/// nobody listens on one of its own, and `localhost` is `::1` before it is `127.0.0.1`:
/// one after the other, a server there was given up before it was asked.
async fn first_of<T, F: Future<Output = io::Result<T>>>(
    addresses: Vec<std::net::SocketAddr>,
    connect: impl Fn(std::net::SocketAddr) -> F,
) -> io::Result<T> {
    let mut left = addresses.into_iter();
    let mut tried = futures::stream::FuturesUnordered::new();
    let mut error = io::Error::new(io::ErrorKind::NotFound, "it has no address");
    loop {
        let next = left.next();
        let is_last = next.is_none();
        tried.extend(next.map(&connect));
        tokio::select! {
            answer = tried.next() => match answer {
                Some(Ok(reached)) => return Ok(reached),
                Some(Err(why)) => error = why,
                None => return Err(error),
            },
            () = tokio::time::sleep(ALONE), if !is_last => {}
        }
    }
}

/// Over TLS, HTTP/2 only where the server agreed to it by ALPN.
fn agreed<T>(
    tls: &tokio_rustls::client::TlsStream<T>,
    host: &str,
    protocol: Protocol,
) -> Result<(), Error> {
    if protocol == Protocol::Http2 && tls.get_ref().1.alpn_protocol() != Some(b"h2") {
        return Err(Error::Broken(format!("{host} doesn't speak HTTP/2 over TLS")));
    }
    Ok(())
}

/// A connection's sending end, in either HTTP.
enum Sender {
    Http1(http1::SendRequest<Body>),
    Http2(http2::SendRequest<Body>),
}

impl Sender {
    async fn send_request(
        &mut self,
        request: http::Request<Body>,
    ) -> Result<http::Response<Incoming>, hyper::Error> {
        match self {
            Sender::Http1(sender) => sender.send_request(request).await,
            Sender::Http2(sender) => sender.send_request(request).await,
        }
    }
}

fn header_list(headers: &http::HeaderMap) -> Vec<(String, String)> {
    headers
        .iter()
        .map(|(name, value)| {
            (name.as_str().to_owned(), String::from_utf8_lossy(value.as_bytes()).into_owned())
        })
        .collect()
}

async fn unix(path: &std::path::Path, upgrades: bool, protocol: Protocol) -> Result<Sender, Error> {
    let stream = local(path)
        .await
        .map_err(|error| Error::Unreachable(format!("no server at {}: {error}", path.display())))?;
    handshake(stream, upgrades, protocol).await
}

#[cfg(unix)]
async fn local(path: &std::path::Path) -> io::Result<tokio::net::UnixStream> {
    tokio::net::UnixStream::connect(path).await
}

/// Windows has such sockets, and tokio no name for them. Once it is connected it is one like
/// TCP's: what waits for those asks the system of the socket, and never of its address.
#[cfg(windows)]
async fn local(path: &std::path::Path) -> io::Result<tokio::net::TcpStream> {
    use socket2::{Domain, SockAddr, Socket, Type};
    let address = SockAddr::unix(path)?;
    let connects = move || {
        let socket = Socket::new(Domain::UNIX, Type::STREAM, None)?;
        socket.connect(&address)?;
        socket.set_nonblocking(true)?;
        Ok::<_, io::Error>(socket)
    };
    // It is there or it isn't, but the runtime's own threads wait for nothing.
    let socket = tokio::task::spawn_blocking(connects).await.map_err(io::Error::other)??;
    tokio::net::TcpStream::from_std(socket.into())
}

async fn handshake<T>(io: T, upgrades: bool, protocol: Protocol) -> Result<Sender, Error>
where
    T: AsyncRead + AsyncWrite + Send + Unpin + 'static,
{
    if protocol == Protocol::Http2 {
        let (sender, connection) =
            http2::handshake(TokioExecutor::new(), TokioIo::new(io)).await.map_err(broken)?;
        tokio::spawn(async move {
            let _ = connection.await;
        });
        return Ok(Sender::Http2(sender));
    }
    let (sender, connection) = http1::handshake(TokioIo::new(io)).await.map_err(broken)?;
    // The connection lives while the request does: it ends with it.
    if upgrades {
        tokio::spawn(async move {
            let _ = connection.with_upgrades().await;
        });
    } else {
        tokio::spawn(async move {
            let _ = connection.await;
        });
    }
    Ok(Sender::Http1(sender))
}

async fn read_bounded(mut body: Incoming, limit: usize) -> Result<Vec<u8>, Error> {
    let mut out = Vec::new();
    while let Some(frame) = body.frame().await {
        let frame =
            frame.map_err(|error| Error::Broken(format!("the answer broke off: {error}")))?;
        if let Ok(data) = frame.into_data() {
            if out.len() + data.len() > limit {
                return Err(Error::TooLarge { limit });
            }
            out.extend_from_slice(&data);
        }
    }
    Ok(out)
}

fn broken(error: hyper::Error) -> Error {
    Error::Broken(format!("the server's answer isn't HTTP, or broke off: {error}"))
}

fn stopped() -> Error {
    Error::Broken("the network's threads stopped".to_owned())
}

/// An answer read as it comes. Dropped, its connection closes.
pub struct Stream {
    pub status: u16,
    pub headers: Vec<(String, String)>,
    chunks: mpsc::Receiver<Result<Bytes, Error>>,
    cancel: Cancel,
    lines: Lines,
    queued: VecDeque<Line>,
    ended: bool,
    trailers: Arc<Mutex<Option<Headers>>>,
    /// What carries it lives as long as it does.
    _net: Net,
}

impl Stream {
    /// The trailers the answer ended with (gRPC's status), once it has ended;
    /// `None` before, or when it sent none.
    pub fn trailers(&self) -> Option<Vec<(String, String)>> {
        self.trailers.lock().unwrap_or_else(PoisonError::into_inner).clone()
    }

    /// The next chunk; `None` at the end.
    pub async fn next(&mut self) -> Option<Result<Bytes, Error>> {
        self.chunks.next().await
    }

    pub fn next_blocking(&mut self) -> Option<Result<Bytes, Error>> {
        futures::executor::block_on(self.next())
    }

    /// The next line, without its line end; one past [`crate::lines::LONGEST`]
    /// is cut. `None` at the end.
    pub async fn next_line(&mut self) -> Option<Result<Line, Error>> {
        loop {
            if let Some(line) = self.queued.pop_front() {
                return Some(Ok(line));
            }
            if self.ended {
                return None;
            }
            match self.chunks.next().await {
                Some(Ok(chunk)) => self.queued.extend(self.lines.push(&chunk)),
                Some(Err(error)) => return Some(Err(error)),
                None => {
                    self.ended = true;
                    self.queued.extend(self.lines.finish());
                }
            }
        }
    }

    pub fn next_line_blocking(&mut self) -> Option<Result<Line, Error>> {
        futures::executor::block_on(self.next_line())
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

/// A request written as it goes ([`Transport::duplex`]) and its answer.
pub struct Duplex {
    pub writer: BodyWriter,
    pub answer: Answer,
}

/// A request's body, written a chunk at a time. Dropped or
/// [`finish`](Self::finish)ed, the body ends.
pub struct BodyWriter {
    outgoing: mpsc::Sender<Bytes>,
    _net: Net,
}

impl BodyWriter {
    /// Sends `bytes`, waiting while the server is behind.
    pub async fn write(&mut self, bytes: impl Into<Bytes>) -> Result<(), Error> {
        self.outgoing
            .send(bytes.into())
            .await
            .map_err(|_| Error::Broken("the request is closed".to_owned()))
    }

    pub fn write_blocking(&mut self, bytes: impl Into<Bytes>) -> Result<(), Error> {
        futures::executor::block_on(self.write(bytes))
    }

    /// Ends the body: nothing more will be written.
    pub fn finish(mut self) {
        self.outgoing.close_channel();
    }
}

/// A duplex request's answer, to wait for.
pub struct Answer {
    answered: oneshot::Receiver<Result<Stream, Error>>,
    _net: Net,
}

impl Answer {
    /// Its headers, then its body as it comes.
    pub async fn wait(self) -> Result<Stream, Error> {
        self.answered.await.unwrap_or_else(|_| Err(stopped()))
    }

    pub fn wait_blocking(self) -> Result<Stream, Error> {
        futures::executor::block_on(self.wait())
    }
}

/// A connection switched to another protocol: bytes both ways. Dropped, it closes.
pub struct Upgraded {
    /// The `101`'s headers: what the server agreed to (a WebSocket's
    /// `Sec-WebSocket-Accept` and subprotocol).
    pub headers: Vec<(String, String)>,
    incoming: mpsc::Receiver<Result<Bytes, Error>>,
    outgoing: mpsc::Sender<Bytes>,
    cancel: Cancel,
    /// Taken apart by `split`: its reader closes the connection now.
    split: bool,
}

/// An upgraded connection's reading end. Dropped, the connection closes.
pub struct UpgradedReader {
    incoming: mpsc::Receiver<Result<Bytes, Error>>,
    cancel: Cancel,
}

impl UpgradedReader {
    /// What came in next; `None` once the other side closed.
    pub async fn read(&mut self) -> Option<Result<Bytes, Error>> {
        self.incoming.next().await
    }

    pub fn read_blocking(&mut self) -> Option<Result<Bytes, Error>> {
        futures::executor::block_on(self.read())
    }

    /// Closes the connection, both ends.
    pub fn close(&self) {
        self.cancel.cancel();
    }
}

impl Drop for UpgradedReader {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

/// An upgraded connection's writing end, for as many writers as need it.
#[derive(Clone)]
pub struct UpgradedWriter {
    outgoing: mpsc::Sender<Bytes>,
}

impl UpgradedWriter {
    /// Sends `bytes`, waiting while the connection is behind.
    pub async fn write(&mut self, bytes: impl Into<Bytes>) -> Result<(), Error> {
        self.outgoing
            .send(bytes.into())
            .await
            .map_err(|_| Error::Broken("the connection is closed".to_owned()))
    }

    pub fn write_blocking(&mut self, bytes: impl Into<Bytes>) -> Result<(), Error> {
        futures::executor::block_on(self.write(bytes))
    }
}

impl Upgraded {
    /// Its two ends, to read on one thread and write from others; the
    /// connection closes when the reader goes.
    pub fn split(mut self) -> (UpgradedReader, UpgradedWriter) {
        let incoming = std::mem::replace(&mut self.incoming, mpsc::channel(1).1);
        let reader = UpgradedReader { incoming, cancel: self.cancel.clone() };
        let writer = UpgradedWriter { outgoing: self.outgoing.clone() };
        self.split = true;
        (reader, writer)
    }

    /// What came in next; `None` once the other side closed.
    pub async fn read(&mut self) -> Option<Result<Bytes, Error>> {
        self.incoming.next().await
    }

    pub fn read_blocking(&mut self) -> Option<Result<Bytes, Error>> {
        futures::executor::block_on(self.read())
    }

    /// Sends `bytes`, waiting while the connection is behind.
    pub async fn write(&mut self, bytes: impl Into<Bytes>) -> Result<(), Error> {
        self.outgoing
            .send(bytes.into())
            .await
            .map_err(|_| Error::Broken("the connection is closed".to_owned()))
    }

    pub fn write_blocking(&mut self, bytes: impl Into<Bytes>) -> Result<(), Error> {
        futures::executor::block_on(self.write(bytes))
    }

    /// Says nothing more will be written; what comes in can still be read.
    pub fn finish_writing(&mut self) {
        self.outgoing.close_channel();
    }
}

impl Drop for Upgraded {
    fn drop(&mut self) {
        if !self.split {
            self.cancel.cancel();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn its_last_request_may_outlive_whoever_asked() {
        let net = Net::new().unwrap();
        let (goes, went) = oneshot::channel::<()>();
        let (says, said) = oneshot::channel();
        let last = net.clone();
        net.spawn(async move {
            let _ = went.await;
            drop(last);
            let _ = says.send(());
        });
        drop(net);
        goes.send(()).unwrap();
        assert!(futures::executor::block_on(said).is_ok(), "it panicked");
    }

    #[test]
    fn an_address_that_says_nothing_keeps_no_other_waiting() {
        let net = Net::new().unwrap();
        let at = |ports: &[u16]| ports.iter().map(|it| ([127, 0, 0, 1], *it).into()).collect();
        // 1 never answers, 2 refuses, anything else is reached.
        let connect = |address: std::net::SocketAddr| async move {
            match address.port() {
                1 => std::future::pending().await,
                2 => Err(io::ErrorKind::ConnectionRefused.into()),
                port => Ok(port),
            }
        };
        let (says, said) = oneshot::channel();
        let asked: [Vec<std::net::SocketAddr>; 5] =
            [at(&[1, 3]), at(&[2, 4, 5]), at(&[1, 2, 6]), at(&[2, 2]), at(&[])];
        net.spawn(async move {
            let mut answers = Vec::new();
            for addresses in asked {
                answers.push(first_of(addresses, connect).await.map_err(|it| it.kind()));
            }
            let _ = says.send(answers);
        });
        let refused = Err(io::ErrorKind::ConnectionRefused);
        let expected = vec![Ok(3), Ok(4), Ok(6), refused, Err(io::ErrorKind::NotFound)];
        assert_eq!(futures::executor::block_on(said).unwrap(), expected);
    }
}
