//! The Credential Manager, as generic credentials of this user on this
//! computer. Its own page shows them, by the name and the label.
//!
//! - One holds 2,560 bytes, less than a key of 4,096 bits: a longer secret is
//!   several, the later ones with a number at the end of their name.
//! - It takes two names for one that differ by capitals. Ours may differ by
//!   that alone, so each name ends with a number made of it as it is.

#![allow(unsafe_code, reason = "the Credential Manager's own calls")]

use std::io;
use std::sync::{Mutex, PoisonError};

use windows::Win32::Foundation::{ERROR_NO_SUCH_LOGON_SESSION, ERROR_NOT_FOUND};
use windows::Win32::Security::Credentials::{
    CRED_MAX_CREDENTIAL_BLOB_SIZE, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW,
    CredDeleteW, CredFree, CredReadW, CredWriteW,
};
use windows::core::{PCWSTR, PWSTR};
use zeroize::Zeroize;

use super::{Secret, SecretError, SecretName, SecretStore};
use crate::win32::error;

const PIECE: usize = CRED_MAX_CREDENTIAL_BLOB_SIZE as usize;

/// More than its `CRED_MAX_USERNAME_LENGTH` is an error.
const LABEL: usize = 512;

/// The lock: a long secret is written in several steps, and none is read
/// between two of them.
#[derive(Default)]
pub(super) struct CredentialManager(Mutex<()>);

impl SecretStore for CredentialManager {
    fn read(&self, name: &SecretName) -> Result<Option<Secret>, SecretError> {
        let _alone = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let mut pieces: Vec<Secret> = Vec::new();
        loop {
            let Some(piece) = read(&target(name, pieces.len())?)? else {
                if pieces.is_empty() {
                    return Ok(None);
                }
                return Err(SecretError::Failed("a part of it is gone".to_owned()));
            };
            let is_last = piece.expose().len() < PIECE;
            pieces.push(piece);
            if is_last {
                break;
            }
        }
        if let [_] = pieces[..] {
            return Ok(pieces.pop());
        }
        // At once as large as it has to be: growing leaves copies behind.
        let mut whole = Vec::with_capacity(pieces.len() * PIECE);
        for piece in &pieces {
            whole.extend_from_slice(piece.expose());
        }
        Ok(Some(whole.into()))
    }

    fn write(&self, name: &SecretName, label: &str, secret: &Secret) -> Result<(), SecretError> {
        let _alone = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        let bytes = secret.expose();
        // The last is never full, which is how it is known.
        let last = bytes.len() / PIECE;
        // Of a long one no half may be left with half of another: the old one
        // goes first, and the new one's beginning comes last.
        if last > 0 || read(&target(name, 1)?)?.is_some() {
            remove(name)?;
        }
        for place in (0..=last).rev() {
            let piece = &bytes[place * PIECE..bytes.len().min((place + 1) * PIECE)];
            if let Err(error) = write(&target(name, place)?, label, piece) {
                if last > 0 {
                    let _ = remove(name);
                }
                return Err(error);
            }
        }
        Ok(())
    }

    fn remove(&self, name: &SecretName) -> Result<(), SecretError> {
        let _alone = self.0.lock().unwrap_or_else(PoisonError::into_inner);
        remove(name)
    }
}

/// What Windows finds a piece by, ended by a zero.
fn target(name: &SecretName, place: usize) -> Result<Vec<u16>, SecretError> {
    // FNV-1a: no secret is in it, only which name this is.
    let whole = name.service.bytes().chain([0]).chain(name.account.bytes());
    let number = whole.fold(0xcbf2_9ce4_8422_2325_u64, |number, byte| {
        (number ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    });
    let mut target = format!("{}/{} #{number:016x}", name.service, name.account);
    if place > 0 {
        target.push_str(&format!(".{}", place + 1));
    }
    if target.contains('\0') {
        return Err(SecretError::Failed("such a name can't be one".to_owned()));
    }
    Ok(target.encode_utf16().chain([0]).collect())
}

fn failed(failure: windows::core::Error) -> SecretError {
    let failure: io::Error = error(failure);
    // Over SSH with a key, or as a service: nobody typed a password that the
    // store could be opened with.
    if is(&failure, ERROR_NO_SUCH_LOGON_SESSION.0) {
        return SecretError::NoStore("this login has no Credential Manager".to_owned());
    }
    SecretError::Failed(failure.to_string())
}

fn is(failure: &io::Error, code: u32) -> bool {
    failure.raw_os_error() == Some(code.cast_signed())
}

fn read(target: &[u16]) -> Result<Option<Secret>, SecretError> {
    let mut found: *mut CREDENTIALW = std::ptr::null_mut();
    // SAFETY: the name ends with a zero, and `found` is there to write to.
    let answer =
        unsafe { CredReadW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, None, &raw mut found) };
    if let Err(failure) = answer {
        if is(&error(failure.clone()), ERROR_NOT_FOUND.0) {
            return Ok(None);
        }
        return Err(failed(failure));
    }
    // SAFETY: the answer is one credential, ours until it is freed, whose
    // secret is so many bytes at that address; none at all may have no
    // address. The copy there is cleared before it is given back.
    unsafe {
        let blob = (*found).CredentialBlob;
        let mut bytes = Vec::new();
        if !blob.is_null() {
            let theirs = std::slice::from_raw_parts_mut(blob, (*found).CredentialBlobSize as usize);
            bytes = theirs.to_vec();
            theirs.zeroize();
        }
        CredFree(found.cast_const().cast());
        Ok(Some(bytes.into()))
    }
}

