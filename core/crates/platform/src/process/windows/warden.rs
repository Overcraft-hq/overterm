//! What a job object can't do for the app: press Ctrl-Break.
//!
//! No warden is needed on Windows. A child's job ends with the last handle to
//! it, and the system closes an app's handles however the app goes.
//!
//! But a program can only be asked to end from its own console, a process has
//! one console at a time, and changing the app's would take its output away
//! from it. So the app's own program is started for a moment, joins the
//! child's console and presses the key there. That is what a [`Guard`] is for
//! here, and the program's `main` begins with [`run_if_asked`] as elsewhere.

#![allow(unsafe_code, reason = "joining a console and pressing Ctrl-Break in it")]

use std::ffi::OsStr;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use windows::Win32::System::Console::{
    AttachConsole, CTRL_BREAK_EVENT, FreeConsole, GenerateConsoleCtrlEvent,
};

use super::job::Job;
use super::spawn::{How, Plan};
use crate::process::{Command, Environment};
use crate::win32::{raw, wait_for};

const ARGUMENT: &str = "--overterm-break";

/// How long it may take: a program's start, and nothing it waits for.
const MOST: Duration = Duration::from_secs(5);

/// Call it first thing in `main`: what presses Ctrl-Break is this same
/// program, started with an argument of its own. So is what launches a
/// detached program ([`hold_launched`](super::Processes::hold_launched)), and
/// what reads on for one that was let go
/// ([`let_go_when_quitting`](crate::process::Run::let_go_when_quitting)). None
/// of them ever returns from here. Any other start goes on at once.
pub fn run_if_asked() {
    let mut arguments = std::env::args_os().skip(1);
    let first = arguments.next();
    if first.as_deref() == Some(OsStr::new(super::launcher::ARGUMENT)) {
        std::process::exit(super::launcher::launch(arguments));
    }
    if first.as_deref() == Some(OsStr::new(super::reader::ARGUMENT)) {
        super::reader::read_on();
        std::process::exit(0);
    }
    if first.as_deref() != Some(OsStr::new(ARGUMENT)) {
        return;
    }
    let mut pressed = false;
    for pid in arguments.filter_map(|pid| pid.to_str()?.parse().ok()) {
        pressed |= press(pid);
    }
    std::process::exit(i32::from(!pressed));
}

/// Presses Ctrl-Break for the group that `pid` leads, in its console, which is
/// this process's from here on. Only where this process has no use for one.
pub(super) fn press(pid: u32) -> bool {
    press_for(pid, pid)
}

/// The same for the group that `leader` led, who may have ended, in the console of `pid`.
pub(super) fn press_for(pid: u32, leader: u32) -> bool {
    // SAFETY: no pointers; what this process had is an error to free when it
    // is none, which is as well.
    unsafe {
        let _ = FreeConsole();
        AttachConsole(pid).and_then(|()| GenerateConsoleCtrlEvent(CTRL_BREAK_EVENT, leader)).is_ok()
    }
}

/// Who presses Ctrl-Break in a child's console.
#[derive(Debug, Clone)]
pub enum Guard {
    /// This program, whose `main` calls [`run_if_asked`].
    ThisProgram,
    /// Another that does.
    Program(PathBuf),
    /// Nobody: a child that is to end is killed at once.
    Nobody,
}

pub(super) struct Presser(Option<PathBuf>);

impl Presser {
    /// The app's program, which launches what is to outlive it too.
    pub(super) fn program(&self) -> Option<&Path> {
        self.0.as_deref()
    }

    pub(super) fn new(guard: Guard) -> io::Result<Self> {
        Ok(Self(match guard {
            Guard::ThisProgram => Some(std::env::current_exe()?),
            Guard::Program(program) => Some(program),
            Guard::Nobody => None,
        }))
    }

    /// Presses Ctrl-Break for each of these groups, by their first process's
    /// number. False when none got it. Blocks for as long as a small program
    /// takes to start.
    pub(super) fn press(&self, groups: &[u32]) -> bool {
        let Some(program) = &self.0 else { return false };
        if groups.is_empty() {
            return false;
        }
        let root = std::env::var_os("SystemRoot").unwrap_or_default();
        let command = Command::new(program, Environment::empty().with("SystemRoot", root))
            .arg(ARGUMENT)
            .args(groups.iter().map(u32::to_string));
        let press = || {
            let plan = Plan::new(command).ok()?;
            let job = Job::new().ok()?;
            let (started, _) = plan.start(How::Beside, &job).ok()?;
            wait_for(&[raw(&started.process)], Some(MOST))?;
            super::leader::code(raw(&started.process))
        };
        press() == Some(0)
    }
}
