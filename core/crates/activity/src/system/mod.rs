//! What is asked of the system, behind one trait: the computer itself, or one
//! that was made up ([`made`](crate::made)).

use std::collections::HashMap;

use crate::command::RawArguments;
use crate::meters::{Counters, SleepHold};
use crate::origin::Markers;
use crate::process::{Id, Os, Process, Signing, User};
use crate::snapshot::{Now, SystemLimits};
use crate::sockets::SocketReader;
use crate::usage::Usage;

/// Every call answers at once, but for [`folder`](Self::folder), and is made
/// on the sampler's thread. A process may be gone between two of them: each
/// is told which it is about, and says nothing of another with its number.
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

    /// Reads sockets, with a memory of its own for what the last reading saw.
    fn sockets(&self) -> Box<dyn SocketReader>;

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
    fn limits(&self) -> SystemLimits {
        SystemLimits::default()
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

/// What is asked of a process's arguments: hiding the secrets of a command
/// line takes longer than all the rest.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Wants {
    pub command: bool,
    pub markers: bool,
}

/// What a process was started with. `None` is what couldn't be read.
#[derive(Debug, Default)]
pub struct Arguments {
    pub command: Option<RawArguments>,
    pub markers: Option<Markers>,
}
