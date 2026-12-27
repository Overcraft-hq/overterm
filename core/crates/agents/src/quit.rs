//! Quitting, or starting again, once the agents have finished.
//!
//! A turn that runs is waited for, and one that begins meanwhile, however long it takes.
//! An agent that asks something works no more, but its question would be lost: the wait
//! holds until it is answered. Once nothing works and nothing is asked it has to stay so
//! for [`SETTLES`], since an agent rests for a moment between two of its commands.
//!
//! Who holds a [`Wait`] looks every [`EVERY`] and ends it at [`State::Go`]. What the
//! person was asked before it began (files not saved, a write that runs) he is asked
//! again at the end only where it is new ([`Answered`]).

use std::collections::BTreeMap;
use std::time::{Duration, Instant};

use crate::attention::{Attention, Mark};
use crate::shown;

/// So often a wait looks at the agents.
pub const EVERY: Duration = Duration::from_millis(500);
/// So long everything must have been quiet.
pub const SETTLES: Duration = Duration::from_secs(5);
/// Two looks further apart than this: the computer slept, or the app stood still, and
/// nobody knows that it was quiet in between.
const FAR: Duration = Duration::from_secs(2);

/// An agent in a tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Agent<Id> {
    /// Its tab's.
    pub tab: Id,
    /// `Claude Code`; `An agent` where nobody knows which.
    pub name: String,
    pub title: String,
}

impl<Id> Agent<Id> {
    /// `Claude Code in “api”`.
    pub fn said(&self) -> String {
        format!("{} in “{}”", self.name, shown::line(&self.title))
    }
}

/// What an agent does, for one who wants to quit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Doing {
    Works,
    Asks,
    /// It runs and never said when it works, so nobody can wait for it.
    SaysNothing,
}

/// What is known of a tab's agent beside its [`Attention`].
#[derive(Debug, Clone, Copy, Default)]
pub struct Signs {
    /// A question of its is known: a hook said so, a tool of Overterm's waits for the
    /// answer, or it was read on its screen.
    pub asks: bool,
    /// Its hooks say that a turn runs.
    pub hooks_say_it_works: bool,
    /// It has told of its progress before, or its program always does.
    pub tells_progress: bool,
    pub has_hooks: bool,
    /// Something runs in its pane, and not only the shell.
    pub is_running: bool,
}

impl Doing {
    /// `None`: a quit cuts nothing off. That a tab waits for the person is no question:
    /// an agent whose turn is over does too.
    pub fn of(tab: &Attention, signs: Signs) -> Option<Self> {
        if signs.asks {
            return Some(Self::Asks);
        }
        if tab.is_working() && tab.mark() != Mark::Waiting {
            return Some(Self::Works);
        }
        // Who broke a turn off ended its progress, and no hook says so.
        if signs.hooks_say_it_works && !signs.tells_progress {
            return Some(Self::Works);
        }
        let is_silent = signs.is_running && !signs.has_hooks && !signs.tells_progress;
        is_silent.then_some(Self::SaysNothing)
    }
}

/// The agents of every window, in the order of their tabs.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Agents<Id> {
    pub work: Vec<Agent<Id>>,
    pub ask: Vec<Agent<Id>>,
    pub say_nothing: Vec<Agent<Id>>,
}

impl<Id> Default for Agents<Id> {
    fn default() -> Self {
        Self { work: Vec::new(), ask: Vec::new(), say_nothing: Vec::new() }
    }
}

impl<Id> FromIterator<(Agent<Id>, Doing)> for Agents<Id> {
    fn from_iter<I: IntoIterator<Item = (Agent<Id>, Doing)>>(all: I) -> Self {
        let mut agents = Self::default();
        for (agent, doing) in all {
            match doing {
                Doing::Works => agents.work.push(agent),
                Doing::Asks => agents.ask.push(agent),
                Doing::SaysNothing => agents.say_nothing.push(agent),
            }
        }
        agents
    }
}

