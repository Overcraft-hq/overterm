//! Passwords and keys, in the system's own store: the login keychain on
//! macOS, the Secret Service (GNOME Keyring, KWallet) on Linux.
//!
//! **There is no fallback.** Where there is no store the answer is
//! [`SecretError::NoStore`], and the page says that nothing can be
//! remembered. A secret is never written to a file of ours, a log, or an
//! error's message.
//!
//! # Reading what the Swift app saved
//!
//! A [`SecretName`] is a service and an account, the two the Swift app finds
//! its generic passwords by. With [`App::OVERTERM`](crate::App::OVERTERM)'s
//! id for `<id>`:
//!
//! | What | Service | Account |
//! |---|---|---|
//! | database connections | `<id>.database` | `<UUID>\|password`, and `serviceAccount`, `ssh`, `registry`, `clientKey`, `clientPassphrase` |
//! | API environments | `<id>.api-secrets` | `<collection's path>\|<environment>\|<name>` |
//! | MCP servers | `Overterm MCP` | `<server>\|<name>` |
//! | Docker domains | `<id>.docker-domains` | `ca` |
//! | browser logins | `<id>.browser-logins.<profile>` | `<UUID>`; its site is in a third field (`kSecAttrGeneric`), not read here yet |
//! | browser, one a site | `<id>.browser-passwords` | the site's key |
//! | web extensions | `<id>.browser-extensions` | the extension's |
//!
//! UUIDs are in capitals, as Swift writes them. macOS asks the person before
//! another program reads an item, so such a read may block until they answer:
//! one at a time, when it is first needed, and never on the interface's
//! thread. `examples/keychain_question.rs` shows what is asked.

mod memory;

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;

use std::fmt;
use std::sync::Arc;

use zeroize::Zeroizing;

pub use memory::MemorySecrets;

/// A password, a key, a token. It can't be printed, copied by accident or
/// written with a serializer, and its bytes are overwritten when it is
/// dropped. That is this copy: what the system's libraries held while they
/// handed it over is theirs to clear.
///
/// ```compile_fail
/// let secret = overterm_platform::secrets::Secret::from("hunter2".to_owned());
/// println!("{secret}");
/// ```
///
/// ```compile_fail
/// let secret = overterm_platform::secrets::Secret::from("hunter2".to_owned());
/// let another = secret.clone();
/// ```
pub struct Secret(Zeroizing<Vec<u8>>);

impl Secret {
    /// The bytes. Named so that a search finds every place that has them.
    pub fn expose(&self) -> &[u8] {
        &self.0
    }

    /// As text; `None` when it isn't.
    pub fn expose_text(&self) -> Option<&str> {
        std::str::from_utf8(&self.0).ok()
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// A second copy, on purpose.
    #[must_use]
    pub fn duplicate(&self) -> Self {
        Self(self.0.clone())
    }
}

/// Takes the text's own memory: no copy of it is left behind.
impl From<String> for Secret {
    fn from(text: String) -> Self {
        Self(Zeroizing::new(text.into_bytes()))
    }
}

impl From<Vec<u8>> for Secret {
    fn from(bytes: Vec<u8>) -> Self {
        Self(Zeroizing::new(bytes))
    }
}

/// Not even its length.
impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret")
    }
}

/// What finds a secret: whose it is, and which of theirs.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct SecretName {
    pub service: String,
    pub account: String,
}

impl SecretName {
    pub fn new(service: impl Into<String>, account: impl Into<String>) -> Self {
        Self { service: service.into(), account: account.into() }
    }
}

/// None holds a secret, or the name of one.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum SecretError {
    /// No keyring runs, or the login has no keychain.
    #[error(
        "this system has no place for passwords that is running, so none can be saved or read ({0})"
    )]
    NoStore(String),
    /// The person said no, or closed the question.
    #[error("the password store was not opened")]
    Refused,
    /// A question would have been needed, and none can be shown (over SSH).
    #[error("the password store is locked, and can't ask to be opened here")]
    Locked,
    /// macOS lets only the app that made an item change it, and an app
    /// without a steady signature is another one after each update.
    #[error(
        "the saved one was made by another build of the app: delete it in Keychain Access, then save it again"
    )]
    AnotherApps,
    #[error("the password store answered with an error: {0}")]
    Failed(String),
    #[error("passwords can't be saved on Windows yet")]
    NotYet,
}

