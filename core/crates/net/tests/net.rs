//! Requests to a small server of the test's own, over TCP and a unix socket.

use std::convert::Infallible;
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use bytes::Bytes;
use http_body_util::combinators::BoxBody;
use http_body_util::{BodyExt, Full, StreamBody};
use hyper::body::{Frame, Incoming};
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use overterm_net::{Address, Cancel, Error, Limits, Net, Request};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

type Body = BoxBody<Bytes, Infallible>;

fn full(bytes: impl Into<Bytes>) -> Body {
    Full::new(bytes.into()).boxed()
}

/// The server: its runtime, and how many requests reached it.
struct Server {
    _runtime: tokio::runtime::Runtime,
    port: u16,
    socket: std::path::PathBuf,
    _folder: tempfile::TempDir,
    requests: Arc<AtomicUsize>,
}

async fn answer(
    request: hyper::Request<Incoming>,
    requests: Arc<AtomicUsize>,
) -> Result<hyper::Response<Body>, Infallible> {
    requests.fetch_add(1, Ordering::SeqCst);
    let path = request.uri().path().to_owned();
    let host =
        request.headers().get("host").and_then(|it| it.to_str().ok()).unwrap_or("").to_owned();
    let response = match path.as_str() {
        "/hello" => hyper::Response::builder()
            .header("x-host", host)
            .header("Content-Type", "text/plain")
            .body(full("hello")),
        "/echo" => {
            let body =
                request.into_body().collect().await.map(|it| it.to_bytes()).unwrap_or_default();
            hyper::Response::builder().body(full(body))
        }
        "/big" => hyper::Response::builder().body(full(vec![b'x'; 2 << 20])),
        "/error" => hyper::Response::builder()
            .status(404)
            .body(full(r#"{"message":"No such container: web"}"#)),
        "/slow" => {
            tokio::time::sleep(Duration::from_secs(5)).await;
            hyper::Response::builder().body(full("late"))
        }
        "/lines" => {
            let pieces = ["one\ntw", "o\r\nthr", "ee\n", "four"]
                .map(|it| Ok::<_, Infallible>(Frame::data(Bytes::from(it))));
            hyper::Response::builder().body(StreamBody::new(futures::stream::iter(pieces)).boxed())
        }
        "/flood" => {
            let megabytes: usize = request
                .uri()
                .query()
                .and_then(|it| it.strip_prefix("mb="))
                .and_then(|it| it.parse().ok())
                .unwrap_or(1);
            let chunk = Bytes::from(vec![b'.'; 64 << 10]);
            let chunks =
                (0..megabytes * 16).map(move |_| Ok::<_, Infallible>(Frame::data(chunk.clone())));
            hyper::Response::builder().body(StreamBody::new(futures::stream::iter(chunks)).boxed())
        }
        "/upgrade" => {
            tokio::spawn(async move {
                if let Ok(upgraded) = hyper::upgrade::on(request).await {
                    let mut io = TokioIo::new(upgraded);
                    let mut buffer = [0; 1024];
                    while let Ok(count) = io.read(&mut buffer).await {
                        if count == 0 || io.write_all(&buffer[..count]).await.is_err() {
                            break;
                        }
                    }
                }
            });
            hyper::Response::builder()
                .status(101)
                .header("Connection", "Upgrade")
                .header("Upgrade", "tcp")
                .body(full(""))
        }
        _ => hyper::Response::builder().status(404).body(full("")),
    };
    Ok(response.expect("a response"))
}

fn serve<S>(stream: S, requests: Arc<AtomicUsize>)
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Send + Unpin + 'static,
{
    tokio::spawn(async move {
        let service = service_fn(move |request| answer(request, requests.clone()));
        let _ = hyper::server::conn::http1::Builder::new()
            .serve_connection(TokioIo::new(stream), service)
            .with_upgrades()
            .await;
    });
}

#[cfg(unix)]
fn listens(runtime: &tokio::runtime::Runtime, socket: &Path, requests: Arc<AtomicUsize>) {
    let _entered = runtime.enter();
    let listener = tokio::net::UnixListener::bind(socket).expect("a socket");
    runtime.spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            serve(stream, requests.clone());
        }
    });
}

