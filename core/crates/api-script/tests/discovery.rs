//! An API a tab is serving, found at the paths frameworks publish their
//! OpenAPI document at — servers of the test's own on 127.0.0.1.

use std::convert::Infallible;
use std::time::{Duration, Instant};

use bytes::Bytes;
use http_body_util::Full;
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper_util::rt::TokioIo;
use overterm_api::discovery::Source;
use overterm_api_script::discovery::{probe, probe_servers};
use overterm_net::Net;

#[derive(Clone, Copy)]
enum Serves {
    /// An OpenAPI document at /v3/api-docs and another at /swagger.json;
    /// /openapi.json answers 404.
    Spring,
    /// YAML at /openapi.yaml only.
    Yaml,
    /// JSON that isn't OpenAPI, everywhere.
    Other,
    /// Nothing, slowly.
    Slow,
}

async fn answer(
    serves: Serves,
    request: hyper::Request<Incoming>,
) -> Result<hyper::Response<Full<Bytes>>, Infallible> {
    let path = request.uri().path().to_owned();
    let (status, body) = match (serves, path.as_str()) {
        (Serves::Spring, "/v3/api-docs") => {
            (200, r#"{"openapi": "3.0.1", "info": {"title": "Shop", "version": "1"}}"#)
        }
        (Serves::Spring, "/swagger.json") => {
            (200, r#"{"swagger": "2.0", "info": {"title": "Older"}}"#)
        }
        (Serves::Yaml, "/openapi.yaml") => (200, "openapi: 3.1.0\ninfo:\n  version: '1'\n"),
        (Serves::Other, _) => (200, r#"{"name": "not an API"}"#),
        (Serves::Slow, _) => {
            tokio::time::sleep(Duration::from_secs(10)).await;
            (404, "")
        }
        _ => (404, "Not Found"),
    };
    Ok(hyper::Response::builder().status(status).body(Full::new(Bytes::from(body))).unwrap())
}

struct Server {
    _runtime: tokio::runtime::Runtime,
    port: u16,
}

fn start(serves: Serves) -> Server {
    let runtime =
        tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    let listener = runtime.block_on(tokio::net::TcpListener::bind("127.0.0.1:0")).unwrap();
    let port = listener.local_addr().unwrap().port();
    runtime.spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            tokio::spawn(async move {
                let _ = hyper::server::conn::http1::Builder::new()
                    .serve_connection(
                        TokioIo::new(stream),
                        service_fn(move |request| answer(serves, request)),
                    )
                    .await;
            });
        }
    });
    Server { _runtime: runtime, port }
}

fn server(base: &str, path: &str, title: &str) -> Source {
    Source::Server { base: base.into(), spec: format!("{base}{path}"), title: title.into() }
}

#[test]
fn the_first_usual_path_that_answers_with_a_document_wins() {
    let (spring, yaml, net) = (start(Serves::Spring), start(Serves::Yaml), Net::new().unwrap());
    let base = format!("http://127.0.0.1:{}", spring.port);
    assert_eq!(probe(&net, &base, None), Some(server(&base, "/v3/api-docs", "Shop")));
    assert_eq!(
        probe(&net, &format!("{base}/"), Some("Named")),
        Some(server(&base, "/v3/api-docs", "Named"))
    );
    let base = format!("http://127.0.0.1:{}", yaml.port);
    assert_eq!(probe(&net, &base, None), Some(server(&base, "/openapi.yaml", "An API")));
}

#[test]
fn nothing_is_offered_where_no_document_answers() {
    let (other, slow, net) = (start(Serves::Other), start(Serves::Slow), Net::new().unwrap());
    assert_eq!(probe(&net, &format!("http://127.0.0.1:{}", other.port), None), None);
    let started = Instant::now();
    assert_eq!(probe(&net, &format!("http://127.0.0.1:{}", slow.port), None), None);
    assert!(started.elapsed() < Duration::from_secs(5), "{:?}", started.elapsed());
    assert_eq!(probe(&net, "https://127.0.0.1:1", None), None);
    assert_eq!(probe(&net, "not a url", None), None);
}

#[test]
fn every_port_is_asked_once_at_the_same_time() {
    let (spring, other, net) = (start(Serves::Spring), start(Serves::Other), Net::new().unwrap());
    // A port nothing listens on: bound, then let go.
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
    let found = probe_servers(&net, "127.0.0.1", &[other.port, spring.port, closed, spring.port]);
    let base = format!("http://127.0.0.1:{}", spring.port);
    assert_eq!(found, [server(&base, "/v3/api-docs", "Shop")]);
    assert!(probe_servers(&net, "127.0.0.1", &[]).is_empty());
}
