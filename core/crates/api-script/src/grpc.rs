//! gRPC (Swift's `GRPCConnection`, `GRPCFrameReader`, `GRPCCall`,
//! `GRPCReflection`, `GRPCCompression` and `callGRPC`) over `overterm-net`'s
//! HTTP/2 — no gRPC library: a call is a stream whose headers name the
//! method (`:path`, `content-type: application/grpc`, `te: trailers`, the
//! metadata), each message a DATA piece with gRPC's five-byte prefix, and
//! the answer the same back with `grpc-status` in the trailers (or in the
//! headers alone, "trailers-only", for a call refused at once). TLS by ALPN
//! h2, or h2c to a local server. Messages are encoded and decoded by
//! `overterm_api::protobuf`, from descriptors the server describes by
//! reflection or the caller has.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::thread;
use std::time::{Duration, Instant};

use overterm_api::import::percent_decode;
use overterm_api::protobuf::{self, Reader, Registry, Value, Wire, Writer};
use overterm_net::{Address, BodyWriter, Cancel, Limits, Method, Net, Protocol, Request, Stream};

/// Why a call failed, in words for the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub message: String,
}

impl Failure {
    fn new(message: impl Into<String>) -> Failure {
        Failure { message: message.into() }
    }
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Failure {}

pub use overterm_api::grpc::{Endpoint, Plan, endpoint};

/// gRPC's status codes, as the spec names them.
pub fn status_name(code: i64) -> String {
    const NAMES: [&str; 17] = [
        "OK",
        "CANCELLED",
        "UNKNOWN",
        "INVALID_ARGUMENT",
        "DEADLINE_EXCEEDED",
        "NOT_FOUND",
        "ALREADY_EXISTS",
        "PERMISSION_DENIED",
        "RESOURCE_EXHAUSTED",
        "FAILED_PRECONDITION",
        "ABORTED",
        "OUT_OF_RANGE",
        "UNIMPLEMENTED",
        "INTERNAL",
        "UNAVAILABLE",
        "DATA_LOSS",
        "UNAUTHENTICATED",
    ];
    usize::try_from(code)
        .ok()
        .and_then(|it| NAMES.get(it))
        .map_or_else(|| format!("STATUS {code}"), |it| (*it).to_owned())
}

/// One message with gRPC's five-byte prefix, uncompressed.
pub fn frame(message: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(message.len() + 5);
    out.push(0);
    out.extend_from_slice(&u32::try_from(message.len()).unwrap_or(u32::MAX).to_be_bytes());
    out.extend_from_slice(message);
    out
}

/// What a call says it takes back compressed.
pub const ACCEPTED: &str = "gzip";
/// The most a message may grow to when unpacked: a small message that
/// unpacks to gigabytes is refused once it passes this.
pub const MAX_SIZE: usize = 64 << 20;

/// A message the server compressed with `encoding` (its `grpc-encoding`), unpacked.
pub fn decompress(data: &[u8], encoding: Option<&str>) -> Result<Vec<u8>, String> {
    let name = encoding.unwrap_or_default().trim_matches([' ', '\t']).to_lowercase();
    if name != "gzip" {
        return Err(if name.is_empty() || name == "identity" {
            "The server marked a message compressed without saying how.".into()
        } else {
            format!(
                "The server compressed a message with {name}, which Overterm doesn't read — only gzip."
            )
        });
    }
    gunzip(data, MAX_SIZE)
}

/// A gzip member's contents (RFC 1952): its header and optional fields
/// passed over, the DEFLATE stream unpacked no further than `limit` —
/// whatever the trailer claims, since a server writes that too — then its
/// length checked against the trailer's.
pub fn gunzip(bytes: &[u8], limit: usize) -> Result<Vec<u8>, String> {
    let bad = || "The server's gzip message can't be read.".to_owned();
    if bytes.len() < 18 || bytes[0] != 0x1F || bytes[1] != 0x8B || bytes[2] != 8 {
        return Err(bad());
    }
    let flags = bytes[3];
    let mut index = 10;
    if flags & 0x04 != 0 {
        if index + 2 > bytes.len() {
            return Err(bad());
        }
        index += 2 + usize::from(bytes[index]) + (usize::from(bytes[index + 1]) << 8);
    }
    for flag in [0x08, 0x10] {
        if flags & flag != 0 {
            while index < bytes.len() && bytes[index] != 0 {
                index += 1;
            }
            index += 1;
        }
    }
    if flags & 0x02 != 0 {
        index += 2;
    }
    if index > bytes.len() - 8 {
        return Err(bad());
    }
    let trailer = bytes.len() - 4;
    let size = u32::from_le_bytes([
        bytes[trailer],
        bytes[trailer + 1],
        bytes[trailer + 2],
        bytes[trailer + 3],
    ]);
    let stream = &bytes[index..bytes.len() - 8];
    if size == 0 && stream.len() <= 2 {
        return Ok(Vec::new());
    }
    let unpacked =
        miniz_oxide::inflate::decompress_to_vec_with_limit(stream, limit).map_err(|error| {
            match error.status {
                miniz_oxide::inflate::TINFLStatus::HasMoreOutput => format!(
                    "The server's message unpacks to more than Overterm reads ({} MB).",
                    limit >> 20
                ),
                _ => bad(),
            }
        })?;
    // ISIZE is the length modulo 2^32.
    if u32::try_from(unpacked.len() & 0xFFFF_FFFF).ok() != Some(size) {
        return Err(bad());
    }
    Ok(unpacked)
}

/// Told each message of an answer as it comes.
pub type OnMessage<'a> = &'a dyn Fn(&[u8]);

/// What came back from a call.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reply {
    pub headers: Vec<(String, String)>,
    pub messages: Vec<Vec<u8>>,
    pub status: i64,
    pub status_message: String,
    pub trailers: Vec<(String, String)>,
}

