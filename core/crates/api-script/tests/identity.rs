//! mTLS: a client certificate read as bruno.json names it — PEM, an
//! encrypted PKCS#8 key, PKCS#12 (AES and the legacy 3DES/RC2) — and
//! presented to a gRPC server of the test's own on 127.0.0.1 that asks for
//! one, its certificates throwaway ones made for these tests
//! (`database-tls/tests/fixtures/mtls`, signed by "Overterm Test CA").

use std::convert::Infallible;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use bytes::Bytes;
use http_body_util::{BodyExt, Full};
use hyper::body::Incoming;
use hyper::service::service_fn;
use hyper_util::rt::{TokioExecutor, TokioIo};
use overterm_api::grpc::{IdentitySource, Plan};
use overterm_api_script::grpc::{self, Connection, Endpoint, Trust, frame};
use overterm_api_script::identity::{self, LARGEST};
use overterm_database_tls::pki_types::pem::PemObject;
use overterm_database_tls::pki_types::{CertificateDer, PrivateKeyDer};
use overterm_net::Net;
use rustls::RootCertStore;
use rustls::server::WebPkiClientVerifier;

fn fixture(name: &str) -> PathBuf {
    // The database drivers' loader is the same one: its fixtures.
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../database-tls/tests/fixtures/mtls").join(name)
}

fn pem(certificate: &str, key: &str, passphrase: &str) -> IdentitySource {
    IdentitySource {
        domain: "localhost".into(),
        certificate: Some(fixture(certificate)),
        key: Some(fixture(key)),
        bundle: None,
        passphrase: passphrase.into(),
    }
}

fn pkcs12(bundle: &str, passphrase: &str) -> IdentitySource {
    IdentitySource {
        domain: "localhost".into(),
        bundle: Some(fixture(bundle)),
        passphrase: passphrase.into(),
        ..IdentitySource::default()
    }
}

fn problem(source: &IdentitySource) -> String {
    identity::load(source).expect_err("refused").message
}

#[test]
fn every_kind_of_identity_is_read() {
    for source in [
        pem("client.pem", "client.key", ""),
        pem("client.pem", "client-encrypted.key", "s3cret"),
        pkcs12("client.p12", "s3cret"),
        pkcs12("client-legacy.p12", "s3cret"),
    ] {
        let loaded = identity::load(&source).unwrap_or_else(|it| panic!("{source:?}: {it}"));
        assert!(!loaded.chain.is_empty(), "{source:?}");
        assert!(identity::tls(&overterm_database_tls::Trust::System, Some(&loaded)).is_ok());
    }
    // The bundle's CA comes along after the client's own certificate.
    let bundled = identity::load(&pkcs12("client.p12", "s3cret")).unwrap();
    let own = CertificateDer::from_pem_file(fixture("client.pem")).unwrap();
    assert!(bundled.chain.contains(&own));
}

#[test]
fn what_cant_be_read_is_said() {
    assert_eq!(
        problem(&pem("client.pem", "client-encrypted.key", "{{pass}}")),
        "The client certificate's passphrase {{pass}} isn't defined — give it as a secret of the environment."
    );
    let wrong = problem(&pem("client.pem", "client-encrypted.key", "nope"));
    assert!(
        wrong.starts_with("The client key couldn't be read — the passphrase may be wrong ("),
        "{wrong}"
    );
    let none = problem(&pem("client.pem", "client-encrypted.key", ""));
    assert!(
        none.starts_with(
            "The client key couldn't be read — if it is encrypted, give its passphrase ("
        ),
        "{none}"
    );
    let bundle = problem(&pkcs12("client.p12", "nope"));
    assert!(
        bundle.starts_with("The PKCS#12 bundle couldn't be opened — the passphrase may be wrong ("),
        "{bundle}"
    );
    let bundle = problem(&pkcs12("client.p12", ""));
    assert!(
        bundle.starts_with("The PKCS#12 bundle couldn't be opened — it may need its passphrase ("),
        "{bundle}"
    );
    assert!(
        problem(&pem("client.key", "client.key", ""))
            .starts_with("The client certificate file has no PEM certificate")
    );

    let missing = fixture("missing.pem");
    assert_eq!(
        problem(&pem("missing.pem", "client.key", "")),
        format!("The client certificate's certificate {} can't be read.", missing.display())
    );
    let no_key = IdentitySource { key: None, ..pem("client.pem", "client.key", "") };
    assert_eq!(
        problem(&no_key),
        "bruno.json's client certificate for localhost names no key file."
    );
    let no_bundle = IdentitySource { bundle: Some(PathBuf::new()), ..IdentitySource::default() };
    assert!(problem(&no_bundle).starts_with("The client certificate's PKCS#12 bundle"));

    let folder = tempfile::tempdir().unwrap();
    let big = folder.path().join("big.pem");
    std::fs::write(&big, vec![b'x'; LARGEST as usize + 1]).unwrap();
    let source = IdentitySource { certificate: Some(big), ..pem("client.pem", "client.key", "") };
    assert_eq!(problem(&source), "The client certificate's certificate big.pem is over 1 MB.");

    let old = folder.path().join("old.key");
    std::fs::write(&old, "-----BEGIN EC PRIVATE KEY-----\nProc-Type: 4,ENCRYPTED\nDEK-Info: AES-256-CBC,00\n\nAAAA\n-----END EC PRIVATE KEY-----\n").unwrap();
    let source = IdentitySource { key: Some(old), ..pem("client.pem", "client.key", "x") };
    assert!(problem(&source).contains("openssl pkcs8 -topk8"));
}

