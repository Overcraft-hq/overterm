//! HTTP/2 to servers of the test's own on 127.0.0.1: with prior knowledge
//! over plain TCP (h2c), by ALPN over TLS — the certificate in `fixtures`,
//! made for these tests alone, for `localhost` and 127.0.0.1 — a body
//! written as it goes and read back as it comes, and the trailers an answer
//! ends with.

use std::convert::Infallible;
use std::sync::Arc;

use bytes::Bytes;
use futures::channel::mpsc;
use http_body_util::combinators::BoxBody;
use http_body_util::{BodyExt, Full, StreamBody};
use hyper::body::{Frame, Incoming};
use hyper::service::service_fn;
use hyper_util::rt::{TokioExecutor, TokioIo};
use overterm_net::{Address, Cancel, Error, Limits, Net, Protocol, Request};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};

type Body = BoxBody<Bytes, Infallible>;

const CERTIFICATE: &[u8] = include_bytes!("fixtures/localhost.pem");
const KEY: &[u8] = include_bytes!("fixtures/localhost.key");

async fn answer(request: hyper::Request<Incoming>) -> Result<hyper::Response<Body>, Infallible> {
    let version = format!("{:?}", request.version());
    let authority = request.uri().authority().map(|it| it.to_string()).unwrap_or_default();
    let scheme = request.uri().scheme_str().unwrap_or_default().to_owned();
    let response = match request.uri().path() {
        "/hello" => hyper::Response::builder()
            .header("x-version", version)
            .header("x-authority", authority)
            .header("x-scheme", scheme)
            .body(Full::new(Bytes::from("hello")).boxed()),
        "/echo" => {
            // Each piece back as it comes, then trailers.
            let (mut out, frames) = mpsc::channel::<Result<Frame<Bytes>, Infallible>>(8);
            let mut body = request.into_body();
            tokio::spawn(async move {
                use futures::SinkExt;
                let mut count = 0;
                while let Some(Ok(frame)) = body.frame().await {
                    // The body's end may come as an empty piece.
                    if let Ok(data) = frame.into_data()
                        && !data.is_empty()
                    {
                        count += 1;
                        let _ = out.send(Ok(Frame::data(data))).await;
                    }
                }
                let mut trailers = http::HeaderMap::new();
                trailers.insert("grpc-status", "0".parse().unwrap());
                trailers.insert("x-pieces", count.to_string().parse().unwrap());
                let _ = out.send(Ok(Frame::trailers(trailers))).await;
            });
            hyper::Response::builder()
                .header("content-type", "application/grpc")
                .body(BodyExt::boxed(StreamBody::new(frames)))
        }
        _ => hyper::Response::builder().status(404).body(Full::new(Bytes::new()).boxed()),
    };
    Ok(response.expect("a response"))
}

struct Server {
    _runtime: tokio::runtime::Runtime,
    port: u16,
}

/// `tls`: offering these ALPN protocols; `None`, plain h2c.
fn start(tls: Option<Vec<Vec<u8>>>) -> Server {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("a runtime");
    let listener = runtime.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).expect("a port");
    let port = listener.local_addr().expect("its address").port();
    let acceptor = tls.map(|protocols| {
        let certificates =
            vec![CertificateDer::from_pem_slice(CERTIFICATE).expect("a certificate")];
        let key = PrivateKeyDer::from_pem_slice(KEY).expect("a key");
        let mut config = rustls::ServerConfig::builder_with_provider(provider())
            .with_safe_default_protocol_versions()
            .expect("versions")
            .with_no_client_auth()
            .with_single_cert(certificates, key)
            .expect("a server configuration");
        config.alpn_protocols = protocols;
        tokio_rustls::TlsAcceptor::from(Arc::new(config))
    });
    runtime.spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let acceptor = acceptor.clone();
            tokio::spawn(async move {
                let service = service_fn(answer);
                let builder = hyper::server::conn::http2::Builder::new(TokioExecutor::new());
                match acceptor {
                    Some(acceptor) => {
                        let Ok(tls) = acceptor.accept(stream).await else { return };
                        if tls.get_ref().1.alpn_protocol() == Some(b"h2") {
                            let _ = builder.serve_connection(TokioIo::new(tls), service).await;
                        } else {
                            let _ = hyper::server::conn::http1::Builder::new()
                                .serve_connection(TokioIo::new(tls), service)
                                .await;
                        }
                    }
                    None => {
                        let _ = builder.serve_connection(TokioIo::new(stream), service).await;
                    }
                }
            });
        }
    });
    Server { _runtime: runtime, port }
}