impl Reply {
    pub fn status_name(&self) -> String {
        status_name(self.status)
    }

    /// The status from the trailers — or from the headers, trailers-only:
    /// `grpc-status` as written (anything else is UNKNOWN), `grpc-message`
    /// percent-decoded.
    pub fn finish(&mut self, fields: &[(String, String)]) {
        let field = |name: &str| fields.iter().find(|(it, _)| it == name).map(|(_, v)| v.as_str());
        self.trailers = fields.to_vec();
        self.status = field("grpc-status").and_then(|it| it.parse().ok()).unwrap_or(2);
        let message = field("grpc-message").unwrap_or_default();
        self.status_message = percent_decode(message).unwrap_or_default();
    }
}

/// The messages in an answer's DATA, as their five-byte prefixes say,
/// gzip read.
#[derive(Debug, Default)]
pub struct FrameReader {
    pending: Vec<u8>,
    encoding: Option<String>,
}

impl FrameReader {
    pub fn new(encoding: Option<String>) -> FrameReader {
        FrameReader { pending: Vec::new(), encoding }
    }

    /// The messages `chunk` completes.
    pub fn push(&mut self, chunk: &[u8]) -> Result<Vec<Vec<u8>>, Failure> {
        self.pending.extend_from_slice(chunk);
        let mut out = Vec::new();
        let mut at = 0;
        while self.pending.len() - at >= 5 {
            let compressed = self.pending[at];
            let length = u32::from_be_bytes([
                self.pending[at + 1],
                self.pending[at + 2],
                self.pending[at + 3],
                self.pending[at + 4],
            ]) as usize;
            if self.pending.len() - at < 5 + length {
                break;
            }
            let bytes = &self.pending[at + 5..at + 5 + length];
            let message = if compressed != 0 {
                decompress(bytes, self.encoding.as_deref()).map_err(Failure::new)?
            } else {
                bytes.to_vec()
            };
            out.push(message);
            at += 5 + length;
        }
        self.pending.drain(..at);
        Ok(out)
    }
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers.iter().find(|(it, _)| it.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str())
}

/// A server's gRPC: where it is and how it is trusted. Each call is a
/// request of its own over HTTP/2.
#[derive(Clone)]
pub struct Connection {
    net: Net,
    address: Address,
    pub authority: String,
    pub app_version: String,
}

/// How a TLS server's certificate is checked.
#[derive(Clone, Default)]
pub enum Trust {
    /// The system's certificates.
    #[default]
    System,
    /// Taken as it is: Settings checks no certificate, or the collection
    /// made this host an exception.
    Any,
    /// As this configuration says: a private CA, a client's certificate.
    With(Arc<overterm_net::TlsConfig>),
}

