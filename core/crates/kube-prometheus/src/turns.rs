//! Whose query is sent next. One of these for each server, for the page and for agents alike.
//!
//! Four at a time, so that a page of thirty charts doesn't ask a server thirty things at
//! once. What two charts need is asked for once. A query that nobody waits for any more isn't
//! sent, or is given up. Those that somebody looks at come first, from the top of the page;
//! an agent's after all of a person's, and only two of them at once, so that one that asks in
//! a loop takes nothing from anybody.
//!
//! A server that is busy and says for how long is left alone so long, by all of them. Where it
//! may not be asked at all everybody who waits is told so, and nothing is asked again until
//! somebody presses.
//!
//! How this is driven: [`wire`](overterm_kube_rows::wire).

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use overterm_kube_rows::ask::Ask;
use overterm_kube_rows::wire::{Heard, Now, Occasion, Request, Step};

use crate::answer::{Answer, Failed, Failure};
use crate::service::TIMEOUT;

const AT_ONCE: usize = 4;
const AGENTS_AT_ONCE: usize = 2;
/// The server gives up before this.
const OVERDUE: Duration = Duration::from_secs(TIMEOUT as u64 + 5);
/// How long a busy one is left alone that doesn't say how long.
const PAUSE: Duration = Duration::from_secs(5);

/// Where a query stands among those that wait: the smallest is sent first.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub struct Place {
    pub asker: Asker,
    pub what: What,
    /// Of those that are alike: which of the page's charts it is for, from the top.
    pub order: u32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum Asker {
    #[default]
    Page,
    Agent,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord)]
pub enum What {
    /// A chart that is seen.
    #[default]
    Seen,
    /// Which of many are the largest.
    Ranking,
    /// What stands beside a line: its peaks, a guess of where it goes.
    Beside,
    /// Seven days of everything, for a proposal.
    Sizing,
}

/// Somebody who waits for an answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Ticket(u64);

/// An answer, and whose it is.
pub type Answered = (Ticket, Result<Arc<Answer>, Failure>);

#[derive(Debug, Default)]
pub struct Turns {
    /// In no order.
    entries: Vec<Entry>,
    answered: VecDeque<Answered>,
    closing: VecDeque<Request>,
    last: Request,
    tickets: u64,
    /// Nothing is sent before then.
    paused: Duration,
    stopped: Option<Failure>,
}

#[derive(Debug)]
struct Entry {
    ask: Ask,
    place: Place,
    /// The first who asked for it: of two in the same place the older one goes first.
    first: Ticket,
    waiting: Vec<Ticket>,
    sent: Option<(Request, Duration)>,
}

impl Turns {
    /// Asks for something. Who asks is told by [`answered`](Self::answered).
    pub fn ask(&mut self, ask: Ask, place: Place) -> Ticket {
        self.tickets += 1;
        let ticket = Ticket(self.tickets);
        if let Some(why) = &self.stopped {
            self.answered.push_back((ticket, Err(why.clone())));
            return ticket;
        }
        match self.entries.iter_mut().find(|entry| entry.ask == ask) {
            Some(entry) => {
                entry.waiting.push(ticket);
                entry.place = entry.place.min(place);
            }
            None => {
                let waiting = vec![ticket];
                self.entries.push(Entry { ask, place, first: ticket, waiting, sent: None });
            }
        }
        ticket
    }

    /// Somebody doesn't wait any more.
    pub fn give_up(&mut self, ticket: Ticket) {
        self.answered.retain(|(its, _)| *its != ticket);
        self.entries.retain_mut(|entry| {
            entry.waiting.retain(|waiting| *waiting != ticket);
            if entry.waiting.is_empty() {
                self.closing.extend(entry.sent.map(|(request, _)| request));
            }
            !entry.waiting.is_empty()
        });
    }

    /// The next answer that is there, once.
    pub fn answered(&mut self) -> Option<Answered> {
        self.answered.pop_front()
    }

    /// Why nothing is asked any more.
    pub fn stopped(&self) -> Option<&Failure> {
        self.stopped.as_ref()
    }

    /// Whether somebody waits for something.
    pub fn is_waiting(&self) -> bool {
        !self.entries.is_empty()
    }

    /// Asks again, where a person pressed for it.
    pub fn retry(&mut self, on: Occasion) {
        if on == Occasion::Press {
            (self.stopped, self.paused) = (None, Duration::ZERO);
        }
    }

    /// When `next` has something to say, if nothing is heard before.
    pub fn wakes(&self) -> Option<Duration> {
        if !self.closing.is_empty() {
            return Some(Duration::ZERO);
        }
        let sent = self.entries.iter().filter_map(|entry| entry.sent);
        let overdue = sent.map(|(_, asked)| asked + OVERDUE).min();
        let next = self.whose_turn().map(|_| self.paused);
        next.into_iter().chain(overdue).min()
    }

