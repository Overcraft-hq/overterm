//! A release's files checked before any is used (docs/rust.md, Updates).
//!
//! The release carries `SHA256SUMS` and its Ed25519 signature,
//! `SHA256SUMS.sig`, made by the release workflow with a key only the
//! repository's secrets hold. The app has the public half built in
//! ([`PUBLIC_KEY`]). A file is used only when the signature is good, the sums
//! name it, its bytes hash to that sum, and GitHub's own digest, where it
//! says one, agrees — anything else and the file is deleted unused.

use std::collections::BTreeMap;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use ring::signature::{ED25519, UnparsedPublicKey};

/// The update key's public half, base64 of its 32 bytes, as the release
/// workflow builds the app with it (`OVERTERM_UPDATE_PUBLIC_KEY`, the
/// repository's variable). None in any other build, which then installs no
/// update and sends the person to the release's page.
pub const PUBLIC_KEY: Option<&str> = option_env!("OVERTERM_UPDATE_PUBLIC_KEY");

/// An Ed25519 public key.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PublicKey([u8; 32]);

impl PublicKey {
    /// From base64 of its 32 bytes, spaces around it allowed.
    pub fn from_base64(text: &str) -> Option<PublicKey> {
        let bytes = STANDARD.decode(text.trim()).ok()?;
        Some(PublicKey(bytes.try_into().ok()?))
    }

    /// The one built in, if this build has one that reads.
    pub fn built_in() -> Option<PublicKey> {
        PUBLIC_KEY.and_then(PublicKey::from_base64)
    }

    pub fn as_bytes(&self) -> &[u8; 32] {
        &self.0
    }
}

/// Why a release's files are not used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Refusal {
    /// This build has no key to check with: not the release workflow's.
    NoKey,
    /// The release carries no `SHA256SUMS` or no signature of it.
    Unsigned,
    /// The signature isn't the key's over these sums.
    BadSignature,
    /// The sums don't read, or name one file twice with two sums.
    BadSums,
    /// The sums don't name the file.
    NotListed { name: String },
    /// GitHub's digest of the file isn't the signed sum.
    DigestDisagrees { name: String },
    /// The downloaded bytes don't hash to the signed sum.
    Mismatched { name: String, found: String },
    /// Not the size the release says.
    WrongSize { name: String, expected: u64, found: u64 },
}

impl Refusal {
    /// What the person is told: the update wasn't used, and why, in a line.
    pub fn said(&self) -> String {
        match self {
            Refusal::NoKey => "This build can't check an update's signature, so it installs none. Download it from the release page.".to_owned(),
            Refusal::Unsigned => "The release isn't signed, so it wasn't downloaded. Download it from the release page, or wait for a signed one.".to_owned(),
            Refusal::BadSignature => "The release's signature isn't Overterm's, so nothing was installed.".to_owned(),
            Refusal::BadSums => "The release's checksums couldn't be read, so nothing was installed.".to_owned(),
            Refusal::NotListed { name } => format!("The release's checksums don't name {name}, so it wasn't used."),
            Refusal::DigestDisagrees { name } => format!("GitHub's checksum of {name} isn't the signed one, so it wasn't used."),
            Refusal::Mismatched { name, .. } => format!("{name} isn't what the release signed, so it was deleted, not opened. Try again, or download it from the release page."),
            Refusal::WrongSize { name, .. } => format!("{name} came in at another size than the release's, so it was deleted, not opened. Try again."),
        }
    }
}

/// `SHA256SUMS`' lines, as `sha256sum` writes them: `<hex>  <name>`, or
/// `<hex> *<name>`. A file named twice with two sums makes the whole
/// unreadable; a line that isn't one is passed over.
pub fn parse_sums(text: &str) -> Option<BTreeMap<String, String>> {
    let mut sums = BTreeMap::new();
    for line in text.lines() {
        let line = line.trim_end_matches('\r');
        let Some((hex, rest)) = line.split_once(' ') else { continue };
        let name = rest.strip_prefix(' ').or_else(|| rest.strip_prefix('*')).unwrap_or(rest);
        let Some(hex) = crate::release::sha256_hex(hex) else { continue };
        if name.is_empty() {
            continue;
        }
        if let Some(before) = sums.insert(name.to_owned(), hex.clone())
            && before != hex
        {
            return None;
        }
    }
    Some(sums)
}

/// The sums, once `signature` is `key`'s over exactly `sums`' bytes: 64 raw
/// bytes, or base64 of them.
pub fn trusted_sums(
    sums: &[u8],
    signature: &[u8],
    key: &PublicKey,
) -> Result<BTreeMap<String, String>, Refusal> {
    let signature = if signature.len() == 64 {
        signature.to_vec()
    } else {
        let text = std::str::from_utf8(signature).map_err(|_| Refusal::BadSignature)?;
        STANDARD.decode(text.trim()).map_err(|_| Refusal::BadSignature)?
    };
    UnparsedPublicKey::new(&ED25519, key.as_bytes())
        .verify(sums, &signature)
        .map_err(|_| Refusal::BadSignature)?;
    let text = std::str::from_utf8(sums).map_err(|_| Refusal::BadSums)?;
    parse_sums(text).ok_or(Refusal::BadSums)
}