impl Connection {
    pub fn new(net: Net, endpoint: &Endpoint, trust: &Trust) -> Result<Connection, Failure> {
        let host = endpoint.host.trim_start_matches('[').trim_end_matches(']').to_owned();
        let port = endpoint.port;
        let address = match (endpoint.tls, trust) {
            (false, _) => Address::Tcp { host: host.clone(), port },
            (true, Trust::System) => Address::Tls { host: host.clone(), port },
            (true, Trust::Any) => {
                let config =
                    overterm_database_tls::client(&overterm_database_tls::Trust::Any { sni: true })
                        .map_err(Failure::new)?;
                Address::TlsWith { name: host.clone(), host: host.clone(), port, config }
            }
            (true, Trust::With(config)) => Address::TlsWith {
                name: host.clone(),
                host: host.clone(),
                port,
                config: config.clone(),
            },
        };
        let default = if endpoint.tls { 443 } else { 80 };
        let authority = if port == default {
            endpoint.host.clone()
        } else {
            format!("{}:{port}", endpoint.host)
        };
        Ok(Connection { net, address, authority, app_version: "dev".into() })
    }

    fn request(
        &self,
        path: &str,
        metadata: &[(String, String)],
        timeout: Option<Duration>,
    ) -> Request {
        let mut request = Request::new(Method::POST, path)
            .header("content-type", "application/grpc")
            .header("te", "trailers")
            .header("user-agent", format!("overterm-grpc/{}", self.app_version));
        if let Some(timeout) = timeout {
            request = request.header("grpc-timeout", format!("{}S", timeout.as_secs().max(1)));
        }
        request = request.header("grpc-accept-encoding", ACCEPTED);
        for (name, value) in metadata {
            request = request.header(name.to_lowercase(), value.clone());
        }
        request
    }

    fn transport(&self, limit: Duration) -> overterm_net::Transport {
        self.net
            .transport(self.address.clone(), self.authority.clone())
            .protocol(Protocol::Http2)
            .limits(Limits { body: MAX_SIZE, timeout: limit })
    }

    /// One call: the messages sent (then the stream half-closed), every
    /// message that came back and the status. `on_message` hears each as it
    /// arrives — a server stream's, shown as they come.
    pub fn call(
        &self,
        path: &str,
        metadata: &[(String, String)],
        messages: &[Vec<u8>],
        timeout: Duration,
        on_message: Option<OnMessage<'_>>,
    ) -> Result<Reply, Failure> {
        self.call_until(path, metadata, messages, timeout, on_message, &Cancel::new())
    }

    /// [`Connection::call`], given up once `cancel` is: the stream reset,
    /// the call's answer "Cancelled.".
    pub fn call_until(
        &self,
        path: &str,
        metadata: &[(String, String)],
        messages: &[Vec<u8>],
        timeout: Duration,
        on_message: Option<OnMessage<'_>>,
        cancel: &Cancel,
    ) -> Result<Reply, Failure> {
        // The stream's own: its drop cancels it too, so the caller's is
        // only watched.
        let asked = cancel.clone();
        let cancel = Cancel::new();
        // Set when the deadline passed, or the caller cancelled: a cancel
        // alone may be the stream's own, dropped.
        let expired = Arc::new(AtomicBool::new(false));
        let stopped = Arc::new(AtomicBool::new(false));
        let (done, finished) = mpsc::channel::<()>();
        let watchdog = {
            let (cancel, expired, stopped) = (cancel.clone(), expired.clone(), stopped.clone());
            let deadline = Instant::now() + timeout + Duration::from_secs(1);
            thread::Builder::new().name("overterm-grpc-deadline".into()).spawn(move || {
                loop {
                    let left = deadline.saturating_duration_since(Instant::now());
                    match finished.recv_timeout(left.min(Duration::from_millis(50))) {
                        Err(mpsc::RecvTimeoutError::Timeout) if asked.is_cancelled() => {
                            stopped.store(true, Ordering::SeqCst);
                            break cancel.cancel();
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) if left.is_zero() => {
                            expired.store(true, Ordering::SeqCst);
                            break cancel.cancel();
                        }
                        Err(mpsc::RecvTimeoutError::Timeout) => {}
                        _ => break,
                    }
                }
            })
        };
        let duplex = self
            .transport(timeout + Duration::from_secs(1))
            .duplex(self.request(path, metadata, Some(timeout)), &cancel);
        let (mut writer, answer) = (duplex.writer, duplex.answer);
        let result = (|| {
            // A server may answer, and end the stream, before reading what
            // was sent (a status at once): the body then can't be written,
            // but the answer is still the call's. So a write that fails stops
            // the writing and the answer decides; its own failure says why.
            let written =
                messages.iter().all(|message| writer.write_blocking(frame(message)).is_ok());
            if written {
                writer.finish();
            } else {
                drop(writer);
            }
            let mut stream = answer.wait_blocking().map_err(|error| failed(&error))?;
            let mut reply = Reply::default();
            let ended = read_headers(&stream, &mut reply)?;
            if !ended {
                let mut reader =
                    FrameReader::new(header(&reply.headers, "grpc-encoding").map(str::to_owned));
                while let Some(chunk) = stream.next_blocking() {
                    let chunk = chunk.map_err(|error| failed(&error))?;
                    for message in reader.push(&chunk)? {
                        if let Some(on_message) = on_message {
                            on_message(&message);
                        }
                        reply.messages.push(message);
                    }
                }
                if let Some(trailers) = stream.trailers() {
                    reply.finish(&trailers);
                } else {
                    reply.status = 2;
                }
            }
            Ok(reply)
        })();
        let _ = done.send(());
        if watchdog.is_err() {
            return Err(Failure::new("No thread could keep the call's deadline."));
        }
        // A stream cut at the deadline ends as if the server had ended it.
        if expired.load(Ordering::SeqCst) {
            return Err(Failure::new(format!(
                "No answer in {} s (DEADLINE_EXCEEDED).",
                timeout.as_secs()
            )));
        }
        // Cancelled: however the stream ended after, the person ended it.
        if stopped.load(Ordering::SeqCst) {
            return Err(Failure::new("Cancelled."));
        }
        result
    }

