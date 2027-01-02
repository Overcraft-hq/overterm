//! One container's log, from stream to stream.

use std::time::Duration;

use overterm_kube_rows::ask::Ask;
use overterm_kube_rows::kind::Kind;
use overterm_kube_rows::wire::{Heard, Now};
use overterm_logs::feed::KEEP;
use overterm_logs::follower::FollowState;
use overterm_logs::line::LogLine;
use serde_json::Value;

use super::container::{GONE, Resume, STARTING};
use super::{Job, Key, Query, Reading, Since, answered, is_waiting_to_start, lines};
use crate::JSON;
use crate::object::Place;

/// The first wait until the pod is asked, and the longest.
const PAUSE: Duration = Duration::from_millis(300);
const LONGEST: Duration = Duration::from_secs(5);
/// One that was open for so long wasn't in vain: the waits begin anew.
const STEADY: Duration = Duration::from_secs(5);
/// A line that never ends is cut here.
const LINE: usize = 1 << 20;

#[derive(Debug)]
pub(crate) enum Wants {
    Ask(Job, Ask, bool),
    /// Everything that is out is of no use any more.
    CloseAll,
}

#[derive(Debug, Default)]
pub(crate) struct News {
    pub lines: Vec<LogLine>,
    pub pod: Option<Value>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Does {
    Nothing,
    /// To be opened.
    Open,
    /// To ask for the pod, then.
    Ask(Duration),
    /// Something is out.
    Waits,
}

#[derive(Debug)]
pub(crate) struct Reader {
    namespace: String,
    pub key: Key,
    is_previous: bool,
    since: Since,
    tail: usize,
    /// It is read once, from this time on.
    pub from: Option<String>,
    /// What came so far.
    pub lines: usize,
    pub bytes: usize,
    /// Whose lines they are, where there are others.
    pub is_named: bool,
    pub reading: Reading,
    does: Does,
    state: FollowState,
    /// A line that isn't whole yet.
    rest: Vec<u8>,
    opened: Duration,
    pause: Duration,
}

impl Reader {
    pub fn new(namespace: &str, key: Key, is_previous: bool, since: Since, tail: usize) -> Self {
        Self {
            namespace: namespace.into(),
            key,
            is_previous,
            since,
            tail,
            from: None,
            lines: 0,
            bytes: 0,
            is_named: false,
            reading: Reading::Idle,
            does: Does::Nothing,
            state: FollowState::new(),
            rest: Vec::new(),
            opened: Duration::ZERO,
            pause: PAUSE,
        }
    }

    pub fn resume(&mut self) {
        if !matches!(self.reading, Reading::Ended(_)) && self.does == Does::Nothing {
            self.does = Does::Open;
        }
    }

    /// Whoever asks gives up what is out.
    pub fn pause(&mut self) {
        self.does = Does::Nothing;
        self.rest.clear();
        if !matches!(self.reading, Reading::Ended(_)) {
            self.reading = Reading::Idle;
        }
    }

    pub fn wakes(&self) -> Option<Duration> {
        if let Does::Ask(at) = self.does { Some(at) } else { None }
    }

    pub fn next(&mut self, now: Now) -> Option<Wants> {
        match self.does {
            Does::Open => {
                self.does = Does::Waits;
                self.reading = Reading::Following;
                self.opened = now.since;
                self.rest.clear();
                let after = self.state.start(false).filter(|_| !self.is_previous);
                // After an hour away, no more than what is kept.
                let tail = if after.is_some() { KEEP } else { self.tail };
                let query = Query {
                    is_previous: self.is_previous,
                    is_followed: !self.is_previous && self.from.is_none(),
                    since: self.since,
                    after: after.as_deref(),
                    from: self.from.as_deref(),
                    tail,
                };
                let ask = query.ask(&self.namespace, &self.key);
                Some(Wants::Ask(Job::Follow(self.key.clone()), ask, true))
            }
            Does::Ask(at) if at <= now.since => {
                self.does = Does::Waits;
                let pod = Place::new(Kind::pods(), "Pod", Some(&self.namespace), &self.key.pod);
                let ask = Ask { path: pod.path(), accept: JSON };
                Some(Wants::Ask(Job::Pod(self.key.clone()), ask, false))
            }
            _ => None,
        }
    }

