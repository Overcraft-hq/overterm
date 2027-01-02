//! A `ConPTY`: a console the system keeps for us, in a `conhost.exe` of its
//! own, that programs believe they are in. It turns what they do to it into
//! the bytes of a terminal, and a terminal's bytes into keys.
//!
//! The parts of its life that differ from a pty's:
//!
//! - Its output ends when the console does, and that is not when the shell
//!   has ended: the console waits for more programs. From Windows 11 24H2
//!   `ReleasePseudoConsole` makes it end with its last program, as a pty
//!   does. Before that it is closed when the shell ends, and what else runs
//!   in it ends too.
//! - Closing it tells every program in it (`CTRL_CLOSE_EVENT`), and before
//!   24H2 waits until its last output was read: so it is closed on a thread
//!   of its own while somebody reads.

#![allow(unsafe_code, reason = "the calls that make, size and close a pseudoconsole")]

use std::io;
use std::os::windows::io::OwnedHandle;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError};

use windows::Win32::System::Console::{
    COORD, ClosePseudoConsole, CreatePseudoConsole, HPCON, ResizePseudoConsole,
    SetConsoleCtrlHandler,
};
use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::core::{HRESULT, s, w};

use super::pipes::{Ours, Reading, drain, pipe};
use crate::process::PtySize;
use crate::win32::{Event, error, raw};

/// What a pipe holds before the console waits for us. The system's own
/// default is 4 KB.
const ROOM: usize = 128 << 10;

pub(super) struct Console {
    handle: Mutex<Option<HPCON>>,
    size: Mutex<PtySize>,
    /// What programs write.
    pub(super) output: Arc<OwnedHandle>,
    /// What is typed.
    pub(super) input: Arc<OwnedHandle>,
    /// Rung at the hang-up: whoever reads or writes stops.
    pub(super) hung_up: Event,
    drained: Mutex<Option<Reading>>,
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Cells, as many as a console can have and at least one: it takes no other.
fn cells(size: PtySize) -> COORD {
    let within = |count: u16| i16::try_from(count).unwrap_or(i16::MAX).max(1);
    COORD { X: within(size.columns), Y: within(size.rows) }
}

impl Console {
    pub(super) fn open(size: PtySize) -> io::Result<Self> {
        let (output, their_output) = pipe(Ours::Reads, ROOM)?;
        let (input, their_input) = pipe(Ours::Writes, ROOM)?;
        // SAFETY: both handles are open during the call, and the console has
        // its own copies after it.
        let handle =
            unsafe { CreatePseudoConsole(cells(size), raw(&their_input), raw(&their_output), 0) }
                .map_err(error)?;
        Ok(Self {
            handle: Mutex::new(Some(handle)),
            size: Mutex::new(size),
            output: Arc::new(output),
            input: Arc::new(input),
            hung_up: Event::new()?,
            drained: Mutex::new(None),
        })
    }

    /// `None` once it is closed.
    pub(super) fn raw(&self) -> Option<HPCON> {
        *lock(&self.handle)
    }

    pub(super) fn resize(&self, size: PtySize) -> io::Result<()> {
        // Held: closed meanwhile, the handle would be to nothing.
        let handle = lock(&self.handle);
        let Some(console) = *handle else { return Err(io::ErrorKind::BrokenPipe.into()) };
        // SAFETY: the console is open while the lock is held.
        unsafe { ResizePseudoConsole(console, cells(size)) }.map_err(error)?;
        *lock(&self.size) = size;
        Ok(())
    }

    /// What it was last given: the system has no question for it.
    pub(super) fn size(&self) -> PtySize {
        *lock(&self.size)
    }

    /// Lets it end with the last program in it. Asked once its first program
    /// is there. False where the system can't.
    pub(super) fn end_with_its_programs(&self) -> bool {
        let handle = lock(&self.handle);
        let (Some(console), Some(release)) = (*handle, release()) else { return false };
        // SAFETY: the function is the system's own of that name, with the
        // signature its documentation gives; the console is open.
        unsafe { release(console) }.is_ok()
    }

    /// Closes it, at once and without waiting: it tells the programs in it.
    pub(super) fn close_beside(&self) {
        let Some(console) = lock(&self.handle).take() else { return };
        let close = move || {
            // SAFETY: taken out of its place, so it is closed once, and
            // nobody uses it any more.
            unsafe { ClosePseudoConsole(console) };
        };
        // Without a thread it stays until the app ends, and its programs are
        // ended by their job.
        let _ = std::thread::Builder::new().name("overterm-console".to_owned()).spawn(close);
    }

    /// Reads away what it wrote: for one nobody listens to any more.
    pub(super) fn drain(&self) {
        drain(&self.output, &mut lock(&self.drained));
    }
}

impl Drop for Console {
    fn drop(&mut self) {
        self.close_beside();
    }
}

type Release = unsafe extern "system" fn(HPCON) -> HRESULT;

fn release() -> Option<Release> {
    static FOUND: OnceLock<Option<Release>> = OnceLock::new();
    *FOUND.get_or_init(|| {
        // SAFETY: kernel32 is in every process for as long as it runs, and
        // the function under this name has this signature.
        unsafe {
            let kernel = GetModuleHandleW(w!("kernel32.dll")).ok()?;
            let found = GetProcAddress(kernel, s!("ReleasePseudoConsole"))?;
            Some(std::mem::transmute::<unsafe extern "system" fn() -> isize, Release>(found))
        }
    })
}

/// Whether Ctrl-C is heard is inherited, and a program started in a group of
/// its own (a service, a login over ssh) doesn't hear it, nor would a shell
/// in one of our panes.
pub(super) fn hear_ctrl_c() {
    // SAFETY: without a function it only turns that one thing on.
    let _ = unsafe { SetConsoleCtrlHandler(None, false) };
}