/// Windows' own such socket, on a thread that ends with the test's process.
#[cfg(windows)]
fn listens(runtime: &tokio::runtime::Runtime, socket: &Path, requests: Arc<AtomicUsize>) {
    use socket2::{Domain, SockAddr, Socket, Type};
    let listener = Socket::new(Domain::UNIX, Type::STREAM, None).expect("this system has them");
    listener.bind(&SockAddr::unix(socket).expect("a short path")).expect("a socket");
    listener.listen(16).expect("it listens");
    let runtime = runtime.handle().clone();
    std::thread::spawn(move || {
        while let Ok((stream, _)) = listener.accept() {
            let _entered = runtime.enter();
            stream.set_nonblocking(true).expect("it waits for nothing");
            serve(tokio::net::TcpStream::from_std(stream.into()).expect("one"), requests.clone());
        }
    });
}

impl Server {
    fn start() -> Server {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .expect("a runtime");
        let requests = Arc::new(AtomicUsize::new(0));
        let listener =
            runtime.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).expect("a port");
        let port = listener.local_addr().expect("its address").port();
        let counted = requests.clone();
        runtime.spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                serve(stream, counted.clone());
            }
        });
        let folder = tempfile::tempdir().expect("a folder");
        let socket = folder.path().join("s.sock");
        listens(&runtime, &socket, requests.clone());
        Server { _runtime: runtime, port, socket, _folder: folder, requests }
    }

    fn unix(&self) -> Address {
        Address::Unix(self.socket.clone())
    }

    fn tcp(&self) -> Address {
        Address::Tcp { host: "127.0.0.1".into(), port: self.port }
    }
}

#[test]
fn a_request_over_tcp() {
    let server = Server::start();
    let net = Net::new().expect("the network");
    let response = net
        .transport(server.tcp(), "acme.local")
        .send_blocking(Request::get("/hello"), &Cancel::new())
        .expect("an answer");
    assert_eq!(response.status, 200);
    assert_eq!(response.body, b"hello");
    assert_eq!(response.header("X-HOST"), Some("acme.local"), "the Host header is the transport's");
    assert_eq!(response.header("content-type"), Some("text/plain"));
}