    /// A call left open: its headers sent, then each message as the caller
    /// sends it, until it finishes sending (half-close) or cancels — what
    /// comes back told by [`Call::next`] as it arrives. No deadline: the
    /// person ends it.
    pub fn open(&self, path: &str, metadata: &[(String, String)]) -> Call {
        let cancel = Cancel::new();
        // The headers may wait for the first message: as long as the person.
        let duplex = self
            .transport(Duration::from_secs(24 * 3600))
            .duplex(self.request(path, metadata, None), &cancel);
        let (told, events) = mpsc::channel();
        let answer = duplex.answer;
        // Set by `Call::cancel`: the stream's own cancel is also its drop.
        let cancelled = Arc::new(AtomicBool::new(false));
        let reading = cancelled.clone();
        let spawned = thread::Builder::new().name("overterm-grpc-call".into()).spawn(move || {
            let event = match follow(answer, &told) {
                // Cancelled: however the stream ended after that, it was the
                // person who ended it.
                _ if reading.load(Ordering::SeqCst) => CallEvent::Failed("Cancelled.".into()),
                Ok(event) => event,
                Err(failure) => CallEvent::Failed(failure.message),
            };
            let _ = told.send(event);
        });
        if spawned.is_err() {
            cancel.cancel();
        }
        Call {
            writer: Mutex::new(Some(duplex.writer)),
            events: Mutex::new(events),
            cancel,
            cancelled,
        }
    }
}

/// The answer's headers read into `reply`; true when they were all of it
/// (trailers-only).
fn read_headers(stream: &Stream, reply: &mut Reply) -> Result<bool, Failure> {
    reply.headers =
        stream.headers.iter().filter(|(name, _)| !name.starts_with(':')).cloned().collect();
    let has_status = header(&stream.headers, "grpc-status").is_some();
    if stream.status != 200 && !has_status {
        let kind = header(&stream.headers, "content-type").map(|it| format!(" ({it})"));
        return Err(Failure::new(format!(
            "Not a gRPC answer: HTTP {}{}.",
            stream.status,
            kind.unwrap_or_default()
        )));
    }
    if has_status {
        let headers = reply.headers.clone();
        reply.finish(&headers);
        return Ok(true);
    }
    Ok(false)
}

fn failed(error: &overterm_net::Error) -> Failure {
    match error {
        overterm_net::Error::Unreachable(why)
        | overterm_net::Error::Refused(why)
        | overterm_net::Error::NoHost(why) => {
            Failure::new(format!("Couldn't reach the server — {why}."))
        }
        overterm_net::Error::Broken(why) if why.contains("broke off") => {
            Failure::new(format!("The server reset the stream ({why})."))
        }
        overterm_net::Error::Cancelled => Failure::new("Cancelled."),
        other => {
            let text = other.to_string();
            let mut chars = text.chars();
            match chars.next() {
                Some(first) => Failure::new(format!("{}{}.", first.to_uppercase(), chars.as_str())),
                None => Failure::new(text),
            }
        }
    }
}

