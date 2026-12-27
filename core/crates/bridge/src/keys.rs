//! What opens one pane's tools and nothing else.

use std::fmt;
use std::hint::black_box;

use zeroize::Zeroizing;

/// The system gave no random bytes, so there is no key. Never a weaker one: the
/// pane starts without the bridge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NoKey;

impl fmt::Display for NoKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("the system gave no random bytes for a key")
    }
}

impl std::error::Error for NoKey {}

/// `bytes` of the system's own randomness, in hexadecimal.
pub(crate) fn random(bytes: usize) -> Result<Zeroizing<String>, NoKey> {
    let mut raw = Zeroizing::new(vec![0; bytes]);
    getrandom::fill(&mut raw).map_err(|_| NoKey)?;
    let mut text = Zeroizing::new(String::with_capacity(bytes * 2));
    for byte in raw.iter() {
        for half in [byte >> 4, byte & 15] {
            text.push(char::from_digit(half.into(), 16).unwrap_or('0'));
        }
    }
    Ok(text)
}

/// One pane's key: 256 bits. It is told to nobody but the pane's environment,
/// and no error, log or `Debug` has it.
#[derive(Clone)]
pub(crate) struct Key(Zeroizing<String>);

impl Key {
    pub(crate) fn new() -> Result<Self, NoKey> {
        random(32).map(Self)
    }

    /// For the pane's environment alone.
    pub(crate) fn told(&self) -> &str {
        &self.0
    }

    /// Whether `authorization`, a request's header, is this key's
    /// (`Bearer <key>`). How long that takes doesn't say where the two differ.
    pub(crate) fn opens(&self, authorization: &[u8]) -> bool {
        let Some(given) = authorization.strip_prefix(b"Bearer ") else { return false };
        let own = self.0.as_bytes();
        given.len() == own.len()
            && given.iter().zip(own).fold(0, |all, (a, b)| black_box(all | (a ^ b))) == 0
    }
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Key")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_is_long_never_the_same_and_told_by_no_debug() {
        let (one, other) = (Key::new().unwrap(), Key::new().unwrap());
        assert_eq!(one.told().len(), 64);
        assert!(one.told().bytes().all(|byte| byte.is_ascii_hexdigit()));
        assert_ne!(one.told(), other.told());
        assert_eq!(format!("{one:?}"), "Key");
    }

    #[test]
    fn only_the_whole_key_opens() {
        let (key, other) = (Key::new().unwrap(), Key::new().unwrap());
        let own = key.told();
        assert!(key.opens(format!("Bearer {own}").as_bytes()));
        for given in [
            String::new(),
            "Bearer ".to_owned(),
            own.to_owned(),
            format!("bearer {own}"),
            format!("Bearer {own} "),
            format!("Bearer  {own}"),
            format!("Bearer {own}{own}"),
            format!("Bearer {}", &own[..63]),
            format!("Bearer {}", own.to_uppercase()),
            format!("Bearer {}", other.told()),
        ] {
            assert!(!key.opens(given.as_bytes()));
        }
    }
}