#[test]
fn a_body_is_sent() {
    let server = Server::start();
    let net = Net::new().expect("the network");
    let request = Request::new(http::Method::POST, "/echo")
        .header("Content-Type", "application/json")
        .body(r#"{"a":1}"#);
    let response =
        net.transport(server.tcp(), "x").send_blocking(request, &Cancel::new()).expect("an answer");
    assert_eq!(response.body, br#"{"a":1}"#);
}

#[test]
fn a_request_over_a_unix_socket_and_one_found_when_connecting() {
    let server = Server::start();
    let net = Net::new().expect("the network");
    let response = net
        .transport(Address::Unix(server.socket.clone()), "docker")
        .send_blocking(Request::get("/hello"), &Cancel::new());
    assert_eq!(response.expect("an answer").body, b"hello");
    let asked = Arc::new(AtomicUsize::new(0));
    let (socket, counted) = (server.socket.clone(), asked.clone());
    let found = Address::Found(Arc::new(move || {
        counted.fetch_add(1, Ordering::SeqCst);
        Ok(socket.clone())
    }));
    let transport = net.transport(found, "docker");
    for _ in 0..2 {
        assert_eq!(
            transport
                .send_blocking(Request::get("/hello"), &Cancel::new())
                .expect("an answer")
                .status,
            200
        );
    }
    assert_eq!(asked.load(Ordering::SeqCst), 2, "found again at each connection");
}

/// What TCP carries, such a socket does: on Windows it is one that tokio takes for TCP's.
#[test]
fn a_unix_socket_carries_all_that_tcp_does() {
    let server = Server::start();
    let net = Net::new().expect("the network");
    let transport = net.transport(server.unix(), "x");
    let body = vec![b'.'; 3 << 20];
    let echo = Request::new(http::Method::POST, "/echo").body(body.clone());
    let echoed = transport.send_blocking(echo, &Cancel::new()).expect("an answer");
    assert!(echoed.body == body, "{} bytes came back", echoed.body.len());

    let all = (0..24).map(|_| transport.send(Request::get("/hello"), &Cancel::new()));
    for answer in futures::executor::block_on(futures::future::join_all(all)) {
        assert_eq!(answer.expect("an answer").body, b"hello");
    }

    // Read as it comes, and let go of in the middle.
    let mut read = 0;
    let flood = Request::get("/flood?mb=8");
    let mut stream = transport.stream_blocking(flood, &Cancel::new()).expect("headers");
    while let Some(chunk) = stream.next_blocking() {
        read += chunk.expect("a chunk").len();
    }
    assert_eq!(read, 8 << 20);
    let flood = Request::get("/flood?mb=4096");
    let mut stream = transport.stream_blocking(flood, &Cancel::new()).expect("headers");
    assert!(stream.next_blocking().is_some());
    drop(stream);

    let request = Request::new(http::Method::POST, "/upgrade")
        .header("Connection", "Upgrade")
        .header("Upgrade", "tcp");
    let upgrade = transport.upgrade(request, &Cancel::new());
    let mut connection = futures::executor::block_on(upgrade).expect("switched");
    connection.write_blocking(&b"ping"[..]).expect("written");
    let mut heard = Vec::new();
    while heard.len() < 4 {
        heard.extend_from_slice(&connection.read_blocking().expect("bytes").expect("bytes"));
    }
    assert_eq!(heard, b"ping");
}

/// Nobody answers, and nobody waits longer than was said.
#[test]
fn one_that_says_nothing_is_given_up() {
    let server = Server::start();
    let net = Net::new().expect("the network");
    let limits = Limits { timeout: Duration::from_millis(300), ..Limits::default() };
    let transport = net.transport(server.unix(), "x").limits(limits);
    let began = std::time::Instant::now();
    assert_eq!(
        transport.send_blocking(Request::get("/slow"), &Cancel::new()),
        Err(Error::TimedOut)
    );
    assert!(began.elapsed() < Duration::from_secs(5));
}

#[test]
fn an_answer_past_the_limit_fails() {
    let server = Server::start();
    let net = Net::new().expect("the network");
    let transport = net
        .transport(server.tcp(), "x")
        .limits(Limits { body: 1 << 20, timeout: Duration::from_secs(10) });
    assert_eq!(
        transport.send_blocking(Request::get("/big"), &Cancel::new()),
        Err(Error::TooLarge { limit: 1 << 20 })
    );
}

#[test]
fn a_cancelled_request_is_never_sent() {
    let server = Server::start();
    let net = Net::new().expect("the network");
    let cancel = Cancel::new();
    cancel.cancel();
    assert_eq!(
        net.transport(server.tcp(), "x").send_blocking(Request::get("/hello"), &cancel),
        Err(Error::Cancelled)
    );
    std::thread::sleep(Duration::from_millis(200));
    assert_eq!(server.requests.load(Ordering::SeqCst), 0);
}

#[test]
fn a_request_cancelled_while_waiting_ends_at_once() {
    let server = Server::start();
    let net = Net::new().expect("the network");
    let cancel = Cancel::new();
    let later = cancel.clone();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_millis(200));
        later.cancel();
    });
    let started = std::time::Instant::now();
    assert_eq!(
        net.transport(server.tcp(), "x").send_blocking(Request::get("/slow"), &cancel),
        Err(Error::Cancelled)
    );
    assert!(started.elapsed() < Duration::from_secs(3), "{:?}", started.elapsed());
}

#[test]
fn a_timeout() {
    let server = Server::start();
    let net = Net::new().expect("the network");
    let transport = net
        .transport(server.tcp(), "x")
        .limits(Limits { body: 1 << 20, timeout: Duration::from_millis(300) });
    assert_eq!(
        transport.send_blocking(Request::get("/slow"), &Cancel::new()),
        Err(Error::TimedOut)
    );
}

#[test]
fn a_stream_read_line_by_line() {
    let server = Server::start();
    let net = Net::new().expect("the network");
    let mut stream = net
        .transport(server.tcp(), "x")
        .stream_blocking(Request::get("/lines"), &Cancel::new())
        .expect("headers");
    assert_eq!(stream.status, 200);
    let mut lines = Vec::new();
    while let Some(line) = stream.next_line_blocking() {
        lines.push(line.expect("a line").text);
    }
    assert_eq!(lines, ["one", "two", "three", "four"]);
}

