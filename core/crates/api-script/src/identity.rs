//! mTLS: the client certificate bruno.json's `clientCertificates` names for
//! a request's host (Swift's `GRPCClientIdentity.load`) — a PEM certificate
//! and key, the key perhaps encrypted (PKCS#8), or a PKCS#12 bundle — read
//! from the files it names when the call connects, held in memory for that
//! connection only. Overterm writes none of it anywhere; a passphrase is the
//! collection's `{{variable}}`, an environment's secret, filled in like any
//! other (`overterm_api::grpc::identity_source`).

use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::sync::Arc;

use overterm_api::grpc::IdentitySource;
use overterm_database_tls::pki_types::pem::PemObject;
use overterm_database_tls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use overterm_database_tls::{ClientConfig, Identity, Trust};
use p12_keystore::{KeyStore, Pkcs12ImportPolicy};
use pkcs8::EncryptedPrivateKeyInfoRef;
use pkcs8::der::Decode;

/// The largest certificate, key or bundle read: a real one is a few KB.
pub const LARGEST: u64 = 1 << 20;

/// Why the identity can't be presented, in words for the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub message: String,
}

impl Problem {
    fn new(message: impl Into<String>) -> Problem {
        Problem { message: message.into() }
    }
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Problem {}

fn read(path: Option<&Path>, what: &str, source: &IdentitySource) -> Result<Vec<u8>, Problem> {
    let Some(path) = path else {
        return Err(Problem::new(format!(
            "bruno.json's client certificate for {} names no {what} file.",
            source.domain
        )));
    };
    let unreadable = || {
        Problem::new(format!("The client certificate's {what} {} can't be read.", path.display()))
    };
    let file = File::open(path).map_err(|_| unreadable())?;
    let mut bytes = Vec::new();
    // One byte past the limit says it is over.
    file.take(LARGEST + 1).read_to_end(&mut bytes).map_err(|_| unreadable())?;
    if bytes.len() as u64 > LARGEST {
        let name = path.file_name().map(|it| it.to_string_lossy().into_owned()).unwrap_or_default();
        return Err(Problem::new(format!("The client certificate's {what} {name} is over 1 MB.")));
    }
    Ok(bytes)
}

/// The certificate chain and key, read now.
pub fn load(source: &IdentitySource) -> Result<Identity, Problem> {
    // An unfilled {{name}} is no passphrase: said, not tried.
    if source.passphrase.contains("{{") {
        return Err(Problem::new(format!(
            "The client certificate's passphrase {} isn't defined — give it as a secret of the environment.",
            source.passphrase
        )));
    }
    let secret = source.passphrase.as_str();
    if source.bundle.is_some() {
        let bytes = read(source.bundle.as_deref(), "PKCS#12 bundle", source)?;
        return bundle(&bytes, secret);
    }
    let chain_bytes = read(source.certificate.as_deref(), "certificate", source)?;
    let key_bytes = read(source.key.as_deref(), "key", source)?;
    let chain = CertificateDer::pem_slice_iter(&chain_bytes)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| {
            Problem::new(format!("The client certificate file has no PEM certificate ({error})."))
        })?;
    if chain.is_empty() {
        return Err(Problem::new("The client certificate file has no PEM certificate."));
    }
    let key = key(&key_bytes, secret).map_err(|error| {
        let hint = if secret.is_empty() {
            "if it is encrypted, give its passphrase"
        } else {
            "the passphrase may be wrong"
        };
        Problem::new(format!("The client key couldn't be read — {hint} ({error})."))
    })?;
    Ok(Identity { chain, key })
}

/// A PEM key: PKCS#8, PKCS#1 or SEC1 as written, or PKCS#8 encrypted with
/// `secret`. OpenSSL's older encrypted PEM (`Proc-Type: 4,ENCRYPTED`) isn't
/// read: `openssl pkcs8 -topk8` writes one that is.
fn key(bytes: &[u8], secret: &str) -> Result<PrivateKeyDer<'static>, String> {
    let text = String::from_utf8_lossy(bytes);
    if text.contains("Proc-Type: 4,ENCRYPTED") {
        return Err(
            "a key in OpenSSL's older encrypted PEM; `openssl pkcs8 -topk8` writes it as PKCS#8"
                .into(),
        );
    }
    if text.contains("-----BEGIN ENCRYPTED PRIVATE KEY-----") {
        let (label, der) = pkcs8::der::pem::decode_vec(bytes).map_err(|it| it.to_string())?;
        if label != "ENCRYPTED PRIVATE KEY" {
            return Err(format!("a {label} where an encrypted key was"));
        }
        let info = EncryptedPrivateKeyInfoRef::from_der(&der).map_err(|it| it.to_string())?;
        let document = info.decrypt(secret).map_err(|it| it.to_string())?;
        return Ok(PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(document.as_bytes().to_vec())));
    }
    PrivateKeyDer::from_pem_slice(bytes).map_err(|it| it.to_string())
}

fn bundle(bytes: &[u8], secret: &str) -> Result<Identity, Problem> {
    let failed = |error: String| {
        let hint = if secret.is_empty() {
            "it may need its passphrase"
        } else {
            "the passphrase may be wrong"
        };
        Problem::new(format!("The PKCS#12 bundle couldn't be opened — {hint} ({error})."))
    };
    let store = KeyStore::from_pkcs12(bytes, secret, Pkcs12ImportPolicy::Relaxed)
        .map_err(|error| failed(error.to_string()))?;
    let Some((_, chain)) = store.private_key_chain() else {
        return Err(Problem::new("The PKCS#12 bundle holds no certificate."));
    };
    if chain.certs().is_empty() {
        return Err(Problem::new("The PKCS#12 bundle holds no certificate."));
    }
    Ok(Identity {
        chain: chain.certs().iter().map(|it| CertificateDer::from(it.as_der().to_vec())).collect(),
        key: PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(chain.key().as_der().to_vec())),
    })
}

/// The TLS a call to a host goes over: its server checked as `trust` says,
/// `identity` presented when it asks.
pub fn tls(trust: &Trust, identity: Option<&Identity>) -> Result<Arc<ClientConfig>, Problem> {
    overterm_database_tls::client_with(trust, identity).map_err(Problem::new)
}