    pub fn heard(&mut self, job: &Job, heard: Heard, now: Now) -> News {
        if self.does != Does::Waits {
            return News::default();
        }
        if matches!(job, Job::Pod(_)) {
            return News { pod: self.pod(heard, now), lines: Vec::new() };
        }
        let mut lines = Vec::new();
        match heard {
            Heard::Began => {}
            Heard::Bytes(bytes) => {
                self.bytes += bytes.len();
                self.rest.extend_from_slice(bytes);
                let whole = match self.rest.iter().rposition(|it| *it == b'\n') {
                    Some(at) => at + 1,
                    None if self.rest.len() > LINE => self.rest.len(),
                    None => 0,
                };
                lines = self.read(whole);
            }
            Heard::Ended => {
                lines = self.read(self.rest.len());
                self.ended(Resume::Follow, now);
            }
            Heard::Broke(_) | Heard::TooLong(_) => {
                // What is left of a line comes again, whole.
                self.rest.clear();
                self.ended(Resume::Follow, now);
            }
            Heard::Stopped(why) => self.reading = self.stops(why.into()),
            answer @ Heard::Answer { .. } => {
                let next = match answered(answer) {
                    Ok(_) => Resume::Follow,
                    Err(status) if status.code == 404 => Resume::Stop(GONE.into()),
                    Err(status) if is_waiting_to_start(&status) => Resume::Wait(STARTING.into()),
                    Err(status) if matches!(status.code, 400 | 401 | 403) => {
                        Resume::Stop(status.message)
                    }
                    Err(_) => Resume::Follow,
                };
                self.ended(next, now);
            }
        }
        News { lines, pod: None }
    }

    fn read(&mut self, whole: usize) -> Vec<LogLine> {
        let whole: Vec<u8> = self.rest.drain(..whole).collect();
        let source = self.is_named.then(|| self.key.to_string());
        let lines = self.state.take(lines(&whole, source.as_deref()));
        self.lines += lines.len();
        lines
    }

    fn stops(&mut self, why: String) -> Reading {
        self.does = Does::Nothing;
        Reading::Ended(Some(why))
    }

    fn ended(&mut self, next: Resume, now: Now) {
        if now.since.saturating_sub(self.opened) >= STEADY {
            self.pause = PAUSE;
        }
        self.reading = match next {
            // An instance that is over has no more to say, nor has what was logged until now.
            Resume::Follow if self.is_previous || self.from.is_some() => {
                self.does = Does::Nothing;
                Reading::Ended(None)
            }
            Resume::Stop(why) => self.stops(why),
            Resume::Follow => self.asks_later(Reading::Resuming, now),
            Resume::Wait(why) => self.asks_later(Reading::Waiting(why), now),
        };
    }

    fn asks_later(&mut self, reading: Reading, now: Now) -> Reading {
        self.does = Does::Ask(now.since + self.pause);
        self.pause = (self.pause * 2).min(LONGEST);
        reading
    }

    /// What the pod says of whether it goes on.
    fn pod(&mut self, heard: Heard, now: Now) -> Option<Value> {
        if let Heard::Stopped(why) = heard {
            self.reading = self.stops(why.into());
            return None;
        }
        let status = match answered(heard) {
            Ok(body) => {
                let pod = crate::object::Object::read(body).ok()?.json().clone();
                self.reading = match Resume::of(&pod, &self.key.container) {
                    Resume::Follow => {
                        self.does = Does::Open;
                        Reading::Resuming
                    }
                    Resume::Wait(why) => self.asks_later(Reading::Waiting(why), now),
                    Resume::Stop(why) => self.stops(why),
                };
                return Some(pod);
            }
            Err(status) => status,
        };
        self.reading = match status.code {
            404 => self.stops(GONE.into()),
            401 | 403 => self.stops(status.message),
            _ => {
                self.asks_later(Reading::Waiting(format!("Reconnecting: {}", status.message)), now)
            }
        };
        None
    }
}
