use std::ffi::CString;
use std::fmt;
use std::io::{self, Read, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use rustix::event::{PollFd, PollFlags};
use rustix::fs::{Mode, OFlags};
use rustix::pty::{OpenptFlags, grantpt, openpt, ptsname, unlockpt};
use rustix::termios::{
    InputModes, LocalModes, OptionalActions, Winsize, tcgetattr, tcgetpgrp, tcgetwinsize,
    tcsetattr, tcsetwinsize,
};

use super::leader::poll_for;
use super::processes::{Ending, Inner, Member};
use crate::process::{Command, Exit, ProcessError, ProcessId, PtySize, Signal, Stream};

const GRACE: Duration = Duration::from_secs(2);

/// A new pty, before anything is on it.
struct Terminal {
    ours: OwnedFd,
    theirs: OwnedFd,
    path: CString,
}

impl Terminal {
    fn open(size: PtySize) -> io::Result<Self> {
        // Close-on-exec comes with the open where the system has it (Linux).
        #[cfg(target_os = "linux")]
        let flags = OpenptFlags::RDWR | OpenptFlags::NOCTTY | OpenptFlags::CLOEXEC;
        #[cfg(not(target_os = "linux"))]
        let flags = OpenptFlags::RDWR | OpenptFlags::NOCTTY;
        let ours = openpt(flags)?;
        rustix::io::fcntl_setfd(&ours, rustix::io::FdFlags::CLOEXEC)?;
        grantpt(&ours)?;
        unlockpt(&ours)?;
        let path = ptsname(&ours, Vec::new())?;
        let flags = OFlags::RDWR | OFlags::NOCTTY | OFlags::CLOEXEC;
        let theirs = rustix::fs::open(&path, flags, Mode::empty())?;
        // Backspace takes a character, not a byte, where the line is edited
        // by the system: every program here speaks UTF-8.
        if let Ok(mut settings) = tcgetattr(&theirs) {
            settings.input_modes |= InputModes::IUTF8;
            tcsetattr(&theirs, OptionalActions::Now, &settings)?;
        }
        tcsetwinsize(&theirs, winsize(size))?;
        rustix::io::ioctl_fionbio(&ours, true)?;
        Ok(Self { ours, theirs, path })
    }
}

fn winsize(size: PtySize) -> Winsize {
    Winsize {
        ws_row: size.rows,
        ws_col: size.columns,
        ws_xpixel: size.width,
        ws_ypixel: size.height,
    }
}

/// A terminal's program, and our side of the terminal. Dropped, it is hung up.
pub struct Pty {
    inner: Arc<Inner>,
    member: Arc<Member>,
    line: Arc<Line>,
    path: CString,
}

/// Our side of the pty, shared by the reader and the writer.
struct Line {
    ours: Arc<OwnedFd>,
    /// Written to at the hang-up, and never read: whoever waits on `hung_up`
    /// is woken, and stays so.
    ring: OwnedFd,
    hung_up: OwnedFd,
    is_hung_up: AtomicBool,
}

impl Line {
    /// Waits until the pty is ready for `flags`; false once it is hung up.
    fn wait(&self, flags: PollFlags) -> bool {
        while !self.is_hung_up.load(Ordering::Acquire) {
            let mut watched = [
                PollFd::from_borrowed_fd(self.ours.as_fd(), flags),
                PollFd::from_borrowed_fd(self.hung_up.as_fd(), PollFlags::IN),
            ];
            poll_for(&mut watched, None);
            if !watched[1].revents().is_empty() {
                return false;
            }
            if !watched[0].revents().is_empty() {
                return true;
            }
        }
        false
    }

    fn hang_up(&self) {
        self.is_hung_up.store(true, Ordering::Release);
        let _ = rustix::io::write(&self.ring, &[1]);
    }
}

impl Pty {
    pub(super) fn open(
        inner: &Arc<Inner>,
        mut command: Command,
        size: PtySize,
    ) -> Result<Self, ProcessError> {
        let terminal = Terminal::open(size).map_err(ProcessError::io("open a terminal"))?;
        let copy = || terminal.theirs.try_clone().map_err(ProcessError::io("open a terminal"));
        command.stdin = Stream::File(copy()?.into());
        command.stdout = Stream::File(copy()?.into());
        command.stderr = Stream::File(copy()?.into());
        let Terminal { ours, theirs, path } = terminal;
        let ours = Arc::new(ours);
        let member = inner.start(command, Some(ours.clone()), Ending::by(Signal::HangUp))?;
        // Ours to close: while it is open here, the program's end isn't the
        // terminal's.
        drop(theirs);
        let line = io::pipe().map(|(hung_up, ring)| {
            Arc::new(Line {
                ours,
                ring: ring.into(),
                hung_up: hung_up.into(),
                is_hung_up: AtomicBool::new(false),
            })
        });
        match line {
            Ok(line) => Ok(Self { inner: inner.clone(), member, line, path }),
            Err(source) => {
                inner.end(&member, Signal::HangUp, Duration::ZERO);
                Err(ProcessError::Io { doing: "open a terminal", source })
            }
        }
    }

    /// The program on it: a shell most often.
    pub fn id(&self) -> ProcessId {
        self.member.leader.id
    }

    /// What the programs on it write. One reader at a time: two would each
    /// have half. Its reads block, and end at the hang-up, or when nothing
    /// holds the terminal any more, which may be long after the shell's
    /// [`exit`](Self::exit): a background job keeps it.
    ///
    /// It has to be read all the while, to that end: on macOS a program whose
    /// last words nobody reads doesn't exit.
    pub fn reader(&self) -> PtyReader {
        PtyReader(self.line.clone())
    }

    /// What is typed. Its writes block while the program doesn't read (a
    /// large paste to a suspended one), and fail after the hang-up: not the
    /// interface's thread's to call.
    pub fn writer(&self) -> PtyWriter {
        PtyWriter(self.line.clone())
    }

    /// Tells the programs on it the new size (SIGWINCH).
    pub fn resize(&self, size: PtySize) -> io::Result<()> {
        Ok(tcsetwinsize(&self.line.ours, winsize(size))?)
    }

    pub fn size(&self) -> io::Result<PtySize> {
        let size = tcgetwinsize(&self.line.ours)?;
        Ok(PtySize {
            rows: size.ws_row,
            columns: size.ws_col,
            width: size.ws_xpixel,
            height: size.ws_ypixel,
        })
    }

    /// The process group that has the terminal now: the shell's own at its
    /// prompt, else the command's. `None` when nobody has it.
    pub fn foreground(&self) -> Option<u32> {
        let group = tcgetpgrp(&self.line.ours).ok()?;
        Some(group.as_raw_nonzero().get().cast_unsigned())
    }

    /// Whether a program reads a password from it, as far as can be told: it
    /// takes whole lines and shows nothing of them.
    pub fn asks_for_password(&self) -> bool {
        tcgetattr(&self.line.ours).is_ok_and(|settings| {
            let modes = settings.local_modes;
            modes.contains(LocalModes::ICANON) && !modes.contains(LocalModes::ECHO)
        })
    }

    /// Whether the terminal itself puts lines together for whoever reads it. It cuts one
    /// that is too long then, at 1,024 bytes on macOS and at 4,096 on Linux; a shell at its
    /// prompt reads every letter by itself.
    pub fn takes_whole_lines(&self) -> bool {
        tcgetattr(&self.line.ours)
            .is_ok_and(|settings| settings.local_modes.contains(LocalModes::ICANON))
    }

    /// The terminal's device, as `tty` prints it.
    pub fn device(&self) -> &Path {
        use std::os::unix::ffi::OsStrExt;
        Path::new(std::ffi::OsStr::from_bytes(self.path.as_bytes()))
    }

    pub fn exit(&self) -> Option<Exit> {
        self.member.leader.exit()
    }

    /// Waits until the shell has ended.
    pub fn wait(&self) -> Exit {
        self.member.leader.wait(None).unwrap_or(Exit::Unknown)
    }

    pub fn wait_for(&self, most: Duration) -> Option<Exit> {
        self.member.leader.wait(Some(most))
    }

    /// Signals the shell's own group, which isn't the running command's:
    /// Ctrl-C is a byte (3) written to it, and goes where it should.
    pub fn signal(&self, signal: Signal) -> io::Result<()> {
        self.member.leader.signal(signal)
    }

    /// Hangs up: the reader ends, the shell gets SIGHUP and passes it on to
    /// its jobs, and is killed if it is there two seconds later. Answers at
    /// once.
    pub fn hang_up(&self) {
        if self.line.is_hung_up.load(Ordering::Acquire) {
            return;
        }
        self.line.hang_up();
        let (inner, member) = (self.inner.clone(), self.member.clone());
        let end = move || inner.end(&member, Signal::HangUp, GRACE);
        if std::thread::Builder::new().name("overterm-close".to_owned()).spawn(end).is_err() {
            self.inner.end(&self.member, Signal::HangUp, Duration::ZERO);
        }
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        self.hang_up();
    }
}

impl fmt::Debug for Pty {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Pty({}, {:?})", self.id(), self.device())
    }
}

/// See [`Pty::reader`].
pub struct PtyReader(Arc<Line>);

impl Read for PtyReader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        while self.0.wait(PollFlags::IN) {
            match rustix::io::read(&self.0.ours, &mut *buffer) {
                Ok(count) => return Ok(count),
                Err(rustix::io::Errno::AGAIN | rustix::io::Errno::INTR) => {}
                // How Linux says that nothing holds the other side.
                Err(rustix::io::Errno::IO) => return Ok(0),
                Err(error) => return Err(error.into()),
            }
        }
        Ok(0)
    }
}

/// See [`Pty::writer`].
pub struct PtyWriter(Arc<Line>);

impl Write for PtyWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        while self.0.wait(PollFlags::OUT) {
            match rustix::io::write(&self.0.ours, bytes) {
                Ok(count) => return Ok(count),
                Err(rustix::io::Errno::AGAIN | rustix::io::Errno::INTR) => {}
                Err(error) => return Err(error.into()),
            }
        }
        Err(io::ErrorKind::BrokenPipe.into())
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl fmt::Debug for PtyReader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PtyReader")
    }
}

impl fmt::Debug for PtyWriter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PtyWriter")
    }
}