    fn whose_turn(&self) -> Option<usize> {
        let count = |is_it: fn(&Entry) -> bool| {
            self.entries.iter().filter(|entry| entry.sent.is_some() && is_it(entry)).count()
        };
        if count(|_| true) >= AT_ONCE {
            return None;
        }
        let are_agents_many = count(|entry| entry.place.asker == Asker::Agent) >= AGENTS_AT_ONCE;
        let may = |entry: &Entry| {
            entry.sent.is_none() && !(are_agents_many && entry.place.asker == Asker::Agent)
        };
        let waiting = self.entries.iter().enumerate().filter(|(_, entry)| may(entry));
        waiting.min_by_key(|(_, entry)| (entry.place, entry.first)).map(|(at, _)| at)
    }

    /// The next thing to do, until there is none.
    pub fn next(&mut self, now: Now) -> Option<Step> {
        let is_overdue =
            |entry: &Entry| entry.sent.is_some_and(|(_, asked)| asked + OVERDUE <= now.since);
        while let Some(at) = self.entries.iter().position(is_overdue) {
            let entry = self.entries.swap_remove(at);
            self.closing.extend(entry.sent.map(|(request, _)| request));
            self.tell(entry.waiting, Err(Failure::slow()));
        }
        if let Some(request) = self.closing.pop_front() {
            return Some(Step::Close(request));
        }
        if self.paused > now.since {
            return None;
        }
        let at = self.whose_turn()?;
        self.last = self.last.after();
        let entry = &mut self.entries[at];
        entry.sent = Some((self.last, now.since));
        Some(Step::Ask { request: self.last, ask: entry.ask.clone(), streams: false })
    }

    /// Something is heard of a request.
    pub fn heard(&mut self, request: Request, heard: Heard, now: Now) {
        if matches!(heard, Heard::Began | Heard::Bytes(_)) {
            // No stream was asked for: its end says that it failed.
            return;
        }
        let is_its = |entry: &Entry| entry.sent.is_some_and(|(sent, _)| sent == request);
        let Some(at) = self.entries.iter().position(is_its) else { return };
        let entry = self.entries.swap_remove(at);
        let answer = match heard {
            Heard::Answer { code, retry_after, body } => Answer::read(code, retry_after, body),
            Heard::Stopped(why) => {
                let why = Failure::new(Failed::Forbidden, why);
                self.tell(entry.waiting, Err(why.clone()));
                return self.stop(why);
            }
            Heard::Broke(why) | Heard::TooLong(why) => Err(Failure::new(Failed::Other, why)),
            _ => Err(Failure::new(Failed::Other, "The answer never came.")),
        };
        let kind = answer.as_ref().err().map(|failure| failure.kind);
        if let Some(Failed::Busy(pause)) = kind {
            let pause = pause.map_or(PAUSE, |pause| Duration::from_secs(pause.into()));
            self.paused = self.paused.max(now.since + pause);
        }
        self.tell(entry.waiting, answer.as_ref().map_err(Clone::clone).cloned());
        if let (Some(Failed::Forbidden), Err(why)) = (kind, answer) {
            self.stop(why);
        }
    }

    fn tell(&mut self, waiting: Vec<Ticket>, answer: Result<Answer, Failure>) {
        let answer = answer.map(Arc::new);
        self.answered.extend(waiting.into_iter().map(|ticket| (ticket, answer.clone())));
    }

