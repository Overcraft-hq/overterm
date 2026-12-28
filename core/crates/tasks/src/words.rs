//! When the words of a task go to its agent. No agent says that it is ready for them, so
//! they wait until it runs, its screen has stopped changing and it asks nothing: what is
//! typed at a question is an answer to it, and in a new folder an agent may ask first
//! whether it is trusted. Once, and never after a time: at a shell they would be run.
//!
//! One that is slow to begin shows nothing of its own yet, and its question may come a
//! moment later. That its own screen is up is known by its taking a paste as one, which a
//! shell doesn't while it runs something. Of any other nobody can tell, and it gets longer.

use std::time::{Duration, Instant};

/// How long the screen stays as it is.
pub const SETTLES: Duration = Duration::from_millis(1500);
/// The same for one that doesn't take a paste as one, or doesn't yet.
pub const SETTLES_SLOWLY: Duration = Duration::from_secs(10);
/// How long the agent has to be ready.
pub const PATIENCE: Duration = Duration::from_secs(60);
/// How often one looks.
pub const EVERY: Duration = Duration::from_millis(400);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Wait,
    Deliver,
    /// It wasn't ready in time.
    Late,
    /// The person was first: the task would come behind his words.
    Typed,
}

/// What is seen at one look.
#[derive(Debug, Clone, Copy)]
pub struct Look<'a> {
    pub runs: bool,
    /// It asks the person something.
    pub asks: bool,
    /// It takes a paste as one.
    pub takes_a_paste: bool,
    /// How often somebody typed into it.
    pub typed: u64,
    pub screen: &'a str,
}

#[derive(Debug)]
pub struct Waits {
    since: Instant,
    /// What the screen said, and since when.
    settled: Option<(String, Instant)>,
    /// How often it had been typed into when it ran and asked nothing.
    typed: Option<u64>,
}

impl Waits {
    /// From when the agent was started.
    pub fn new(now: Instant) -> Self {
        Self { since: now, settled: None, typed: None }
    }

    pub fn look(&mut self, look: Look<'_>, now: Instant) -> Step {
        if look.asks {
            // The person has all the time there is for that.
            (self.since, self.settled, self.typed) = (now, None, None);
            return Step::Wait;
        }
        if look.runs && *self.typed.get_or_insert(look.typed) != look.typed {
            return Step::Typed;
        }
        if now.saturating_duration_since(self.since) > PATIENCE {
            return Step::Late;
        }
        if !look.runs || look.screen.trim().is_empty() {
            self.settled = None;
            return Step::Wait;
        }
        match &self.settled {
            Some((screen, since)) if screen == look.screen => {
                let settles = if look.takes_a_paste { SETTLES } else { SETTLES_SLOWLY };
                let is_settled = now.saturating_duration_since(*since) >= settles;
                if is_settled { Step::Deliver } else { Step::Wait }
            }
            _ => {
                self.settled = Some((look.screen.to_owned(), now));
                Step::Wait
            }
        }
    }
}

/// What is typed: without what is blank at its end, where Return comes. None: nothing is.
pub fn typed(text: &str) -> Option<&str> {
    let text = text.trim_end();
    (!text.trim().is_empty()).then_some(text)
}
