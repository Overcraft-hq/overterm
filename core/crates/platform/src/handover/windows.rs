//! A named pipe with one instance, made as the first of its name: while it is there nobody
//! makes another, and it is there as long as the app is. Another user could have made one of
//! that name before us. Then we have none; and who comes to it looks at whose it is before
//! a word is said.

#![allow(unsafe_code, reason = "named pipes have no safe wrapper")]

use std::io;
use std::os::windows::io::OwnedHandle;
use std::path::Path;
use std::sync::Arc;
use std::time::Instant;

use windows::Win32::Foundation::{ERROR_PIPE_CONNECTED, GENERIC_READ, GENERIC_WRITE};
use windows::Win32::Security::Authorization::SE_KERNEL_OBJECT;
use windows::Win32::Storage::FileSystem::{
    CreateFileW, FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAG_OVERLAPPED, FILE_SHARE_NONE,
    OPEN_EXISTING, PIPE_ACCESS_DUPLEX, ReadFile, SECURITY_IDENTIFICATION, SECURITY_SQOS_PRESENT,
    WriteFile,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, GetNamedPipeServerProcessId,
    PIPE_READMODE_BYTE, PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;
use windows::core::HSTRING;

use super::left;
use crate::folders::App;
use crate::private::{Descriptor, nobody_else_may};
use crate::win32::{self, Event, error, owned, person, raw, session, wait_for};

/// How much one read or write takes at most.
const PIECE: usize = 4 << 10;

pub(super) type Address = String;

/// Pipes are the whole computer's, so the person is in the name; and the session, as no
/// window comes to the front in another one.
pub(super) fn name(app: App) -> io::Result<String> {
    Ok(format!("{}.{}.{}", app.id, person()?, session()?))
}

pub(super) fn address(_: &Path, name: &str) -> Address {
    format!(r"\\.\pipe\{name}")
}

pub(super) struct Ringer(Arc<Event>);
pub(super) struct Stop(Arc<Event>);

pub(super) fn bell() -> io::Result<(Ringer, Stop)> {
    let event = Arc::new(Event::new()?);
    Ok((Ringer(event.clone()), Stop(event)))
}

impl Drop for Ringer {
    fn drop(&mut self) {
        self.0.ring();
    }
}

impl Stop {
    pub(super) fn is_rung(&self) -> bool {
        self.0.is_rung()
    }
}

/// Whoever has the lock.
pub(super) struct Listener(Arc<OwnedHandle>);

impl Listener {
    pub(super) fn open(address: &Address) -> io::Result<Self> {
        let rights = Descriptor::of_the_person("")?;
        let attributes = rights.attributes();
        // SAFETY: the name is ended by a zero; it, the attributes and what they point at are
        // there until the call returns. The new handle is looked at and nobody else's.
        unsafe {
            let pipe = CreateNamedPipeW(
                &HSTRING::from(address.as_str()),
                PIPE_ACCESS_DUPLEX | FILE_FLAG_OVERLAPPED | FILE_FLAG_FIRST_PIPE_INSTANCE,
                PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
                1,
                PIECE as u32,
                PIECE as u32,
                0,
                Some(&raw const attributes),
            );
            if pipe.is_invalid() {
                return Err(io::Error::last_os_error());
            }
            Ok(Self(Arc::new(owned(pipe))))
        }
    }

    /// The next one's line, or why it has none; nothing once `stop` is rung.
    pub(super) fn next(&mut self, stop: &Stop) -> Option<io::Result<Line>> {
        let mut came = match win32::Transfer::<1>::new(self.0.clone()) {
            Ok(came) => came,
            Err(_) => return None,
        };
        // SAFETY: what it writes its end to stays where it is until that is collected.
        let begun =
            came.begin(|pipe, overlapped| unsafe { ConnectNamedPipe(pipe, Some(overlapped)) });
        let connected = Some(ERROR_PIPE_CONNECTED.0.cast_signed());
        let ended = match begun {
            Ok(()) => {
                if wait_for(&[stop.0.raw(), came.event()], None) == Some(0) {
                    return None;
                }
                came.collect(true).unwrap_or(Ok(0)).map(drop)
            }
            // It was there before it was waited for.
            Err(error) if error.raw_os_error() == connected => Ok(()),
            Err(error) => Err(error),
        };
        if stop.is_rung() {
            return None;
        }
        // Also after an error: one that came and went is let go of.
        let line = Line::of(self.0.clone(), true);
        if ended.is_err() {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        Some(ended.and(line))
    }
}

pub(super) struct Line {
    pipe: Arc<OwnedHandle>,
    transfer: win32::Transfer<PIECE>,
    is_first: bool,
}

pub(super) fn connect(address: &Address) -> io::Result<Line> {
    // SAFETY: the name is ended by a zero and there until the call returns; the new handle
    // is nobody else's.
    let pipe = unsafe {
        let pipe = CreateFileW(
            &HSTRING::from(address.as_str()),
            GENERIC_READ.0 | GENERIC_WRITE.0,
            FILE_SHARE_NONE,
            None,
            OPEN_EXISTING,
            // Whoever is at the other end learns who we are and can't act as us.
            FILE_FLAG_OVERLAPPED | SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION,
            None,
        );
        owned(pipe.map_err(error)?)
    };
    if !nobody_else_may(&pipe, SE_KERNEL_OBJECT)? {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    // The person just started this process, so it may bring a window to the front, and no
    // other may unless it says so.
    let mut first = 0;
    // SAFETY: the handle is open, and `first` there to write to.
    unsafe {
        if GetNamedPipeServerProcessId(raw(&pipe), &raw mut first).is_ok() {
            // Refused where this process may not itself: then the taskbar shows it.
            let _ = AllowSetForegroundWindow(first);
        }
    }
    Line::of(Arc::new(pipe), false)
}

impl Line {
    fn of(pipe: Arc<OwnedHandle>, is_first: bool) -> io::Result<Self> {
        Ok(Self { transfer: win32::Transfer::new(pipe.clone())?, pipe, is_first })
    }

    /// All of `into`, or an error.
    pub(super) fn read(&mut self, into: &mut [u8], deadline: Instant) -> io::Result<()> {
        let mut at = 0;
        while at < into.len() {
            let want = (into.len() - at).min(PIECE);
            let buffer = self.transfer.bytes();
            self.transfer.begin(|pipe, overlapped| {
                // SAFETY: both stay where they are until the read has ended; the buffer is
                // `PIECE` long, and nobody reads it meanwhile.
                unsafe {
                    let buffer = std::slice::from_raw_parts_mut(buffer, want);
                    ReadFile(pipe, Some(buffer), None, Some(overlapped))
                }
            })?;
            let count = self.ends(deadline)?;
            if count == 0 {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            // SAFETY: the read has ended and wrote so many bytes.
            let came = unsafe { std::slice::from_raw_parts(self.transfer.bytes(), count) };
            into[at..at + count].copy_from_slice(came);
            at += count;
        }
        Ok(())
    }

    /// All of `bytes`, or an error.
    pub(super) fn write(&mut self, mut bytes: &[u8], deadline: Instant) -> io::Result<()> {
        while !bytes.is_empty() {
            let count = bytes.len().min(PIECE);
            let buffer = self.transfer.bytes();
            // SAFETY: the buffer is `PIECE` long, and nothing is under way.
            unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), buffer, count) };
            self.transfer.begin(|pipe, overlapped| {
                // SAFETY: both stay where they are until the write has ended.
                unsafe {
                    let bytes = std::slice::from_raw_parts(buffer, count);
                    WriteFile(pipe, Some(bytes), None, Some(overlapped))
                }
            })?;
            let count = self.ends(deadline)?;
            bytes = &bytes[count..];
        }
        Ok(())
    }

    /// How many bytes the transfer under way moved, or that the time is over.
    fn ends(&mut self, deadline: Instant) -> io::Result<usize> {
        loop {
            let time = left(deadline);
            if let Ok(time) = time {
                wait_for(&[self.transfer.event()], Some(time));
            }
            if let Some(ended) = self.transfer.collect(false) {
                return ended;
            }
            if let Err(over) = time {
                self.transfer.cancel();
                return Err(over);
            }
        }
    }
}

/// The first's own end stays, for the next one to come.
impl Drop for Line {
    fn drop(&mut self) {
        self.transfer.cancel();
        if self.is_first {
            // SAFETY: the handle is open. It fails only where nobody is there.
            let _ = unsafe { DisconnectNamedPipe(raw(&*self.pipe)) };
        }
    }
}
