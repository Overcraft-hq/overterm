//! How a run is brought to its end, and what it leaves where it doesn't come to it.

use std::fmt::Write as _;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use std::time::{Duration, Instant};

use overterm_platform::process::{Cancel, Command, Insist, Keep, Pressed, Run, Signal};
use overterm_terraform::said::escaped;

use crate::heard::{Board, Told};

/// How long a terraform has that was asked to end: as long as it lives. It waits for what
/// it is at, gives its lock back and takes away what a test made, which can take longer
/// than anybody would guess. Cut off, it leaves a lock, or things that cost money and that
/// no state knows. The platform wants a number, so a hundred years.
const NO_LIMIT: Duration = Duration::from_secs(100 * 365 * 24 * 60 * 60);

/// And once a person has cut it off: it says what is still there, and waits some seconds
/// itself for whatever it was making.
const LAST_WORDS: Duration = Duration::from_secs(20);

/// What a run has until it ends by itself, and leaves where it doesn't.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Holds {
    /// The state's lock, in the person's name.
    Lock,
    /// What its tests made.
    Things,
    /// The folder, half set up.
    Folder,
    Nothing,
}

impl Holds {
    /// A run of `command` that has all the time it takes, and is ended by `insist` alone.
    pub(crate) fn run(self, command: Command, insist: &Insist) -> Run {
        let run = Run::new(command)
            .timeout(None)
            .stopped_by(Signal::Interrupt, NO_LIMIT)
            .insisted_by(insist, LAST_WORDS)
            .keep_stdout(Keep::First(0));
        match self {
            Self::Lock | Self::Things => run.let_go_when_quitting(),
            Self::Folder | Self::Nothing => run,
        }
    }
}

/// A run that was asked to end, and hasn't yet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ending {
    pub since: Instant,
    pub holds: Holds,
    /// Test files whose things terraform may still be taking away: which of them are
    /// there it doesn't say before its end.
    pub unfinished: Vec<String>,
    /// What it has given up on, by address.
    pub left: Vec<String>,
}

impl Ending {
    /// What a person is told before they [cut it off](Stopper::cut_off).
    pub fn if_cut_off(&self) -> String {
        let mut said = String::from(match self.holds {
            Holds::Lock => {
                "Cut off now, terraform doesn't give its lock back: the state stays locked in \
                 your name until somebody unlocks it."
            }
            Holds::Things => {
                "Cut off now, terraform takes nothing more away: what these tests made stays, \
                 may cost money, and no state knows of it."
            }
            Holds::Folder => "Cut off now, terraform leaves this folder half set up: init again.",
            Holds::Nothing => "Cut off now, terraform leaves nothing behind.",
        });
        what_is_left(&mut said, self.holds, &self.unfinished, &self.left);
        said
    }
}

/// How a run ended that didn't come to its own end.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Early {
    CutOff,
    /// By the app, which quits. Nobody hears of its end.
    LetGo,
}

/// What a person has to know of it. `None` where nothing is left behind.
pub(crate) fn left_behind(early: Early, holds: Holds, told: &Told) -> Option<String> {
    let mut said = String::from(match (early, holds) {
        (_, Holds::Nothing) => return None,
        (Early::CutOff, Holds::Lock) => {
            "terraform was cut off: the state may still be locked, in your name."
        }
        (Early::CutOff, Holds::Things) => {
            "terraform was cut off: what its tests made may still be there."
        }
        (Early::CutOff, Holds::Folder) => {
            "terraform was cut off: the folder may be half set up. Init again."
        }
        (Early::LetGo, Holds::Things) => {
            "terraform still runs, without Overterm: it was asked to end, and may yet take away \
             what its tests made."
        }
        (Early::LetGo, _) => {
            "terraform still runs, without Overterm: it was asked to end, and may yet give the \
             state's lock back."
        }
    });
    what_is_left(&mut said, holds, &told.unfinished, &told.left);
    Some(said)
}