/// An open call's answer followed, each part told; the event it ended with.
fn follow(
    answer: overterm_net::Answer,
    told: &mpsc::Sender<CallEvent>,
) -> Result<CallEvent, Failure> {
    let mut stream = answer.wait_blocking().map_err(|error| failed(&error))?;
    let mut reply = Reply::default();
    let ended = read_headers(&stream, &mut reply)?;
    let _ = told.send(CallEvent::Headers(reply.headers.clone()));
    if ended {
        return Ok(CallEvent::Ended {
            status: reply.status,
            message: reply.status_message,
            trailers: reply.trailers,
        });
    }
    let mut reader = FrameReader::new(header(&reply.headers, "grpc-encoding").map(str::to_owned));
    while let Some(chunk) = stream.next_blocking() {
        let chunk = chunk.map_err(|error| failed(&error))?;
        for message in reader.push(&chunk)? {
            let _ = told.send(CallEvent::Message(message));
        }
    }
    match stream.trailers() {
        Some(trailers) => {
            reply.finish(&trailers);
            Ok(CallEvent::Ended {
                status: reply.status,
                message: reply.status_message,
                trailers: reply.trailers,
            })
        }
        None => Err(Failure::new("The server closed the stream without a status.")),
    }
}

/// What an open call's server did, in order.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CallEvent {
    Headers(Vec<(String, String)>),
    Message(Vec<u8>),
    Ended { status: i64, message: String, trailers: Vec<(String, String)> },
    Failed(String),
}

/// A call left open: messages sent one at a time, then half-closed or
/// cancelled. Dropped, it is cancelled.
pub struct Call {
    writer: Mutex<Option<BodyWriter>>,
    events: Mutex<mpsc::Receiver<CallEvent>>,
    cancel: Cancel,
    cancelled: Arc<AtomicBool>,
}

impl Call {
    /// Sends one encoded message; nothing once it finished sending.
    pub fn send(&self, message: &[u8]) -> Result<(), Failure> {
        let mut writer = self.writer.lock().unwrap_or_else(PoisonError::into_inner);
        let Some(writer) = writer.as_mut() else {
            return Err(Failure::new("The call finished sending."));
        };
        writer.write_blocking(frame(message)).map_err(|error| failed(&error))
    }

    /// Half-closes: no more messages, the server's answer awaited.
    pub fn finish(&self) {
        if let Some(writer) = self.writer.lock().unwrap_or_else(PoisonError::into_inner).take() {
            writer.finish();
        }
    }

    /// Ends it: the stream reset. The writer goes only after: dropped, it
    /// ends the request's body, a half-close — the server told the call is
    /// done sending, which it may finish and answer `OK` before the reset.
    pub fn cancel(&self) {
        self.cancelled.store(true, Ordering::SeqCst);
        self.cancel.cancel();
        self.writer.lock().unwrap_or_else(PoisonError::into_inner).take();
    }

    /// What came next, waiting `timeout` at most; `None` when nothing came,
    /// or once the call is over and everything was told.
    pub fn next(&self, timeout: Duration) -> Option<CallEvent> {
        self.events.lock().unwrap_or_else(PoisonError::into_inner).recv_timeout(timeout).ok()
    }
}

impl Drop for Call {
    fn drop(&mut self) {
        self.cancel();
    }
}

// MARK: Reflection

/// gRPC server reflection, v1 then v1alpha: a server's services, then the
/// files that declare them and what they import.
pub mod reflection {
    use super::*;

    pub const PATHS: [&str; 2] = [
        "/grpc.reflection.v1.ServerReflection/ServerReflectionInfo",
        "/grpc.reflection.v1alpha.ServerReflection/ServerReflectionInfo",
    ];

    /// A ServerReflectionRequest: `list_services` (7),
    /// `file_containing_symbol` (4) or `file_by_filename` (3).
    pub fn request(field: u64, text: &str) -> Vec<u8> {
        let mut writer = Writer::default();
        writer.field(field, text.as_bytes());
        writer.data
    }