fn header<'a>(headers: &'a [(String, String)], name: &str) -> Option<&'a str> {
    headers.iter().find(|(it, _)| it == name).map(|(_, value)| value.as_str())
}

fn provider() -> Arc<rustls::crypto::CryptoProvider> {
    // ring, as the workspace's features have it: the system verifier's.
    use rustls_platform_verifier::ConfigVerifierExt;
    let system = rustls::ClientConfig::with_platform_verifier().expect("the system's TLS");
    system.crypto_provider().clone()
}

fn trusting() -> Arc<rustls::ClientConfig> {
    let mut roots = rustls::RootCertStore::empty();
    roots.add(CertificateDer::from_pem_slice(CERTIFICATE).expect("a certificate")).expect("added");
    Arc::new(
        rustls::ClientConfig::builder_with_provider(provider())
            .with_safe_default_protocol_versions()
            .expect("versions")
            .with_root_certificates(roots)
            .with_no_client_auth(),
    )
}

#[test]
fn h2c_with_prior_knowledge() {
    let server = start(None);
    let net = Net::new().expect("the network");
    let transport = net
        .transport(Address::Tcp { host: "127.0.0.1".into(), port: server.port }, "grpc.local:50051")
        .protocol(Protocol::Http2);
    let response =
        transport.send_blocking(Request::get("/hello"), &Cancel::new()).expect("an answer");
    assert_eq!(response.status, 200);
    assert_eq!(response.body, b"hello");
    assert_eq!(header(&response.headers, "x-version"), Some("HTTP/2.0"));
    assert_eq!(header(&response.headers, "x-authority"), Some("grpc.local:50051"));
    assert_eq!(header(&response.headers, "x-scheme"), Some("http"));
    // Spoken to as HTTP/1.1, the same server doesn't answer.
    let plain = net.transport(Address::Tcp { host: "127.0.0.1".into(), port: server.port }, "x");
    assert!(matches!(
        plain.send_blocking(Request::get("/hello"), &Cancel::new()),
        Err(Error::Broken(_))
    ));
}

#[test]
fn a_body_written_as_it_goes_is_read_back_as_it_comes_and_its_trailers_kept() {
    let server = start(None);
    let net = Net::new().expect("the network");
    let transport = net
        .transport(Address::Tcp { host: "127.0.0.1".into(), port: server.port }, "127.0.0.1")
        .protocol(Protocol::Http2);
    let duplex = transport.duplex(
        Request::new(http::Method::POST, "/echo").header("content-type", "application/grpc"),
        &Cancel::new(),
    );
    let (mut writer, answer) = (duplex.writer, duplex.answer);
    writer.write_blocking(Bytes::from("one")).expect("written");
    let mut stream = answer.wait_blocking().expect("the answer's headers");
    assert_eq!(stream.status, 200);
    assert_eq!(header(&stream.headers, "content-type"), Some("application/grpc"));
    assert_eq!(stream.next_blocking().expect("a piece").expect("read"), "one");
    assert_eq!(stream.trailers(), None, "not yet ended");
    writer.write_blocking(Bytes::from("two")).expect("written");
    assert_eq!(stream.next_blocking().expect("a piece").expect("read"), "two");
    writer.finish();
    assert!(stream.next_blocking().is_none(), "ended");
    let trailers = stream.trailers().expect("trailers");
    assert_eq!(header(&trailers, "grpc-status"), Some("0"));
    assert_eq!(header(&trailers, "x-pieces"), Some("2"));
}

