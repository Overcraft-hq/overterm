//! TLS for the database drivers' own sockets, with rustls: what a
//! connection's TLS mode trusts — any certificate (encrypted, not checked,
//! as libpq's Require and Swift's `certificateVerification = .none`), the
//! system's certificates, or a private CA's bundle — and the handshake.

use std::sync::Arc;

pub use rustls::ClientConfig;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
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
    // The provider the system's verifier is built with: ring, as the
    // workspace's features have it.
    let system = {
        use rustls_platform_verifier::ConfigVerifierExt;
        ClientConfig::with_platform_verifier().map_err(|it| it.to_string())?
    };
    if *trust == Trust::System {
        return Ok(Arc::new(system));
    }
    let provider = system.crypto_provider().clone();
    let builder = ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .map_err(|it| it.to_string())?;
    let config = match trust {
        Trust::System => return Ok(Arc::new(system)),
        Trust::Any { sni } => {
            let mut config = builder
                .dangerous()
                .with_custom_certificate_verifier(Arc::new(Unchecked(provider)))
                .with_no_client_auth();
            config.enable_sni = *sni;
            config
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
            builder.with_root_certificates(roots).with_no_client_auth()
        }
    };
    Ok(Arc::new(config))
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
