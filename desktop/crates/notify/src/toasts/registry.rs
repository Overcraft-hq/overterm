//! Whether Windows knows the app's name. It is only read.
#![allow(unsafe_code, reason = "the registry's own calls")]

use windows::Win32::System::Registry::{
    HKEY, HKEY_CURRENT_USER, KEY_READ, RegCloseKey, RegOpenKeyExW,
};
use windows::core::HSTRING;

/// Whether the installer made the key for `id`: the person's, not the computer's,
/// which GPUI doesn't look at and would write a second one beside.
pub(super) fn knows(id: &str) -> bool {
    let name = HSTRING::from(format!(r"Software\Classes\AppUserModelId\{id}"));
    let mut key = HKEY::default();
    // SAFETY: the name ends in a zero and lives as long as the call, and so does the
    // place that the key is written to.
    let opened = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, &name, None, KEY_READ, &raw mut key) };
    if opened.is_err() {
        return false;
    }
    // SAFETY: it was opened here, and nobody else has it.
    let _ = unsafe { RegCloseKey(key) };
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Nothing is written for it: one that nobody has made isn't there.
    #[test]
    fn a_name_that_nobody_registered_is_not_known() {
        assert!(!knows("overterm-test-never-registered"));
    }
}
