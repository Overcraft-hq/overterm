//! Pipes of which this side is asynchronous: a read is begun, and its end is
//! an event that is waited for beside a program's exit, a cancel and the
//! clock. The other side is an ordinary one, as programs expect.

#![allow(unsafe_code, reason = "overlapped reads and writes have no safe wrapper")]

use std::fs::File;
use std::hash::{BuildHasher, Hasher};
use std::io;
use std::os::windows::io::{FromRawHandle, IntoRawHandle, OwnedHandle};
use std::ptr::NonNull;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Duration;

use windows::Win32::Foundation::{
    ERROR_BROKEN_PIPE, ERROR_IO_INCOMPLETE, ERROR_IO_PENDING, ERROR_NO_DATA,
    ERROR_PIPE_NOT_CONNECTED, GENERIC_READ, GENERIC_WRITE, HANDLE,
};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, FILE_FLAGS_AND_ATTRIBUTES,
    FILE_SHARE_NONE, OPEN_EXISTING, PIPE_ACCESS_INBOUND, PIPE_ACCESS_OUTBOUND, ReadFile, WriteFile,
};
use windows::Win32::System::IO::{CancelIoEx, GetOverlappedResult, OVERLAPPED};
use windows::Win32::System::Pipes::{
    CreateNamedPipeW, PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
    PeekNamedPipe,
};
use windows::core::PCWSTR;

use super::sys::{Event, error, owned, raw, wait_for};

/// How much one read or write takes at most.
pub(super) const PIECE: usize = 64 << 10;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Ours {
    Reads,
    Writes,
}

/// A pipe: this side, and the one to hand to a program. It holds `room` bytes
/// before a writer waits. The system's own anonymous pipes can't be waited
/// for, so it is a named one, whose name nobody else can guess or join: it
/// takes one connection and has it before this returns.
pub(super) fn pipe(ours: Ours, room: usize) -> io::Result<(OwnedHandle, File)> {
    static COUNT: AtomicU32 = AtomicU32::new(0);
    let chance = std::collections::hash_map::RandomState::new().build_hasher().finish();
    let count = COUNT.fetch_add(1, Ordering::Relaxed);
    let name = format!(r"\\.\pipe\overterm-{}-{count}-{chance:016x}", std::process::id());
    let name: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let name = PCWSTR(name.as_ptr());
    let (access, theirs) = match ours {
        Ours::Reads => (PIPE_ACCESS_INBOUND, GENERIC_WRITE),
        Ours::Writes => (PIPE_ACCESS_OUTBOUND, GENERIC_READ),
    };
    let room = u32::try_from(room).unwrap_or(u32::MAX);
    // SAFETY: the name is there, ended by a zero, for both calls; the handles
    // are checked and nobody else's.
    unsafe {
        let ours = CreateNamedPipeW(
            name,
            access | FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            room,
            room,
            0,
            None,
        );
        if ours.is_invalid() {
            return Err(io::Error::last_os_error());
        }
        let ours = owned(ours);
        let theirs = CreateFileW(
            name,
            theirs.0,
            FILE_SHARE_NONE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )
        .map_err(error)?;
        Ok((ours, File::from_raw_handle(owned(theirs).into_raw_handle())))
    }
}

/// What the system writes to while a read or a write is under way: it stays
/// where it is until that has ended.
#[repr(C)]
struct Io {
    overlapped: OVERLAPPED,
    buffer: [u8; PIECE],
}

/// One read or write at a time on one side of a pipe.
struct Transfer {
    pipe: Arc<OwnedHandle>,
    done: Event,
    io: NonNull<Io>,
    /// Begun, and its end not collected.
    under_way: bool,
}

// SAFETY: `io` is this value's alone, and the system doesn't mind which thread
// begins or collects a transfer.
unsafe impl Send for Transfer {}

impl Transfer {
    fn new(pipe: Arc<OwnedHandle>) -> io::Result<Self> {
        let done = Event::new()?;
        // Not through the stack: it is as large as some threads' whole one.
        // SAFETY: zeroes are a value of every field of it.
        let io = unsafe { Box::<Io>::new_zeroed().assume_init() };
        let io = NonNull::from(Box::leak(io));
        // SAFETY: just made, and nothing is under way.
        unsafe { (*io.as_ptr()).overlapped.hEvent = done.raw() };
        Ok(Self { pipe, done, io, under_way: false })
    }