#[test]
fn several_requests_at_once_over_http2() {
    let server = start(None);
    let net = Net::new().expect("the network");
    let transport = net
        .transport(Address::Tcp { host: "127.0.0.1".into(), port: server.port }, "127.0.0.1")
        .protocol(Protocol::Http2);
    let requests: Vec<_> =
        (0..8).map(|_| transport.send(Request::get("/hello"), &Cancel::new())).collect();
    let answers = futures::executor::block_on(futures::future::join_all(requests));
    assert!(answers.iter().all(|it| it.as_ref().is_ok_and(|it| it.body == b"hello")));
}

#[test]
fn over_tls_http2_is_asked_for_by_alpn() {
    let server = start(Some(vec![b"h2".to_vec(), b"http/1.1".to_vec()]));
    let net = Net::new().expect("the network");
    let address = Address::TlsWith {
        host: "127.0.0.1".into(),
        port: server.port,
        name: "localhost".into(),
        config: trusting(),
    };
    let transport = net.transport(address.clone(), "localhost").protocol(Protocol::Http2);
    let response =
        transport.send_blocking(Request::get("/hello"), &Cancel::new()).expect("an answer");
    assert_eq!(header(&response.headers, "x-version"), Some("HTTP/2.0"));
    assert_eq!(header(&response.headers, "x-scheme"), Some("https"));
    // The same server and address over HTTP/1.1 is spoken to so.
    let response = net
        .transport(address, "localhost")
        .send_blocking(Request::get("/hello"), &Cancel::new())
        .expect("an answer");
    assert_eq!(header(&response.headers, "x-version"), Some("HTTP/1.1"));
}

#[test]
fn a_tls_server_that_wont_speak_http2_is_said_so() {
    let server = start(Some(vec![b"http/1.1".to_vec()]));
    let net = Net::new().expect("the network");
    let address = Address::TlsWith {
        host: "127.0.0.1".into(),
        port: server.port,
        name: "localhost".into(),
        config: trusting(),
    };
    let failed = net
        .transport(address, "localhost")
        .protocol(Protocol::Http2)
        .limits(Limits { timeout: std::time::Duration::from_secs(5), ..Limits::default() })
        .send_blocking(Request::get("/hello"), &Cancel::new())
        .err();
    match failed {
        Some(Error::Broken(why)) => {
            assert!(
                why == "127.0.0.1 doesn't speak HTTP/2 over TLS"
                    || why.contains("TLS with 127.0.0.1 failed"),
                "{why}"
            );
        }
        other => panic!("{other:?}"),
    }
}

#[test]
fn http2_upgrades_to_nothing() {
    let server = start(None);
    let net = Net::new().expect("the network");
    let transport = net
        .transport(Address::Tcp { host: "127.0.0.1".into(), port: server.port }, "127.0.0.1")
        .protocol(Protocol::Http2);
    let failed = transport.upgrade_blocking(Request::get("/upgrade"), &Cancel::new()).err();
    assert_eq!(failed, Some(Error::Broken("HTTP/2 switches to no other protocol".into())));
}

#[test]
fn a_dropped_writer_ends_the_body() {
    let server = start(None);
    let net = Net::new().expect("the network");
    let transport = net
        .transport(Address::Tcp { host: "127.0.0.1".into(), port: server.port }, "127.0.0.1")
        .protocol(Protocol::Http2);
    let duplex = transport.duplex(Request::new(http::Method::POST, "/echo"), &Cancel::new());
    drop(duplex.writer);
    let mut stream = duplex.answer.wait_blocking().expect("the answer");
    let rest: Vec<_> = futures::executor::block_on(async {
        let mut out = Vec::new();
        while let Some(piece) = stream.next().await {
            out.push(piece);
        }
        out
    });
    assert!(rest.is_empty());
    assert_eq!(header(&stream.trailers().expect("trailers"), "x-pieces"), Some("0"));
}
