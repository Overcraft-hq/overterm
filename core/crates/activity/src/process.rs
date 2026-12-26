//! One process: which it is, what the system says of it, what it uses.

use std::fmt;
use std::str::FromStr;

/// A process and no other: its number together with when it started. Numbers
/// come round again within hours on a busy computer, so a row, a selection, a
/// measurement or a signal kept by the number alone would land on whatever has
/// it next. A program that replaces itself (`exec`) keeps both.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Id {
    // First, so that the older comes first.
    /// In microseconds of the system's process clock
    /// ([`System::clock`](crate::system::System::clock)): since 1970 on macOS
    /// and Windows, since the computer started on Linux.
    pub start: u64,
    pub pid: u32,
}

impl Id {
    pub fn new(pid: u32, start: u64) -> Self {
        Self { start, pid }
    }
}

/// `pid:start`: what rows are kept by.
impl fmt::Display for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}", self.pid, self.start)
    }
}

impl fmt::Debug for Id {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotAnId;

impl fmt::Display for NotAnId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("not a process's id")
    }
}

impl std::error::Error for NotAnId {}

impl FromStr for Id {
    type Err = NotAnId;

    fn from_str(text: &str) -> Result<Self, NotAnId> {
        let (pid, start) = text.split_once(':').ok_or(NotAnId)?;
        let digits =
            |part: &str| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_digit());
        if !digits(pid) || !digits(start) {
            return Err(NotAnId);
        }
        let pid = pid.parse::<i32>().map_err(|_| NotAnId)?;
        Ok(Self { pid: pid.cast_unsigned(), start: start.parse().map_err(|_| NotAnId)? })
    }
}

/// A user, by the system's number. Windows has none: there this user is
/// [`User::ME`] and everybody else [`User::OTHER`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct User(pub u32);

impl User {
    pub const ROOT: Self = Self(0);
    pub const ME: Self = Self(1000);
    pub const OTHER: Self = Self(0);
}

/// Who a process runs as.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Users {
    /// Whom the system asks about reading it.
    pub effective: User,
    /// Whom it asks about a signal, with the saved one: a setuid program that
    /// the user started keeps the user here.
    pub real: User,
    pub saved: User,
}

impl Users {
    pub fn all(user: User) -> Self {
        Self { effective: user, real: user, saved: user }
    }

    pub fn are_all(self, user: User) -> bool {
        self == Self::all(user)
    }
}

/// What the system says a process is doing.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Status {
    /// Neither stopped nor ended. Whether it runs or waits is told by its
    /// threads, where they can be read.
    Alive,
    Stopped,
    /// It has ended, and its parent hasn't collected it.
    Zombie,
}

/// One process as every user may see it.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Process {
    pub id: Id,
    /// As the system says it: that number may be another's by now.
    /// [`Table`](crate::table::Table) links only what can be.
    pub parent: u32,
    pub group: u32,
    /// The terminal it hangs on, by the system's number for the device.
    pub terminal: Option<u64>,
    /// The group that has the terminal's keyboard.
    pub terminal_group: Option<u32>,
    pub users: Users,
    pub status: Status,
    /// Intel code run on Apple silicon.
    pub translated: bool,
    /// A debugger holds it: nothing is offered.
    pub traced: bool,
    pub session_leader: bool,
    /// It chose to outlive its terminal (`nohup`). Known of this user's.
    pub ignores_hang_up: bool,
    pub nice: i8,
    /// The program's name as the system keeps it, cut at 15 bytes on Linux
    /// and at 16 on macOS: for a process nothing more is known of yet.
    pub short_name: String,
}

impl Process {
    pub fn pid(&self) -> u32 {
        self.id.pid
    }

    pub fn is_stopped(&self) -> bool {
        self.status == Status::Stopped
    }

    pub fn is_zombie(&self) -> bool {
        self.status == Status::Zombie
    }

    /// `user` may read it.
    pub fn is_own(&self, user: User) -> bool {
        self.users.effective == user
    }

    /// It runs as `user` and nobody else, as a signal asks. The system would
    /// let the user signal a setuid program they started; Overterm doesn't.
    pub fn is_wholly_own(&self, user: User) -> bool {
        self.users.are_all(user)
    }

    /// Its terminal's keyboard is its group's.
    pub fn in_foreground(&self) -> bool {
        self.terminal.is_some() && self.terminal_group == Some(self.group)
    }
}

/// What macOS says of a program's signature.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Signing {
    /// Apple's own.
    pub system: bool,
    /// Nobody may read its environment.
    pub restricted: bool,
}

/// The kind of system a reading comes from. A value, so that what is told
/// apart by it is tested on every one.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Os {
    Mac,
    Linux,
    Windows,
}

impl Os {
    pub const HERE: Self = if cfg!(target_os = "macos") {
        Self::Mac
    } else if cfg!(windows) {
        Self::Windows
    } else {
        Self::Linux
    };
}

/// What the State column says.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum State {
    Running,
    Sleeping,
    Stopped,
    Zombie,
    /// Another user's: whether it runs or sleeps can't be told.
    Unknown,
}

impl State {
    pub fn of(status: Status, running_threads: Option<u32>) -> Self {
        match (status, running_threads) {
            (Status::Stopped, _) => Self::Stopped,
            (Status::Zombie, _) => Self::Zombie,
            (Status::Alive, Some(0)) => Self::Sleeping,
            (Status::Alive, Some(_)) => Self::Running,
            (Status::Alive, None) => Self::Unknown,
        }
    }

    /// htop's letter; nothing where it isn't known.
    pub fn letter(self) -> &'static str {
        match self {
            Self::Running => "R",
            Self::Sleeping => "S",
            Self::Stopped => "T",
            Self::Zombie => "Z",
            Self::Unknown => "",
        }
    }
}
