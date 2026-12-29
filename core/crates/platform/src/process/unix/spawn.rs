//! Starting a child: what it is given, prepared, and the two ways the system
//! is asked for it.
//!
//! - **macOS: `posix_spawn`**, as the Swift app has it, but for terminals. The app isn't copied
//!   for each child, and `POSIX_SPAWN_CLOEXEC_DEFAULT` closes every
//!   descriptor that wasn't handed over, those of frameworks too, which open
//!   them without close-on-exec.
//! - **Linux: `fork` and `exec`**, of our own rather than the standard
//!   library's: that one's descriptor for reporting errors may sit on the
//!   very number a child is to be handed, and `/dev/fd/3` would then get its
//!   bytes. The child also tells the warden of itself before it becomes the
//!   program, so there is no moment when a killed app leaves it behind.
//! - **Both, what has a session of its own**, a terminal's shell and what is
//!   held back ([`Hold`]): `fork`. `posix_spawn` leaves a moment between the
//!   child's start and the warden's being told, and an app killed then left
//!   the shell behind (`tests/warden.rs` kills it at every moment). Started
//!   suspended it would stay suspended for good: nothing hangs up another
//!   session's group, as it does the app's own.

#![allow(unsafe_code, reason = "fork, exec and posix_spawn have no safe wrapper that does this")]

use std::ffi::{CString, OsStr, OsString};
use std::fs::File;
use std::io;
use std::os::fd::{AsRawFd, OwnedFd, RawFd};
use std::os::unix::ffi::OsStrExt;
use std::ptr;
use std::time::{Duration, Instant};

use rustix::process::Pid;

use super::warden::Record;
use crate::process::{Command, ProcessError, Stream};

/// Everything a child is given, in the form the system takes: nothing is
/// allocated between a fork and its exec.
pub(crate) struct Plan {
    program: CString,
    arguments: Vec<CString>,
    environment: Vec<CString>,
    directory: Option<CString>,
    /// The child's number, and ours, which is above all of the child's.
    descriptors: Vec<(RawFd, OwnedFd)>,
    /// A session of its own, not only a group.
    session: bool,
    /// Its stdin is a terminal to be its own.
    terminal: bool,
    /// It starts with [`LEFT_WAITING`] kept back.
    waiting: bool,
}

/// What a launcher is told before it listens, it hears when it does: blocked
/// while it becomes its program, by which another would be ended.
pub(super) const LEFT_WAITING: [libc::c_int; 4] =
    [libc::SIGINT, libc::SIGTERM, libc::SIGHUP, libc::SIGQUIT];

/// A child that waits to be let go before it becomes its program.
pub(crate) struct Hold {
    /// A byte written lets it go; closed without one, it ends.
    pub(crate) go: File,
    /// The error of its exec, or nothing.
    pub(crate) failed: File,
}

fn c_string(text: &OsStr) -> Result<CString, ProcessError> {
    CString::new(text.as_bytes()).map_err(|_| {
        ProcessError::Refused("an argument, a variable or a path has a zero byte in it")
    })
}

/// A copy of `descriptor` numbered `above` or more, closed at exec.
fn lifted(descriptor: OwnedFd, above: RawFd) -> io::Result<OwnedFd> {
    if descriptor.as_raw_fd() >= above {
        rustix::io::fcntl_setfd(&descriptor, rustix::io::FdFlags::CLOEXEC)?;
        return Ok(descriptor);
    }
    Ok(rustix::io::fcntl_dupfd_cloexec(&descriptor, above)?)
}

