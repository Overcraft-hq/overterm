//! What every part needs of the system: handles that close themselves,
//! events, waiting for several things at once.

#![allow(
    unsafe_code,
    reason = "handles, events and waits have no safe wrapper in the standard library"
)]

use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::time::Duration;

use windows::Win32::Foundation::{
    DUPLICATE_SAME_ACCESS, DuplicateHandle, HANDLE, WAIT_FAILED, WAIT_OBJECT_0,
};
use windows::Win32::System::Threading::{
    CreateEventW, GetCurrentProcess, INFINITE, ResetEvent, SetEvent, WaitForMultipleObjects,
};

/// The system's own number of an error, which `std` knows by kind; the crate
/// has it wrapped in another.
pub(super) fn error(error: windows::core::Error) -> io::Error {
    const FROM_WIN32: u32 = 0x8007_0000;
    let code = error.code().0.cast_unsigned();
    let code = if code & 0xffff_0000 == FROM_WIN32 { code & 0xffff } else { code };
    io::Error::from_raw_os_error(code.cast_signed())
}

pub(super) fn raw(handle: &impl AsRawHandle) -> HANDLE {
    HANDLE(handle.as_raw_handle())
}

/// # Safety
///
/// `handle` is open, and nobody else closes it.
pub(super) unsafe fn owned(handle: HANDLE) -> OwnedHandle {
    // SAFETY: as this function asks.
    unsafe { OwnedHandle::from_raw_handle(handle.0) }
}

/// A second handle to the same thing, which a child may be handed.
pub(super) fn inheritable(handle: &impl AsRawHandle) -> io::Result<OwnedHandle> {
    let mut copy = HANDLE::default();
    // SAFETY: both processes are this one, the handle is open for as long as
    // it is borrowed, and `copy` is written before it is read.
    unsafe {
        let this = GetCurrentProcess();
        DuplicateHandle(this, raw(handle), this, &raw mut copy, 0, true, DUPLICATE_SAME_ACCESS)
            .map_err(error)?;
        Ok(owned(copy))
    }
}

/// Rung once it stays so until it is reset, for everyone who waits on it.
#[derive(Debug)]
pub(super) struct Event(OwnedHandle);

impl Event {
    pub(super) fn new() -> io::Result<Self> {
        // SAFETY: no pointer is passed, and the new handle is nobody else's.
        unsafe { Ok(Self(owned(CreateEventW(None, true, false, None).map_err(error)?))) }
    }

    pub(super) fn raw(&self) -> HANDLE {
        raw(&self.0)
    }

    pub(super) fn ring(&self) {
        // SAFETY: the handle is open. It can only fail for one that isn't.
        let _ = unsafe { SetEvent(self.raw()) };
    }

    pub(super) fn reset(&self) {
        // SAFETY: as above.
        let _ = unsafe { ResetEvent(self.raw()) };
    }

    pub(super) fn is_rung(&self) -> bool {
        wait_for(&[self.raw()], Some(Duration::ZERO)).is_some()
    }
}

/// Waits until one of `handles` (64 at most) is signalled, and says which: the
/// first of them, if several are. `None` when the time was over before.
pub(super) fn wait_for(handles: &[HANDLE], left: Option<Duration>) -> Option<usize> {
    let left = left.map_or(INFINITE, |left| {
        // Rounded up: a wait for less than a millisecond is no spin.
        let most = u128::from(INFINITE - 1);
        u32::try_from(left.as_nanos().div_ceil(1_000_000).min(most)).unwrap_or(INFINITE - 1)
    });
    // SAFETY: the slice is there for as long as the call takes; a handle that
    // isn't open is an error.
    let answer = unsafe { WaitForMultipleObjects(handles, false, left) };
    if answer == WAIT_FAILED {
        // Only for a handle that isn't one: no reason to spin on it.
        std::thread::sleep(Duration::from_millis(10));
        return None;
    }
    let index = answer.0.wrapping_sub(WAIT_OBJECT_0.0) as usize;
    (index < handles.len()).then_some(index)
}
