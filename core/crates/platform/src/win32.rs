//! What every part on Windows needs of the system: handles that close
//! themselves, events, waiting for several things at once, transfers that are
//! begun now and collected later, who the person is, and paths as programs
//! write them.

#![allow(
    unsafe_code,
    reason = "handles, events, waits and overlapped transfers have no safe wrapper"
)]

use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::sync::Arc;
use std::time::Duration;

use windows::Win32::Foundation::{
    DUPLICATE_SAME_ACCESS, DuplicateHandle, ERROR_IO_INCOMPLETE, ERROR_IO_PENDING, HANDLE, HLOCAL,
    LocalFree, WAIT_FAILED, WAIT_OBJECT_0,
};
use windows::Win32::Security::Authorization::ConvertSidToStringSidW;
use windows::Win32::Security::{
    GetTokenInformation, PSID, TOKEN_QUERY, TOKEN_USER, TokenSessionId, TokenUser,
};
use windows::Win32::Storage::FileSystem::{MOVE_FILE_FLAGS, MoveFileExW};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Threading::{
    CreateEventW, EVENT_MODIFY_STATE, GetCurrentProcess, INFINITE, OpenEventW, OpenProcessToken,
    ResetEvent, SetEvent, WaitForMultipleObjects,
};
use windows::core::{HSTRING, PWSTR};

/// The system's own number of an error, which `std` knows by kind; the crate
/// has it wrapped in another.
pub(crate) fn error(error: windows::core::Error) -> io::Error {
    const FROM_WIN32: u32 = 0x8007_0000;
    let code = error.code().0.cast_unsigned();
    let code = if code & 0xffff_0000 == FROM_WIN32 { code & 0xffff } else { code };
    io::Error::from_raw_os_error(code.cast_signed())
}

pub(crate) fn raw(handle: &impl AsRawHandle) -> HANDLE {
    HANDLE(handle.as_raw_handle())
}

/// # Safety
///
/// `handle` is open, and nobody else closes it.
pub(crate) unsafe fn owned(handle: HANDLE) -> OwnedHandle {
    // SAFETY: as this function asks.
    unsafe { OwnedHandle::from_raw_handle(handle.0) }
}