impl Plan {
    /// `command`'s streams that are piped must have been replaced by now.
    pub(crate) fn new(command: Command) -> Result<Self, ProcessError> {
        let Command {
            program,
            arg0,
            arguments,
            environment,
            directory,
            purpose: _,
            stdin,
            stdout,
            stderr,
            descriptors,
        } = command;
        // A relative one would be looked for from the child's folder or ours,
        // by system.
        if !program.is_absolute() {
            return Err(ProcessError::Refused("a program is named by its full path"));
        }
        let mut numbered = descriptors;
        numbered.sort_by_key(|(number, _)| *number);
        if numbered.iter().any(|(number, _)| !(3..=255).contains(number)) {
            return Err(ProcessError::Refused(
                "a descriptor is handed over under a number from 3 to 255",
            ));
        }
        if numbered.windows(2).any(|pair| pair[0].0 == pair[1].0) {
            return Err(ProcessError::Refused("two descriptors are handed over under one number"));
        }
        for (number, stream) in [(0, stdin), (1, stdout), (2, stderr)] {
            let file = match stream {
                Stream::File(file) => file,
                Stream::Null if number == 0 => {
                    File::open("/dev/null").map_err(ProcessError::io("open /dev/null"))?
                }
                Stream::Null => File::options()
                    .write(true)
                    .open("/dev/null")
                    .map_err(ProcessError::io("open /dev/null"))?,
                Stream::Piped => {
                    return Err(ProcessError::Refused("its output can't go to the app here"));
                }
            };
            numbered.push((number, file.into()));
        }
        // Ours above every number of the child's: placing one never covers
        // another that is still to be placed.
        let above = numbered.iter().map(|(number, _)| *number).max().unwrap_or(2) + 1;
        let descriptors = numbered
            .into_iter()
            .map(|(number, descriptor)| Ok((number, lifted(descriptor, above)?)))
            .collect::<io::Result<_>>()
            .map_err(ProcessError::io("prepare a program's files"))?;

        let mut words = vec![c_string(arg0.as_deref().unwrap_or(program.as_os_str()))?];
        for argument in &arguments {
            words.push(c_string(argument)?);
        }
        let mut variables = Vec::new();
        for (name, value) in environment.iter() {
            if name.is_empty() || name.as_bytes().contains(&b'=') {
                return Err(ProcessError::Refused("a variable's name is empty or has a = in it"));
            }
            let mut variable = OsString::from(name);
            variable.push("=");
            variable.push(value);
            variables.push(c_string(&variable)?);
        }
        Ok(Self {
            program: c_string(program.as_os_str())?,
            arguments: words,
            environment: variables,
            directory: directory.map(|directory| c_string(directory.as_os_str())).transpose()?,
            descriptors,
            session: false,
            terminal: false,
            waiting: false,
        })
    }

    pub(crate) fn in_a_session(mut self) -> Self {
        self.session = true;
        self
    }

    /// It unblocks [`LEFT_WAITING`] itself.
    pub(super) fn that_listens(mut self) -> Self {
        self.waiting = true;
        self
    }

