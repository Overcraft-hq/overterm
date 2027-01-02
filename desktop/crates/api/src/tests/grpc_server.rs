//! A stand-in gRPC server on 127.0.0.1 (hyper's HTTP/2, h2c): reflection v1
//! with one service, `test.Echoer` — `Say` (unary: `said <text> from <x-who>`),
//! `Many` (three replies) and `Chat` (bidi: `re: <text>` for each message as
//! it comes; how many came, once the client finishes sending).

use std::convert::Infallible;

use bytes::Bytes;
use futures::SinkExt;
use futures::channel::mpsc;
use http_body_util::combinators::BoxBody;
use http_body_util::{BodyExt, StreamBody};
use hyper::body::{Frame, Incoming};
use hyper::service::service_fn;
use hyper_util::rt::{TokioExecutor, TokioIo};
use overterm_api::protobuf::{Reader, Wire, Writer};
use overterm_api_script::grpc::{FrameReader, frame};

type Body = BoxBody<Bytes, Infallible>;
type Out = mpsc::Sender<Result<Frame<Bytes>, Infallible>>;

fn method(name: &str, client: bool, server: bool) -> Vec<u8> {
    let mut writer = Writer::default();
    writer.field(1, name.as_bytes());
    writer.field(2, b".test.Echo");
    writer.field(3, b".test.Echo");
    if client {
        writer.tag(5, Wire::Varint);
        writer.varint(1);
    }
    if server {
        writer.tag(6, Wire::Varint);
        writer.varint(1);
    }
    writer.data
}

/// `echo.proto`: `message Echo { string text = 1; }`, `service Echoer`.
fn echo_file() -> Vec<u8> {
    let mut field = Writer::default();
    field.field(1, b"text");
    for (number, value) in [(3, 1), (4, 1), (5, 9)] {
        field.tag(number, Wire::Varint);
        field.varint(value);
    }
    field.field(10, b"text");
    let mut message = Writer::default();
    message.field(1, b"Echo");
    message.field(2, &field.data);
    let mut service = Writer::default();
    service.field(1, b"Echoer");
    service.field(2, &method("Say", false, false));
    service.field(2, &method("Many", false, true));
    service.field(2, &method("Chat", true, true));
    let mut writer = Writer::default();
    writer.field(1, b"echo.proto");
    writer.field(2, b"test");
    writer.field(4, &message.data);
    writer.field(6, &service.data);
    writer.data
}

fn text_of(data: &[u8]) -> String {
    let mut reader = Reader::new(data);
    while let Some((number, wire)) = reader.tag().unwrap() {
        if number == 1 && wire == Wire::LengthDelimited {
            return String::from_utf8_lossy(reader.bytes().unwrap()).into_owned();
        }
        reader.skip(wire).unwrap();
    }
    String::new()
}

fn echo(text: &str) -> Vec<u8> {
    let mut writer = Writer::default();
    writer.field(1, text.as_bytes());
    writer.data
}

fn reflection_answer(asked: &[u8]) -> Vec<u8> {
    let mut reader = Reader::new(asked);
    let mut out = Writer::default();
    while let Some((number, _)) = reader.tag().unwrap() {
        let _ = reader.bytes().unwrap();
        let mut inner = Writer::default();
        if number == 7 {
            let mut service = Writer::default();
            service.field(1, b"test.Echoer");
            inner.field(1, &service.data);
            out.field(6, &inner.data);
        } else {
            inner.field(1, &echo_file());
            out.field(4, &inner.data);
        }
    }
    out.data
}

async fn send(out: &mut Out, message: &[u8]) {
    let _ = out.send(Ok(Frame::data(Bytes::from(frame(message))))).await;
}

async fn answer(request: hyper::Request<Incoming>) -> Result<hyper::Response<Body>, Infallible> {
    let path = request.uri().path().to_owned();
    let who = request.headers().get("x-who").map(|it| it.to_str().unwrap().to_owned());
    let (mut out, frames) = mpsc::channel::<Result<Frame<Bytes>, Infallible>>(8);
    let mut body = request.into_body();
    tokio::spawn(async move {
        let mut reader = FrameReader::default();
        let mut texts = Vec::new();
        while let Some(Ok(piece)) = body.frame().await {
            let Ok(data) = piece.into_data() else { continue };
            for message in reader.push(&data).unwrap() {
                if path.ends_with("ServerReflectionInfo") {
                    send(&mut out, &reflection_answer(&message)).await;
                } else if path == "/test.Echoer/Chat" {
                    texts.push(text_of(&message));
                    send(&mut out, &echo(&format!("re: {}", text_of(&message)))).await;
                } else {
                    texts.push(text_of(&message));
                }
            }
        }
        match path.as_str() {
            "/test.Echoer/Say" => {
                let said = format!("said {} from {}", texts.join(","), who.unwrap_or_default());
                send(&mut out, &echo(&said)).await;
            }
            "/test.Echoer/Many" => {
                for at in 1..=3 {
                    send(&mut out, &echo(&format!("{} {at}", texts[0]))).await;
                }
            }
            "/test.Echoer/Chat" => send(&mut out, &echo(&format!("{} came", texts.len()))).await,
            _ => {}
        }
        let mut trailers = http::HeaderMap::new();
        trailers.insert("grpc-status", "0".parse().unwrap());
        let _ = out.send(Ok(Frame::trailers(trailers))).await;
    });
    let response = hyper::Response::builder().header("content-type", "application/grpc");
    Ok(response.body(BodyExt::boxed(StreamBody::new(frames))).unwrap())
}

pub struct Server {
    _runtime: tokio::runtime::Runtime,
    pub port: u16,
}

pub fn start() -> Server {
    let runtime =
        tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    let listener = runtime.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
    let port = listener.local_addr().unwrap().port();
    runtime.spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                let _ = hyper::server::conn::http2::Builder::new(TokioExecutor::new())
                    .serve_connection(TokioIo::new(stream), service_fn(answer))
                    .await;
            });
        }
    });
    Server { _runtime: runtime, port }
}