    /// Where its bytes are.
    fn bytes(&self) -> *mut u8 {
        // SAFETY: it only makes an address; `io` is there while `self` is.
        unsafe { (&raw mut (*self.io.as_ptr()).buffer).cast() }
    }

    fn begin(
        &mut self,
        start: impl FnOnce(HANDLE, *mut OVERLAPPED) -> windows::core::Result<()>,
    ) -> io::Result<()> {
        // SAFETY: as in `bytes`.
        let overlapped = unsafe { &raw mut (*self.io.as_ptr()).overlapped };
        match start(raw(&*self.pipe), overlapped) {
            // Done already: the event is rung all the same.
            Ok(()) => {}
            Err(error) if error.code() == ERROR_IO_PENDING.to_hresult() => {}
            Err(failed) => return Err(error(failed)),
        }
        self.under_way = true;
        Ok(())
    }

    /// How many bytes it moved, or `None` while it is under way.
    fn collect(&mut self, wait: bool) -> Option<io::Result<usize>> {
        let mut count = 0;
        // SAFETY: the transfer was begun with this structure, which has not
        // moved since.
        let ended = unsafe {
            let overlapped = &raw const (*self.io.as_ptr()).overlapped;
            GetOverlappedResult(raw(&*self.pipe), overlapped, &raw mut count, wait)
        };
        let ended = match ended {
            Ok(()) => Ok((count as usize).min(PIECE)),
            Err(error) if error.code() == ERROR_IO_INCOMPLETE.to_hresult() => return None,
            Err(failed) => Err(error(failed)),
        };
        self.under_way = false;
        Some(ended)
    }

    /// Stops what is under way, and waits until the system has let go of it.
    fn cancel(&mut self) {
        if self.under_way {
            // SAFETY: as in `collect`. An error says it has ended by itself.
            let _ = unsafe {
                CancelIoEx(raw(&*self.pipe), Some(&raw const (*self.io.as_ptr()).overlapped))
            };
            self.collect(true);
        }
    }
}

impl Drop for Transfer {
    fn drop(&mut self) {
        self.cancel();
        // SAFETY: made by a box, and nothing is under way.
        drop(unsafe { Box::from_raw(self.io.as_ptr()) });
    }
}

/// Whether it is the other side's being closed: the end, not a failure.
fn is_the_end(error: &io::Error) -> bool {
    let code = error.raw_os_error().map(i32::cast_unsigned);
    [ERROR_BROKEN_PIPE, ERROR_PIPE_NOT_CONNECTED, ERROR_NO_DATA]
        .iter()
        .any(|end| code == Some(end.0))
}

/// Reads a pipe piece by piece.
pub(super) struct Reading {
    transfer: Transfer,
    ended: bool,
}

/// What a read came to.
pub(super) enum Came<'a> {
    Bytes(&'a [u8]),
    NothingYet,
    End,
}

impl Reading {
    pub(super) fn new(pipe: Arc<OwnedHandle>) -> io::Result<Self> {
        Ok(Self { transfer: Transfer::new(pipe)?, ended: false })
    }

    /// Rung when [`take`](Self::take) has an answer.
    pub(super) fn event(&self) -> HANDLE {
        self.transfer.done.raw()
    }

    pub(super) fn has_ended(&self) -> bool {
        self.ended
    }

    /// Begins a read if none is under way.
    pub(super) fn begin(&mut self) {
        if self.ended || self.transfer.under_way {
            return;
        }
        let buffer = self.transfer.bytes();
        let begun = self.transfer.begin(|pipe, overlapped| {
            // SAFETY: both stay where they are until the read has ended; the
            // buffer is `PIECE` long, and nobody reads it meanwhile.
            unsafe {
                let buffer = std::slice::from_raw_parts_mut(buffer, PIECE);
                ReadFile(pipe, Some(buffer), None, Some(overlapped))
            }
        });
        // However it failed, there is no more to be had.
        self.ended = begun.is_err();
    }

