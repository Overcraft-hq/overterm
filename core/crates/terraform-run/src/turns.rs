//! One run for a state at a time.

use std::collections::{BTreeMap, VecDeque};
use std::fmt;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, Waker};

use overterm_terraform::backend::Identity;

/// What two runs may share.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Shared {
    State(Identity),
    /// The settings don't say where the state is. Then at least what `init` keeps in
    /// the folder is one's own; between two folders there is terraform's lock.
    Folder(PathBuf),
}

/// Whose turn it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Who {
    pub does: Does,
    pub folder: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Does {
    Init,
    Plan,
}

impl fmt::Display for Does {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        out.write_str(match self {
            Self::Init => "init",
            Self::Plan => "plan",
        })
    }
}

/// The lines, one for each state that somebody has a turn at. The first in a line has it.
#[derive(Clone, Debug, Default)]
pub(crate) struct Turns(Arc<Mutex<Lines>>);

#[derive(Debug, Default)]
struct Lines {
    by_state: BTreeMap<Shared, VecDeque<Asker>>,
    tickets: u64,
}

#[derive(Debug)]
struct Asker {
    ticket: u64,
    who: Who,
    waker: Option<Waker>,
}

impl Turns {
    fn lines(&self) -> MutexGuard<'_, Lines> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn line_up(&self, shared: Shared, who: Who) -> Place {
        let mut lines = self.lines();
        lines.tickets += 1;
        let ticket = lines.tickets;
        let line = lines.by_state.entry(shared.clone()).or_default();
        line.push_back(Asker { ticket, who, waker: None });
        Place { turns: self.clone(), shared, ticket }
    }
}

/// A place in a line, given up when it is dropped: before its turn, and after it.
#[derive(Debug)]
pub(crate) struct Place {
    turns: Turns,
    shared: Shared,
    ticket: u64,
}

impl Place {
    /// Who has the turn, unless it is this one.
    pub(crate) fn behind(&self) -> Option<Who> {
        let lines = self.turns.lines();
        let first = lines.by_state.get(&self.shared)?.front()?;
        (first.ticket != self.ticket).then(|| first.who.clone())
    }

    pub(crate) fn turn(&self) -> Turn<'_> {
        Turn(self)
    }
}

/// Ready when the turn has come.
pub(crate) struct Turn<'p>(&'p Place);

impl Future for Turn<'_> {
    type Output = ();

    fn poll(self: Pin<&mut Self>, context: &mut Context) -> Poll<()> {
        let place = self.0;
        let mut lines = place.turns.lines();
        let line = lines.by_state.get_mut(&place.shared).into_iter().flatten();
        match line.enumerate().find(|(_, asker)| asker.ticket == place.ticket) {
            Some((at, asker)) if at > 0 => {
                asker.waker = Some(context.waker().clone());
                Poll::Pending
            }
            _ => Poll::Ready(()),
        }
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let waker = {
            let mut lines = self.turns.lines();
            let Some(line) = lines.by_state.get_mut(&self.shared) else { return };
            line.retain(|asker| asker.ticket != self.ticket);
            let waker = line.front_mut().and_then(|first| first.waker.take());
            if line.is_empty() {
                lines.by_state.remove(&self.shared);
            }
            waker
        };
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::task::Wake;

    use super::*;

    #[derive(Default)]
    struct Bell(AtomicUsize);

    impl Wake for Bell {
        fn wake(self: Arc<Self>) {
            self.0.fetch_add(1, Ordering::Relaxed);
        }
    }

    fn state(location: &str) -> Shared {
        Shared::State(Identity { backend: "s3".to_owned(), location: location.to_owned() })
    }

    fn who(folder: &str) -> Who {
        Who { does: Does::Plan, folder: folder.into() }
    }

    fn has_turn(place: &Place, bell: &Arc<Bell>) -> bool {
        let waker = bell.clone().into();
        Pin::new(&mut place.turn()).poll(&mut Context::from_waker(&waker)).is_ready()
    }

    #[test]
    fn they_go_in_the_order_they_came() {
        let (turns, bell) = (Turns::default(), Arc::new(Bell::default()));
        let first = turns.line_up(state("a"), who("one"));
        let second = turns.line_up(state("a"), who("two"));
        let third = turns.line_up(state("a"), who("three"));
        let elsewhere = turns.line_up(state("b"), who("four"));
        assert!(has_turn(&first, &bell) && has_turn(&elsewhere, &bell));
        assert!(!has_turn(&second, &bell) && !has_turn(&third, &bell));
        assert_eq!((first.behind(), third.behind()), (None, Some(who("one"))));

        drop(first);
        assert_eq!(bell.0.load(Ordering::Relaxed), 1, "only the next is told");
        assert_eq!((second.behind(), third.behind()), (None, Some(who("two"))));
        assert!(!has_turn(&third, &bell));
        // It has the turn, and lets it go before it was ever told.
        drop(second);
        assert_eq!(bell.0.load(Ordering::Relaxed), 2);
        assert!(has_turn(&third, &bell));
    }

    #[test]
    fn one_that_waits_no_longer_leaves_the_turn_where_it_is() {
        let (turns, bell) = (Turns::default(), Arc::new(Bell::default()));
        let first = turns.line_up(state("a"), who("one"));
        let second = turns.line_up(state("a"), who("two"));
        let third = turns.line_up(state("a"), who("three"));
        assert!(!has_turn(&third, &bell));
        drop(second);
        assert!(!has_turn(&third, &bell));
        drop(first);
        assert!(has_turn(&third, &bell));
        drop(third);
        assert!(turns.lines().by_state.is_empty());
    }
}
