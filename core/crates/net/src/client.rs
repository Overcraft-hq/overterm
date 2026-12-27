//! Requests, streams and upgrades, done on the [`Net`]'s own threads.

use std::collections::VecDeque;
use std::future::Future;
use std::io;
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use futures::channel::{mpsc, oneshot};
use futures::{SinkExt, StreamExt};
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::client::conn::http1::{self, SendRequest};
use hyper_util::rt::TokioIo;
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
    runtime: tokio::runtime::Runtime,
    /// `Err`: the system's certificates couldn't be read, and why.
    tls: Result<Arc<rustls::ClientConfig>, String>,
}

impl Net {
    pub fn new() -> io::Result<Net> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("overterm-net")
            .enable_all()
            .build()?;
        Ok(Net(Arc::new(Shared { runtime, tls: tls_config() })))
    }

    /// A server at `address`, its requests' `Host` header `host`.
    pub fn transport(&self, address: Address, host: impl Into<String>) -> Transport {
        Transport { net: self.clone(), address, host: host.into(), limits: Limits::default() }
    }

    fn spawn<F: Future<Output = ()> + Send + 'static>(&self, work: F) {
        self.0.runtime.spawn(work);
    }
}

fn tls_config() -> Result<Arc<rustls::ClientConfig>, String> {
    use rustls_platform_verifier::ConfigVerifierExt;
    let mut config =
        rustls::ClientConfig::with_platform_verifier().map_err(|error| error.to_string())?;
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(Arc::new(config))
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
            let (status, headers, body) = self.answer(request, cancel, false).await?;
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
            let started =
                transport.bounded(&cancel, transport.answer(request, &cancel, false)).await;
            let (status, headers, mut body) = match started {
                Ok(started) => started,
                Err(error) => {
                    let _ = answer.send(Err(error));
                    return;
                }
            };
            let (mut chunks, received) = mpsc::channel(CHUNKS_AHEAD);
            let stream = Stream {
                status,
                headers,
                chunks: received,
                cancel: cancel.clone(),
                lines: Lines::new(),
                queued: VecDeque::new(),
                ended: false,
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
                    Some(Err(error)) => {
                        Err(Error::Broken(format!("the answer broke off: {error}")))
                    }
                    Some(Ok(frame)) => match frame.into_data() {
                        Ok(data) => Ok(data),
                        Err(_) => continue,
                    },
                };
                let failed = item.is_err();
                if chunks.send(item).await.is_err() || failed {
                    break;
                }
            }
        });
        async move { answered.await.unwrap_or_else(|_| Err(stopped())) }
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
        let mut sender = self.connect(true).await?;
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let response = sender.send_request(self.build(request)?).await.map_err(broken)?;
        let status = response.status().as_u16();
        if status != 101 {
            return Err(Error::NotUpgraded { status });
        }
        let headers = response
            .headers()
            .iter()
            .map(|(name, value)| {
                (name.as_str().to_owned(), String::from_utf8_lossy(value.as_bytes()).into_owned())
            })
            .collect();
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
        cancel: &Cancel,
        upgrades: bool,
    ) -> Result<(u16, Vec<(String, String)>, Incoming), Error> {
        let mut sender = self.connect(upgrades).await?;
        if cancel.is_cancelled() {
            return Err(Error::Cancelled);
        }
        let response = sender.send_request(self.build(request)?).await.map_err(broken)?;
        let (parts, body) = response.into_parts();
        let headers = parts
            .headers
            .iter()
            .map(|(name, value)| {
                (name.as_str().to_owned(), String::from_utf8_lossy(value.as_bytes()).into_owned())
            })
            .collect();
        Ok((parts.status.as_u16(), headers, body))
    }

    fn build(&self, request: Request) -> Result<http::Request<Full<Bytes>>, Error> {
        let mut builder = http::Request::builder()
            .method(request.method)
            .uri(&request.path)
            .header(http::header::HOST, &self.host);
        for (name, value) in &request.headers {
            builder = builder.header(name, value);
        }
        builder
            .body(Full::new(request.body))
            .map_err(|error| Error::Broken(format!("the request can't be made: {error}")))
    }

    async fn connect(&self, upgrades: bool) -> Result<SendRequest<Full<Bytes>>, Error> {
        match &self.address {
            Address::Tcp { host, port } => {
                let stream = tokio::net::TcpStream::connect((host.as_str(), *port)).await.map_err(
                    |error| Error::Unreachable(format!("couldn't reach {host}:{port}: {error}")),
                )?;
                let _ = stream.set_nodelay(true);
                handshake(stream, upgrades).await
            }
            Address::Tls { host, port } => {
                let config = self.net.0.tls.clone().map_err(|why| {
                    Error::Broken(format!("the system's certificates can't be read: {why}"))
                })?;
                let stream = tokio::net::TcpStream::connect((host.as_str(), *port)).await.map_err(
                    |error| Error::Unreachable(format!("couldn't reach {host}:{port}: {error}")),
                )?;
                let name =
                    rustls::pki_types::ServerName::try_from(host.clone()).map_err(|error| {
                        Error::Broken(format!("{host} can't be a TLS server's name: {error}"))
                    })?;
                let tls = tokio_rustls::TlsConnector::from(config)
                    .connect(name, stream)
                    .await
                    .map_err(|error| Error::Broken(format!("TLS with {host} failed: {error}")))?;
                handshake(tls, upgrades).await
            }
            Address::TlsWith { host, port, name, config } => {
                let mut config = config.clone();
                if config.alpn_protocols.is_empty() {
                    Arc::make_mut(&mut config).alpn_protocols = vec![b"http/1.1".to_vec()];
                }
                let stream = tokio::net::TcpStream::connect((host.as_str(), *port)).await.map_err(
                    |error| Error::Unreachable(format!("couldn't reach {host}:{port}: {error}")),
                )?;
                let _ = stream.set_nodelay(true);
                let server =
                    rustls::pki_types::ServerName::try_from(name.clone()).map_err(|error| {
                        Error::Broken(format!("{name} can't be a TLS server's name: {error}"))
                    })?;
                let tls = tokio_rustls::TlsConnector::from(config)
                    .connect(server, stream)
                    .await
                    .map_err(|error| Error::Broken(format!("TLS with {host} failed: {error}")))?;
                handshake(tls, upgrades).await
            }
            Address::Unix(path) => unix(path, upgrades).await,
            Address::Found(finder) => {
                // A finder may block (an ssh forward opening): never on the
                // runtime's own threads.
                let finder = finder.clone();
                let path = tokio::task::spawn_blocking(move || finder())
                    .await
                    .map_err(|_| Error::Unreachable("couldn't find the socket".to_owned()))?
                    .map_err(|error| Error::Unreachable(error.to_string()))?;
                unix(&path, upgrades).await
            }
        }
    }
}

#[cfg(unix)]
async fn unix(path: &std::path::Path, upgrades: bool) -> Result<SendRequest<Full<Bytes>>, Error> {
    let stream = tokio::net::UnixStream::connect(path)
        .await
        .map_err(|error| Error::Unreachable(format!("no server at {}: {error}", path.display())))?;
    handshake(stream, upgrades).await
}

#[cfg(not(unix))]
async fn unix(path: &std::path::Path, _upgrades: bool) -> Result<SendRequest<Full<Bytes>>, Error> {
    Err(Error::Unreachable(format!(
        "{} is a unix socket, which this system's servers aren't reached by",
        path.display()
    )))
}

async fn handshake<T>(io: T, upgrades: bool) -> Result<SendRequest<Full<Bytes>>, Error>
where
    T: AsyncRead + AsyncWrite + Send + Unpin + 'static,
{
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
    Ok(sender)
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
}

impl Stream {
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
