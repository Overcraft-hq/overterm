//! TLS as libpq's modes have it: Prefer and Require encrypt without checking
//! whose certificate it is; Verify Full checks it against the system's
//! certificates, or a private CA's bundle, and the host's name.

use std::sync::Arc;

use overterm_database::connection::SslMode;
use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier};
use rustls::crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, ServerName, UnixTime};
use rustls::{ClientConfig, DigitallySignedStruct, Error, RootCertStore, SignatureScheme};

/// Encrypts, and believes any certificate: libpq's Prefer and Require.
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

/// The client's TLS for `mode`; `None` for Disable.
pub fn config(mode: SslMode, ca_file: &str) -> Result<Option<Arc<ClientConfig>>, String> {
    if mode == SslMode::Disable {
        return Ok(None);
    }
    // The provider the system's verifier is built with: ring, as the
    // workspace's features have it.
    let system = {
        use rustls_platform_verifier::ConfigVerifierExt;
        ClientConfig::with_platform_verifier().map_err(|it| it.to_string())?
    };
    if mode == SslMode::VerifyFull && ca_file.trim().is_empty() {
        return Ok(Some(Arc::new(system)));
    }
    let provider = system.crypto_provider().clone();
    let builder = ClientConfig::builder_with_provider(provider.clone())
        .with_safe_default_protocol_versions()
        .map_err(|it| it.to_string())?;
    let config = match mode {
        SslMode::Disable => return Ok(None),
        SslMode::Prefer | SslMode::Require => builder
            .dangerous()
            .with_custom_certificate_verifier(Arc::new(Unchecked(provider)))
            .with_no_client_auth(),
        SslMode::VerifyFull => {
            let mut roots = RootCertStore::empty();
            let certificates = CertificateDer::pem_file_iter(ca_file.trim())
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
    Ok(Some(Arc::new(config)))
}
