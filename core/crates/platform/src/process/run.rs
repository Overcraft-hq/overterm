use std::fmt;
use std::time::Duration;

use super::{Command, Exit, Insist, Signal};

/// What is kept of one of a run's streams. All of it is read either way: a
/// full pipe would stop the program.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Keep {
    /// The first so many bytes, the rest read and dropped.
    First(usize),
    /// The last so many bytes.
    Last(usize),
    /// The first so many bytes, and then the program is stopped: a search
    /// that needs fifty matches needn't read a whole repository.
    FirstThenStop(usize),
}

/// What the program left running in its process group, once it has exited.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Leftovers {
    /// Ended with it: a plugin Terraform started and lost.
    #[default]
    End,
    /// Left alone. For git, whose credential cache is meant to stay. A run
    /// that was stopped takes them with it all the same.
    Leave,
}

pub(crate) type Hear = Box<dyn FnMut(&[u8]) + Send>;

/// A command that is run to its end, and the bounds it is held to.
pub struct Run {
    pub(crate) command: Command,
    pub(crate) input: Option<Vec<u8>>,
    pub(crate) timeout: Option<Duration>,
    pub(crate) stop: Signal,
    pub(crate) grace: Duration,
    pub(crate) cancellable: bool,
    pub(crate) insisted: Option<(Insist, Duration)>,
    pub(crate) let_go: bool,
    pub(crate) leftovers: Leftovers,
    pub(crate) keep_stdout: Keep,
    pub(crate) keep_stderr: Keep,
    pub(crate) hear_stdout: Option<Hear>,
    pub(crate) hear_stderr: Option<Hear>,
}

impl Run {
    /// Two minutes to end in; 16 MB of stdout and 64 KB of stderr kept;
    /// stopped with [`Signal::Terminate`] and two seconds later killed. The
    /// command's own streams are replaced.
    pub fn new(command: Command) -> Self {
        Self {
            command,
            input: None,
            timeout: Some(Duration::from_secs(120)),
            stop: Signal::Terminate,
            grace: Duration::from_secs(2),
            cancellable: true,
            insisted: None,
            let_go: false,
            leftovers: Leftovers::End,
            keep_stdout: Keep::First(16 << 20),
            keep_stderr: Keep::First(64 << 10),
            hear_stdout: None,
            hear_stderr: None,
        }
    }

    /// Written to its stdin, which is then closed. Without it stdin is empty.
    #[must_use]
    pub fn input(mut self, input: impl Into<Vec<u8>>) -> Self {
        self.input = Some(input.into());
        self
    }

    /// `None` for what may rightly take long: a commit runs the repository's hooks.
    #[must_use]
    pub fn timeout(mut self, timeout: Option<Duration>) -> Self {
        self.timeout = timeout;
        self
    }

    /// How it is stopped, and how long it then has before it is killed.
    /// Terraform wants [`Signal::Interrupt`]: it gives its lock back.
    #[must_use]
    pub fn stopped_by(mut self, signal: Signal, grace: Duration) -> Self {
        self.stop = signal;
        self.grace = grace;
        self
    }

    /// Once started it ends on its own, or at its timeout: a cancel, or a
    /// dropped [`Running`](super::Running), leaves it. For what writes or
    /// holds a lock, and would be left half done.
    #[must_use]
    pub fn uncancellable(mut self) -> Self {
        self.cancellable = false;
        self
    }

    /// For what takes long to end once it was stopped, with a grace to match, or
    /// can't be stopped at all: at `insist`'s press it is sent
    /// [its signal](Self::stopped_by) once more, whether it had it before or
    /// not, and killed when `grace` has passed. The run is then
    /// [`Cancelled`](Stopped::Cancelled), as any that a person stopped.
    ///
    /// A `terraform test` that made real resources deletes them before it ends,
    /// so it is given the time it takes. Killed, nobody knows what is left; at a
    /// second interrupt it says so, if `grace` is long enough to say it in.
    #[must_use]
    pub fn insisted_by(mut self, insist: &Insist, grace: Duration) -> Self {
        self.insisted = Some((insist.clone(), grace));
        self
    }

    /// Quitting doesn't kill it. Asked to end, and still there once
    /// [`shutdown`](super::Processes::shutdown)'s time has passed, it is let go
    /// and ends in its own time. For what holds a lock that nobody else gives
    /// back: a plan of Terraform's that is killed leaves the state locked, in
    /// the person's name.
    ///
    /// What it says from then on is read, and dropped, by the app's own program,
    /// started once more for that
    /// ([`run_if_asked`](super::warden::run_if_asked)): many a program ends at a
    /// word that nobody reads, and any would wait at a full pipe. With
    /// [`Guard::Nobody`](super::warden::Guard::Nobody) it is let go without.
    ///
    /// What it leaves running then, or in a file, is nobody's to end or to take.
    /// And it is for quitting alone: an app that is killed lets nothing go.
    ///
    /// On Windows a run of a confined program, or of one that was lent a file, is
    /// refused with this: it would leave something that nobody deletes.
    #[must_use]
    pub fn let_go_when_quitting(mut self) -> Self {
        self.let_go = true;
        self
    }

    #[must_use]
    pub fn leftovers(mut self, leftovers: Leftovers) -> Self {
        self.leftovers = leftovers;
        self
    }

