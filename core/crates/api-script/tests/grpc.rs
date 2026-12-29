//! gRPC against a server of the test's own on 127.0.0.1 (hyper's HTTP/2,
//! h2c): unary, server, client and bidirectional streams, a status in the
//! trailers or the headers alone, a gzipped answer, a deadline, and server
//! reflection — v1 refused, v1alpha answering, an import asked by name.

use std::convert::Infallible;
use std::time::Duration;

use bytes::Bytes;
use futures::SinkExt;
use futures::channel::mpsc;
use http_body_util::combinators::BoxBody;
use http_body_util::{BodyExt, Full, StreamBody};
use hyper::body::{Frame, Incoming};
use hyper::service::service_fn;
use hyper_util::rt::{TokioExecutor, TokioIo};
use overterm_api::import::parse_json;
use overterm_api::protobuf::{self, Reader, Registry, Value, Wire, Writer};
use overterm_api_script::grpc::{
    self, CallEvent, Connection, Endpoint, FrameReader, Plan, Trust, frame, reflection,
};
use overterm_net::{Cancel, Net};

type Body = BoxBody<Bytes, Infallible>;

// MARK: Descriptors, written by hand

fn field(name: &str, number: u64, kind: u64, type_name: Option<&str>) -> Vec<u8> {
    let mut writer = Writer::default();
    writer.field(1, name.as_bytes());
    writer.tag(3, Wire::Varint);
    writer.varint(number);
    writer.tag(4, Wire::Varint);
    writer.varint(1);
    writer.tag(5, Wire::Varint);
    writer.varint(kind);
    if let Some(type_name) = type_name {
        writer.field(6, type_name.as_bytes());
    }
    writer.field(10, name.as_bytes());
    writer.data
}

fn message(name: &str, fields: &[Vec<u8>]) -> Vec<u8> {
    let mut writer = Writer::default();
    writer.field(1, name.as_bytes());
    for it in fields {
        writer.field(2, it);
    }
    writer.data
}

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

/// `dep.proto`: `message Meta { string who = 1; }`.
fn dep_file() -> Vec<u8> {
    let mut writer = Writer::default();
    writer.field(1, b"dep.proto");
    writer.field(2, b"test");
    writer.field(4, &message("Meta", &[field("who", 1, 9, None)]));
    writer.data
}

/// `echo.proto`, importing `dep.proto`: `message Echo { string text = 1;
/// Meta meta = 2; }` and a service of four methods, one of each kind.
fn echo_file() -> Vec<u8> {
    let mut writer = Writer::default();
    writer.field(1, b"echo.proto");
    writer.field(2, b"test");
    writer.field(3, b"dep.proto");
    writer.field(
        4,
        &message("Echo", &[field("text", 1, 9, None), field("meta", 2, 11, Some(".test.Meta"))]),
    );
    let mut service = Writer::default();
    service.field(1, b"Echoer");
    for (name, client, server) in [
        ("Say", false, false),
        ("Many", false, true),
        ("Gather", true, false),
        ("Chat", true, true),
        ("Missing", false, false),
        ("Zip", false, false),
        ("Slow", false, false),
    ] {
        service.field(2, &method(name, client, server));
    }
    writer.field(6, &service.data);
    writer.data
}