/// A second handle to the same thing, which a child may be handed.
pub(crate) fn inheritable(handle: &impl AsRawHandle) -> io::Result<OwnedHandle> {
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
pub(crate) struct Event(OwnedHandle);

impl Event {
    pub(crate) fn new() -> io::Result<Self> {
        // SAFETY: no pointer is passed, and the new handle is nobody else's.
        unsafe { Ok(Self(owned(CreateEventW(None, true, false, None).map_err(error)?))) }
    }

    /// One that others find by its name, and that is reset by the wait that
    /// it ends. The same one if it is there already.
    pub(crate) fn named(name: &str) -> io::Result<Self> {
        // SAFETY: the name is ended by a zero and there until the call returns;
        // the new handle is nobody else's.
        unsafe {
            let event = CreateEventW(None, false, false, &HSTRING::from(name)).map_err(error)?;
            Ok(Self(owned(event)))
        }
    }

    /// Somebody else's of that name, to be rung.
    pub(crate) fn find(name: &str) -> Option<Self> {
        // SAFETY: as above.
        unsafe {
            let event = OpenEventW(EVENT_MODIFY_STATE, false, &HSTRING::from(name)).ok()?;
            Some(Self(owned(event)))
        }
    }

    pub(crate) fn raw(&self) -> HANDLE {
        raw(&self.0)
    }

    pub(crate) fn ring(&self) {
        // SAFETY: the handle is open. It can only fail for one that isn't.
        let _ = unsafe { SetEvent(self.raw()) };
    }

    pub(crate) fn reset(&self) {
        // SAFETY: as above.
        let _ = unsafe { ResetEvent(self.raw()) };
    }

    pub(crate) fn is_rung(&self) -> bool {
        wait_for(&[self.raw()], Some(Duration::ZERO)).is_some()
    }
}

/// A time to wait, as the system is told it: `None` for ever.
pub(crate) fn milliseconds(left: Option<Duration>) -> u32 {
    left.map_or(INFINITE, |left| {
        // Rounded up: a wait for less than a millisecond is no spin.
        let most = u128::from(INFINITE - 1);
        u32::try_from(left.as_nanos().div_ceil(1_000_000).min(most)).unwrap_or(INFINITE - 1)
    })
}

/// Waits until one of `handles` (64 at most) is signalled, and says which: the
/// first of them, if several are. `None` when the time was over before.
pub(crate) fn wait_for(handles: &[HANDLE], left: Option<Duration>) -> Option<usize> {
    // SAFETY: the slice is there for as long as the call takes; a handle that
    // isn't open is an error.
    let answer = unsafe { WaitForMultipleObjects(handles, false, milliseconds(left)) };
    if answer == WAIT_FAILED {
        // Only for a handle that isn't one: no reason to spin on it.
        std::thread::sleep(Duration::from_millis(10));
        return None;
    }
    let index = answer.0.wrapping_sub(WAIT_OBJECT_0.0) as usize;
    (index < handles.len()).then_some(index)
}

/// What the system writes to while a read or a write is under way: it stays
/// where it is until that has ended.
#[repr(C)]
struct Io<const ROOM: usize> {
    overlapped: OVERLAPPED,
    /// Behind the 32 bytes of the other, so as aligned as anything needs.
    buffer: [u8; ROOM],
}

/// One read or write at a time of something that was opened for overlapped
/// ones: a pipe, or a folder's changes.
pub(crate) struct Transfer<const ROOM: usize> {
    file: Arc<OwnedHandle>,
    done: Event,
    io: NonNull<Io<ROOM>>,
    /// Begun, and its end not collected.
    under_way: bool,
}

// SAFETY: `io` is this value's alone, and the system doesn't mind which thread
// begins or collects a transfer.
unsafe impl<const ROOM: usize> Send for Transfer<ROOM> {}

impl<const ROOM: usize> Transfer<ROOM> {
    pub(crate) fn new(file: Arc<OwnedHandle>) -> io::Result<Self> {
        let done = Event::new()?;
        // Not through the stack: it is as large as some threads' whole one.
        // SAFETY: zeroes are a value of every field of it.
        let io = unsafe { Box::<Io<ROOM>>::new_zeroed().assume_init() };
        let io = NonNull::from(Box::leak(io));
        // SAFETY: just made, and nothing is under way.
        unsafe { (*io.as_ptr()).overlapped.hEvent = done.raw() };
        Ok(Self { file, done, io, under_way: false })
    }

    /// Rung when [`collect`](Self::collect) has an answer.
    pub(crate) fn event(&self) -> HANDLE {
        self.done.raw()
    }

    pub(crate) fn is_under_way(&self) -> bool {
        self.under_way
    }

    /// Where its bytes are, `ROOM` of them.
    pub(crate) fn bytes(&self) -> *mut u8 {
        // SAFETY: it only makes an address; `io` is there while `self` is.
        unsafe { (&raw mut (*self.io.as_ptr()).buffer).cast() }
    }

    /// Begins one, by a call that is given the file and what the system writes
    /// its end to.
    pub(crate) fn begin(
        &mut self,
        start: impl FnOnce(HANDLE, *mut OVERLAPPED) -> windows::core::Result<()>,
    ) -> io::Result<()> {
        // SAFETY: as in `bytes`.
        let overlapped = unsafe { &raw mut (*self.io.as_ptr()).overlapped };
        match start(raw(&*self.file), overlapped) {
            // Done already: the event is rung all the same.
            Ok(()) => {}
            Err(error) if error.code() == ERROR_IO_PENDING.to_hresult() => {}
            Err(failed) => return Err(error(failed)),
        }
        self.under_way = true;
        Ok(())
    }

    /// How many bytes it moved, or `None` while it is under way.
    pub(crate) fn collect(&mut self, wait: bool) -> Option<io::Result<usize>> {
        let mut count = 0;
        // SAFETY: the transfer was begun with this structure, which has not
        // moved since.
        let ended = unsafe {
            let overlapped = &raw const (*self.io.as_ptr()).overlapped;
            GetOverlappedResult(raw(&*self.file), overlapped, &raw mut count, wait)
        };
        let ended = match ended {
            Ok(()) => Ok((count as usize).min(ROOM)),
            Err(error) if error.code() == ERROR_IO_INCOMPLETE.to_hresult() => return None,
            Err(failed) => Err(error(failed)),
        };
        self.under_way = false;
        Some(ended)
    }

    /// Stops what is under way, and waits until the system has let go of it.
    pub(crate) fn cancel(&mut self) {
        if self.under_way {
            // SAFETY: as in `collect`. An error says it has ended by itself.
            let _ = unsafe {
                CancelIoEx(raw(&*self.file), Some(&raw const (*self.io.as_ptr()).overlapped))
            };
            self.collect(true);
        }
    }
}

impl<const ROOM: usize> Drop for Transfer<ROOM> {
    fn drop(&mut self) {
        self.cancel();
        // SAFETY: made by a box, and nothing is under way.
        drop(unsafe { Box::from_raw(self.io.as_ptr()) });
    }
}

/// Whose process this is, as the system numbers people: `S-1-5-21-…`.
pub(crate) fn person() -> io::Result<String> {
    // The longest number there is has 68 bytes, after a pointer and a word.
    let mut answer = [0_u64; 16];
    let mut token = HANDLE::default();
    let mut size = 0;
    // SAFETY: the answer has as many bytes as is said, enough and aligned for
    // what it begins with, whose number points into it. The token is closed by
    // its owner.
    unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token).map_err(error)?;
        let token = owned(token);
        let room = size_of_val(&answer) as u32;
        let into = answer.as_mut_ptr().cast();
        GetTokenInformation(raw(&token), TokenUser, Some(into), room, &raw mut size)
            .map_err(error)?;
        sid_text((*answer.as_ptr().cast::<TOKEN_USER>()).User.Sid)
    }
}

