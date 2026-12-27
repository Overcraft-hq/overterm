//! What can be sent to a process, to whom it goes, and what came of it. The
//! sending itself is [`Signals`](crate::signals::Signals)'s.

use std::fmt;

use crate::policy::words;
use crate::process::{Id, Os};

/// These nine and no other. No number can be asked for, nor 0, nor a name or
/// a pattern of processes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Signal {
    HangUp,
    Interrupt,
    Quit,
    Terminate,
    User1,
    User2,
    Kill,
    Stop,
    Continue,
}

impl Signal {
    pub const ALL: [Self; 9] = [
        Self::HangUp,
        Self::Interrupt,
        Self::Quit,
        Self::Terminate,
        Self::User1,
        Self::User2,
        Self::Kill,
        Self::Stop,
        Self::Continue,
    ];

    /// `TERM`, as `kill` has it.
    pub fn name(self) -> &'static str {
        match self {
            Self::HangUp => "HUP",
            Self::Interrupt => "INT",
            Self::Quit => "QUIT",
            Self::Terminate => "TERM",
            Self::User1 => "USR1",
            Self::User2 => "USR2",
            Self::Kill => "KILL",
            Self::Stop => "STOP",
            Self::Continue => "CONT",
        }
    }

    /// What one could type instead: `kill -TERM 4242`.
    pub fn command(self, os: Os, pid: u32) -> String {
        match os {
            Os::Windows => format!("taskkill /F /PID {pid}"),
            _ => format!("kill -{} {pid}", self.name()),
        }
    }
}

/// How eagerly a process is given the processor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Priority {
    /// After everybody else: macOS's background, Windows' idle class.
    Background,
    Normal,
    /// The nice it gets, up to 20 (19 on Linux). It can only be raised:
    /// lowering it, even to where it was, takes an administrator.
    Nice(i8),
}

impl Priority {
    pub fn command(self, os: Os, pid: u32) -> String {
        let class = match self {
            Self::Background if os == Os::Windows => "Idle",
            Self::Normal if os == Os::Windows => "Normal",
            Self::Nice(_) if os == Os::Windows => "BelowNormal",
            Self::Background => return format!("taskpolicy -b -p {pid}"),
            Self::Normal => return format!("taskpolicy -B -p {pid}"),
            Self::Nice(nice) => return format!("renice {nice} -p {pid}"),
        };
        format!("(Get-Process -Id {pid}).PriorityClass = '{class}'")
    }
}

/// A process as the person saw it when they were asked.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Aim {
    pub id: Id,
    /// The file it ran then. `None` when it couldn't be read: it was deleted
    /// or replaced while the process runs.
    pub path: Option<String>,
}

impl Aim {
    pub fn new(id: Id, path: Option<String>) -> Self {
        Self { id, path }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum Answer {
    /// `pinned`: it can only have reached that process. Else its number was
    /// all there was to go by, looked at once more just before.
    Sent {
        pinned: bool,
    },
    /// It had ended, and nothing was sent. `now`: who has its number now.
    Ended {
        now: Option<String>,
    },
    /// The same process runs another program than the person saw: nothing was
    /// sent, and they are asked again.
    RunsAnother {
        path: Option<String>,
    },
    Refused(Refusal),
    /// The system said no, with its number for why.
    Failed(i32),
}

impl Answer {
    pub fn was_sent(&self) -> bool {
        matches!(self, Self::Sent { .. })
    }
}

/// Why nothing was sent, whatever had been decided before.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Refusal {
    /// The first process, or the system itself.
    System,
    Overterm,
    /// What Overterm started to work with: whoever started it ends it.
    Helper,
    /// It runs as somebody else, or could.
    NotYours,
    /// A test's or a scenario's Overterm changes only what it started.
    Isolated,
    /// The system gave no way to be sure it is that process, and it isn't a
    /// single Stop.
    Unpinned,
    /// Not everything in its group started under it.
    Group,
    /// Its group has a shell, an agent or a terraform write in it by now.
    GroupHolds,
    /// Its group has one more by now than the person was shown.
    GroupChanged,
    /// Its nice is that high already.
    NiceDown,
    /// There is no such thing on this system.
    Missing,
}

impl fmt::Display for Refusal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::System => words::SYSTEM,
            Self::Overterm => words::OVERTERM,
            Self::Helper => words::HELPER,
            Self::NotYours => {
                "It doesn’t run as you alone — root’s, another user’s, or a setuid program’s, \
                 even one running as you for now: Overterm signals only what runs as you."
            }
            Self::Isolated => {
                "This run is isolated (a scenario or a test): it changes only its own processes."
            }
            Self::Unpinned => {
                "It can’t be pinned to this process: the system gave no handle for it, and \
                 without one Overterm sends only a single Stop or Interrupt."
            }
            Self::Group => {
                "Its process group isn’t its own alone: something in it didn’t start under it, or \
                 isn’t yours."
            }
            Self::GroupHolds => {
                "Its process group now holds a pane’s shell, an agent or a terraform write: no \
                 group Stop reaches it — nothing was sent."
            }
            Self::GroupChanged => {
                "A process joined its group since you were asked: nothing was sent — ask again to \
                 see every member it holds now."
            }
            Self::NiceDown => {
                "Its nice is already that high or higher: nice can only be raised, and lowering \
                 it needs an administrator."
            }
            Self::Missing => "This system has no such signal.",
        })
    }
}