    /// Everybody who waits is told why, and so is everybody who asks from now on.
    fn stop(&mut self, why: Failure) {
        for entry in std::mem::take(&mut self.entries) {
            self.closing.extend(entry.sent.map(|(request, _)| request));
            self.tell(entry.waiting, Err(why.clone()));
        }
        self.stopped = Some(why);
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    const ANSWER: &[u8] =
        br#"{"status":"success","data":{"resultType":"scalar","result":[1,"2"]}}"#;

    #[derive(Default)]
    struct World {
        turns: Turns,
        at: u64,
        open: Vec<(Request, String)>,
    }

    fn place(asker: Asker, what: What, order: u32) -> Place {
        Place { asker, what, order }
    }

    impl World {
        fn now(&self) -> Now {
            Now { since: Duration::from_secs(1_000 + self.at), clock: 0 }
        }

        fn ask(&mut self, path: &str, place: Place) -> Ticket {
            self.turns.ask(Ask { path: path.into(), accept: "application/json" }, place)
        }

        fn sends(&mut self) -> Vec<String> {
            let mut sent = Vec::new();
            while let Some(step) = self.turns.next(self.now()) {
                match step {
                    Step::Ask { request, ask, .. } => {
                        self.open.push((request, ask.path.clone()));
                        sent.push(ask.path);
                    }
                    Step::Close(request) => self.open.retain(|(open, _)| *open != request),
                }
            }
            let wakes = self.turns.wakes();
            assert!(wakes.is_none_or(|at| at > self.now().since), "round and round: {wakes:?}");
            sent
        }

        fn hear(&mut self, path: &str, heard: Heard) {
            let at = self.open.iter().position(|(_, open)| open == path).unwrap();
            let (request, _) = self.open.remove(at);
            self.turns.heard(request, heard, self.now());
        }

        fn answers(&mut self) -> Vec<(Ticket, Result<f64, Failed>)> {
            let answers = std::iter::from_fn(|| self.turns.answered());
            let of = |(ticket, answer): Answered| {
                (ticket, answer.map(|it| it.number().unwrap()).map_err(|it| it.kind))
            };
            answers.map(of).collect()
        }
    }

    fn answer<'a>(code: u16, retry_after: Option<&'a str>, body: &'a [u8]) -> Heard<'a> {
        Heard::Answer { code, retry_after, body }
    }

    #[test]
    fn what_is_seen_goes_first_and_an_agent_last() {
        use {Asker::*, What::*};
        let mut world = World::default();
        for (path, place) in [
            ("agent", place(Agent, Seen, 0)),
            ("sizing", place(Page, Sizing, 0)),
            ("agent-2", place(Agent, Seen, 0)),
            ("low", place(Page, Seen, 9)),
            ("agent-3", place(Agent, Seen, 0)),
            ("ranking", place(Page, Ranking, 0)),
            ("top", place(Page, Seen, 1)),
        ] {
            world.ask(path, place);
        }
        assert_eq!(world.sends(), ["top", "low", "ranking", "sizing"]);
        for path in ["top", "low", "ranking"] {
            world.hear(path, answer(200, None, ANSWER));
        }
        assert_eq!(world.sends(), ["agent", "agent-2"], "two of theirs at the most");
        world.hear("agent", answer(200, None, ANSWER));
        assert_eq!(world.sends(), ["agent-3"]);
        // What a person waits for too isn't an agent's any more.
        world.ask("agent-4", place(Agent, Seen, 0));
        assert_eq!(world.sends(), [""; 0]);
        world.ask("agent-4", place(Page, Sizing, 0));
        assert_eq!(world.sends(), ["agent-4"]);
    }

    #[test]
    fn the_same_is_asked_for_once_and_told_to_all() {
        let mut world = World::default();
        let first = world.ask("up", Place::default());
        world.sends();
        let second = world.ask("up", Place::default());
        assert_eq!(world.sends(), [""; 0]);
        world.hear("up", answer(200, None, ANSWER));
        assert_eq!(world.answers(), [(first, Ok(2.0)), (second, Ok(2.0))]);
        assert!(!world.turns.is_waiting());
        // Asked for after it was answered it is another question.
        world.ask("up", Place::default());
        assert_eq!(world.sends(), ["up"]);
    }

    #[test]
    fn what_nobody_waits_for_is_given_up() {
        let mut world = World::default();
        let tickets: Vec<_> =
            (0..6).map(|at| world.ask(&at.to_string(), Place::default())).collect();
        assert_eq!(world.sends(), ["0", "1", "2", "3"]);
        world.turns.give_up(tickets[4]);
        world.turns.give_up(tickets[0]);
        assert_eq!(world.sends(), ["5"], "its place is another's");
        assert_eq!(world.open.len(), 4);
        // One of two who wait.
        let other = world.ask("1", Place::default());
        world.turns.give_up(tickets[1]);
        assert_eq!((world.sends().len(), world.open.len()), (0, 4));
        world.hear("1", answer(200, None, ANSWER));
        world.turns.give_up(tickets[2]);
        assert_eq!(world.answers(), [(other, Ok(2.0))]);
    }

    #[test]
    fn a_busy_server_is_left_alone_by_all() {
        for (retry_after, seconds) in [(Some("60"), 60), (Some("9999"), 300), (None, 5)] {
            let mut world = World::default();
            let first = world.ask("a", Place::default());
            world.sends();
            world.ask("b", Place::default());
            world.hear("a", answer(429, retry_after, b""));
            let pause = retry_after.and_then(|text| text.parse().ok()).map(|it: u32| it.min(300));
            assert_eq!(world.answers(), [(first, Err(Failed::Busy(pause)))]);
            world.at += seconds - 1;
            assert_eq!(world.sends(), [""; 0]);
            assert_eq!(world.turns.wakes(), Some(world.now().since + Duration::from_secs(1)));
            world.at += 1;
            assert_eq!(world.sends(), ["b"]);
        }
    }

    #[test]
    fn who_may_not_ask_is_told_once_for_all() {
        const NO: &[u8] = br#"{"kind":"Status","code":403,"message":"no services/proxy"}"#;
        for heard in [answer(403, None, NO), Heard::Stopped("Sign in to acme.")] {
            let mut world = World::default();
            for path in ["a", "b", "c", "d", "e"] {
                world.ask(path, Place::default());
            }
            world.sends();
            world.hear("b", heard);
            assert_eq!(world.answers().len(), 5);
            assert_eq!((world.sends().len(), world.open.len()), (0, 0));
            let late = world.ask("f", Place::default());
            assert_eq!(world.answers(), [(late, Err(Failed::Forbidden))]);
            assert!(world.turns.stopped().is_some());
            world.turns.retry(Occasion::Front);
            assert!(world.turns.stopped().is_some());
            world.turns.retry(Occasion::Press);
            world.ask("f", Place::default());
            assert_eq!(world.sends(), ["f"]);
        }
    }

    #[test]
    fn an_answer_that_never_comes_is_too_slow() {
        let mut world = World::default();
        let ticket = world.ask("a", Place::default());
        world.sends();
        world.at += 25;
        assert_eq!((world.sends().len(), world.open.len()), (0, 0));
        assert_eq!(world.answers(), [(ticket, Err(Failed::Slow))]);
        let ticket = world.ask("a", Place::default());
        world.sends();
        world.hear("a", Heard::Broke("gone"));
        assert_eq!(world.answers(), [(ticket, Err(Failed::Other))]);
    }

    #[derive(Clone, Debug)]
    enum Happens {
        Asks(u8, bool, u32),
        GivesUp(usize),
        Hears(usize, u8),
        Waits(u8),
    }

    proptest! {
        /// Whatever happens: no more than four at once and two of an agent's, and everybody
        /// who still waits is told exactly once.
        #[test]
        fn everybody_is_told_once(what in prop::collection::vec(prop_oneof![
            4 => (0..9_u8, any::<bool>(), 0..3_u32).prop_map(|(path, agent, order)| Happens::Asks(path, agent, order)),
            1 => (0..40_usize).prop_map(Happens::GivesUp),
            4 => (0..4_usize, 0..8_u8).prop_map(|(at, how)| Happens::Hears(at, how)),
            2 => (0..30_u8).prop_map(Happens::Waits),
        ], 0..80)) {
            let mut world = World::default();
            let (mut waiting, mut told) = (Vec::new(), Vec::new());
            let mut agents = std::collections::BTreeSet::new();
            for what in what {
                match what {
                    Happens::Asks(path, is_agent, order) => {
                        let asker = if is_agent { Asker::Agent } else { Asker::Page };
                        // One path is either the one's or the other's here.
                        let path = format!("{asker:?}-{path}");
                        if is_agent {
                            agents.insert(path.clone());
                        }
                        waiting.push(world.ask(&path, place(asker, What::Seen, order)));
                    }
                    Happens::GivesUp(at) if at < waiting.len() => {
                        let ticket = waiting.remove(at);
                        world.turns.give_up(ticket);
                    }
                    Happens::Hears(at, how) if at < world.open.len() => {
                        let path = world.open[at].1.clone();
                        world.hear(&path, match how {
                            0 => answer(429, Some("3"), b""),
                            1 => Heard::Broke("gone"),
                            2 => answer(400, None, b"{}"),
                            _ => answer(200, None, ANSWER),
                        });
                    }
                    Happens::Waits(count) => world.at += u64::from(count),
                    _ => {}
                }
                world.sends();
                let of_agents = world.open.iter().filter(|(_, path)| agents.contains(path));
                prop_assert!(world.open.len() <= 4 && of_agents.count() <= 2);
                told.extend(world.answers().into_iter().map(|(ticket, _)| ticket));
            }
            for _ in 0..200 {
                while let Some((_, path)) = world.open.first().cloned() {
                    world.hear(&path, answer(200, None, ANSWER));
                }
                world.sends();
                told.extend(world.answers().into_iter().map(|(ticket, _)| ticket));
                world.at += 1;
            }
            prop_assert!(!world.turns.is_waiting());
            let mut once = told.clone();
            once.sort();
            once.dedup();
            prop_assert_eq!(once.len(), told.len());
            prop_assert!(waiting.iter().all(|ticket| told.contains(ticket)));
        }
    }
}