/// Where secrets are kept. Every call may block for as long as a person takes
/// to answer a question of the system's.
pub trait SecretStore: Send + Sync {
    /// `None`: there is none by that name. Any trouble is an error, never
    /// passed off as none: "no password" was all a server said once.
    fn read(&self, name: &SecretName) -> Result<Option<Secret>, SecretError>;

    /// Saves it, in the place of the one that was there. `label` is what the
    /// system's own password app shows, so no secret and nothing private.
    fn write(&self, name: &SecretName, label: &str, secret: &Secret) -> Result<(), SecretError>;

    /// Removes it; fine when there is none.
    fn remove(&self, name: &SecretName) -> Result<(), SecretError>;
}

pub(crate) fn system_secrets() -> Arc<dyn SecretStore> {
    #[cfg(target_os = "macos")]
    return Arc::new(macos::Keychain::login());
    #[cfg(target_os = "linux")]
    return Arc::new(linux::SecretService::of_the_session());
    #[cfg(windows)]
    return Arc::new(NotYet);
}

#[cfg(windows)]
struct NotYet;

#[cfg(windows)]
impl SecretStore for NotYet {
    fn read(&self, _: &SecretName) -> Result<Option<Secret>, SecretError> {
        Err(SecretError::NotYet)
    }

    fn write(&self, _: &SecretName, _: &str, _: &Secret) -> Result<(), SecretError> {
        Err(SecretError::NotYet)
    }

    fn remove(&self, _: &SecretName) -> Result<(), SecretError> {
        Err(SecretError::NotYet)
    }
}

/// What every store has to do, for each one's test.
#[cfg(test)]
pub(crate) fn check_a_store(store: &dyn SecretStore) {
    let name = SecretName::new("io.github.overcraft-hq.overterm.test", "4F0C|password");
    let other = SecretName::new("io.github.overcraft-hq.overterm.test", "4F0C|ssh");
    assert!(store.read(&name).unwrap().is_none());
    store.write(&name, "Overterm test", &Secret::from("first".to_owned())).unwrap();
    store.write(&name, "Overterm test", &Secret::from("pässwort \n 2".to_owned())).unwrap();
    store.write(&other, "Overterm test", &Secret::from(vec![0, 159, 146, 150])).unwrap();
    let read = store.read(&name).unwrap().expect("saved");
    assert_eq!(read.expose_text(), Some("pässwort \n 2"), "the second in the place of the first");
    let read = store.read(&other).unwrap().expect("saved");
    assert_eq!(read.expose(), [0, 159, 146, 150], "bytes, not text");
    assert_eq!(read.expose_text(), None);
    store.remove(&name).unwrap();
    store.remove(&name).unwrap();
    assert!(store.read(&name).unwrap().is_none());
    assert!(store.read(&other).unwrap().is_some(), "only the one named");
    store.remove(&other).unwrap();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_secret_says_nothing_of_itself() {
        let secret = Secret::from("hunter2".to_owned());
        assert_eq!(format!("{secret:?}"), "Secret");
        assert_eq!(format!("{:?}", Some(secret.duplicate())), "Some(Secret)");
        assert_eq!(secret.expose_text(), Some("hunter2"));
    }

    #[test]
    fn a_secret_is_cleared_when_it_is_dropped() {
        fn cleared<T: zeroize::ZeroizeOnDrop>(_: &T) {}
        // Its only field is one that clears itself; that it does is the
        // zeroize crate's to test.
        cleared(&Secret::from(vec![1]).0);
    }

    #[test]
    fn no_error_tells_a_name_or_a_secret() {
        let store = MemorySecrets::new();
        store.fail_with(Some(SecretError::Failed("status -50".into())));
        let name = SecretName::new("service-name", "account-name");
        let error = store.write(&name, "label", &Secret::from("hunter2".to_owned())).unwrap_err();
        let said = format!("{error} {error:?}");
        for word in ["hunter2", "service-name", "account-name"] {
            assert!(!said.contains(word), "{said}");
        }
    }
}