fn what_is_left(said: &mut String, holds: Holds, unfinished: &[String], left: &[String]) {
    /// So many are named.
    const SAID: usize = 5;
    if holds != Holds::Things {
        return;
    }
    for (what, all) in [("Not done with", unfinished), ("Still there or half made", left)] {
        if all.is_empty() {
            continue;
        }
        let named: Vec<_> = all.iter().take(SAID).map(|one| escaped(one)).collect();
        let _ = write!(said, " {what}: {}", named.join(", "));
        if let more @ 1.. = all.len().saturating_sub(SAID) {
            let _ = write!(said, " and {more} more");
        }
        said.push('.');
    }
}

/// Asks a run to end and sees how far it is with that, for who doesn't have it: a button,
/// or a list of what still goes. It works after the run was dropped too. Clones are the
/// same one.
#[derive(Clone)]
pub struct Stopper(Arc<Inner>);

struct Inner {
    cancel: Cancel,
    insist: Insist,
    board: Board,
    holds: Holds,
    since: OnceLock<Instant>,
    is_cut_off: AtomicBool,
}

impl Stopper {
    pub(crate) fn new(cancel: Cancel, insist: Insist, board: Board, holds: Holds) -> Self {
        let (since, is_cut_off) = (OnceLock::new(), AtomicBool::new(false));
        Self(Arc::new(Inner { cancel, insist, board, holds, since, is_cut_off }))
    }

    /// Asks terraform to end, once however often it is pressed: a second interrupt
    /// makes it leave its lock behind, and what a test made. It ends in its own time,
    /// however long that is.
    pub fn stop(&self) {
        self.0.since.get_or_init(Instant::now);
        self.0.cancel.cancel();
    }

    /// `None` before it was asked to, and when it has ended.
    pub fn ending(&self) -> Option<Ending> {
        let Inner { board, holds, since, .. } = &*self.0;
        let since = *since.get()?;
        let (unfinished, left) = board.left()?;
        Some(Ending { since, holds: *holds, unfinished, left })
    }

    /// Ends it now, whatever it leaves: a second interrupt, at which terraform gives up
    /// and says what is still there, and some time later its end. For a person who has
    /// read [`Ending::if_cut_off`], and never by itself.
    ///
    /// `None` where nobody has asked it to end: then this would be the first interrupt,
    /// and terraform would tidy up all the same.
    pub fn cut_off(&self) -> Option<Pressed> {
        self.0.since.get()?;
        let pressed = self.0.insist.press();
        if pressed == Pressed::Heard {
            self.0.is_cut_off.store(true, Ordering::Release);
        }
        Some(pressed)
    }

    pub(crate) fn is_cut_off(&self) -> bool {
        self.0.is_cut_off.load(Ordering::Acquire)
    }

    pub(crate) fn board(&self) -> &Board {
        &self.0.board
    }

    pub(crate) fn holds(&self) -> Holds {
        self.0.holds
    }
}

impl std::fmt::Debug for Stopper {
    fn fmt(&self, out: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(out, "Stopper(ending: {:?})", self.ending())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_left_is_named_as_far_as_there_is_room() {
        let left = (0..7).map(|number| format!("acme_disk.a[{number}]")).collect();
        let ending = Ending {
            since: Instant::now(),
            holds: Holds::Things,
            unfinished: vec!["a.tftest.hcl".to_owned(), "b.tftest.hcl".to_owned()],
            left,
        };
        let said = ending.if_cut_off();
        let expected = " Not done with: a.tftest.hcl, b.tftest.hcl. Still there or half made: \
                        acme_disk.a[0], acme_disk.a[1], acme_disk.a[2], acme_disk.a[3], \
                        acme_disk.a[4] and 2 more.";
        assert!(said.ends_with(expected), "{said}");
        // A plan names no such thing.
        let plan = Ending { holds: Holds::Lock, ..ending };
        assert!(plan.if_cut_off().ends_with("until somebody unlocks it."));
    }

    #[test]
    fn a_run_that_goes_on_is_none_that_was_cut_off() {
        let told = Told::default();
        let left = |early, holds| left_behind(early, holds, &told);
        for holds in [Holds::Lock, Holds::Things] {
            let (cut_off, let_go) = (left(Early::CutOff, holds), left(Early::LetGo, holds));
            assert!(cut_off.unwrap().starts_with("terraform was cut off"));
            assert!(let_go.unwrap().starts_with("terraform still runs"));
        }
        assert_eq!(left(Early::CutOff, Holds::Nothing), None);
    }
}
