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
use overterm_database_tls::identity::{self as shared, Unreadable};
use overterm_database_tls::{ClientConfig, Identity, Trust};

/// The largest certificate, key or bundle read: a real one is a few KB.
pub use overterm_database_tls::identity::LARGEST;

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

/// The certificate chain and key, read now through the loader the database
/// drivers share (`overterm_database_tls::identity`), said in the API
/// client's words.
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
        return shared::from_pkcs12(&bytes, secret).map_err(|it| said(it, secret));
    }
    let chain = read(source.certificate.as_deref(), "certificate", source)?;
    let key = read(source.key.as_deref(), "key", source)?;
    shared::from_pem(&chain, &key, secret).map_err(|it| said(it, secret))
}

fn said(unreadable: Unreadable, secret: &str) -> Problem {
    match unreadable {
        Unreadable::NoCertificate(None) => {
            Problem::new("The client certificate file has no PEM certificate.")
        }
        Unreadable::NoCertificate(Some(error)) => {
            Problem::new(format!("The client certificate file has no PEM certificate ({error})."))
        }
        Unreadable::Key(error) => {
            let hint = if secret.is_empty() {
                "if it is encrypted, give its passphrase"
            } else {
                "the passphrase may be wrong"
            };
            Problem::new(format!("The client key couldn't be read — {hint} ({error})."))
        }
        Unreadable::Bundle(error) => {
            let hint = if secret.is_empty() {
                "it may need its passphrase"
            } else {
                "the passphrase may be wrong"
            };
            Problem::new(format!("The PKCS#12 bundle couldn't be opened — {hint} ({error})."))
        }
        Unreadable::EmptyBundle => Problem::new("The PKCS#12 bundle holds no certificate."),
    }
}

/// The TLS a call to a host goes over: its server checked as `trust` says,
/// `identity` presented when it asks.
pub fn tls(trust: &Trust, identity: Option<&Identity>) -> Result<Arc<ClientConfig>, Problem> {
    overterm_database_tls::client_with(trust, identity).map_err(Problem::new)
}
