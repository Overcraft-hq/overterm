//! The few shapes a call to the library takes, so that each unsafe block
//! elsewhere is one call with one reason.

use crate::keys::Key;
use ghostty_vt_sys as sys;
use std::ffi::{c_int, c_void};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::ptr::{from_mut, from_ref};

/// Why the library did not do as asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    OutOfMemory,
    /// Refused, with the library's own code: a mistake of this crate's.
    Refused(i32),
}

impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::OutOfMemory => f.write_str("the terminal is out of memory"),
            Self::Refused(code) => write!(f, "the terminal refused a call ({code})"),
        }
    }
}

impl std::error::Error for Error {}

pub(crate) fn check(result: sys::GhosttyResult) -> Result<(), Error> {
    match result {
        sys::GHOSTTY_SUCCESS => Ok(()),
        sys::GHOSTTY_OUT_OF_MEMORY => Err(Error::OutOfMemory),
        code => Err(Error::Refused(code)),
    }
}

/// Reads one field of a handle's into `out`, by the library's function for that
/// kind of handle; false where it has no value.
///
/// # Safety
/// `handle` is alive and nobody else's for the call, and `call` is the function
/// `key` belongs to.
pub(crate) unsafe fn get<H, T>(
    call: unsafe extern "C" fn(H, c_int, *mut c_void) -> sys::GhosttyResult,
    handle: H,
    key: Key<T>,
    out: &mut T,
) -> bool {
    // SAFETY: the caller's word, and the key says that a `T` is written.
    unsafe { call(handle, key.id, pointer(out)) == sys::GHOSTTY_SUCCESS }
}

/// [`get`] of a terminal.
///
/// # Safety
/// `terminal` is alive and nobody else's for the call.
pub(crate) unsafe fn read<T>(terminal: sys::GhosttyTerminal, key: Key<T>, out: &mut T) -> bool {
    // SAFETY: the caller's word.
    unsafe { get(sys::ghostty_terminal_get, terminal, key, out) }
}

/// Sets an option of a terminal's that is read through a pointer, or clears it.
///
/// # Safety
/// As [`read`]'s, and `option` takes a pointer to its value.
pub(crate) unsafe fn set<T>(
    terminal: sys::GhosttyTerminal,
    option: Key<T>,
    value: Option<&T>,
) -> Result<(), Error> {
    let value = value.map_or(std::ptr::null(), from_ref);
    // SAFETY: the caller's word; the library copies the value.
    check(unsafe { sys::ghostty_terminal_set(terminal, option.id, value.cast()) })
}

/// Bytes a callback was lent, copied out.
///
/// # Safety
/// `text` is a string the library lent for the running callback.
pub(crate) unsafe fn bytes<'a>(text: sys::GhosttyString) -> &'a [u8] {
    if text.ptr.is_null() || text.len == 0 {
        return &[];
    }
    // SAFETY: the library's pointer and length, alive while the callback runs.
    unsafe { std::slice::from_raw_parts(text.ptr, text.len) }
}

/// A string lent to the library for the length of a call.
pub(crate) fn lend(text: &[u8]) -> sys::GhosttyString {
    sys::GhosttyString { ptr: text.as_ptr(), len: text.len() }
}

/// Runs a callback's body; a panic ends there, never in the library's frames.
pub(crate) fn guard<R>(otherwise: R, body: impl FnOnce() -> R) -> R {
    catch_unwind(AssertUnwindSafe(body)).unwrap_or(otherwise)
}

/// Calls an encoder that says how much room it needs when it has too little.
pub(crate) fn encoded(
    mut call: impl FnMut(*mut std::ffi::c_char, usize, *mut usize) -> sys::GhosttyResult,
) -> Vec<u8> {
    let mut out = vec![0_u8; 128];
    for _ in 0..2 {
        let mut length = 0;
        match call(out.as_mut_ptr().cast(), out.len(), &mut length) {
            sys::GHOSTTY_SUCCESS => {
                out.truncate(length);
                return out;
            }
            sys::GHOSTTY_OUT_OF_SPACE => out.resize(length, 0),
            _ => break,
        }
    }
    Vec::new()
}

/// The library's pointer for a value of ours.
pub(crate) fn pointer<T>(value: &mut T) -> *mut c_void {
    from_mut(value).cast()
}