impl<Id> Agents<Id> {
    /// What is said before a quit while turns run; `None` where none does, and there is
    /// nothing to wait for. `queued`: the prompts that wait in the panes, which nobody
    /// sends during the wait.
    pub fn question(&self, queued: usize) -> Option<String> {
        if self.work.is_empty() {
            return None;
        }
        let of = |agents: &[Agent<Id>], one: &'static str, several: &'static str| match agents {
            [_] => one,
            _ => several,
        };
        let mut said = format!(
            "{} {} in the middle of a turn. Quitting now cuts {} off.",
            listed(&self.work),
            of(&self.work, "is", "are"),
            of(&self.work, "it", "them"),
        );
        if !self.ask.is_empty() {
            let ask = of(&self.ask, "asks", "ask");
            said += &format!(
                " {} {ask} you something: the wait holds until it is answered.",
                listed(&self.ask)
            );
        }
        if !self.say_nothing.is_empty() {
            let why = of(
                &self.say_nothing,
                "doesn't say when it works, so it isn't waited for.",
                "don't say when they work, so they aren't waited for.",
            );
            said += &format!(" {} {why}", listed(&self.say_nothing));
        }
        if queued > 0 {
            said += &match queued {
                1 => " The queued prompt isn't sent meanwhile;".to_owned(),
                _ => format!(" The {queued} queued prompts aren't sent meanwhile;"),
            };
            said += " only one with a time is kept for the next launch.";
        }
        Some(said)
    }

    /// What is said where the person quits during the wait; `None` where nothing is cut
    /// off any more.
    pub fn cut_off(&self) -> Option<String>
    where
        Id: Clone,
    {
        let all: Vec<_> = self.work.iter().chain(&self.ask).cloned().collect();
        let (have, them) = match &all[..] {
            [] => return None,
            [_] => ("hasn't", "it"),
            _ => ("haven't", "them"),
        };
        let all = listed(&all);
        Some(format!("{all} {have} finished: this cuts {them} off. Cancel goes on waiting."))
    }
}

/// `A`, `A and B`, `A, B, C and 2 more`.
fn listed<Id>(agents: &[Agent<Id>]) -> String {
    let names: Vec<String> = agents.iter().take(3).map(Agent::said).collect();
    match &names[..] {
        _ if agents.len() > 3 => format!("{} and {} more", names.join(", "), agents.len() - 3),
        [others @ .., last] if !others.is_empty() => format!("{} and {last}", others.join(", ")),
        _ => names.concat(),
    }
}

/// What a wait ends in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Purpose {
    Quit,
    /// A newer Overterm was installed over the one that runs.
    Relaunch,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum State<Id> {
    /// So many work.
    Waits(usize),
    /// This one asks something.
    Held(Agent<Id>),
    /// Nothing works any more: it goes then.
    Settles(Instant),
    Go,
}

/// The app's one quit that waits. Nothing of it is written down: after a crash nobody
/// quits by himself.
#[derive(Debug, Clone)]
pub struct Wait {
    pub purpose: Purpose,
    pub since: Instant,
    pub answered: Answered,
    quiet: Option<Instant>,
    looked: Instant,
}

impl Wait {
    pub fn new(purpose: Purpose, answered: Answered, now: Instant) -> Self {
        Self { purpose, since: now, answered, quiet: None, looked: now }
    }

    pub fn look<Id: Clone>(&mut self, agents: &Agents<Id>, now: Instant) -> State<Id> {
        if now.saturating_duration_since(self.looked) > FAR {
            self.quiet = None;
        }
        self.looked = now;
        if agents.work.is_empty() && agents.ask.is_empty() {
            let until = *self.quiet.get_or_insert(now) + SETTLES;
            return if now >= until { State::Go } else { State::Settles(until) };
        }
        self.quiet = None;
        match agents.ask.first() {
            Some(asks) if agents.work.is_empty() => State::Held(asks.clone()),
            _ => State::Waits(agents.work.len()),
        }
    }

    /// In the strip: `Quits when 2 agents finish`.
    pub fn words<Id>(&self, state: &State<Id>, now: Instant) -> String {
        let of = |quit, relaunch| match self.purpose {
            Purpose::Quit => quit,
            Purpose::Relaunch => relaunch,
        };
        let (when, going) = (of("Quits", "Relaunches"), of("Quitting", "Relaunching"));
        match state {
            State::Waits(1) => format!("{when} when 1 agent finishes"),
            State::Waits(many) => format!("{when} when {many} agents finish"),
            State::Held(agent) => format!("Waiting: {} needs you", agent.said()),
            State::Settles(until) => {
                let left = until.saturating_duration_since(now).as_secs_f64().ceil().max(1.0);
                format!("{going} in {left} s")
            }
            State::Go => format!("{going}…"),
        }
    }
}

