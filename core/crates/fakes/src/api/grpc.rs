//! A gRPC server over HTTP/2 without TLS (h2c), as Swift's `E2EGRPCServer`
//! is, on the loopback: reflection (v1 and v1alpha) naming one service,
//! `test.Echoer`, of one message, `test.Echo { string text = 1; }`:
//!
//! - `Say`, unary: `said <text> from <x-who>`; `missing` is NOT_FOUND.
//! - `Many`, a server stream: `<text> 1`, `<text> 2`, `<text> 3`.
//! - `Upload`, a client stream: `<n> came: <texts>` once the client finishes.
//! - `Chat`, both ways: `re: <text>` for each message as it comes.
//!
//! What each call was sent is kept; its protobuf is written and read here,
//! by hand.

use std::convert::Infallible;
use std::io;
use std::sync::Arc;

use bytes::Bytes;
use futures::SinkExt as _;
use futures::channel::mpsc;
use http_body_util::combinators::BoxBody;
use http_body_util::{BodyExt as _, StreamBody};
use hyper::body::{Frame, Incoming};
use hyper::service::service_fn;
use hyper_util::rt::{TokioExecutor, TokioIo};

use crate::serve::Log;

type Body = BoxBody<Bytes, Infallible>;
type Out = mpsc::Sender<Result<Frame<Bytes>, Infallible>>;

/// One call: its path, its `x-who` metadata, and the texts it was sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Call {
    pub path: String,
    pub who: Option<String>,
    pub texts: Vec<String>,
}

pub struct FakeGrpc {
    runtime: Option<tokio::runtime::Runtime>,
    port: u16,
    calls: Arc<Log<Call>>,
}

impl FakeGrpc {
    pub fn start() -> io::Result<FakeGrpc> {
        let runtime =
            tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
        let listener = runtime.block_on(tokio::net::TcpListener::bind("127.0.0.1:0"))?;
        let port = listener.local_addr()?.port();
        let calls = Arc::new(Log::new());
        let kept = calls.clone();
        runtime.spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let kept = kept.clone();
                tokio::spawn(async move {
                    let service = service_fn(move |request| answer(request, kept.clone()));
                    let _ = hyper::server::conn::http2::Builder::new(TokioExecutor::new())
                        .serve_connection(TokioIo::new(stream), service)
                        .await;
                });
            }
        });
        Ok(FakeGrpc { runtime: Some(runtime), port, calls })
    }

    /// `grpc://127.0.0.1:<port>`.
    pub fn url(&self) -> String {
        format!("grpc://127.0.0.1:{}", self.port)
    }

    /// The calls it was sent, reflection's left out, each once it ended.
    pub fn calls(&self) -> Vec<Call> {
        self.calls.all()
    }
}

impl Drop for FakeGrpc {
    fn drop(&mut self) {
        if let Some(runtime) = self.runtime.take() {
            runtime.shutdown_background();
        }
    }
}

