//! mTLS's client certificate (Swift's `KafkaClientIdentity`): a PKCS#12
//! bundle, or a PEM certificate chain and its private key. What signs — the
//! bundle or the key — is kept in the keychain with its passphrase
//! (`SecretKind::ClientKey`, `ClientPassphrase`), never in connections.json;
//! only a PEM chain, which is public, stays a file the connection names.
//! Read through the loader the API client shares
//! (`overterm_database_tls::identity`), said in Swift's words.

use std::fmt;
use std::io::Read;
use std::path::PathBuf;

use base64::Engine;
use overterm_database::connection::ClientCertificate;
use overterm_database::result::DatabaseError;
use overterm_database_tls::Identity;
use overterm_database_tls::identity::{self as shared, LARGEST, Unreadable};
use zeroize::Zeroizing;

/// What a connection presents when its broker asks for a certificate.
#[derive(Clone)]
pub struct ClientIdentity {
    pub format: ClientCertificate,
    /// The PEM chain's file, `~` already expanded; for a bundle, only the
    /// name of the file it was read from (unread).
    pub chain_file: PathBuf,
    /// The keychain's value: a PEM key as its text, a bundle as base64.
    pub stored: Option<Zeroizing<String>>,
    pub passphrase: Option<Zeroizing<String>>,
}

impl fmt::Debug for ClientIdentity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClientIdentity")
            .field("format", &self.format)
            .field("chain_file", &self.chain_file)
            .finish_non_exhaustive()
    }
}

impl ClientIdentity {
    /// The certificate and key, read now: the chain's file and the
    /// keychain's value.
    pub fn read(&self) -> Result<Option<Identity>, DatabaseError> {
        let mut chain = None;
        if self.format == ClientCertificate::Pem {
            let unreadable = || {
                DatabaseError::failed(format!(
                    "The client certificate {} can't be read — choose it again in Edit Connection….",
                    self.chain_file.display()
                ))
            };
            let file = std::fs::File::open(&self.chain_file).map_err(|_| unreadable())?;
            let mut bytes = Vec::new();
            // One byte past the limit says it is over.
            file.take(LARGEST + 1).read_to_end(&mut bytes).map_err(|_| unreadable())?;
            if bytes.len() as u64 > LARGEST {
                return Err(unreadable());
            }
            chain = Some(bytes);
        }
        load(
            self.format,
            self.stored.as_deref().map(String::as_str),
            self.passphrase.as_deref().map(String::as_str),
            chain.as_deref(),
        )
    }
}

/// What the keychain keeps for a file picked: a PEM key as its text, a
/// PKCS#12 bundle as base64.
pub fn stored(data: &[u8], format: ClientCertificate) -> Result<Zeroizing<String>, DatabaseError> {
    if data.len() as u64 > LARGEST {
        return Err(DatabaseError::failed(
            "That file is over 1 MB — it isn't a key or a PKCS#12 bundle.",
        ));
    }
    match format {
        ClientCertificate::None => Ok(Zeroizing::new(String::new())),
        ClientCertificate::Pkcs12 => {
            Ok(Zeroizing::new(base64::engine::general_purpose::STANDARD.encode(data)))
        }
        ClientCertificate::Pem => {
            let text = Zeroizing::new(String::from_utf8_lossy(data).into_owned());
            if !text.contains("-----BEGIN") || !text.contains("PRIVATE KEY-----") {
                return Err(DatabaseError::failed(
                    "That file has no PEM private key (-----BEGIN … PRIVATE KEY-----).",
                ));
            }
            Ok(text)
        }
    }
}

/// The certificate and key to present, or none when the connection names
/// none. `stored` is the keychain's value, `chain_pem` the PEM chain's
/// file's bytes.
pub fn load(
    format: ClientCertificate,
    stored: Option<&str>,
    passphrase: Option<&str>,
    chain_pem: Option<&[u8]>,
) -> Result<Option<Identity>, DatabaseError> {
    if format == ClientCertificate::None {
        return Ok(None);
    }
    let Some(stored) = stored.filter(|it| !it.is_empty()) else {
        return Err(DatabaseError::failed(if format == ClientCertificate::Pkcs12 {
            "The client certificate's PKCS#12 bundle isn't in the keychain — choose it again in Edit Connection…."
        } else {
            "The client certificate's private key isn't in the keychain — choose it again in Edit Connection…."
        }));
    };
    let secret = passphrase.unwrap_or("");
    let hint = |encrypted: &str| {
        if secret.is_empty() { encrypted.to_string() } else { "the passphrase may be wrong".into() }
    };
    let loaded = match format {
        ClientCertificate::None => return Ok(None),
        ClientCertificate::Pkcs12 => {
            let bytes = Zeroizing::new(
                base64::engine::general_purpose::STANDARD.decode(stored.trim()).map_err(|_| {
                    DatabaseError::failed(
                        "The keychain's PKCS#12 bundle is damaged — choose it again.",
                    )
                })?,
            );
            shared::from_pkcs12(&bytes, secret)
        }
        ClientCertificate::Pem => {
            let Some(chain) = chain_pem.filter(|it| !it.is_empty()) else {
                return Err(DatabaseError::failed(
                    "The client certificate file can't be read — choose it again in Edit Connection….",
                ));
            };
            shared::from_pem(chain, stored.as_bytes(), secret)
        }
    };
    loaded.map(Some).map_err(|unreadable| {
        DatabaseError::failed(match unreadable {
            Unreadable::NoCertificate(None) => {
                "The client certificate file has no PEM certificate.".to_string()
            }
            Unreadable::NoCertificate(Some(error)) => {
                format!("The client certificate file has no PEM certificate ({error}).")
            }
            Unreadable::Key(error) => format!(
                "The private key couldn't be read — {} ({error}).",
                hint("if it is encrypted, give its passphrase")
            ),
            Unreadable::Bundle(error) => format!(
                "The PKCS#12 bundle couldn't be opened — {} ({error}).",
                hint("it may need its passphrase")
            ),
            Unreadable::EmptyBundle => "The PKCS#12 bundle holds no certificate.".to_string(),
        })
    })
}