    #[derive(Clone, Debug, Default, PartialEq, Eq)]
    pub struct Response {
        pub services: Vec<String>,
        pub files: Vec<Vec<u8>>,
        pub error: Option<String>,
    }

    fn each(
        data: &[u8],
        mut on: impl FnMut(u64, &[u8]) -> Result<(), protobuf::Failure>,
    ) -> Result<(), protobuf::Failure> {
        let mut reader = Reader::new(data);
        while let Some((number, wire)) = reader.tag()? {
            if wire == Wire::LengthDelimited {
                let bytes = reader.bytes()?;
                on(number, bytes)?;
            } else {
                reader.skip(wire)?;
            }
        }
        Ok(())
    }

    /// A ServerReflectionResponse: its service names, its files' bytes, its error.
    pub fn response(data: &[u8]) -> Result<Response, Failure> {
        let mut out = Response::default();
        let read = each(data, |number, bytes| match number {
            4 => each(bytes, |field, file| {
                if field == 1 {
                    out.files.push(file.to_vec());
                }
                Ok(())
            }),
            6 => each(bytes, |field, service| {
                if field == 1 {
                    each(service, |inner, name| {
                        if inner == 1 {
                            out.services.push(String::from_utf8_lossy(name).into_owned());
                        }
                        Ok(())
                    })?;
                }
                Ok(())
            }),
            7 => {
                let mut message = String::new();
                each(bytes, |field, text| {
                    if field == 2 {
                        message = String::from_utf8_lossy(text).into_owned();
                    }
                    Ok(())
                })?;
                out.error = Some(message);
                Ok(())
            }
            _ => Ok(()),
        });
        read.map_err(|error| Failure::new(error.to_string()))?;
        Ok(out)
    }

    /// Everything the server describes, read into a registry.
    pub fn registry(
        connection: &Connection,
        metadata: &[(String, String)],
        prefix: &str,
    ) -> Result<Registry, Failure> {
        let timeout = Duration::from_secs(15);
        let mut last = "The server has no reflection.".to_owned();
        for path in PATHS {
            let path = format!("{prefix}{path}");
            let listed = connection.call(&path, metadata, &[request(7, "")], timeout, None)?;
            if listed.status != 0 {
                // UNIMPLEMENTED: the other version.
                if listed.status == 12 {
                    last = "The server has no reflection (UNIMPLEMENTED) — give the request a .proto file.".into();
                    continue;
                }
                return Err(Failure::new(format!(
                    "Reflection: {} {}",
                    listed.status_name(),
                    listed.status_message
                )));
            }
            let mut services = Vec::new();
            for message in &listed.messages {
                services.extend(response(message)?.services);
            }
            services.retain(|it| !it.starts_with("grpc.reflection."));
            let asked: Vec<Vec<u8>> = services.iter().map(|it| request(4, it)).collect();
            let found = connection.call(&path, metadata, &asked, timeout, None)?;
            let mut files: Vec<protobuf::File> = Vec::new();
            let add =
                |files: &mut Vec<protobuf::File>, messages: &[Vec<u8>]| -> Result<bool, Failure> {
                    let mut added = false;
                    for message in messages {
                        for bytes in response(message)?.files {
                            let file = protobuf::file(&bytes)
                                .map_err(|it| Failure::new(it.to_string()))?;
                            match files.iter_mut().find(|it| it.name == file.name) {
                                Some(kept) => *kept = file,
                                None => {
                                    files.push(file);
                                    added = true;
                                }
                            }
                        }
                    }
                    Ok(added)
                };
            add(&mut files, &found.messages)?;
            // What they import and the server didn't send yet, asked by name.
            for _ in 0..4 {
                let mut missing: Vec<String> = files
                    .iter()
                    .flat_map(|it| it.dependencies.iter().cloned())
                    .filter(|name| !files.iter().any(|it| it.name == *name))
                    .collect();
                missing.sort();
                missing.dedup();
                if missing.is_empty() {
                    break;
                }
                let asked: Vec<Vec<u8>> = missing.iter().map(|it| request(3, it)).collect();
                let more = connection.call(&path, metadata, &asked, timeout, None)?;
                if !add(&mut files, &more.messages)? {
                    break;
                }
            }
            files.sort_by(|a, b| a.name.cmp(&b.name));
            return Ok(Registry::new(&files));
        }
        Err(Failure::new(last))
    }
}

// MARK: A call, start to end