/// Resident memory, in KB, as `ps` says it.
#[cfg(unix)]
fn resident_kb(processes: &overterm_platform::process::Processes) -> usize {
    use overterm_platform::process::{Command, Environment, Run};
    let command = Command::new("/bin/ps", Environment::empty()).args([
        "-o",
        "rss=",
        "-p",
        &std::process::id().to_string(),
    ]);
    let ended =
        processes.run(Run::new(command), &overterm_platform::process::Cancel::new()).expect("ps");
    String::from_utf8_lossy(&ended.stdout).trim().parse().expect("a size")
}

#[cfg(unix)]
#[test]
fn a_long_stream_holds_no_more_as_it_goes() {
    let processes = overterm_platform::process::Processes::new(
        overterm_platform::process::warden::Guard::Nobody,
    )
    .expect("processes");
    let server = Server::start();
    let net = Net::new().expect("the network");
    let mut stream = net
        .transport(server.tcp(), "x")
        .stream_blocking(Request::get("/flood?mb=512"), &Cancel::new())
        .expect("headers");
    let mut read = 0usize;
    let mut after_first = None;
    while let Some(chunk) = stream.next_blocking() {
        read += chunk.expect("a chunk").len();
        if after_first.is_none() && read >= 32 << 20 {
            after_first = Some(resident_kb(&processes));
        }
    }
    assert_eq!(read, 512 << 20);
    let grew = resident_kb(&processes).saturating_sub(after_first.expect("measured"));
    assert!(grew < 64 << 10, "512 MB streamed, memory grew {grew} KB past the first 32 MB");
}

#[test]
fn a_dropped_stream_closes_its_connection() {
    let server = Server::start();
    let net = Net::new().expect("the network");
    let mut stream = net
        .transport(server.tcp(), "x")
        .stream_blocking(Request::get("/flood?mb=4096"), &Cancel::new())
        .expect("headers");
    assert!(stream.next_blocking().is_some());
    drop(stream);
    // The server's answer would take minutes to read; the next request is answered now.
    let response =
        net.transport(server.tcp(), "x").send_blocking(Request::get("/hello"), &Cancel::new());
    assert_eq!(response.expect("an answer").status, 200);
}

#[test]
fn an_upgraded_connection_carries_bytes_both_ways() {
    let server = Server::start();
    let net = Net::new().expect("the network");
    let request = Request::new(http::Method::POST, "/upgrade")
        .header("Connection", "Upgrade")
        .header("Upgrade", "tcp");
    let mut connection = futures::executor::block_on(
        net.transport(server.tcp(), "x").upgrade(request, &Cancel::new()),
    )
    .expect("switched");
    connection.write_blocking(&b"ping"[..]).expect("written");
    let mut heard = Vec::new();
    while heard.len() < 4 {
        heard.extend_from_slice(&connection.read_blocking().expect("bytes").expect("bytes"));
    }
    assert_eq!(heard, b"ping");
    let refused = futures::executor::block_on(
        net.transport(server.tcp(), "x").upgrade(Request::get("/hello"), &Cancel::new()),
    );
    assert!(matches!(refused, Err(Error::NotUpgraded { status: 200 })), "{:?}", refused.err());
}

#[test]
fn errors_say_what_was_tried() {
    let net = Net::new().expect("the network");
    // A port nobody listens on: bound, then let go.
    let port = std::net::TcpListener::bind("127.0.0.1:0")
        .expect("a port")
        .local_addr()
        .expect("its address")
        .port();
    let closed = net
        .transport(Address::Tcp { host: "127.0.0.1".into(), port }, "x")
        .send_blocking(Request::get("/"), &Cancel::new());
    match closed {
        Err(Error::Refused(why)) => {
            assert!(why.contains(&format!("127.0.0.1:{port}")), "{why}")
        }
        other => panic!("{other:?}"),
    }
    // Longer than any name may be: no server is asked for it.
    let nowhere = net
        .transport(Address::Tcp { host: "x".repeat(300), port }, "x")
        .send_blocking(Request::get("/"), &Cancel::new());
    assert!(matches!(&nowhere, Err(Error::NoHost(_))), "{nowhere:?}");
    let folder = tempfile::tempdir().expect("a folder");
    let long = folder.path().join("x".repeat(200));
    for path in [folder.path().join("missing.sock"), long] {
        let missing = net
            .transport(Address::Unix(path.clone()), "x")
            .send_blocking(Request::get("/"), &Cancel::new());
        assert!(
            matches!(&missing, Err(Error::Unreachable(why)) if why.contains(path.to_str().unwrap())),
            "{missing:?}"
        );
    }
    let server = Server::start();
    let tls = net
        .transport(Address::Tls { host: "127.0.0.1".into(), port: server.port }, "x")
        .send_blocking(Request::get("/"), &Cancel::new());
    assert!(matches!(&tls, Err(Error::Broken(why)) if why.contains("TLS")), "{tls:?}");
    let error = net
        .transport(server.tcp(), "x")
        .send_blocking(Request::get("/error"), &Cancel::new())
        .expect("an answer");
    assert_eq!(error.clone().ok().expect_err("a 404").message, "No such container: web");
    assert_eq!(error.status, 404);
}

