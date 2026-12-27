use std::fmt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::{Duration, Instant};

use super::Cancel;
use super::cancel::Wake;

/// A person's "end it now", for one run that takes long to tidy up after it
/// was stopped ([`Run::insisted_by`](super::Run::insisted_by)). Clones are the
/// same one; pressed again it does no more.
///
/// Nothing else presses it: not a dropped [`Running`](super::Running), no
/// [`Cancel`], no quitting. By Terraform's source a second interrupt is its
/// hard stop: it tidies up no more, and what it says last is what it leaves.
#[derive(Clone, Default)]
pub struct Insist(Arc<Mutex<State>>);

/// What became of a press.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pressed {
    /// Its program is told, unless it ends by itself first. One that hasn't
    /// started doesn't start.
    Heard,
    /// The run was over: nothing happened.
    Over,
    /// It was [let go](super::Run::let_go_when_quitting), and goes on in its
    /// own time: nothing happened.
    LetGo,
}

#[derive(Default)]
struct State {
    pressed: bool,
    run: At,
}

/// Where the run is.
#[derive(Default)]
enum At {
    #[default]
    BeforeItsStart,
    Runs {
        ring: Weak<dyn Wake>,
        is_let_go: Cancel,
    },
    Over,
    LetGo,
}

impl Insist {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn press(&self) -> Pressed {
        let ring = {
            let mut state = self.state();
            let ring = match &state.run {
                At::BeforeItsStart => None,
                At::Over => return Pressed::Over,
                At::LetGo => return Pressed::LetGo,
                At::Runs { is_let_go, .. } if is_let_go.is_cancelled() => return Pressed::LetGo,
                At::Runs { ring, .. } => ring.upgrade(),
            };
            state.pressed = true;
            ring
        };
        if let Some(ring) = ring {
            ring.wake();
        }
        Pressed::Heard
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl fmt::Debug for Insist {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Insist({})", self.state().pressed)
    }
}

/// How long after its signal a program is told once more. Two that come as one
/// are heard as one: a signal that waits to be taken isn't sent twice.
const APART: Duration = Duration::from_millis(100);

/// The run's side of it: one that nobody can press where none was given.
pub(crate) struct Insisted {
    by: Option<(Insist, Duration)>,
    /// The program was told.
    told: bool,
}

impl Insisted {
    pub(crate) fn new(by: Option<(Insist, Duration)>) -> Self {
        Self { by, told: false }
    }

    /// The program runs: `ring` is what wakes its run.
    pub(crate) fn started(&self, ring: &Arc<dyn Wake>, is_let_go: &Cancel) {
        if let Some((insist, _)) = &self.by {
            let (ring, is_let_go) = (Arc::downgrade(ring), is_let_go.clone());
            insist.state().run = At::Runs { ring, is_let_go };
        }
    }

    /// Pressed, and the program not told of it yet.
    pub(crate) fn is_new(&self) -> bool {
        !self.told && self.by.as_ref().is_some_and(|(insist, _)| insist.state().pressed)
    }

    /// The same, and how long until it may be told, which was `asked` to end
    /// then.
    pub(crate) fn due(&self, asked: Option<Instant>) -> Option<Duration> {
        self.is_new().then(|| asked.map_or(Duration::ZERO, |at| APART.saturating_sub(at.elapsed())))
    }

    /// The program is told now, and has this long.
    pub(crate) fn tell(&mut self) -> Duration {
        self.told = true;
        self.by.as_ref().map_or(Duration::ZERO, |(_, grace)| *grace)
    }

    /// The program has ended, or never ran, or was let go.
    pub(crate) fn over(&self) {
        if let Some((insist, _)) = &self.by {
            let mut state = insist.state();
            state.run = match &state.run {
                At::Runs { is_let_go, .. } if is_let_go.is_cancelled() => At::LetGo,
                At::LetGo => At::LetGo,
                _ => At::Over,
            };
        }
    }
}

impl Drop for Insisted {
    fn drop(&mut self) {
        self.over();
    }
}
