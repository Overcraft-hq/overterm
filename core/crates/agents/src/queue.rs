//! A pane's prompts that wait for its agent: sent one at a time, each when the turn
//! before it is over and nothing is asked. The agent's hooks say when that is, and
//! where they say nothing nothing is sent.
//!
//! A prompt may have a time. Before it it isn't sent, and after it by the same rules
//! as any other; those without one go past it.

use std::time::{Duration, Instant};

use jiff::civil::Time;
use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan};
use serde::{Deserialize, Serialize};

use crate::answer::without_keys;
use crate::attention::Mark;
use crate::hooks::{Agent, Phase};

/// More aren't held.
pub const MOST: usize = 20;
/// More letters than this one of them hasn't.
pub const LONGEST: usize = 8000;
/// So long after a turn its agent has drawn where it is typed.
const SETTLES: Duration = Duration::from_millis(1500);
/// So long after its time one is late.
const LATE: i64 = 60;

/// The time, by the clock on the wall, and by one that nobody sets.
#[derive(Debug, Clone, Copy)]
pub struct Now {
    pub clock: Timestamp,
    pub at: Instant,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Prompt {
    /// Of those in this queue.
    pub id: u64,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub due: Option<Due>,
}

/// Not before then.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct Due {
    /// In seconds since 1970.
    pub at: i64,
    /// And every day again when it is this time: in seconds since midnight, for a day
    /// may have an hour more or less.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub daily: Option<i32>,
}

impl Prompt {
    fn is_due(&self, now: Now) -> bool {
        self.due.is_none_or(|it| it.at <= now.clock.as_second())
    }
}

#[derive(Debug, Clone, Default)]
pub struct Queue {
    prompts: Vec<Prompt>,
    /// The person holds it.
    pub is_paused: bool,
    last: Option<Sent>,
    ids: u64,
}

/// The one that was sent last.
#[derive(Debug, Clone)]
struct Sent {
    prompt: Prompt,
    place: usize,
    at: Instant,
}

/// Why nothing is sent now.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Held {
    Empty,
    /// Nothing goes there on its own, whatever it is.
    Production,
    Paused,
    /// All have a time that is still to come, and this is the first.
    Until(Timestamp),
    Terraform,
    /// The person has locked the pane.
    Locked,
    NoHooks,
    Working,
    Asking,
    /// The last one hasn't begun its turn.
    Sent,
    /// Something in the tab waits for the person.
    Waiting,
    Failed,
    /// In a moment.
    Settles,
}

/// How the pane is.
#[derive(Debug, Clone, Copy, Default)]
pub struct Pane<'a> {
    pub agent: Option<&'a Agent>,
    /// Its tab's.
    pub mark: Mark,
    pub asks_terraform: bool,
    pub is_production: bool,
    pub is_locked: bool,
}

impl Queue {
    /// Puts `text` at the end. `false` where nothing is left of it, or no more are held.
    pub fn add(&mut self, text: &str) -> bool {
        let text: String = without_keys(text).chars().take(LONGEST).collect();
        self.push(text)
    }

    /// The same with its lines. It is typed as one paste, in which a line's end sends
    /// nothing; who wrote it has said how long it may be.
    pub fn add_lines(&mut self, text: &str) -> bool {
        self.push(with_lines(text))
    }

    fn push(&mut self, text: String) -> bool {
        let is_taken = !text.is_empty() && self.prompts.len() < MOST;
        if is_taken {
            self.ids += 1;
            self.prompts.push(Prompt { id: self.ids, text, due: None });
        }
        is_taken
    }

    pub fn prompts(&self) -> &[Prompt] {
        &self.prompts
    }

    pub fn remove(&mut self, id: u64) {
        self.prompts.retain(|it| it.id != id);
    }

    pub fn clear(&mut self) {
        self.prompts.clear();
    }

    /// So many places on, or back, as far as there are any.
    pub fn go(&mut self, id: u64, by: isize) {
        let Some(from) = self.place(id) else { return };
        let to = from.saturating_add_signed(by).min(self.prompts.len() - 1);
        let prompt = self.prompts.remove(from);
        self.prompts.insert(to, prompt);
    }

    fn place(&self, id: u64) -> Option<usize> {
        self.prompts.iter().position(|it| it.id == id)
    }

    /// Gives one a time, or none. Every day at one that is past today means tomorrow;
    /// once at one that is past means now.
    pub fn due(
        &mut self,
        id: u64,
        at: Option<Timestamp>,
        is_daily: bool,
        now: Now,
        zone: &TimeZone,
    ) {
        let Some(place) = self.place(id) else { return };
        self.prompts[place].due = at.map(|at| {
            let time = zone.to_datetime(at).time();
            let daily = is_daily.then(|| seconds(time));
            let is_past = at <= now.clock;
            let at = if is_daily && is_past { next(now.clock, time, zone) } else { at };
            Due { at: at.as_second(), daily }
        });
    }

    /// Why the first of them isn't sent now. `None`: it may be ([`Queue::take`]).
    pub fn held(&self, pane: &Pane, now: Now) -> Option<Held> {
        if self.prompts.is_empty() {
            return Some(Held::Empty);
        }
        if pane.is_production {
            return Some(Held::Production);
        }
        if self.is_paused {
            return Some(Held::Paused);
        }
        if !self.prompts.iter().any(|it| it.is_due(now)) {
            let first = self.prompts.iter().filter_map(|it| Some(it.due?.at)).min();
            return first.and_then(|it| Timestamp::from_second(it).ok()).map(Held::Until);
        }
        if pane.asks_terraform {
            return Some(Held::Terraform);
        }
        if pane.is_locked {
            return Some(Held::Locked);
        }
        let Some(agent) = pane.agent else { return Some(Held::NoHooks) };
        match agent.phase {
            Phase::Working => return Some(Held::Working),
            Phase::Asking => return Some(Held::Asking),
            Phase::Idle => {}
        }
        if self.last.as_ref().is_some_and(|last| agent.since <= last.at) {
            return Some(Held::Sent);
        }
        match pane.mark {
            Mark::Waiting => return Some(Held::Waiting),
            Mark::Failed => return Some(Held::Failed),
            Mark::None | Mark::Done => {}
        }
        let is_settled = now.at.saturating_duration_since(agent.since) >= SETTLES;
        (!is_settled).then_some(Held::Settles)
    }

