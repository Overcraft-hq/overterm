use std::sync::{Mutex, PoisonError};

use security_framework::base::Error;
use security_framework::item::{
    ItemAddOptions, ItemAddValue, ItemClass, ItemSearchOptions, ItemUpdateOptions, ItemUpdateValue,
    SearchResult, update_item,
};
use security_framework::os::macos::keychain::SecKeychain;

use core_foundation::data::CFData;

use super::{Secret, SecretError, SecretName, SecretStore};

/// Statuses of `SecBase.h`.
mod status {
    pub(super) const USER_CANCELED: i32 = -128;
    pub(super) const NOT_AVAILABLE: i32 = -25291;
    pub(super) const AUTH_FAILED: i32 = -25293;
    pub(super) const NO_SUCH_KEYCHAIN: i32 = -25294;
    pub(super) const DUPLICATE_ITEM: i32 = -25299;
    pub(super) const ITEM_NOT_FOUND: i32 = -25300;
    pub(super) const NO_DEFAULT_KEYCHAIN: i32 = -25307;
    pub(super) const INTERACTION_NOT_ALLOWED: i32 = -25308;
    pub(super) const INVALID_OWNER_EDIT: i32 = -25244;
}

/// A keychain file: the login one, where the Swift app's items are. The newer
/// data-protection keychain needs a signature with an entitlement, which
/// neither app has.
pub(crate) struct Keychain {
    /// `None`: the person's. A test has a keychain of its own.
    only: Option<Mutex<SecKeychain>>,
}

impl Keychain {
    pub(crate) fn login() -> Self {
        Self { only: None }
    }

    fn search(&self, name: &SecretName) -> ItemSearchOptions {
        let mut search = ItemSearchOptions::new();
        search.class(ItemClass::generic_password()).service(&name.service).account(&name.account);
        if let Some(only) = &self.only {
            let keychain = only.lock().unwrap_or_else(PoisonError::into_inner);
            search.keychains(std::slice::from_ref(&keychain));
        }
        search
    }

    fn add(&self, name: &SecretName, label: &str, data: CFData) -> Result<(), Error> {
        let value = ItemAddValue::Data { class: ItemClass::generic_password(), data };
        let mut item = ItemAddOptions::new(value);
        item.set_service(&name.service).set_account_name(&name.account).set_label(label);
        if let Some(only) = &self.only {
            let keychain = only.lock().unwrap_or_else(PoisonError::into_inner);
            item.set_location(security_framework::item::Location::FileKeychain(keychain.clone()));
        }
        item.add()
    }
}

fn said(error: Error) -> SecretError {
    match error.code() {
        status::USER_CANCELED | status::AUTH_FAILED => SecretError::Refused,
        status::INTERACTION_NOT_ALLOWED => SecretError::Locked,
        status::DUPLICATE_ITEM | status::INVALID_OWNER_EDIT => SecretError::AnotherApps,
        status::NOT_AVAILABLE | status::NO_SUCH_KEYCHAIN | status::NO_DEFAULT_KEYCHAIN => {
            SecretError::NoStore(error.to_string())
        }
        // The system's words for the number: they name no item.
        _ => SecretError::Failed(error.to_string()),
    }
}

impl SecretStore for Keychain {
    fn read(&self, name: &SecretName) -> Result<Option<Secret>, SecretError> {
        let mut search = self.search(name);
        search.load_data(true).limit(1);
        match search.search() {
            Ok(found) => Ok(found.into_iter().find_map(|one| match one {
                SearchResult::Data(bytes) => Some(Secret::from(bytes)),
                _ => None,
            })),
            Err(error) if error.code() == status::ITEM_NOT_FOUND => Ok(None),
            Err(error) => Err(said(error)),
        }
    }

    /// Changed where it is, else added. Removing it first and adding it anew
    /// failed silently on an item another build had made: the removal was
    /// refused, the addition a duplicate, and the new password went nowhere.
    fn write(&self, name: &SecretName, label: &str, secret: &Secret) -> Result<(), SecretError> {
        let data = CFData::from_buffer(secret.expose());
        let mut change = ItemUpdateOptions::new();
        change.set_value(ItemUpdateValue::Data(data.clone())).set_label(label);
        match update_item(&self.search(name), &change) {
            Err(error) if error.code() == status::ITEM_NOT_FOUND => {
                self.add(name, label, data).map_err(said)
            }
            other => other.map_err(said),
        }
    }

    fn remove(&self, name: &SecretName) -> Result<(), SecretError> {
        match self.search(name).delete() {
            Err(error) if error.code() != status::ITEM_NOT_FOUND => Err(said(error)),
            _ => Ok(()),
        }
    }
}

#[cfg(test)]
mod tests {
    use security_framework::os::macos::keychain::CreateOptions;

    use super::*;

    /// A keychain file of the test's own, in a temporary folder: made with
    /// its password, so it is open, and not put among the person's. Whatever
    /// would show a dialog is an error while the test runs.
    #[test]
    fn a_keychain_of_its_own_keeps_what_every_store_keeps() {
        let _no_dialogs = SecKeychain::disable_user_interaction().unwrap();
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("test.keychain-db");
        let keychain =
            CreateOptions::new().password("of the test").prompt_user(false).create(&file).unwrap();
        let store = Keychain { only: Some(Mutex::new(keychain)) };
        super::super::check_a_store(&store);

        // Nothing readable on disk, and nothing in the person's keychain.
        let name = SecretName::new("io.github.overcraft-hq.overterm.test", "plain");
        store.write(&name, "Overterm test", &Secret::from("find-me-in-a-file".to_owned())).unwrap();
        for entry in std::fs::read_dir(folder.path()).unwrap() {
            let bytes = std::fs::read(entry.unwrap().path()).unwrap();
            assert!(!bytes.windows(17).any(|part| part == b"find-me-in-a-file"));
        }
    }

    #[test]
    fn each_trouble_is_told_apart() {
        let said = |code| said(Error::from_code(code));
        assert_eq!(said(-128), SecretError::Refused);
        assert_eq!(said(-25308), SecretError::Locked);
        assert_eq!(said(-25299), SecretError::AnotherApps);
        assert!(matches!(said(-25307), SecretError::NoStore(_)));
        assert!(matches!(said(-50), SecretError::Failed(_)));
    }
}