fn registry() -> Registry {
    Registry::new(&[protobuf::file(&dep_file()).unwrap(), protobuf::file(&echo_file()).unwrap()])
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

// MARK: The server

type Out = mpsc::Sender<Result<Frame<Bytes>, Infallible>>;

async fn send(out: &mut Out, message: &[u8]) {
    let _ = out.send(Ok(Frame::data(Bytes::from(frame(message))))).await;
}

async fn status(out: &mut Out, code: &str, message: &str) {
    let mut trailers = http::HeaderMap::new();
    trailers.insert("grpc-status", code.parse().unwrap());
    if !message.is_empty() {
        trailers.insert("grpc-message", message.parse().unwrap());
    }
    let _ = out.send(Ok(Frame::trailers(trailers))).await;
}

fn reflection_answer(asked: &[u8]) -> Vec<u8> {
    let mut reader = Reader::new(asked);
    let mut out = Writer::default();
    while let Some((number, wire)) = reader.tag().unwrap() {
        let text = String::from_utf8_lossy(reader.bytes().unwrap()).into_owned();
        assert_eq!(wire, Wire::LengthDelimited);
        match number {
            7 => {
                let mut list = Writer::default();
                for name in ["test.Echoer", "grpc.reflection.v1alpha.ServerReflection"] {
                    let mut service = Writer::default();
                    service.field(1, name.as_bytes());
                    list.field(1, &service.data);
                }
                out.field(6, &list.data);
            }
            4 => {
                assert_eq!(text, "test.Echoer");
                let mut files = Writer::default();
                files.field(1, &echo_file());
                out.field(4, &files.data);
            }
            3 => {
                assert_eq!(text, "dep.proto");
                let mut files = Writer::default();
                files.field(1, &dep_file());
                out.field(4, &files.data);
            }
            _ => panic!("asked {number}"),
        }
    }
    out.data
}

async fn answer(request: hyper::Request<Incoming>) -> Result<hyper::Response<Body>, Infallible> {
    let path = request.uri().path().to_owned();
    let metadata = request.headers().get("x-who").map(|it| it.to_str().unwrap().to_owned());
    assert_eq!(request.headers()["content-type"], "application/grpc");
    assert_eq!(request.headers()["te"], "trailers");
    let headers_only = |code: &str, message: &str| {
        hyper::Response::builder()
            .header("content-type", "application/grpc")
            .header("grpc-status", code)
            .header("grpc-message", message)
            .body(Full::new(Bytes::new()).boxed())
            .unwrap()
    };
    match path.as_str() {
        "/grpc.reflection.v1.ServerReflection/ServerReflectionInfo" => {
            return Ok(headers_only("12", "v1%20isn%27t%20here"));
        }
        "/test.Echoer/Missing" => return Ok(headers_only("5", "nothing%20here")),
        "/elsewhere" => {
            return Ok(hyper::Response::builder()
                .status(404)
                .header("content-type", "text/html")
                .body(Full::new(Bytes::new()).boxed())
                .unwrap());
        }
        _ => {}
    }
    let (mut out, frames) = mpsc::channel::<Result<Frame<Bytes>, Infallible>>(8);
    let mut body = request.into_body();
    let zipped = path == "/test.Echoer/Zip";
    tokio::spawn(async move {
        let mut reader = FrameReader::default();
        let mut texts = Vec::new();
        while let Some(Ok(piece)) = body.frame().await {
            let Ok(data) = piece.into_data() else { continue };
            for message in reader.push(&data).unwrap() {
                match path.as_str() {
                    "/test.Echoer/Chat" => {
                        send(&mut out, &echo(&format!("re: {}", text_of(&message)))).await
                    }
                    "/grpc.reflection.v1alpha.ServerReflection/ServerReflectionInfo" => {
                        send(&mut out, &reflection_answer(&message)).await;
                    }
                    _ => texts.push(text_of(&message)),
                }
            }
        }
        match path.as_str() {
            "/test.Echoer/Say" => {
                let said = format!("{} from {}", texts.join(","), metadata.unwrap_or_default());
                send(&mut out, &echo(&said)).await;
            }
            "/test.Echoer/Many" => {
                for at in 1..=3 {
                    send(&mut out, &echo(&format!("{} {at}", texts[0]))).await;
                }
            }
            "/test.Echoer/Gather" => send(&mut out, &echo(&texts.join("+"))).await,
            "/test.Echoer/Zip" => {
                let text = echo("packed packed packed");
                let mut gzip = vec![0x1F, 0x8B, 8, 0, 0, 0, 0, 0, 0, 3];
                gzip.extend(miniz_oxide::deflate::compress_to_vec(&text, 6));
                gzip.extend([0, 0, 0, 0]);
                gzip.extend(u32::try_from(text.len()).unwrap().to_le_bytes());
                let mut message = vec![1];
                message.extend(u32::try_from(gzip.len()).unwrap().to_be_bytes());
                message.extend(gzip);
                let _ = out.send(Ok(Frame::data(Bytes::from(message)))).await;
            }
            "/test.Echoer/Slow" => tokio::time::sleep(Duration::from_secs(10)).await,
            _ => {}
        }
        status(&mut out, "0", "").await;
    });
    let mut response = hyper::Response::builder().header("content-type", "application/grpc");
    if zipped {
        response = response.header("grpc-encoding", "gzip");
    }
    Ok(response.body(BodyExt::boxed(StreamBody::new(frames))).unwrap())
}

struct Server {
    _runtime: tokio::runtime::Runtime,
    port: u16,
}

fn start() -> Server {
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

impl Server {
    fn connection(&self, net: &Net) -> Connection {
        let endpoint = Endpoint {
            host: "127.0.0.1".into(),
            port: self.port,
            tls: false,
            prefix: String::new(),
        };
        Connection::new(net.clone(), &endpoint, &Trust::System).unwrap()
    }

    fn plan(&self, method: &str, messages: &[&str]) -> Plan {
        Plan::new(
            &format!("grpc://127.0.0.1:{}", self.port),
            method,
            vec![("X-Who".into(), "Ada".into())],
            messages.iter().map(|it| parse_json(it).unwrap()).collect(),
        )
    }
}

const SECOND: Duration = Duration::from_secs(5);

#[test]
fn a_unary_call_with_its_metadata_and_status() {
    let (server, net) = (start(), Net::new().unwrap());
    let reply = server
        .connection(&net)
        .call("/test.Echoer/Say", &[("X-Who".into(), "Ada".into())], &[echo("hi")], SECOND, None)
        .unwrap();
    assert_eq!(reply.status, 0);
    assert_eq!(reply.status_name(), "OK");
    assert_eq!(reply.messages.iter().map(|it| text_of(it)).collect::<Vec<_>>(), ["hi from Ada"]);
    assert!(
        reply
            .headers
            .iter()
            .any(|(name, value)| name == "content-type" && value == "application/grpc")
    );
    assert!(reply.trailers.iter().any(|(name, value)| name == "grpc-status" && value == "0"));
}

#[test]
fn a_status_in_the_headers_alone_and_an_answer_that_isnt_grpc() {
    let (server, net) = (start(), Net::new().unwrap());
    let connection = server.connection(&net);
    let refused = connection.call("/test.Echoer/Missing", &[], &[echo("x")], SECOND, None).unwrap();
    assert_eq!((refused.status, refused.status_message.as_str()), (5, "nothing here"));
    assert_eq!(refused.status_name(), "NOT_FOUND");
    let wrong = connection.call("/elsewhere", &[], &[], SECOND, None).unwrap_err();
    assert_eq!(wrong.message, "Not a gRPC answer: HTTP 404 (text/html).");
}

#[test]
fn an_answer_before_the_body_is_read_is_still_the_calls() {
    // The server answers a status at once and never reads what is sent; a
    // body too big to buffer then can't be written, and the answer decides.
    let (server, net) = (start(), Net::new().unwrap());
    let big = vec![b'x'; 256 * 1024];
    let messages = vec![echo(std::str::from_utf8(&big).unwrap()); 64];
    let refused =
        server.connection(&net).call("/test.Echoer/Missing", &[], &messages, SECOND, None).unwrap();
    assert_eq!((refused.status, refused.status_message.as_str()), (5, "nothing here"));
}

#[test]
fn every_kind_of_stream_through_a_plan() {
    let (server, net) = (start(), Net::new().unwrap());
    let known = Some(registry());
    let texts = |values: &[Value]| -> Vec<String> {
        values.iter().map(|it| it.pretty().replace([' ', '\n'], "")).collect()
    };
    let (unary, _) = grpc::call(
        &net,
        &server.plan("/test.Echoer/Say", &[r#"{"text": "one"}"#, r#"{"text": "two"}"#]),
        known.clone(),
        SECOND,
        None,
        &Cancel::new(),
    )
    .unwrap();
    assert_eq!(unary.kind, "unary");
    assert_eq!(texts(&unary.sent), [r#"{"text":"one"}"#], "one message only");
    assert_eq!(texts(&unary.received), [r#"{"text":"onefromAda"}"#]);
    assert!(unary.succeeded());

    let heard = std::sync::Mutex::new(Vec::new());
    let tell = |value: &Value| heard.lock().unwrap().push(value.pretty().replace([' ', '\n'], ""));
    let (many, _) = grpc::call(
        &net,
        &server.plan("/test.Echoer/Many", &[r#"{"text": "n"}"#]),
        known.clone(),
        SECOND,
        Some(&tell),
        &Cancel::new(),
    )
    .unwrap();
    assert_eq!(many.kind, "server-streaming");
    assert_eq!(texts(&many.received).len(), 3);
    assert_eq!(
        *heard.lock().unwrap(),
        [r#"{"text":"n1"}"#, r#"{"text":"n2"}"#, r#"{"text":"n3"}"#]
    );

    let (gathered, _) = grpc::call(
        &net,
        &server.plan("/test.Echoer/Gather", &[r#"{"text": "a"}"#, r#"{"text": "b"}"#]),
        known.clone(),
        SECOND,
        None,
        &Cancel::new(),
    )
    .unwrap();
    assert_eq!(gathered.kind, "client-streaming");
    assert_eq!(texts(&gathered.received), [r#"{"text":"a+b"}"#]);

    let (zipped, _) = grpc::call(
        &net,
        &server.plan("/test.Echoer/Zip", &[]),
        known.clone(),
        SECOND,
        None,
        &Cancel::new(),
    )
    .unwrap();
    assert_eq!(texts(&zipped.received), [r#"{"text":"packedpackedpacked"}"#]);

    let missing =
        grpc::call(&net, &server.plan("/test.Nope/Nope", &[]), known, SECOND, None, &Cancel::new())
            .unwrap_err();
    assert!(
        missing
            .message
            .starts_with("The server has no method /test.Nope/Nope — it has /test.Echoer/Say, "),
        "{}",
        missing.message
    );
}

#[test]
fn a_call_past_its_deadline() {
    let (server, net) = (start(), Net::new().unwrap());
    let started = std::time::Instant::now();
    let late = server
        .connection(&net)
        .call("/test.Echoer/Slow", &[], &[echo("x")], Duration::from_secs(1), None)
        .unwrap_err();
    assert_eq!(late.message, "No answer in 1 s (DEADLINE_EXCEEDED).");
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn a_call_cancelled_ends_at_once() {
    let (server, net) = (start(), Net::new().unwrap());
    let cancel = Cancel::new();
    let later = cancel.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(300));
        later.cancel();
    });
    let started = std::time::Instant::now();
    let plan = server.plan("/test.Echoer/Slow", &[r#"{"text": "x"}"#]);
    let gone = grpc::call(&net, &plan, Some(registry()), Duration::from_secs(30), None, &cancel)
        .unwrap_err();
    assert_eq!(gone.message, "Cancelled.");
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn a_plan_opened_sends_one_message_at_a_time() {
    let (server, net) = (start(), Net::new().unwrap());
    let opened =
        grpc::open(&net, &server.plan("/test.Echoer/Chat", &[]), Some(registry())).unwrap();
    assert_eq!(opened.method.kind(), "bidi-streaming");
    let encode = |text: &str| {
        let value = Value::Object(vec![("text".into(), Value::String(text.into()))]);
        protobuf::encode(&value, &opened.method.input, &opened.registry).unwrap()
    };
    opened.call.send(&encode("one")).unwrap();
    assert!(matches!(opened.call.next(SECOND), Some(CallEvent::Headers(_))));
    match opened.call.next(SECOND) {
        Some(CallEvent::Message(data)) => assert_eq!(text_of(&data), "re: one"),
        other => panic!("{other:?}"),
    }
    opened.call.finish();
    assert!(matches!(opened.call.next(SECOND), Some(CallEvent::Ended { status: 0, .. })));
    let missing = grpc::open(&net, &server.plan("/test.Nope/Nope", &[]), Some(registry()));
    assert!(missing.err().unwrap().message.starts_with("The server has no method"));
}

#[test]
fn an_open_call_both_ways_at_once() {
    let (server, net) = (start(), Net::new().unwrap());
    let call = server.connection(&net).open("/test.Echoer/Chat", &[]);
    call.send(&echo("hello")).unwrap();
    assert!(matches!(call.next(SECOND), Some(CallEvent::Headers(_))));
    match call.next(SECOND) {
        Some(CallEvent::Message(data)) => assert_eq!(text_of(&data), "re: hello"),
        other => panic!("{other:?}"),
    }
    call.send(&echo("again")).unwrap();
    match call.next(SECOND) {
        Some(CallEvent::Message(data)) => assert_eq!(text_of(&data), "re: again"),
        other => panic!("{other:?}"),
    }
    call.finish();
    assert_eq!(call.send(&echo("late")).unwrap_err().message, "The call finished sending.");
    match call.next(SECOND) {
        Some(CallEvent::Ended { status, .. }) => assert_eq!(status, 0),
        other => panic!("{other:?}"),
    }
    // Cancelled while open.
    let call = server.connection(&net).open("/test.Echoer/Chat", &[]);
    call.send(&echo("one")).unwrap();
    assert!(matches!(call.next(SECOND), Some(CallEvent::Headers(_))));
    assert!(matches!(call.next(SECOND), Some(CallEvent::Message(_))));
    call.cancel();
    assert_eq!(call.next(SECOND), Some(CallEvent::Failed("Cancelled.".into())));
}

#[test]
fn reflection_falls_back_to_v1alpha_and_asks_for_imports() {
    let (server, net) = (start(), Net::new().unwrap());
    let registry = reflection::registry(&server.connection(&net), &[], "").unwrap();
    assert_eq!(registry.files, ["dep.proto", "echo.proto"]);
    assert!(registry.paths().contains(&"/test.Echoer/Chat".to_owned()));
    assert!(
        registry.messages.contains_key(".test.Meta") || registry.messages.contains_key("test.Meta")
    );
    // Read by reflection when no schema is known, and used.
    let plan = server.plan("/test.Echoer/Say", &[r#"{"text": "hi", "meta": {"who": "me"}}"#]);
    let (outcome, read) = grpc::call(&net, &plan, None, SECOND, None, &Cancel::new()).unwrap();
    assert_eq!(read.files.len(), 2);
    assert_eq!(outcome.status, Some(0));
}

#[test]
fn a_reflection_answer_is_read() {
    let mut writer = Writer::default();
    let mut error = Writer::default();
    error.tag(1, Wire::Varint);
    error.varint(5);
    error.field(2, b"no such symbol");
    writer.field(7, &error.data);
    let read = reflection::response(&writer.data).unwrap();
    assert_eq!(read.error.as_deref(), Some("no such symbol"));
    assert_eq!(reflection::request(7, ""), [0x3A, 0]);
}
