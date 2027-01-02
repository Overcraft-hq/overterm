use std::collections::BTreeMap;
use std::fmt;
use std::sync::{Mutex, MutexGuard, PoisonError};

use super::{Secret, SecretError, SecretName, SecretStore};

/// A store that forgets: for tests and isolated runs. Nothing of it reaches
/// the system's.
#[derive(Default)]
pub struct MemorySecrets(Mutex<Kept>);

#[derive(Default)]
struct Kept {
    secrets: BTreeMap<SecretName, Secret>,
    failing: Option<SecretError>,
}

impl MemorySecrets {
    pub fn new() -> Self {
        Self::default()
    }

    /// Every call answers this error until told otherwise: a locked keychain,
    /// a missing keyring.
    pub fn fail_with(&self, error: Option<SecretError>) {
        self.kept().failing = error;
    }

    /// What has been saved, by name.
    pub fn names(&self) -> Vec<SecretName> {
        self.kept().secrets.keys().cloned().collect()
    }

    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn open(&self) -> Result<MutexGuard<'_, Kept>, SecretError> {
        let kept = self.kept();
        match &kept.failing {
            Some(error) => Err(error.clone()),
            None => Ok(kept),
        }
    }
}

impl SecretStore for MemorySecrets {
    fn read(&self, name: &SecretName) -> Result<Option<Secret>, SecretError> {
        Ok(self.open()?.secrets.get(name).map(Secret::duplicate))
    }

    fn write(&self, name: &SecretName, _label: &str, secret: &Secret) -> Result<(), SecretError> {
        self.open()?.secrets.insert(name.clone(), secret.duplicate());
        Ok(())
    }

    fn remove(&self, name: &SecretName) -> Result<(), SecretError> {
        self.open()?.secrets.remove(name);
        Ok(())
    }
}

impl fmt::Debug for MemorySecrets {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "MemorySecrets({})", self.kept().secrets.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_keeps_what_every_store_keeps() {
        super::super::check_a_store(&MemorySecrets::new());
    }

    #[test]
    fn a_store_that_fails_says_so_and_not_that_there_is_none() {
        let store = MemorySecrets::new();
        let name = SecretName::new("s", "a");
        store.write(&name, "l", &Secret::from("x".to_owned())).unwrap();
        store.fail_with(Some(SecretError::Locked));
        assert_eq!(store.read(&name).unwrap_err(), SecretError::Locked);
        store.fail_with(None);
        assert!(store.read(&name).unwrap().is_some());
    }
}