fn write(target: &[u16], label: &str, piece: &[u8]) -> Result<(), SecretError> {
    let mut target = target.to_vec();
    let label = label.encode_utf16().filter(|unit| *unit != 0).take(LABEL);
    let mut label: Vec<u16> = label.chain([0]).collect();
    let credential = CREDENTIALW {
        Type: CRED_TYPE_GENERIC,
        TargetName: PWSTR(target.as_mut_ptr()),
        UserName: PWSTR(label.as_mut_ptr()),
        CredentialBlobSize: u32::try_from(piece.len()).unwrap_or(u32::MAX),
        CredentialBlob: piece.as_ptr().cast_mut(),
        Persist: CRED_PERSIST_LOCAL_MACHINE,
        ..CREDENTIALW::default()
    };
    // SAFETY: both texts end with a zero, the secret is as long as it says,
    // and all three are there until this returns. It writes to none of them.
    unsafe { CredWriteW(&raw const credential, 0) }.map_err(failed)
}

/// All the pieces there are; fine when there is none.
fn remove(name: &SecretName) -> Result<(), SecretError> {
    let mut place = 0;
    loop {
        let target = target(name, place)?;
        // SAFETY: the name ends with a zero.
        let answer = unsafe { CredDeleteW(PCWSTR(target.as_ptr()), CRED_TYPE_GENERIC, None) };
        match answer {
            Ok(()) => {}
            Err(failure) if is(&error(failure.clone()), ERROR_NOT_FOUND.0) => {
                // A write that broke off may have left the others.
                if place > 0 {
                    return Ok(());
                }
            }
            Err(failure) => return Err(failed(failure)),
        }
        place += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::super::{check_a_store, test_service};
    use super::*;

    /// Goes whatever becomes of the test.
    struct Named(SecretName);

    impl Drop for Named {
        fn drop(&mut self) {
            let _ = CredentialManager::default().remove(&self.0);
        }
    }

    /// Where a login has no store, as over SSH with a key, that is said, and
    /// there is nothing more to try.
    fn store() -> Option<CredentialManager> {
        let store = CredentialManager::default();
        let name = Named(SecretName::new(test_service(), "is there a store"));
        match store.write(&name.0, "Overterm test", &Secret::from("no secret".to_owned())) {
            Ok(()) => Some(store),
            Err(SecretError::NoStore(why)) => {
                eprintln!("not tested: {why}");
                None
            }
            Err(error) => panic!("{error}"),
        }
    }

    #[test]
    fn the_credential_manager_keeps_secrets() {
        if let Some(store) = store() {
            check_a_store(&store);
        }
    }

    #[test]
    fn a_long_one_is_kept_whole_and_leaves_nothing() {
        let Some(store) = store() else { return };
        let name = Named(SecretName::new(test_service(), "long"));
        let name = &name.0;
        for length in [2 * PIECE + 1, 0, PIECE - 1, PIECE, PIECE + 1, 5] {
            let bytes: Vec<u8> = (0..length).map(|at| (at % 251) as u8).collect();
            store.write(name, "Overterm test", &Secret::from(bytes.clone())).unwrap();
            let read = store.read(name).unwrap().expect("saved");
            assert!(read.expose() == bytes, "{length}");
        }
        let second = target(name, 1).unwrap();
        assert!(read(&second).unwrap().is_none(), "of the longer ones before");
        store.write(name, "Overterm test", &Secret::from(vec![1; 3 * PIECE])).unwrap();
        store.remove(name).unwrap();
        for place in 0..5 {
            assert!(read(&target(name, place).unwrap()).unwrap().is_none(), "{place}");
        }
    }

    #[test]
    fn names_that_differ_by_little_are_two() {
        let of = |service: &str, account: &str| {
            String::from_utf16(&target(&SecretName::new(service, account), 0).unwrap())
                .unwrap()
                .to_lowercase()
        };
        assert_ne!(of("s", "folder|prod|token"), of("s", "folder|prod|TOKEN"));
        assert_ne!(of("a/b", "c"), of("a", "b/c"));
        assert!(target(&SecretName::new("s", "a\0b"), 0).is_err());
        let Some(store) = store() else { return };
        let (small, large) = (
            Named(SecretName::new(test_service(), "token")),
            Named(SecretName::new(test_service(), "TOKEN")),
        );
        store.write(&small.0, "Overterm test", &Secret::from("small".to_owned())).unwrap();
        assert!(store.read(&large.0).unwrap().is_none());
    }
}