#[test]
fn async_callers_await_from_any_executor() {
    let server = Server::start();
    let net = Net::new().expect("the network");
    let transport = net.transport(server.tcp(), "x");
    let answers = futures::executor::block_on(futures::future::join_all(
        (0..20).map(|_| transport.send(Request::get("/hello"), &Cancel::new())),
    ));
    assert!(answers.iter().all(|it| it.as_ref().is_ok_and(|response| response.body == b"hello")));
}

/// A stand-in for Docker's `\\.\pipe\docker_engine`: a pipe of the test's own,
/// an instance waiting for the next client as each is taken.
#[cfg(windows)]
fn pipe_server(runtime: &tokio::runtime::Runtime, requests: Arc<AtomicUsize>) -> String {
    use tokio::net::windows::named_pipe::ServerOptions;
    let name = format!(r"\\.\pipe\overterm-test-{}-{}", std::process::id(), rand_part());
    let _entered = runtime.enter();
    let mut server =
        ServerOptions::new().first_pipe_instance(true).create(&name).expect("a pipe of its own");
    let named = name.clone();
    runtime.spawn(async move {
        loop {
            if server.connect().await.is_err() {
                return;
            }
            let Ok(next) = ServerOptions::new().create(&named) else { return };
            serve(std::mem::replace(&mut server, next), requests.clone());
        }
    });
    name
}

#[cfg(windows)]
fn rand_part() -> u128 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
}

#[cfg(windows)]
#[test]
fn a_request_over_a_named_pipe() {
    let server = Server::start();
    let pipe = pipe_server(&server._runtime, server.requests.clone());
    let net = Net::new().expect("the network");
    let transport = net.transport(Address::Pipe(pipe), "docker");
    let hello = transport.send_blocking(Request::get("/hello"), &Cancel::new());
    let hello = hello.expect("an answer");
    assert_eq!(hello.body, b"hello");
    assert_eq!(hello.header("x-host"), Some("docker"));
    let body = vec![b'.'; 1 << 20];
    let echo = Request::new(http::Method::POST, "/echo").body(body.clone());
    let echoed = transport.send_blocking(echo, &Cancel::new()).expect("an answer");
    assert!(echoed.body == body, "{} bytes came back", echoed.body.len());
    // Several at once: an instance busy is waited for, or another taken.
    let all = (0..8).map(|_| transport.send(Request::get("/hello"), &Cancel::new()));
    for answer in futures::executor::block_on(futures::future::join_all(all)) {
        assert_eq!(answer.expect("an answer").body, b"hello");
    }
    let gone = net.transport(Address::Pipe(r"\\.\pipe\overterm-test-none".into()), "docker");
    let said = gone.send_blocking(Request::get("/hello"), &Cancel::new()).unwrap_err();
    assert!(matches!(said, Error::Refused(_)), "{said:?}");
}

#[cfg(not(windows))]
#[test]
fn a_named_pipe_is_windows_alone() {
    let net = Net::new().expect("the network");
    let transport = net.transport(Address::Pipe(r"\\.\pipe\docker_engine".into()), "docker");
    let said = transport.send_blocking(Request::get("/_ping"), &Cancel::new()).unwrap_err();
    assert!(said.to_string().contains("a Windows named pipe"), "{said}");
}
