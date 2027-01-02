//! What a No holds: the same proposal for as long as that agent runs, any from its pane for
//! a minute, and after three in ten minutes all of them, until the person allows it again.
//! In memory only: a relaunch starts another agent.

use std::collections::HashMap;
use std::time::{Duration, Instant};

const PAUSE: Duration = Duration::from_secs(60);
const WINDOW: Duration = Duration::from_secs(600);
const MOST: usize = 3;

/// By pane. `A` is the agent that runs in it: another process there is another agent.
#[derive(Debug)]
pub struct Holds<A>(HashMap<String, Pane<A>>);

#[derive(Debug)]
struct Pane<A> {
    agent: A,
    /// The branch and the text of each.
    declined: Vec<(String, String)>,
    noes: Vec<Instant>,
    is_held: bool,
}

impl<A> Default for Holds<A> {
    fn default() -> Self {
        Self(HashMap::new())
    }
}

impl<A: PartialEq> Holds<A> {
    /// Why this agent may not propose it now.
    pub fn refusal(
        &self,
        pane: &str,
        agent: &A,
        (branch, text): (&str, &str),
        now: Instant,
    ) -> Option<&'static str> {
        let known = self.0.get(pane)?;
        if known.is_held {
            return Some(
                "The person declined 3 proposals in a row: no more are asked until they press Allow Again on your pane's header. Go on without it.",
            );
        }
        let (branch, text) = (key(branch), key(text));
        let is_it = |it: &(String, String)| it.0 == branch || it.1 == text;
        if known.agent == *agent && known.declined.iter().any(is_it) {
            return Some("The person already declined this task: it isn't asked again.");
        }
        let is_soon = known.noes.last().is_some_and(|it| now.duration_since(*it) < PAUSE);
        is_soon.then_some(
            "The person just declined a task: nothing is proposed for a minute after that. Go on without it.",
        )
    }

    /// A No. Whether the pane is held from now on.
    pub fn declined(
        &mut self,
        pane: &str,
        agent: A,
        (branch, text): (&str, &str),
        now: Instant,
    ) -> bool {
        let (declined, noes, is_held) = match self.0.remove(pane) {
            Some(known) if known.agent == agent => (known.declined, known.noes, known.is_held),
            // Another agent: nobody declined what it says. That he said No here he did.
            Some(known) => (Vec::new(), known.noes, known.is_held),
            None => (Vec::new(), Vec::new(), false),
        };
        let mut known = Pane { agent, declined, noes, is_held };
        known.declined.push((key(branch), key(text)));
        known.noes.retain(|it| now.duration_since(*it) < WINDOW);
        known.noes.push(now);
        known.is_held |= known.noes.len() >= MOST;
        let is_held = known.is_held;
        self.0.insert(pane.to_owned(), known);
        is_held
    }

    pub fn is_held(&self, pane: &str) -> bool {
        self.0.get(pane).is_some_and(|it| it.is_held)
    }

    /// It may propose again. What was declined stays so.
    pub fn allow_again(&mut self, pane: &str) {
        if let Some(known) = self.0.get_mut(pane) {
            known.is_held = false;
            known.noes.clear();
        }
    }

    /// The pane closed.
    pub fn forget(&mut self, pane: &str) {
        self.0.remove(pane);
    }
}

/// The same words spaced or cased another way are the same words.
fn key(text: &str) -> String {
    text.to_lowercase().split_whitespace().collect::<Vec<_>>().join(" ")
}
