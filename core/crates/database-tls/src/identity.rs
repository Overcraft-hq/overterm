//! A client's certificate and key read from their bytes — a PEM chain and a
//! PEM key (PKCS#8, PKCS#1 or SEC1, or PKCS#8 encrypted), or a PKCS#12
//! bundle (AES, or the legacy 3DES/RC2) — the one loader the database
//! drivers (Kafka's mTLS, Swift's `KafkaClientIdentity`) and the API client
//! (bruno.json's `clientCertificates`, Swift's `GRPCClientIdentity`) share.
//! Where the bytes come from, and the words a failure is said in, are the
//! caller's: [`Unreadable`] says only what went wrong. Nothing is written
//! anywhere; the key is held in memory for the connection.

use p12_keystore::{KeyStore, Pkcs12ImportPolicy};
use pkcs8::EncryptedPrivateKeyInfoRef;
use pkcs8::der::Decode;
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};

use crate::Identity;

/// The largest certificate, key or bundle a caller reads: a real one is a
/// few KB.
pub const LARGEST: u64 = 1 << 20;

/// Why an identity couldn't be read; the parser's own words inside.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Unreadable {
    /// The chain's bytes hold no PEM certificate — `Some` with why, when
    /// one was there but couldn't be read.
    NoCertificate(Option<String>),
    /// The key couldn't be read or decrypted.
    Key(String),
    /// The PKCS#12 bundle couldn't be opened.
    Bundle(String),
    /// The bundle opened and holds no certificate.
    EmptyBundle,
}

/// A PEM chain and its PEM key, the key decrypted with `passphrase` when it
/// is encrypted PKCS#8.
pub fn from_pem(chain: &[u8], key: &[u8], passphrase: &str) -> Result<Identity, Unreadable> {
    let chain = CertificateDer::pem_slice_iter(chain)
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| Unreadable::NoCertificate(Some(error.to_string())))?;
    if chain.is_empty() {
        return Err(Unreadable::NoCertificate(None));
    }
    let key = pem_key(key, passphrase).map_err(Unreadable::Key)?;
    Ok(Identity { chain, key })
}

/// A PKCS#12 bundle opened with `passphrase`: its key and its chain, the
/// key's own certificate first.
pub fn from_pkcs12(bytes: &[u8], passphrase: &str) -> Result<Identity, Unreadable> {
    let store = KeyStore::from_pkcs12(bytes, passphrase, Pkcs12ImportPolicy::Relaxed)
        .map_err(|error| Unreadable::Bundle(error.to_string()))?;
    let Some((_, chain)) = store.private_key_chain() else {
        return Err(Unreadable::EmptyBundle);
    };
    if chain.certs().is_empty() {
        return Err(Unreadable::EmptyBundle);
    }
    Ok(Identity {
        chain: chain.certs().iter().map(|it| CertificateDer::from(it.as_der().to_vec())).collect(),
        key: PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(chain.key().as_der().to_vec())),
    })
}

/// A PEM key: PKCS#8, PKCS#1 or SEC1 as written, or PKCS#8 encrypted with
/// `secret`. OpenSSL's older encrypted PEM (`Proc-Type: 4,ENCRYPTED`) isn't
/// read: `openssl pkcs8 -topk8` writes one that is.
fn pem_key(bytes: &[u8], secret: &str) -> Result<PrivateKeyDer<'static>, String> {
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