    /// What the read that is under way brought.
    pub(super) fn take(&mut self) -> Came<'_> {
        if self.ended {
            return Came::End;
        }
        if !self.transfer.under_way {
            return Came::NothingYet;
        }
        match self.transfer.collect(false) {
            // Somebody wrote nothing: no end.
            None | Some(Ok(0)) => Came::NothingYet,
            Some(Ok(count)) => {
                // SAFETY: the read has ended and wrote so many bytes; the next
                // needs `self` again.
                Came::Bytes(unsafe { std::slice::from_raw_parts(self.transfer.bytes(), count) })
            }
            Some(Err(_)) => {
                self.ended = true;
                Came::End
            }
        }
    }

    /// The next piece, waited for; `None` at the end, and when `stop` is rung.
    pub(super) fn next(&mut self, stop: &Event) -> Option<&[u8]> {
        loop {
            self.begin();
            if self.ended {
                return None;
            }
            if wait_for(&[stop.raw(), self.event()], None) == Some(0) {
                self.transfer.cancel();
                return None;
            }
            let count = match self.take() {
                Came::Bytes(bytes) => bytes.len(),
                Came::NothingYet => continue,
                Came::End => return None,
            };
            // SAFETY: as in `take`, whose answer it is.
            return Some(unsafe { std::slice::from_raw_parts(self.transfer.bytes(), count) });
        }
    }
}

/// Writes to a pipe piece by piece.
pub(super) struct Writing(Transfer);

impl Writing {
    pub(super) fn new(pipe: Arc<OwnedHandle>) -> io::Result<Self> {
        Ok(Self(Transfer::new(pipe)?))
    }

    /// Rung when [`take`](Self::take) has an answer.
    pub(super) fn event(&self) -> HANDLE {
        self.0.done.raw()
    }

    pub(super) fn is_under_way(&self) -> bool {
        self.0.under_way
    }

    /// Begins to write the first of `bytes`, `PIECE` of them at most.
    pub(super) fn begin(&mut self, bytes: &[u8]) -> io::Result<()> {
        self.0.cancel();
        let count = bytes.len().min(PIECE);
        let buffer = self.0.bytes();
        // SAFETY: the buffer is `PIECE` long, and nothing is under way.
        unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), buffer, count) };
        self.0.begin(|pipe, overlapped| {
            // SAFETY: both stay where they are until the write has ended.
            unsafe {
                let bytes = std::slice::from_raw_parts(buffer, count);
                WriteFile(pipe, Some(bytes), None, Some(overlapped))
            }
        })
    }

    /// How many were written, once they are.
    pub(super) fn take(&mut self) -> Option<io::Result<usize>> {
        self.0.collect(false)
    }

    /// Writes some of `bytes` and waits until they are; `BrokenPipe` when
    /// `stop` is rung or nobody reads any more.
    pub(super) fn write(&mut self, bytes: &[u8], stop: &Event) -> io::Result<usize> {
        let broken = || io::Error::from(io::ErrorKind::BrokenPipe);
        let told = |error: io::Error| if is_the_end(&error) { broken() } else { error };
        if stop.is_rung() {
            return Err(broken());
        }
        self.begin(bytes).map_err(told)?;
        loop {
            if wait_for(&[stop.raw(), self.event()], None) == Some(0) {
                self.0.cancel();
                return Err(broken());
            }
            if let Some(count) = self.take() {
                return count.map_err(told);
            }
        }
    }
}

/// Reads away what a pipe holds now, for a side nobody reads any more.
pub(super) fn drain(pipe: &Arc<OwnedHandle>, reading: &mut Option<Reading>) {
    for _ in 0..256 {
        let mut waiting = 0;
        // SAFETY: the handle is open, and `waiting` is there to write to.
        let asked =
            unsafe { PeekNamedPipe(raw(&**pipe), None, 0, None, Some(&raw mut waiting), None) };
        if asked.is_err() || waiting == 0 {
            return;
        }
        if reading.is_none() {
            *reading = Reading::new(pipe.clone()).ok();
        }
        let Some(reading) = reading else { return };
        reading.begin();
        wait_for(&[reading.event()], Some(Duration::from_millis(10)));
        if !matches!(reading.take(), Came::Bytes(_)) {
            return;
        }
    }
}