// MARK: A server that asks for a certificate

fn server_config() -> Arc<rustls::ServerConfig> {
    // The provider the client's TLS is built with.
    let provider = overterm_database_tls::client(&overterm_database_tls::Trust::System)
        .unwrap()
        .crypto_provider()
        .clone();
    let mut roots = RootCertStore::empty();
    roots.add(CertificateDer::from_pem_file(fixture("ca.pem")).unwrap()).unwrap();
    let verifier = WebPkiClientVerifier::builder_with_provider(Arc::new(roots), provider.clone())
        .build()
        .unwrap();
    let chain = vec![CertificateDer::from_pem_file(fixture("server.pem")).unwrap()];
    let key = PrivateKeyDer::from_pem_file(fixture("server.key")).unwrap();
    let mut config = rustls::ServerConfig::builder_with_provider(provider)
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_client_cert_verifier(verifier)
        .with_single_cert(chain, key)
        .unwrap();
    config.alpn_protocols = vec![b"h2".to_vec()];
    Arc::new(config)
}

async fn answer(
    _request: hyper::Request<Incoming>,
) -> Result<hyper::Response<http_body_util::combinators::BoxBody<Bytes, Infallible>>, Infallible> {
    let mut trailers = http::HeaderMap::new();
    trailers.insert("grpc-status", "0".parse().unwrap());
    let body = Full::new(Bytes::from(frame(b"\x0a\x02ok")))
        .with_trailers(async move { Some(Ok(trailers)) })
        .boxed();
    Ok(hyper::Response::builder().header("content-type", "application/grpc").body(body).unwrap())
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
    let acceptor = tokio_rustls::TlsAcceptor::from(server_config());
    runtime.spawn(async move {
        while let Ok((stream, _)) = listener.accept().await {
            let acceptor = acceptor.clone();
            tokio::spawn(async move {
                let Ok(stream) = acceptor.accept(stream).await else { return };
                let _ = hyper::server::conn::http2::Builder::new(TokioExecutor::new())
                    .serve_connection(TokioIo::new(stream), service_fn(answer))
                    .await;
            });
        }
    });
    Server { _runtime: runtime, port }
}

fn call(net: &Net, port: u16, identity: Option<&IdentitySource>) -> Result<i64, String> {
    let trust = overterm_database_tls::Trust::Bundle(fixture("ca.pem").display().to_string());
    let loaded = identity.map(|it| identity::load(it).unwrap());
    let config = identity::tls(&trust, loaded.as_ref()).map_err(|it| it.message)?;
    let endpoint = Endpoint { host: "127.0.0.1".into(), port, tls: true, prefix: String::new() };
    let connection = Connection::new(net.clone(), &endpoint, &Trust::With(config)).unwrap();
    connection
        .call("/test.Echoer/Say", &[], &[Vec::new()], Duration::from_secs(5), None)
        .map(|reply| reply.status)
        .map_err(|it| it.message)
}

#[test]
fn the_server_hears_the_certificate_it_asked_for() {
    let (server, net) = (start(), Net::new().unwrap());
    for source in [
        pem("client.pem", "client.key", ""),
        pem("client.pem", "client-encrypted.key", "s3cret"),
        pkcs12("client.p12", "s3cret"),
        pkcs12("client-legacy.p12", "s3cret"),
    ] {
        assert_eq!(call(&net, server.port, Some(&source)), Ok(0), "{source:?}");
    }
    // Without one the server ends the handshake.
    assert!(call(&net, server.port, None).is_err());
}

#[test]
fn a_plan_presents_its_certificate_only_over_tls() {
    let net = Net::new().unwrap();
    // An unfilled passphrase is said before anything connects.
    let mut plan = Plan::new("grpcs://localhost:1", "/a/B", Vec::new(), Vec::new());
    plan.client_certificate = Some(pem("client.pem", "client-encrypted.key", "{{pass}}"));
    let refused = grpc::connect(&net, &plan).err().expect("refused").message;
    assert!(refused.contains("isn't defined"), "{refused}");
    // Over h2c there is nothing to present it in, and nothing is read.
    plan.address = "grpc://localhost:1".into();
    assert!(grpc::connect(&net, &plan).is_ok());
}