    /// Its stdin is a terminal, and becomes the one it controls.
    pub(crate) fn on_a_terminal(mut self) -> Self {
        self.session = true;
        self.terminal = true;
        self
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn has_a_session(&self) -> bool {
        self.session
    }

    fn pointers(strings: &[CString]) -> Vec<*mut libc::c_char> {
        strings.iter().map(|string| string.as_ptr().cast_mut()).chain([ptr::null_mut()]).collect()
    }

    /// Starts it with `fork`. `register`: the warden's pipe and what the
    /// child writes there, its own number filled in. `hold`: it waits.
    pub(crate) fn fork(
        &self,
        register: Option<(RawFd, Record)>,
        hold: bool,
    ) -> io::Result<(Pid, Option<Hold>)> {
        while_busy(|| self.fork_once(register, hold))
    }

    fn fork_once(
        &self,
        register: Option<(RawFd, Record)>,
        hold: bool,
    ) -> io::Result<(Pid, Option<Hold>)> {
        let above = self.descriptors.iter().map(|(number, _)| *number).max().unwrap_or(2) + 1;
        let (failed, child_failed) = io::pipe()?;
        let child_failed = lifted(child_failed.into(), above)?;
        let go = if hold {
            let (child_go, go) = io::pipe()?;
            Some((lifted(child_go.into(), above)?, go))
        } else {
            None
        };
        let child_go = go.as_ref().map(|(child_go, _)| child_go.as_raw_fd());
        // What stays open past the clean-up, in order.
        let mut kept: Vec<RawFd> = self.descriptors.iter().map(|(number, _)| *number).collect();
        kept.push(child_failed.as_raw_fd());
        kept.extend(child_go);
        kept.sort_unstable();
        let mut open = Open::prepared();
        let child = ForkedChild {
            plan: self,
            arguments: Self::pointers(&self.arguments),
            environment: Self::pointers(&self.environment),
            failed: child_failed.as_raw_fd(),
            go: child_go,
            kept: &kept,
            open: &raw mut open,
            register,
        };

        let mut every = std::mem::MaybeUninit::<libc::sigset_t>::uninit();
        let mut before = std::mem::MaybeUninit::<libc::sigset_t>::uninit();
        // The child has the app's handlers until it resets them: no signal
        // may reach one there.
        // SAFETY: both sets are written before they are read; the mask is
        // this thread's, and put back below.
        let pid = unsafe {
            libc::sigfillset(every.as_mut_ptr());
            libc::pthread_sigmask(libc::SIG_SETMASK, every.as_ptr(), before.as_mut_ptr());
            let pid = libc::fork();
            if pid == 0 {
                child.become_program();
            }
            let error = io::Error::last_os_error();
            libc::pthread_sigmask(libc::SIG_SETMASK, before.as_ptr(), ptr::null_mut());
            if pid < 0 {
                return Err(error);
            }
            pid
        };
        let pid = Pid::from_raw(pid).ok_or_else(|| io::Error::other("fork gave no number"))?;
        // Ours closed, or the end of the child's would never be seen.
        drop(child_failed);
        let hold = go.map(|(child_go, go)| {
            drop(child_go);
            File::from(OwnedFd::from(go))
        });
        let failed = File::from(OwnedFd::from(failed));
        match hold {
            Some(go) => Ok((pid, Some(Hold { go, failed }))),
            None => {
                exec_error(failed).inspect_err(|_| collect_failed(pid))?;
                Ok((pid, None))
            }
        }
    }

    /// Starts it with `posix_spawn`, `suspended` until it is told to continue.
    #[cfg(target_os = "macos")]
    pub(crate) fn posix_spawn(&self, suspended: bool) -> io::Result<Pid> {
        // From `spawn.h`; not in the libc crate.
        const SETSID: libc::c_int = 0x0400;

        fn check(code: libc::c_int) -> io::Result<()> {
            if code == 0 { Ok(()) } else { Err(io::Error::from_raw_os_error(code)) }
        }
        struct Actions(libc::posix_spawn_file_actions_t);
        impl Drop for Actions {
            fn drop(&mut self) {
                // SAFETY: made by init, destroyed once.
                unsafe { libc::posix_spawn_file_actions_destroy(&raw mut self.0) };
            }
        }
        struct Attributes(libc::posix_spawnattr_t);
        impl Drop for Attributes {
            fn drop(&mut self) {
                // SAFETY: made by init, destroyed once.
                unsafe { libc::posix_spawnattr_destroy(&raw mut self.0) };
            }
        }

        // SAFETY: a null handle is what init is given; each is initialised
        // before any other use, and every pointer passed lives past the call.
        unsafe {
            let mut actions = Actions(ptr::null_mut());
            check(libc::posix_spawn_file_actions_init(&raw mut actions.0))?;
            let mut attributes = Attributes(ptr::null_mut());
            check(libc::posix_spawnattr_init(&raw mut attributes.0))?;

            for (number, ours) in &self.descriptors {
                check(libc::posix_spawn_file_actions_adddup2(
                    &raw mut actions.0,
                    ours.as_raw_fd(),
                    *number,
                ))?;
            }
            if let Some(directory) = &self.directory {
                check(libc::posix_spawn_file_actions_addchdir_np(
                    &raw mut actions.0,
                    directory.as_ptr(),
                ))?;
            }

            // A new session makes the child its own group's leader; setsid
            // after setpgid would fail.
            let mut flags = libc::POSIX_SPAWN_CLOEXEC_DEFAULT
                | libc::POSIX_SPAWN_SETSIGDEF
                | libc::POSIX_SPAWN_SETSIGMASK
                | if self.session { SETSID } else { libc::POSIX_SPAWN_SETPGROUP };
            if suspended {
                flags |= libc::POSIX_SPAWN_START_SUSPENDED;
            }
            check(libc::posix_spawnattr_setflags(&raw mut attributes.0, flags as libc::c_short))?;
            if !self.session {
                check(libc::posix_spawnattr_setpgroup(&raw mut attributes.0, 0))?;
            }
            let mut signals = std::mem::MaybeUninit::<libc::sigset_t>::uninit();
            libc::sigfillset(signals.as_mut_ptr());
            check(libc::posix_spawnattr_setsigdefault(&raw mut attributes.0, signals.as_ptr()))?;
            libc::sigemptyset(signals.as_mut_ptr());
            check(libc::posix_spawnattr_setsigmask(&raw mut attributes.0, signals.as_ptr()))?;

            let mut pid = 0;
            check(libc::posix_spawn(
                &raw mut pid,
                self.program.as_ptr(),
                &raw const actions.0,
                &raw const attributes.0,
                Self::pointers(&self.arguments).as_ptr(),
                Self::pointers(&self.environment).as_ptr(),
            ))?;
            Pid::from_raw(pid).ok_or_else(|| io::Error::other("posix_spawn gave no number"))
        }
    }
}

/// What a forked child said of its exec: nothing, since the pipe closed as it
/// became the program, or the error.
pub(crate) fn exec_error(mut failed: File) -> io::Result<()> {
    let mut code = [0; 4];
    match io::Read::read_exact(&mut failed, &mut code) {
        Ok(()) => Err(io::Error::from_raw_os_error(i32::from_ne_bytes(code))),
        Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => Ok(()),
        Err(error) => Err(error),
    }
}

/// Tries a start again while its program is open for writing somewhere, for which Linux
/// starts none: it is being installed at this moment, or a child that was forked while it
/// was has it open until it becomes its own program.
pub(super) fn while_busy<T>(mut start: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    let until = Instant::now() + Duration::from_secs(1);
    loop {
        match start() {
            Err(error)
                if error.kind() == io::ErrorKind::ExecutableFileBusy && Instant::now() < until =>
            {
                std::thread::sleep(Duration::from_millis(10));
            }
            done => return done,
        }
    }
}

/// Collects a child that ended without becoming its program.
pub(crate) fn collect_failed(pid: Pid) {
    use rustix::process::{WaitOptions, waitpid};
    while matches!(waitpid(Some(pid), WaitOptions::empty()), Err(rustix::io::Errno::INTR)) {}
}

/// The child's side of a fork: only what POSIX allows between fork and exec
/// in a program with threads. No allocation, no lock, no panic.
struct ForkedChild<'a> {
    plan: &'a Plan,
    arguments: Vec<*mut libc::c_char>,
    environment: Vec<*mut libc::c_char>,
    failed: RawFd,
    go: Option<RawFd>,
    kept: &'a [RawFd],
    open: *mut Open,
    register: Option<(RawFd, Record)>,
}