    /// The first that may be sent, to be typed now. One of every day stays, for the
    /// next. With it, how long after its time that is, where it is late.
    pub fn take(&mut self, now: Now, zone: &TimeZone) -> Option<(String, Option<Duration>)> {
        let place = self.prompts.iter().position(|it| it.is_due(now))?;
        let prompt = self.prompts[place].clone();
        match prompt.due.and_then(|it| it.daily) {
            Some(daily) => {
                let next = next(now.clock, time(daily), zone);
                self.prompts[place].due = Some(Due { at: next.as_second(), daily: Some(daily) });
            }
            None => drop(self.prompts.remove(place)),
        }
        let late = prompt.due.map(|it| now.clock.as_second() - it.at).filter(|it| *it > LATE);
        let late = late.and_then(|it| u64::try_from(it).ok()).map(Duration::from_secs);
        let text = prompt.text.clone();
        self.last = Some(Sent { prompt, place, at: now.at });
        Some((text, late))
    }

    /// It couldn't be typed after all: it is where it was, with its time.
    pub fn put_back(&mut self) {
        let Some(Sent { prompt, place, .. }) = self.last.take() else { return };
        match self.place(prompt.id) {
            Some(there) => self.prompts[there] = prompt,
            None => self.prompts.insert(place.min(self.prompts.len()), prompt),
        }
    }

    /// What is kept while Overterm is closed: those with a time.
    pub fn kept(&self) -> Option<Kept> {
        let prompts: Vec<Prompt> =
            self.prompts.iter().filter(|it| it.due.is_some()).cloned().collect();
        (!prompts.is_empty()).then_some(Kept { prompts, is_paused: self.is_paused })
    }

    /// What was kept, again. `is_its_agents`: the pane goes on with the agent that they
    /// were for. Else they wait for the person: whatever runs there now, they weren't
    /// meant for it.
    pub fn restored(kept: Kept, is_its_agents: bool) -> Self {
        let mut queue = Self { is_paused: kept.is_paused || !is_its_agents, ..Self::default() };
        for prompt in kept.prompts.into_iter().filter(|it| it.due.is_some()) {
            if queue.add_lines(&prompt.text)
                && let Some(last) = queue.prompts.last_mut()
            {
                last.due = prompt.due;
            }
        }
        queue
    }
}

/// A pane's prompts, as they are written down.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Kept {
    pub prompts: Vec<Prompt>,
    pub is_paused: bool,
}

impl Held {
    /// For the line over the queue. `zone`: the person's.
    pub fn words(self, now: Timestamp, zone: &TimeZone) -> String {
        match self {
            Self::Empty => "nothing queued",
            Self::Production => "never sent to a pane pinned to production",
            Self::Paused => "paused",
            Self::Until(at) => return format!("next at {}", when(at, now, zone)),
            Self::Terraform => "held: a Terraform write is asked",
            Self::Locked => "held: the pane's input is locked",
            Self::NoHooks => {
                "waits for the agent's hooks — only Claude Code started from Overterm sends them"
            }
            Self::Working => "waits for the turn to end",
            Self::Asking => "waits: the agent asks you something",
            Self::Sent => "waits for the last one to start",
            Self::Waiting => "waits for you",
            Self::Failed => "held: the last turn failed",
            Self::Settles => "sending…",
        }
        .into()
    }
}

/// `09:00`, `tomorrow 09:00`, `Dec 9 09:00`.
pub fn when(at: Timestamp, now: Timestamp, zone: &TimeZone) -> String {
    let (at, now) = (zone.to_datetime(at), zone.to_datetime(now));
    let form = match at.date() {
        day if day == now.date() => "%H:%M",
        day if now.date().tomorrow().ok() == Some(day) => "tomorrow %H:%M",
        _ => "%b %-d %H:%M",
    };
    at.strftime(form).to_string()
}

/// The next moment after `now` when it is `time` there.
fn next(now: Timestamp, time: Time, zone: &TimeZone) -> Timestamp {
    let today = zone.to_datetime(now).date();
    // The day after tomorrow, for one that no clock has: the hour that spring takes.
    let days = (0..3).filter_map(|it| today.checked_add(it.days()).ok());
    let mut moments =
        days.filter_map(|day| day.to_datetime(time).to_zoned_datetime(zone.clone()).ok());
    let later = moments.find(|it| it.timestamp() > now);
    later.map_or(now, |it| it.timestamp())
}

fn seconds(time: Time) -> i32 {
    i32::from(time.hour()) * 3600 + i32::from(time.minute()) * 60 + i32::from(time.second())
}

fn time(seconds: i32) -> Time {
    let part = |of: i32| i8::try_from(of).unwrap_or(0);
    let seconds = seconds.clamp(0, 24 * 3600 - 1);
    Time::constant(part(seconds / 3600), part(seconds / 60 % 60), part(seconds % 60), 0)
}

/// `text` with its lines, and without what a terminal would take for a key.
pub(crate) fn with_lines(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let kept: String = text.chars().filter(|it| !it.is_control() || "\n\t".contains(*it)).collect();
    kept.trim().to_owned()
}