fn varint(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        out.push((value as u8) | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

/// A length-delimited field.
fn field(out: &mut Vec<u8>, number: u64, bytes: &[u8]) {
    varint(out, number << 3 | 2);
    varint(out, bytes.len() as u64);
    out.extend_from_slice(bytes);
}

/// A varint field.
fn number(out: &mut Vec<u8>, number: u64, value: u64) {
    varint(out, number << 3);
    varint(out, value);
}

fn read_varint(data: &[u8], at: &mut usize) -> Option<u64> {
    let mut value = 0u64;
    for shift in (0..64).step_by(7) {
        let byte = *data.get(*at)?;
        *at += 1;
        value |= u64::from(byte & 0x7F) << shift;
        if byte & 0x80 == 0 {
            return Some(value);
        }
    }
    None
}

/// A message's fields: each number and, length-delimited, its bytes (a
/// varint's are empty).
fn fields(data: &[u8]) -> Vec<(u64, &[u8])> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < data.len() {
        let Some(tag) = read_varint(data, &mut at) else { break };
        match tag & 7 {
            0 => {
                if read_varint(data, &mut at).is_none() {
                    break;
                }
                out.push((tag >> 3, &data[at..at]));
            }
            2 => {
                let Some(length) = read_varint(data, &mut at) else { break };
                let end = at.saturating_add(length as usize);
                let Some(bytes) = data.get(at..end) else { break };
                out.push((tag >> 3, bytes));
                at = end;
            }
            1 => at += 8,
            5 => at += 4,
            _ => break,
        }
    }
    out
}

fn method(name: &str, client: bool, server: bool) -> Vec<u8> {
    let mut out = Vec::new();
    field(&mut out, 1, name.as_bytes());
    field(&mut out, 2, b".test.Echo");
    field(&mut out, 3, b".test.Echo");
    if client {
        number(&mut out, 5, 1);
    }
    if server {
        number(&mut out, 6, 1);
    }
    out
}

/// `echo.proto`, as a FileDescriptorProto.
fn echo_file() -> Vec<u8> {
    let mut text = Vec::new();
    field(&mut text, 1, b"text");
    number(&mut text, 3, 1);
    number(&mut text, 4, 1);
    number(&mut text, 5, 9);
    field(&mut text, 10, b"text");
    let mut message = Vec::new();
    field(&mut message, 1, b"Echo");
    field(&mut message, 2, &text);
    let mut service = Vec::new();
    field(&mut service, 1, b"Echoer");
    field(&mut service, 2, &method("Say", false, false));
    field(&mut service, 2, &method("Many", false, true));
    field(&mut service, 2, &method("Upload", true, false));
    field(&mut service, 2, &method("Chat", true, true));
    let mut file = Vec::new();
    field(&mut file, 1, b"echo.proto");
    field(&mut file, 2, b"test");
    field(&mut file, 4, &message);
    field(&mut file, 6, &service);
    field(&mut file, 12, b"proto3");
    file
}

/// Reflection's answer to one request: the services listed, else the file.
fn reflection_answer(asked: &[u8]) -> Vec<u8> {
    let mut out = Vec::new();
    for (number, _) in fields(asked) {
        let mut inner = Vec::new();
        match number {
            7 => {
                let mut service = Vec::new();
                field(&mut service, 1, b"test.Echoer");
                field(&mut inner, 1, &service);
                field(&mut out, 6, &inner);
            }
            3..=6 => {
                field(&mut inner, 1, &echo_file());
                field(&mut out, 4, &inner);
            }
            _ => {}
        }
    }
    out
}

fn text_of(message: &[u8]) -> String {
    fields(message)
        .into_iter()
        .find(|(number, _)| *number == 1)
        .map(|(_, bytes)| String::from_utf8_lossy(bytes).into_owned())
        .unwrap_or_default()
}

fn echo(text: &str) -> Vec<u8> {
    let mut out = Vec::new();
    field(&mut out, 1, text.as_bytes());
    out
}

/// gRPC's framing: not compressed, its length, the message.
fn frame(message: &[u8]) -> Bytes {
    let mut out = vec![0];
    out.extend_from_slice(&(message.len() as u32).to_be_bytes());
    out.extend_from_slice(message);
    Bytes::from(out)
}

/// Whole messages out of the frames as they come.
#[derive(Default)]
struct Messages(Vec<u8>);

impl Messages {
    fn push(&mut self, data: &[u8]) -> Vec<Vec<u8>> {
        self.0.extend_from_slice(data);
        let mut out = Vec::new();
        while self.0.len() >= 5 {
            let length = u32::from_be_bytes([self.0[1], self.0[2], self.0[3], self.0[4]]) as usize;
            if self.0.len() < 5 + length {
                break;
            }
            out.push(self.0[5..5 + length].to_vec());
            self.0.drain(..5 + length);
        }
        out
    }
}

async fn send(out: &mut Out, message: &[u8]) {
    let _ = out.send(Ok(Frame::data(frame(message)))).await;
}

async fn answer(
    request: hyper::Request<Incoming>,
    calls: Arc<Log<Call>>,
) -> Result<hyper::Response<Body>, Infallible> {
    let path = request.uri().path().to_owned();
    let who = request.headers().get("x-who").and_then(|it| it.to_str().ok()).map(str::to_owned);
    let (mut out, frames) = mpsc::channel::<Result<Frame<Bytes>, Infallible>>(8);
    let mut body = request.into_body();
    tokio::spawn(async move {
        let reflects = path.ends_with("/ServerReflectionInfo");
        let mut messages = Messages::default();
        let mut texts = Vec::new();
        while let Some(Ok(piece)) = body.frame().await {
            let Ok(data) = piece.into_data() else { continue };
            for message in messages.push(&data) {
                if reflects {
                    send(&mut out, &reflection_answer(&message)).await;
                    continue;
                }
                let text = text_of(&message);
                if path == "/test.Echoer/Chat" {
                    send(&mut out, &echo(&format!("re: {text}"))).await;
                }
                texts.push(text);
            }
        }
        let mut status = ("0", None);
        match path.as_str() {
            "/test.Echoer/Say" if texts.first().is_some_and(|it| it == "missing") => {
                status = ("5", Some("no such text"));
            }
            "/test.Echoer/Say" => {
                let said =
                    format!("said {} from {}", texts.join(","), who.clone().unwrap_or_default());
                send(&mut out, &echo(&said)).await;
            }
            "/test.Echoer/Many" => {
                let text = texts.first().cloned().unwrap_or_default();
                for at in 1..=3 {
                    send(&mut out, &echo(&format!("{text} {at}"))).await;
                }
            }
            "/test.Echoer/Upload" => {
                let said = format!("{} came: {}", texts.len(), texts.join(","));
                send(&mut out, &echo(&said)).await;
            }
            "/test.Echoer/Chat" => {}
            _ if reflects => {}
            _ => status = ("12", Some("no such method")),
        }
        if !reflects {
            calls.push(Call { path, who, texts });
        }
        let mut trailers = http::HeaderMap::new();
        trailers.insert("grpc-status", http::HeaderValue::from_static(status.0));
        if let Some(message) = status.1 {
            trailers.insert("grpc-message", http::HeaderValue::from_static(message));
        }
        let _ = out.send(Ok(Frame::trailers(trailers))).await;
    });
    let response = hyper::Response::builder().header("content-type", "application/grpc");
    let body = StreamBody::new(frames).boxed();
    Ok(response.body(body).unwrap_or_else(|_| hyper::Response::new(empty())))
}

fn empty() -> Body {
    http_body_util::Empty::new().map_err(|never| match never {}).boxed()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reflection_names_the_service_and_its_file() {
        let mut asked = Vec::new();
        field(&mut asked, 7, b"");
        let answer = reflection_answer(&asked);
        let listed = fields(&answer);
        assert_eq!(listed[0].0, 6);
        let service = fields(fields(listed[0].1)[0].1);
        assert_eq!(service[0].1, b"test.Echoer");
        let mut asked = Vec::new();
        field(&mut asked, 4, b"test.Echoer");
        let answer = reflection_answer(&asked);
        let file = fields(fields(fields(&answer)[0].1)[0].1);
        assert_eq!(file[0], (1, &b"echo.proto"[..]));
    }

    #[test]
    fn messages_come_whole_from_frames() {
        let mut messages = Messages::default();
        let framed = frame(&echo("hello"));
        assert!(messages.push(&framed[..3]).is_empty());
        let whole = messages.push(&framed[3..]);
        assert_eq!(whole.iter().map(|it| text_of(it)).collect::<Vec<_>>(), ["hello"]);
    }
}