/// The number of the session this process is in: each has its own screen.
pub(crate) fn session() -> io::Result<u32> {
    let (mut session, mut size) = (0_u32, 0);
    let mut token = HANDLE::default();
    // SAFETY: the answer has as many bytes as is said; the token is closed by its owner.
    unsafe {
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &raw mut token).map_err(error)?;
        let token = owned(token);
        let into = (&raw mut session).cast();
        GetTokenInformation(raw(&token), TokenSessionId, Some(into), 4, &raw mut size)
            .map_err(error)?;
    }
    Ok(session)
}

/// Such a number as it is written.
///
/// # Safety
///
/// `sid` points at a whole one.
pub(crate) unsafe fn sid_text(sid: PSID) -> io::Result<String> {
    let mut text = PWSTR::null();
    // SAFETY: as this function asks; the text is ended by a zero, and this
    // call's to free.
    unsafe {
        ConvertSidToStringSidW(sid, &raw mut text).map_err(error)?;
        let copy = String::from_utf16_lossy(text.as_wide());
        LocalFree(Some(HLOCAL(text.0.cast())));
        Ok(copy)
    }
}

/// Another name for `from`, on the same disk and only where there is nothing.
/// `std`'s takes the place of what it finds.
pub(crate) fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    // As the system writes them, which knows no longest path then; and a link
    // is itself.
    let real = |path: &Path| match (path.parent(), path.file_name()) {
        (Some(folder), Some(name)) => {
            Ok(HSTRING::from(folder.canonicalize()?.join(name).as_path()))
        }
        _ => Err(io::Error::from(io::ErrorKind::InvalidInput)),
    };
    let (from, to) = (real(from)?, real(to)?);
    // SAFETY: two texts with their ends.
    unsafe { MoveFileExW(&from, &to, MOVE_FILE_FLAGS(0)) }.map_err(error)
}

/// `path` as programs write it. [`Path::canonicalize`] answers `\\?\C:\x` and
/// `\\?\UNC\server\share`, which `cmd.exe` takes for no folder at all.
pub(crate) fn plain(path: &Path) -> PathBuf {
    use std::path::{Component, Prefix};
    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else { return path.to_owned() };
    let mut start = match prefix.kind() {
        Prefix::VerbatimDisk(letter) => std::ffi::OsString::from(format!("{}:", letter as char)),
        Prefix::VerbatimUNC(server, share) => {
            let mut start = std::ffi::OsString::from(r"\\");
            start.push(server);
            start.push(r"\");
            start.push(share);
            start
        }
        _ => return path.to_owned(),
    };
    start.push(r"\");
    let mut plain = PathBuf::from(start);
    plain.extend(parts.filter(|part| !matches!(part, Component::RootDir)));
    plain
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_path_is_written_as_programs_know_it() {
        for (path, is) in [
            (r"\\?\C:\a b\c", r"C:\a b\c"),
            (r"\\?\C:\", r"C:\"),
            (r"\\?\UNC\server\share\x", r"\\server\share\x"),
            (r"\\?\UNC\wsl.localhost\Ubuntu\home", r"\\wsl.localhost\Ubuntu\home"),
            (r"C:\a", r"C:\a"),
            (r"\\wsl$\Ubuntu", r"\\wsl$\Ubuntu"),
            (r"\\?\Volume{1}\x", r"\\?\Volume{1}\x"),
        ] {
            assert_eq!(plain(Path::new(path)).as_os_str(), is, "{path}");
        }
    }
}