impl ForkedChild<'_> {
    /// SAFETY: only in the child of a fork, with every signal blocked.
    unsafe fn become_program(&self) -> ! {
        // SAFETY: each call is async-signal-safe, and each pointer was
        // prepared before the fork and is never freed here.
        unsafe {
            if self.plan.session {
                libc::setsid();
            } else {
                libc::setpgid(0, 0);
            }
            // Known to the warden before it is anything: this copy of the
            // pipe is open until then, so the warden can't see the app's end
            // first.
            if let Some((warden, record)) = self.register {
                let bytes = record.of(libc::getpid()).bytes();
                if libc::write(warden, bytes.as_ptr().cast(), bytes.len()) < 0 {
                    self.fail();
                }
            }
            for (number, ours) in &self.plan.descriptors {
                if libc::dup2(ours.as_raw_fd(), *number) < 0 {
                    self.fail();
                }
            }
            if self.plan.terminal && libc::ioctl(0, libc::TIOCSCTTY as _, 0) < 0 {
                self.fail();
            }
            if let Some(directory) = &self.plan.directory
                && libc::chdir(directory.as_ptr()) < 0
            {
                self.fail();
            }
            // Closed now, not at exec: a child that is held keeps no pipe of
            // the app's open while it waits.
            (*self.open).close_all_but(self.kept);

            if let Some(go) = self.go {
                let mut byte = 0_u8;
                loop {
                    match libc::read(go, (&raw mut byte).cast(), 1) {
                        1 => break,
                        -1 if io::Error::last_os_error().raw_os_error() == Some(libc::EINTR) => {}
                        // Nobody will let it go.
                        _ => libc::_exit(125),
                    }
                }
                libc::close(go);
            }

            let mut action: libc::sigaction = std::mem::zeroed();
            action.sa_sigaction = libc::SIG_DFL;
            for signal in 1..=LAST_SIGNAL {
                // The two that can't be changed, and the C library's own,
                // answer an error.
                libc::sigaction(signal, &raw const action, ptr::null_mut());
            }
            let mut blocked = std::mem::MaybeUninit::<libc::sigset_t>::uninit();
            libc::sigemptyset(blocked.as_mut_ptr());
            if self.plan.waiting {
                for signal in LEFT_WAITING {
                    libc::sigaddset(blocked.as_mut_ptr(), signal);
                }
            }
            libc::sigprocmask(libc::SIG_SETMASK, blocked.as_ptr(), ptr::null_mut());

            libc::execve(
                self.plan.program.as_ptr(),
                self.arguments.as_ptr().cast(),
                self.environment.as_ptr().cast(),
            );
            self.fail()
        }
    }

    /// Says the error, and ends.
    ///
    /// SAFETY: as `become_program`.
    unsafe fn fail(&self) -> ! {
        let code = io::Error::last_os_error().raw_os_error().unwrap_or(libc::EIO).to_ne_bytes();
        // SAFETY: the pipe is the child's own, and the bytes are on its stack.
        unsafe {
            libc::write(self.failed, code.as_ptr().cast(), code.len());
            libc::_exit(127)
        }
    }
}