/// What was open when a wait began, and what the person answered "quit anyway" to.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Answered {
    /// What was open, by a name that is another for another thing (`file:/r/a.rs`,
    /// `process:501:1735`), with a number that changes as it does.
    pub open: BTreeMap<String, u64>,
}

impl Answered {
    /// Of what is open `now`, what he wasn't asked about yet, or what went on since.
    /// Anything there stops the quit, and he is asked.
    pub fn new_in<'a>(&self, now: &'a BTreeMap<String, u64>) -> Vec<&'a str> {
        let is_new = |it: &(&String, &u64)| self.open.get(it.0) != Some(it.1);
        now.iter().filter(is_new).map(|(name, _)| name.as_str()).collect()
    }
}

/// Whether macOS asks for a quit because the person logs out, restarts or shuts down:
/// the reason of its Apple event, as its four letters. A wait is never offered then,
/// since what refuses to quit stops all of that.
pub fn is_log_out(reason: Option<u32>) -> bool {
    let reasons = [b"logo", b"rlgo", b"rrst", b"rsdn", b"rest", b"shut"];
    reason.is_some_and(|reason| reasons.iter().any(|it| u32::from_be_bytes(**it) == reason))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::attention::{Event, Listening, Source};

    fn agent(tab: u32, name: &str, title: &str) -> Agent<u32> {
        Agent { tab, name: name.into(), title: title.into() }
    }

    fn agents(all: &[(u32, Doing)]) -> Agents<u32> {
        all.iter().map(|(tab, doing)| (agent(*tab, "Codex", &format!("t{tab}")), *doing)).collect()
    }

    fn at(start: Instant, seconds: f64) -> Instant {
        start + Duration::from_secs_f64(seconds)
    }

    #[test]
    fn it_goes_once_all_was_quiet_for_five_seconds() {
        let start = Instant::now();
        let mut wait = Wait::new(Purpose::Quit, Answered::default(), start);
        let mut look = |all: &[(u32, Doing)], seconds| {
            let now = at(start, seconds);
            let state = wait.look(&agents(all), now);
            (wait.words(&state, now), state)
        };
        let two = [(1, Doing::Works), (2, Doing::Works), (3, Doing::Asks)];
        assert_eq!(look(&two, 0.0).0, "Quits when 2 agents finish");
        assert_eq!(look(&two[1..], 0.5).0, "Quits when 1 agent finishes");
        assert_eq!(look(&two[2..], 1.0).0, "Waiting: Codex in “t3” needs you");
        // One that says nothing isn't waited for.
        let rest = [(4, Doing::SaysNothing)];
        assert_eq!(look(&rest, 1.5), ("Quitting in 5 s".into(), State::Settles(at(start, 6.5))));
        assert_eq!(look(&rest, 3.0).0, "Quitting in 4 s");
        // Between two of its commands it rests for a moment.
        assert_eq!(look(&two[..1], 3.5).1, State::Waits(1));
        for tenths in (40..90).step_by(5) {
            let state = look(&[], f64::from(tenths) / 10.0).1;
            assert_eq!(state, State::Settles(at(start, 9.0)));
        }
        assert_eq!(look(&[], 9.0), ("Quitting…".into(), State::Go));
    }

    #[test]
    fn a_computer_that_slept_was_not_quiet() {
        let start = Instant::now();
        let mut wait = Wait::new(Purpose::Relaunch, Answered::default(), start);
        let none = Agents::<u32>::default();
        assert_eq!(wait.look(&none, start), State::Settles(at(start, 5.0)));
        let woken = at(start, 3600.0);
        let state = wait.look(&none, woken);
        assert_eq!(state, State::Settles(woken + SETTLES));
        assert_eq!(wait.words(&state, woken), "Relaunching in 5 s");
        assert_eq!(wait.words(&State::<u32>::Waits(1), woken), "Relaunches when 1 agent finishes");
    }

    #[test]
    fn what_an_agent_does_is_known_by_its_signs() {
        let now = Instant::now();
        let mut tab = Attention::default();
        let of = |tab: &Attention, change: fn(&mut Signs)| {
            let mut signs = Signs { is_running: true, ..Signs::default() };
            change(&mut signs);
            Doing::of(tab, signs)
        };
        assert_eq!(of(&tab, |_| {}), Some(Doing::SaysNothing));
        assert_eq!(of(&tab, |it| it.is_running = false), None);
        assert_eq!(of(&tab, |it| it.has_hooks = true), None, "it rests, and would say so");
        assert_eq!(of(&tab, |it| it.tells_progress = true), None);
        assert_eq!(of(&tab, |it| it.hooks_say_it_works = true), Some(Doing::Works));
        let broken_off = |it: &mut Signs| (it.hooks_say_it_works, it.tells_progress) = (true, true);
        assert_eq!(of(&tab, broken_off), None);
        assert_eq!(of(&tab, |it| it.asks = true), Some(Doing::Asks));

        tab.hear(Event::Working(None), Listening::new(false), now);
        assert_eq!(of(&tab, |_| {}), Some(Doing::Works));
        assert_eq!(of(&tab, |it| it.asks = true), Some(Doing::Asks));
        // Its turn is over and the person's word is next: that is no question.
        tab.tell(Source::Tool, Mark::Waiting, "done", false, now);
        assert_eq!(of(&tab, |it| it.tells_progress = true), None);
    }

    #[test]
    fn before_a_quit_it_is_said_who_works() {
        let one: Agents<u32> =
            [(agent(1, "Claude Code", "api"), Doing::Works)].into_iter().collect();
        assert_eq!(
            one.question(0).as_deref(),
            Some("Claude Code in “api” is in the middle of a turn. Quitting now cuts it off.")
        );
        let all = [
            (agent(1, "Claude Code", "api"), Doing::Works),
            (agent(2, "Codex", "web"), Doing::Works),
            (agent(3, "Codex", "db\u{202e}"), Doing::Asks),
            (agent(4, "pi", "docs"), Doing::SaysNothing),
            (agent(5, "opencode", "e2e"), Doing::SaysNothing),
        ];
        let all: Agents<u32> = all.into_iter().collect();
        assert_eq!(
            all.question(2).unwrap(),
            "Claude Code in “api” and Codex in “web” are in the middle of a turn. Quitting now \
             cuts them off. Codex in “db\\u{202E}” asks you something: the wait holds until it is \
             answered. pi in “docs” and opencode in “e2e” don't say when they work, so they aren't \
             waited for. The 2 queued prompts aren't sent meanwhile; only one with a time is kept \
             for the next launch."
        );
        assert!(all.question(1).unwrap().contains("The queued prompt isn't sent"));
        assert_eq!(
            all.cut_off().unwrap(),
            "Claude Code in “api”, Codex in “web” and Codex in “db\\u{202E}” haven't finished: \
             this cuts them off. Cancel goes on waiting."
        );
        assert_eq!(agents(&[(4, Doing::SaysNothing)]).cut_off(), None);
        assert_eq!(agents(&[(1, Doing::Asks), (2, Doing::SaysNothing)]).question(3), None);
        let five: Vec<_> = (1..=5).map(|it| (it, Doing::Works)).collect();
        let said = agents(&five).question(0).unwrap();
        assert!(said.starts_with("Codex in “t1”, Codex in “t2”, Codex in “t3” and 2 more are"));
    }

    #[test]
    fn he_is_asked_again_only_about_what_is_new() {
        let open = |all: &[(&str, u64)]| {
            all.iter().map(|(name, version)| (name.to_string(), *version)).collect()
        };
        let answered = Answered { open: open(&[("file:/r/a.rs", 3), ("write:501:9", 0)]) };
        assert!(answered.new_in(&open(&[("file:/r/a.rs", 3)])).is_empty());
        let now = open(&[("file:/r/a.rs", 4), ("file:/r/b.rs", 1), ("write:501:9", 0)]);
        assert_eq!(answered.new_in(&now), ["file:/r/a.rs", "file:/r/b.rs"]);
    }

    #[test]
    fn a_log_out_is_known_by_its_reason() {
        for reason in [b"logo", b"rlgo", b"rrst", b"rsdn", b"rest", b"shut"] {
            assert!(is_log_out(Some(u32::from_be_bytes(*reason))));
        }
        assert!(!is_log_out(None) && !is_log_out(Some(u32::from_be_bytes(*b"quia"))));
    }
}