/// What a call gave back.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Outcome {
    pub method: String,
    pub kind: String,
    pub sent: Vec<Value>,
    pub received: Vec<Value>,
    pub status: Option<i64>,
    pub status_message: String,
    pub headers: Vec<String>,
    pub trailers: Vec<String>,
    pub duration: Duration,
}

impl Outcome {
    pub fn status_name(&self) -> String {
        self.status.map(status_name).unwrap_or_default()
    }

    pub fn succeeded(&self) -> bool {
        self.status == Some(0)
    }
}

/// A connection to `plan`'s server, its client certificate presented if it
/// has one, and the path prefix its address gives the methods.
pub fn connect(net: &Net, plan: &Plan) -> Result<(Connection, String), Failure> {
    let endpoint = endpoint(&plan.address)
        .ok_or_else(|| Failure::new(format!("The URL isn't an address: “{}”.", plan.address)))?;
    let trust = match &plan.client_certificate {
        // A client certificate only over TLS, presented when the server asks.
        Some(source) if endpoint.tls => {
            let identity = crate::identity::load(source).map_err(|it| Failure::new(it.message))?;
            let checked = if plan.verify_tls {
                overterm_database_tls::Trust::System
            } else {
                overterm_database_tls::Trust::Any { sni: true }
            };
            let config = crate::identity::tls(&checked, Some(&identity))
                .map_err(|it| Failure::new(it.message))?;
            Trust::With(config)
        }
        _ if plan.verify_tls => Trust::System,
        _ => Trust::Any,
    };
    let connection = Connection::new(net.clone(), &endpoint, &trust)?;
    Ok((connection, endpoint.prefix))
}

/// `plan`'s method in `registry`, or why not.
fn method_of(plan: &Plan, registry: &Registry) -> Result<protobuf::Method, Failure> {
    if plan.method.is_empty() {
        return Err(Failure::new("Pick a method."));
    }
    match registry.method(&plan.method) {
        Some((_, method)) => Ok(method.clone()),
        None => Err(Failure::new(format!(
            "The server has no method {} — it has {}.",
            plan.method,
            registry.paths().join(", ")
        ))),
    }
}

/// A call of `plan` held open (Swift's `GRPCStreamSession.open`): its
/// schema (`known`, else read by reflection), its method, the call.
pub struct Opened {
    pub call: Call,
    pub registry: Registry,
    pub method: protobuf::Method,
}

/// Opens `plan`'s call, sending nothing yet: the caller sends each message
/// encoded by `method.input`, then finishes — or cancels.
pub fn open(net: &Net, plan: &Plan, known: Option<Registry>) -> Result<Opened, Failure> {
    let (connection, prefix) = connect(net, plan)?;
    let registry = match known {
        Some(registry) => registry,
        None => reflection::registry(&connection, &plan.metadata, &prefix)?,
    };
    let method = method_of(plan, &registry)?;
    let call = connection.open(&format!("{prefix}{}", plan.method), &plan.metadata);
    Ok(Opened { call, registry, method })
}

