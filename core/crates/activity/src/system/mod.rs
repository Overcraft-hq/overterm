//! What is asked of the system, behind one trait: the computer itself, or one
//! that was made up ([`made`](crate::made)).

#[cfg(any(target_os = "macos", windows, test))]
mod bytes;
#[cfg(test)]
pub(crate) mod child;
pub(crate) mod control;
#[cfg(any(target_os = "linux", test))]
mod linux;
#[cfg(target_os = "macos")]
pub(crate) mod mac;
#[cfg(unix)]
mod unix;
#[cfg(any(windows, test))]
mod windows;

use std::collections::HashMap;
#[cfg(any(target_os = "macos", target_os = "linux", windows))]
use std::sync::Arc;

use overterm_platform::process::ProcessId;
use overterm_terraform::running::Selects;

use crate::command::RawArguments;
use crate::meters::{Counters, SleepHold};
use crate::origin::Markers;
use crate::process::{Id, Os, Process, Signing, User};
use crate::snapshot::{Constants, Now};
use crate::sockets::{Protocol, Socket, SocketReader};
use crate::usage::Usage;

/// The computer this runs on.
#[cfg(target_os = "macos")]
pub fn here() -> Arc<dyn System> {
    Arc::new(mac::Mac::new())
}

/// The computer this runs on.
#[cfg(target_os = "linux")]
pub fn here() -> Arc<dyn System> {
    Arc::new(linux::Linux::new())
}

/// The computer this runs on.
#[cfg(windows)]
pub fn here() -> Arc<dyn System> {
    Arc::new(windows::Windows::new())
}

/// A process of ours by the name that readings have for it. `None` once it is
/// over, or where the system says nothing of it.
pub fn id_of(process: ProcessId) -> Option<Id> {
    let id = here().process(process.pid())?.id;
    // Its number may be another's by now, and wasn't if it still is its own.
    (ProcessId::of(process.pid()) == Some(process)).then_some(id)
}

/// The bundles of the apps that run, by pid. macOS only: what an app is elsewhere, its
/// process alone doesn't say. For the app's main thread, on which macOS keeps the list.
pub fn running_apps() -> HashMap<u32, String> {
    #[cfg(target_os = "macos")]
    return mac::running_apps();
    #[cfg(not(target_os = "macos"))]
    HashMap::new()
}

/// The same as [`here`], to change what runs on it: for [`Signals`](crate::signals::Signals)
/// alone.
#[cfg(target_os = "macos")]
pub(crate) fn control() -> Arc<dyn control::Control> {
    Arc::new(mac::Mac::new())
}

#[cfg(target_os = "linux")]
pub(crate) fn control() -> Arc<dyn control::Control> {
    Arc::new(linux::Linux::new())
}

#[cfg(windows)]
pub(crate) fn control() -> Arc<dyn control::Control> {
    Arc::new(windows::Windows::new())
}

/// Every call answers at once, but for [`folder`](Self::folder) and
/// [`open_path`](Self::open_path), and is made on the sampler's thread. A
/// process may be gone between two of them: each is told which it is about,
/// and says nothing of another with its number.
pub trait System: Send + Sync {
    fn os(&self) -> Os;

    fn user(&self) -> User;

    fn now(&self) -> Now;

    /// Every process, with what it uses where the list has that already.
    /// `None` when the system refuses.
    fn processes(&self) -> Option<Vec<Listed>>;

    /// One, read now: another user's too, and a zombie.
    fn process(&self, pid: u32) -> Option<Process>;

    /// What it uses. `listed`: what the list said of it.
    fn usage(&self, id: Id, listed: Option<&Usage>) -> Option<Usage>;

    /// Its name and its file, of whosever it is.
    fn identity(&self, id: Id) -> Identity;

    /// Its command line, and which run started it. Only asked of this user's.
    fn arguments(&self, id: Id, wants: Wants) -> Arguments;

    /// Where it works. This asks the disk, which may not answer for minutes:
    /// it is called on a thread of its own.
    fn folder(&self, id: Id) -> Option<String>;

    /// Which computer it is: a made-up one has processes of the same numbers as another.
    fn computer(&self) -> usize {
        0
    }

    /// Whether [`folder`](Self::folder) can be known here at all.
    fn tells_folders(&self) -> bool {
        true
    }

    /// Whether what works in a folder, or has a file open there, can be found.
    fn tells_who_is_inside(&self) -> bool {
        self.tells_folders()
    }

    /// Everything it has open, in the order of the numbers. `None` where that
    /// can't be known, or it is gone. `ends`: what its sockets are connected
    /// to is wanted too.
    fn open(&self, _id: Id, _ends: bool) -> Option<Vec<Open>> {
        None
    }

    /// The path of the file it has open under this number. As
    /// [`folder`](Self::folder), it may not answer.
    fn open_path(&self, _id: Id, _number: i32) -> Option<String> {
        None
    }

    /// Reads sockets, with a memory of its own for what the last reading saw.
    fn sockets(&self) -> Box<dyn SocketReader>;

    /// Whether somebody has this port, whoever it is. Asked before a decision
    /// and never to watch a port: on macOS it is tried for a moment, and
    /// whoever starts to listen just then is refused. `None`: it can't be
    /// told.
    fn is_taken(&self, _port: u16, _protocol: Protocol) -> Option<bool> {
        None
    }

    /// The computer as a whole.
    fn counters(&self) -> Option<Counters>;

    /// The process whose service this one is: `None` when there is no answer.
    /// macOS only.
    fn responsible(&self, _id: Id) -> Option<u32> {
        None
    }

    /// Who keeps the computer awake, by pid. macOS only.
    fn awake(&self) -> Option<HashMap<u32, SleepHold>> {
        None
    }

    /// `ttys003`, `pts/3`.
    fn terminal_name(&self, terminal: u64) -> Option<String>;

    fn user_name(&self, user: User) -> Option<String>;

    /// Asked once.
    fn constants(&self) -> Constants {
        Constants::default()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Listed {
    pub process: Process,
    pub usage: Option<Usage>,
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Identity {
    pub name: Option<String>,
    pub path: Option<String>,
    pub signing: Option<Signing>,
}

/// Something that a process has open.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Open {
    /// A file descriptor's.
    pub number: i32,
    pub holds: Holds,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Holds {
    /// Its path is asked for apart.
    File,
    Socket(Option<Box<Socket>>),
    /// The system's own things, by name: `pipe`.
    Other(String),
}

/// What is asked of a process's arguments: hiding the secrets of a command
/// line takes longer than all the rest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Wants {
    pub command: bool,
    pub markers: bool,
    /// [`terraform::NAMES`](crate::terraform::NAMES).
    pub terraform: bool,
}

/// What a process was started with. `None` is what couldn't be read.
#[derive(Debug, Default)]
pub struct Arguments {
    pub command: Option<RawArguments>,
    pub markers: Option<Markers>,
    pub terraform: Option<Selects>,
}

#[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
mod tests;