#[cfg(target_os = "linux")]
const LAST_SIGNAL: libc::c_int = 64;
#[cfg(not(target_os = "linux"))]
const LAST_SIGNAL: libc::c_int = 31;

/// What a forked child needs to close every descriptor it isn't to have. A
/// limit of a million isn't rare, so they aren't tried one by one if it can be
/// helped: Linux closes ranges, and macOS lists the open ones.
struct Open {
    /// No number is above it.
    most: RawFd,
    #[cfg(target_os = "macos")]
    list: Vec<libc::proc_fdinfo>,
}

impl Open {
    /// In the parent: the child may not allocate.
    fn prepared() -> Self {
        Self {
            // SAFETY: it reads a limit of this process.
            most: unsafe { libc::getdtablesize() },
            #[cfg(target_os = "macos")]
            list: {
                // SAFETY: with no place to write it only says how much room
                // the list needs.
                let bytes = unsafe {
                    libc::proc_pidinfo(libc::getpid(), libc::PROC_PIDLISTFDS, 0, ptr::null_mut(), 0)
                };
                // Room for those that other threads open meanwhile.
                let count =
                    usize::try_from(bytes).unwrap_or(0) / size_of::<libc::proc_fdinfo>() + 256;
                vec![libc::proc_fdinfo { proc_fd: 0, proc_fdtype: 0 }; count]
            },
        }
    }

    /// `kept` is in order.
    ///
    /// SAFETY: only in the child of a fork: they are other code's.
    unsafe fn close_all_but(&mut self, kept: &[RawFd]) {
        #[cfg(target_os = "macos")]
        {
            let room = size_of_val(self.list.as_slice()) as libc::c_int;
            // SAFETY: it writes at most `room` bytes to the list. It is a
            // system call and no more, so it may be made here.
            let bytes = unsafe {
                let list = self.list.as_mut_ptr().cast();
                libc::proc_pidinfo(libc::getpid(), libc::PROC_PIDLISTFDS, 0, list, room)
            };
            // A full list may be a cut one.
            if bytes > 0 && bytes < room {
                for open in self.list.iter().take(bytes as usize / size_of::<libc::proc_fdinfo>()) {
                    if !kept.contains(&open.proc_fd) {
                        // SAFETY: the child's own table.
                        unsafe { libc::close(open.proc_fd) };
                    }
                }
                return;
            }
        }
        let mut from = 0;
        for next in kept.iter().copied().chain([RawFd::MAX]) {
            if from < next {
                // SAFETY: as this function's.
                unsafe { close_between(from, next, self.most) };
            }
            from = next.saturating_add(1);
        }
    }
}

/// Closes the descriptors from `from` up to `to`, itself not.
///
/// SAFETY: only in the child of a fork: they are other code's.
unsafe fn close_between(from: RawFd, to: RawFd, most: RawFd) {
    // SAFETY: the child's own table; the numbers aren't negative.
    unsafe {
        #[cfg(target_os = "linux")]
        if libc::syscall(libc::SYS_close_range, from, to - 1, 0) == 0 {
            return;
        }
        for descriptor in from..to.min(most) {
            libc::close(descriptor);
        }
    }
}

/// An error of a start, told apart: a folder that isn't there gives the same
/// number as a program that isn't.
pub(crate) fn start_error(
    program: &std::path::Path,
    folder: Option<&std::path::Path>,
    source: io::Error,
) -> ProcessError {
    match folder {
        Some(folder) if !folder.is_dir() => {
            ProcessError::NoFolder { program: program.to_owned(), folder: folder.to_owned() }
        }
        _ => ProcessError::Start { program: program.to_owned(), source },
    }
}
