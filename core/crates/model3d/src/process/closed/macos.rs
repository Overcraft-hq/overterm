#![allow(unsafe_code, reason = "the sandbox's one call is the system library's")]

use std::ffi::{CStr, c_char, c_int};

use super::Open;

// libsystem_sandbox's, whose header calls it deprecated in favour of the App
// Sandbox: an entitlement's, for a whole app, which can't be put on after a
// program has started. Chromium's and Firefox's processes use it.
unsafe extern "C" {
    fn sandbox_init(profile: *const c_char, flags: u64, error: *mut *mut c_char) -> c_int;
}

/// No file, no network, no other program, no service: what is open stays open.
const PROFILE: &CStr = c"(version 1)(deny default)";

pub(super) fn close() -> Result<(), Open> {
    let mut error = std::ptr::null_mut();
    // SAFETY: the profile is a C string that lives for the call, and `error`
    // a place for the pointer it may write. Its text is never read nor freed:
    // the program ends.
    let answer = unsafe { sandbox_init(PROFILE.as_ptr(), 0, &raw mut error) };
    if answer == 0 { Ok(()) } else { Err(Open) }
}