/// One call of `plan`, start to end: its schema (`known`, else read by
/// reflection), its messages encoded by the method's input type, the
/// replies decoded by its output type, each told to `received` as it comes.
/// Given up once `cancel` is.
pub fn call(
    net: &Net,
    plan: &Plan,
    known: Option<Registry>,
    timeout: Duration,
    received: Option<&dyn Fn(&Value)>,
    cancel: &Cancel,
) -> Result<(Outcome, Registry), Failure> {
    let started = Instant::now();
    let (connection, prefix) = connect(net, plan)?;
    let registry = match known {
        Some(registry) => registry,
        None => reflection::registry(&connection, &plan.metadata, &prefix)?,
    };
    if cancel.is_cancelled() {
        return Err(Failure::new("Cancelled."));
    }
    let method = method_of(plan, &registry)?;
    // One message for a unary call or a server stream; every one for the rest.
    let messages: Vec<Value> = if method.client_streaming {
        plan.messages.iter().map(Value::from_json).collect()
    } else {
        plan.messages.iter().take(1).map(Value::from_json).collect()
    };
    let to_send =
        if messages.is_empty() { vec![Value::Object(Vec::new())] } else { messages.clone() };
    let encoded = to_send
        .iter()
        .map(|it| protobuf::encode(it, &method.input, &registry))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| Failure::new(error.to_string()))?;
    let output = method.output.clone();
    let decode = |data: &[u8]| {
        protobuf::decode(data, &output, &registry)
            .unwrap_or_else(|_| Value::String(protobuf::base64(data)))
    };
    let tell = |data: &[u8]| {
        if let Some(received) = received {
            received(&decode(data));
        }
    };
    let reply = connection.call_until(
        &format!("{prefix}{}", plan.method),
        &plan.metadata,
        &encoded,
        timeout,
        Some(&tell),
        cancel,
    )?;
    let replies = reply
        .messages
        .iter()
        .map(|it| protobuf::decode(it, &output, &registry))
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| Failure::new(error.to_string()))?;
    let outcome = Outcome {
        method: plan.method.clone(),
        kind: method.kind().to_owned(),
        sent: messages,
        received: replies,
        status: Some(reply.status),
        status_message: reply.status_message,
        headers: reply.headers.iter().map(|(n, v)| format!("{n}: {v}")).collect(),
        trailers: reply.trailers.iter().map(|(n, v)| format!("{n}: {v}")).collect(),
        duration: started.elapsed(),
    };
    Ok((outcome, registry))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_says_its_host_port_tls_and_prefix() {
        let at = |text: &str| endpoint(text).map(|it| (it.host, it.port, it.tls, it.prefix));
        assert_eq!(
            at("grpc://localhost:50051"),
            Some(("localhost".into(), 50051, false, String::new()))
        );
        assert_eq!(at("grpcs://api.test"), Some(("api.test".into(), 443, true, String::new())));
        assert_eq!(at("api.test:8443/v1/"), Some(("api.test".into(), 8443, true, "/v1".into())));
        assert_eq!(at("127.0.0.1:9000"), Some(("127.0.0.1".into(), 9000, false, String::new())));
        assert_eq!(at("[::1]:9000"), Some(("[::1]".into(), 9000, false, String::new())));
        assert_eq!(at("http://x.test"), Some(("x.test".into(), 80, false, String::new())));
        assert_eq!(at(""), None);
        assert_eq!(at("grpc://:50051"), None);
    }

    #[test]
    fn messages_are_framed_and_read_across_pieces() {
        let mut bytes = frame(b"one");
        bytes.extend(frame(b""));
        bytes.extend(frame(b"three"));
        let mut reader = FrameReader::default();
        assert_eq!(reader.push(&bytes[..6]).unwrap(), Vec::<Vec<u8>>::new());
        assert_eq!(reader.push(&bytes[6..14]).unwrap(), [b"one".to_vec(), Vec::new()]);
        assert_eq!(reader.push(&bytes[14..]).unwrap(), [b"three".to_vec()]);
    }

    #[test]
    fn a_compressed_message_is_read_as_gzip_only() {
        let text = b"hello hello hello hello";
        let mut gzip = vec![0x1F, 0x8B, 8, 0, 0, 0, 0, 0, 0, 3];
        gzip.extend(miniz_oxide::deflate::compress_to_vec(text, 6));
        gzip.extend([0, 0, 0, 0]);
        gzip.extend(u32::try_from(text.len()).unwrap().to_le_bytes());
        let mut message = vec![1];
        message.extend(u32::try_from(gzip.len()).unwrap().to_be_bytes());
        message.extend(&gzip);
        let mut reader = FrameReader::new(Some("gzip".into()));
        assert_eq!(reader.push(&message).unwrap(), [text.to_vec()]);
        assert_eq!(
            FrameReader::new(Some("snappy".into())).push(&message).unwrap_err().message,
            "The server compressed a message with snappy, which Overterm doesn't read — only gzip."
        );
        assert_eq!(
            FrameReader::new(None).push(&message).unwrap_err().message,
            "The server marked a message compressed without saying how."
        );
        assert_eq!(
            gunzip(&gzip, 4).unwrap_err(),
            "The server's message unpacks to more than Overterm reads (0 MB)."
        );
        let mut wrong = gzip.clone();
        let last = wrong.len() - 4;
        wrong[last] = 99;
        assert_eq!(
            gunzip(&wrong, MAX_SIZE).unwrap_err(),
            "The server's gzip message can't be read."
        );
    }

    #[test]
    fn statuses_by_name() {
        assert_eq!(status_name(0), "OK");
        assert_eq!(status_name(16), "UNAUTHENTICATED");
        assert_eq!(status_name(17), "STATUS 17");
        assert_eq!(status_name(-1), "STATUS -1");
    }
}