/// The SHA-256 a file must have: the signed sum, which GitHub's digest, if it
/// says one, has to agree with.
pub fn expected(
    sums: &BTreeMap<String, String>,
    name: &str,
    github: Option<&str>,
) -> Result<String, Refusal> {
    let sum = sums.get(name).ok_or_else(|| Refusal::NotListed { name: name.to_owned() })?;
    if github.is_some_and(|it| it != sum) {
        return Err(Refusal::DigestDisagrees { name: name.to_owned() });
    }
    Ok(sum.clone())
}

#[cfg(test)]
mod tests {
    use ring::rand::SystemRandom;
    use ring::signature::{Ed25519KeyPair, KeyPair};

    use super::*;

    fn pair() -> (Ed25519KeyPair, PublicKey) {
        let document = Ed25519KeyPair::generate_pkcs8(&SystemRandom::new()).expect("a key");
        let pair = Ed25519KeyPair::from_pkcs8(document.as_ref()).expect("its pair");
        let public = PublicKey(pair.public_key().as_ref().try_into().expect("32 bytes"));
        (pair, public)
    }

    #[test]
    fn signed_sums_only() {
        let (signer, key) = pair();
        let hex = "ab".repeat(32);
        let sums =
            format!("{hex}  Overterm-1-x64-setup.exe\n{} *b.deb\nnot a line\n", "cd".repeat(32));
        let signature = signer.sign(sums.as_bytes());
        let read = trusted_sums(sums.as_bytes(), signature.as_ref(), &key).expect("good");
        assert_eq!(read.get("Overterm-1-x64-setup.exe"), Some(&hex));
        assert_eq!(read.get("b.deb").map(String::as_str), Some(&*"cd".repeat(32)));
        let base64 = STANDARD.encode(signature.as_ref());
        assert!(trusted_sums(sums.as_bytes(), format!("{base64}\n").as_bytes(), &key).is_ok());

        let tampered = sums.replace("ab", "ac");
        assert_eq!(
            trusted_sums(tampered.as_bytes(), signature.as_ref(), &key),
            Err(Refusal::BadSignature)
        );
        let (_, other) = pair();
        assert_eq!(
            trusted_sums(sums.as_bytes(), signature.as_ref(), &other),
            Err(Refusal::BadSignature)
        );
        assert_eq!(trusted_sums(sums.as_bytes(), b"short", &key), Err(Refusal::BadSignature));
    }

    /// What the release workflow's `openssl pkeyutl -sign -rawin` makes, and
    /// its `pkey -pubout -outform DER | tail -c 32 | base64`, from a key made
    /// for this test and thrown away.
    #[test]
    fn openssls_signature_reads() {
        let key =
            PublicKey::from_base64("Sj7YJN2v4K2UZVRJx1j8Cei0CagL8yOw5PByG5Wh7qg=").expect("a key");
        let signature = STANDARD
            .decode("Koh/fVO7JiS+yhTJdLQiEyVrqX3DKUA6aueudL41qG284NcSMC66Q+fQ8lB5SSAk/lH+FBc8FtIMAqC0UXwnDg==")
            .expect("its signature");
        assert_eq!(
            trusted_sums(b"abc  file\n", &signature, &key),
            Ok(BTreeMap::new()),
            "abc is no sum"
        );
        assert_eq!(trusted_sums(b"abd  file\n", &signature, &key), Err(Refusal::BadSignature));
    }

    #[test]
    fn a_name_twice_with_two_sums() {
        let text = format!("{}  a\n{}  a\n", "ab".repeat(32), "cd".repeat(32));
        assert_eq!(parse_sums(&text), None);
        let same = format!("{}  a\r\n{}  a\r\n", "ab".repeat(32), "ab".repeat(32));
        assert_eq!(parse_sums(&same).map(|it| it.len()), Some(1));
    }

    #[test]
    fn githubs_digest_has_to_agree() {
        let sums = BTreeMap::from([("a".to_owned(), "ab".repeat(32))]);
        assert_eq!(expected(&sums, "a", None), Ok("ab".repeat(32)));
        assert_eq!(expected(&sums, "a", Some(&"ab".repeat(32))), Ok("ab".repeat(32)));
        assert_eq!(
            expected(&sums, "a", Some(&"cd".repeat(32))),
            Err(Refusal::DigestDisagrees { name: "a".into() })
        );
        assert_eq!(expected(&sums, "b", None), Err(Refusal::NotListed { name: "b".into() }));
    }

    #[test]
    fn keys_read() {
        let (_, key) = pair();
        let text = STANDARD.encode(key.as_bytes());
        assert_eq!(PublicKey::from_base64(&format!(" {text}\n")), Some(key));
        assert_eq!(PublicKey::from_base64("AAAA"), None);
    }
}
