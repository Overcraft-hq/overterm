//! TLS for the database drivers' own sockets, with rustls: what a
//! connection's TLS mode trusts — any certificate (encrypted, not checked,
//! as libpq's Require and Swift's `certificateVerification = .none`), the
//! system's certificates, or a private CA's bundle — the identity a client
//! presents when the server asks for one (mTLS) and the loader that reads
//! it (`identity`), and the handshake.

pub mod identity;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use rustls::client::ResolvesClientCert;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::pem::PemObject;
pub use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use rustls::pki_types::{ServerName, UnixTime};
pub use rustls::{ClientConfig, pki_types};
use rustls::{DigitallySignedStruct, Error, RootCertStore, SignatureScheme};
use tokio::io::{AsyncRead, AsyncWrite};
use tokio_rustls::TlsConnector;
pub use tokio_rustls::client::TlsStream;

/// What a connection's certificate is checked against.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Trust {
    /// Encrypts, and believes any certificate. `sni`: whether the host's name
    /// is sent (Redis's Require sends none, as NIO's handler without a name).
    Any { sni: bool },
    /// The system's certificates, and the host's name.
    System,
    /// A private CA's bundle (a PEM file), and the host's name.
    Bundle(String),
}

/// A client's certificate chain and its key, presented when the server
/// asks (mTLS). Held in memory only.
#[derive(Debug)]
pub struct Identity {
    pub chain: Vec<CertificateDer<'static>>,
    pub key: PrivateKeyDer<'static>,
}

/// Believes any certificate; checks only that the handshake's signatures
/// are the certificate's.
#[derive(Debug)]
struct Unchecked(Arc<CryptoProvider>);

impl ServerCertVerifier for Unchecked {
    fn verify_server_cert(
        &self,
        _end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, Error> {
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls12_signature(message, cert, signature, &self.0.signature_verification_algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        signature: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, Error> {
        verify_tls13_signature(message, cert, signature, &self.0.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.0.signature_verification_algorithms.supported_schemes()
    }
}

/// The client's TLS for `trust`, its failures in words.
pub fn client(trust: &Trust) -> Result<Arc<ClientConfig>, String> {
    client_with(trust, None)
}

/// The client's TLS for `trust`, presenting `identity` when the server asks
/// for a certificate; its failures in words.
pub fn client_with(
    trust: &Trust,
    identity: Option<&Identity>,
) -> Result<Arc<ClientConfig>, String> {
    // The provider the system's verifier is built with: ring, as the
    // workspace's features have it.
    let system = {
        use rustls_platform_verifier::ConfigVerifierExt;
        ClientConfig::with_platform_verifier().map_err(|it| it.to_string())?
    };
    if *trust == Trust::System && identity.is_none() {
        return Ok(Arc::new(system));
    }
    let provider = system.crypto_provider().clone();
    let builder = ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .map_err(|it| it.to_string())?;
    let wants_identity = match trust {
        Trust::System => {
            use rustls_platform_verifier::BuilderVerifierExt;
            builder.with_platform_verifier().map_err(|it| it.to_string())?
        }
        Trust::Any { .. } => {
            builder.dangerous().with_custom_certificate_verifier(Arc::new(Unchecked(provider)))
        }
        Trust::Bundle(file) => {
            let mut roots = RootCertStore::empty();
            let certificates = CertificateDer::pem_file_iter(file.trim())
                .map_err(|error| format!("The CA file couldn't be read: {error}"))?;
            for certificate in certificates {
                let certificate = certificate
                    .map_err(|error| format!("The CA file couldn't be read: {error}"))?;
                roots.add(certificate).map_err(|error| {
                    format!("The CA file holds a certificate that can't be used: {error}")
                })?;
            }
            builder.with_root_certificates(roots)
        }
    };
    let mut config = match identity {
        None => wants_identity.with_no_client_auth(),
        Some(identity) => wants_identity
            .with_client_auth_cert(identity.chain.clone(), identity.key.clone_key())
            .map_err(|error| format!("The client certificate can't be used: {error}"))?,
    };
    if let Trust::Any { sni } = trust {
        config.enable_sni = *sni;
    }
    Ok(Arc::new(config))
}

/// `config`, noting when a server asks for a client certificate it has
/// none to present for — the only word of it there may be: in TLS 1.3 the
/// server refuses such a client after the client's handshake is done, and
/// its alert can be lost (Windows drops what a socket hadn't read yet when
/// the peer resets it, as a server closing with the client's first request
/// unread does), so the client sees only a closed connection.
pub fn noting_certificate_requests(config: &Arc<ClientConfig>) -> (Arc<ClientConfig>, Asked) {
    let asked = Asked::default();
    let mut noting = ClientConfig::clone(config);
    noting.client_auth_cert_resolver =
        Arc::new(Noting { inner: config.client_auth_cert_resolver.clone(), asked: asked.clone() });
    (Arc::new(noting), asked)
}

/// Whether the server asked for a client certificate none was presented
/// for (`noting_certificate_requests`).
#[derive(Clone, Debug, Default)]
pub struct Asked(Arc<AtomicBool>);

impl Asked {
    pub fn is_set(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

#[derive(Debug)]
struct Noting {
    inner: Arc<dyn ResolvesClientCert>,
    asked: Asked,
}

impl ResolvesClientCert for Noting {
    fn resolve(
        &self,
        root_hint_subjects: &[&[u8]],
        sigschemes: &[SignatureScheme],
    ) -> Option<Arc<rustls::sign::CertifiedKey>> {
        let presented = self.inner.resolve(root_hint_subjects, sigschemes);
        if presented.is_none() {
            self.asked.0.store(true, Ordering::SeqCst);
        }
        presented
    }

    fn only_raw_public_keys(&self) -> bool {
        self.inner.only_raw_public_keys()
    }

    fn has_certs(&self) -> bool {
        self.inner.has_certs()
    }
}

/// The handshake over `stream`, the certificate checked for `name` as
/// `config` says; its failure begins "TLS failed".
pub async fn connect<S>(
    stream: S,
    config: Arc<ClientConfig>,
    name: &str,
) -> Result<TlsStream<S>, String>
where
    S: AsyncRead + AsyncWrite + Unpin,
{
    let name = ServerName::try_from(name.trim().to_string())
        .map_err(|error| format!("TLS failed: {error}"))?;
    TlsConnector::from(config)
        .connect(name, stream)
        .await
        .map_err(|error| format!("TLS failed: {error}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_trust_makes_a_config() {
        assert!(client(&Trust::System).is_ok());
        let any = client(&Trust::Any { sni: false }).expect("a config");
        assert!(!any.enable_sni);
        assert!(client(&Trust::Any { sni: true }).expect("a config").enable_sni);
    }

    #[test]
    fn a_missing_bundle_is_said() {
        let said = client(&Trust::Bundle("/nonexistent/ca.pem".into())).expect_err("no file");
        assert!(said.starts_with("The CA file couldn't be read"), "{said}");
    }
}