    #[must_use]
    pub fn keep_stdout(mut self, keep: Keep) -> Self {
        self.keep_stdout = keep;
        self
    }

    #[must_use]
    pub fn keep_stderr(mut self, keep: Keep) -> Self {
        self.keep_stderr = keep;
        self
    }

    /// Handed each piece of stdout as it comes, all of it, whatever is kept.
    /// Called on the run's thread, which reads nothing more meanwhile.
    #[must_use]
    pub fn on_stdout(mut self, hear: impl FnMut(&[u8]) + Send + 'static) -> Self {
        self.hear_stdout = Some(Box::new(hear));
        self
    }

    /// The same for stderr: a long tool's progress.
    #[must_use]
    pub fn on_stderr(mut self, hear: impl FnMut(&[u8]) + Send + 'static) -> Self {
        self.hear_stderr = Some(Box::new(hear));
        self
    }
}

impl fmt::Debug for Run {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Run")
            .field("command", &self.command)
            .field("timeout", &self.timeout)
            .finish_non_exhaustive()
    }
}

/// Why this crate stopped a run. It is asked to end once, whatever comes
/// together: at a second interrupt Terraform gives up at once, and leaves its
/// lock behind. Only a person who [insists](Run::insisted_by) asks again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Stopped {
    /// Or [insisted on](Run::insisted_by).
    Cancelled,
    TimedOut,
    /// [`Keep::FirstThenStop`] had its fill.
    HadEnough,
    /// [`Processes::shutdown`](super::Processes::shutdown).
    Quit,
    /// The same, and it was [let go](Run::let_go_when_quitting): it runs still,
    /// so its exit is unknown.
    LetGo,
}

/// How a run ended. `exit` is the program's own, whatever `stopped` says: one
/// that was asked to stop may still have ended well.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Finished {
    pub exit: Exit,
    pub stopped: Option<Stopped>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    /// Not all of stdout was kept.
    pub stdout_cut: bool,
    pub stderr_cut: bool,
}

impl Finished {
    pub(crate) fn new(exit: Exit, stopped: Option<Stopped>, out: Kept, err: Kept) -> Self {
        let ((stdout, stdout_cut), (stderr, stderr_cut)) = (out.finish(), err.finish());
        Self { exit, stopped, stdout, stderr, stdout_cut, stderr_cut }
    }

    /// It ended by itself, with 0.
    pub fn succeeded(&self) -> bool {
        self.stopped.is_none() && self.exit.succeeded()
    }
}

/// One stream's bytes, held to its [`Keep`].
pub(crate) struct Kept {
    keep: Keep,
    pub(crate) bytes: Vec<u8>,
    pub(crate) cut: bool,
    /// How many came before `bytes` and aren't kept any more.
    pub(crate) before: u64,
}

impl Kept {
    pub(crate) fn new(keep: Keep) -> Self {
        Self { keep, bytes: Vec::new(), cut: false, before: 0 }
    }

    /// Adds `more`; true once a [`Keep::FirstThenStop`] is full.
    pub(crate) fn add(&mut self, more: &[u8]) -> bool {
        match self.keep {
            Keep::First(limit) | Keep::FirstThenStop(limit) => {
                let room = limit.saturating_sub(self.bytes.len());
                self.bytes.extend_from_slice(&more[..more.len().min(room)]);
                self.cut |= more.len() > room;
                matches!(self.keep, Keep::FirstThenStop(_)) && self.bytes.len() >= limit
            }
            Keep::Last(limit) => {
                self.bytes.extend_from_slice(more);
                // Trimmed at twice the limit, not at every piece.
                if self.bytes.len() > limit.saturating_mul(2) {
                    self.trim(limit);
                }
                false
            }
        }
    }

    fn trim(&mut self, limit: usize) {
        let over = self.bytes.len().saturating_sub(limit);
        self.bytes.drain(..over);
        self.before += over as u64;
        self.cut |= over > 0;
    }

    pub(crate) fn finish(mut self) -> (Vec<u8>, bool) {
        if let Keep::Last(limit) = self.keep {
            self.trim(limit);
        }
        (self.bytes, self.cut)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_bytes_are_kept_and_the_cut_said() {
        let mut kept = Kept::new(Keep::First(4));
        assert!(!kept.add(b"abc"));
        assert!(!kept.cut);
        assert!(!kept.add(b"def"));
        assert_eq!(kept.finish(), (b"abcd".to_vec(), true));
    }

    #[test]
    fn a_stream_that_just_fits_is_not_cut() {
        let mut kept = Kept::new(Keep::First(3));
        kept.add(b"abc");
        kept.add(b"");
        assert_eq!(kept.finish(), (b"abc".to_vec(), false));
    }

    #[test]
    fn the_last_bytes_are_kept() {
        let mut kept = Kept::new(Keep::Last(16));
        for _ in 0..100 {
            kept.add(b"aaaaaaa");
            assert!(kept.bytes.len() <= 39, "bounded as it goes");
        }
        kept.add(b"the end");
        assert_eq!(kept.finish(), (b"aaaaaaaaathe end".to_vec(), true));
    }

    #[test]
    fn enough_is_said_once_the_limit_is_reached() {
        let mut kept = Kept::new(Keep::FirstThenStop(4));
        assert!(!kept.add(b"abc"));
        assert!(kept.add(b"defg"));
        assert_eq!(kept.finish(), (b"abcd".to_vec(), true));
    }
}
