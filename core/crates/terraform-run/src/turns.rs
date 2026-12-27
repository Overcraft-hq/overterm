//! Runs that share something go one after the other.

use std::fmt;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll, Waker};

use overterm_terraform::backend::Identity;

/// What two runs may share.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Shared {
    State(Identity),
    /// What `init` keeps in a folder. It stands for the state too where the settings
    /// don't say where that is; between two folders there is terraform's lock then.
    Folder(PathBuf),
    /// Where inits leave the providers for each other.
    Cache(PathBuf),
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
    Test,
    Unlock,
    Apply,
}

impl fmt::Display for Does {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        out.write_str(match self {
            Self::Init => "init",
            Self::Plan => "plan",
            Self::Test => "test",
            Self::Unlock => "force-unlock",
            Self::Apply => "apply",
        })
    }
}

/// All who run and all who wait to, in the order they came. One has its turn when nobody
/// before it shares anything with it, also nobody who still waits: so no two ever wait
/// for each other, and none for good.
#[derive(Clone, Debug, Default)]
pub(crate) struct Turns(Arc<Mutex<Line>>);

#[derive(Debug, Default)]
struct Line {
    askers: Vec<Asker>,
    tickets: u64,
}

#[derive(Debug)]
struct Asker {
    ticket: u64,
    shares: Vec<Shared>,
    who: Who,
    waker: Option<Waker>,
}

impl Line {
    fn at(&self, ticket: u64) -> Option<usize> {
        self.askers.iter().position(|asker| asker.ticket == ticket)
    }

    /// The first one that the one at `at` has to wait for.
    fn before(&self, at: usize) -> Option<&Asker> {
        let shares = &self.askers[at].shares;
        self.askers[..at].iter().find(|one| one.shares.iter().any(|it| shares.contains(it)))
    }
}

impl Turns {
    fn line(&self) -> MutexGuard<'_, Line> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn line_up(&self, shares: Vec<Shared>, who: Who) -> Place {
        let mut line = self.line();
        line.tickets += 1;
        let ticket = line.tickets;
        line.askers.push(Asker { ticket, shares, who, waker: None });
        Place { turns: self.clone(), ticket }
    }
}

/// A place in the line, given up when it is dropped: before its turn, and after it.
#[derive(Debug)]
pub(crate) struct Place {
    turns: Turns,
    ticket: u64,
}

impl Place {
    /// Whom it waits for, unless it has the turn.
    pub(crate) fn behind(&self) -> Option<Who> {
        let line = self.turns.line();
        Some(line.before(line.at(self.ticket)?)?.who.clone())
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
        let mut line = self.0.turns.line();
        match line.at(self.0.ticket) {
            Some(at) if line.before(at).is_some() => {
                line.askers[at].waker = Some(context.waker().clone());
                Poll::Pending
            }
            _ => Poll::Ready(()),
        }
    }
}

impl Drop for Place {
    fn drop(&mut self) {
        let mut line = self.turns.line();
        line.askers.retain(|asker| asker.ticket != self.ticket);
        let free = (0..line.askers.len()).filter(|at| line.before(*at).is_none());
        let free: Vec<usize> = free.collect();
        let wakers: Vec<Waker> =
            free.into_iter().filter_map(|at| line.askers[at].waker.take()).collect();
        drop(line);
        wakers.into_iter().for_each(Waker::wake);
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
        let first = turns.line_up(vec![state("a")], who("one"));
        let second = turns.line_up(vec![state("a")], who("two"));
        let third = turns.line_up(vec![state("a")], who("three"));
        let elsewhere = turns.line_up(vec![state("b")], who("four"));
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
        let first = turns.line_up(vec![state("a")], who("one"));
        let second = turns.line_up(vec![state("a")], who("two"));
        let third = turns.line_up(vec![state("a")], who("three"));
        assert!(!has_turn(&third, &bell));
        drop(second);
        assert!(!has_turn(&third, &bell));
        drop(first);
        assert!(has_turn(&third, &bell));
        drop(third);
        assert!(turns.line().askers.is_empty());
    }
    #[test]
    fn one_that_shares_two_things_waits_for_both() {
        let (turns, bell) = (Turns::default(), Arc::new(Bell::default()));
        let cache = || Shared::Cache("cache".into());
        let plan = turns.line_up(vec![state("a")], who("one"));
        let init = turns.line_up(vec![state("b"), cache()], who("two"));
        let both = turns.line_up(vec![state("a"), cache()], who("three"));
        let last = turns.line_up(vec![state("c"), cache()], who("four"));
        assert!(has_turn(&plan, &bell) && has_turn(&init, &bell));
        assert!(!has_turn(&both, &bell) && !has_turn(&last, &bell));
        drop(plan);
        assert_eq!((bell.0.load(Ordering::Relaxed), both.behind()), (0, Some(who("two"))));
        drop(init);
        assert_eq!(bell.0.load(Ordering::Relaxed), 1);
        assert!(has_turn(&both, &bell) && !has_turn(&last, &bell));
        assert_eq!(last.behind(), Some(who("three")));
    }
}
