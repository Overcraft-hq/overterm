//! What is known of one cluster, kept right while somebody looks: its version,
//! what it serves, and what it makes of lists that stream.
//!
//! Read once, it is good for five minutes, so that going back and forth between
//! two clusters asks nothing. Nothing of it outlives the program.
//!
//! A new kind of the cluster's own shows by itself: where the definitions of
//! such kinds may be listed and watched, they are, and a change reads what is
//! served again: a moment later, for a chart brings fifty of them at once, and
//! once more after that, for the server itself takes its time to serve what it
//! was told to. Where they may not be, or some group didn't answer, it is read
//! again every five minutes.

use std::collections::{HashSet, VecDeque};
use std::time::Duration;

use crate::discovery::{Discovery, Stands, Version};
use crate::follow::{Follow, Found, News, Streams};
use crate::kind::Kind;
use crate::list::List;
use crate::scope::Scope;
use crate::status::Status;
use crate::walk::Walk;
use crate::wire::{Chance, Heard, Now, Occasion, Request, Step};

/// How long what was read is good for.
const FRESH: Duration = Duration::from_secs(300);
/// How long after the first of many changes they are looked at.
const MOMENT: Duration = Duration::from_millis(300);
/// How long a server takes at the most to serve a kind it was just told of, or
/// to forget one.
const SERVED: Duration = Duration::from_secs(5);
/// The longest wait where nothing was read yet, and so nothing can be shown.
const LONGEST_FIRST_WAIT: Duration = Duration::from_secs(30);
/// How long after a reading the next one begins at the soonest: a definition
/// that somebody's controller writes again and again is not worth more.
const APART: Duration = Duration::from_secs(5);

/// One cluster, as one person reaches it. When its name comes to mean another
/// one, or another person, this is to be thrown away with all it knows.
///
/// How it is driven: [`wire`](crate::wire).
#[derive(Debug)]
pub struct Cluster {
    version: Option<Version>,
    discovery: Option<Discovery>,
    streams: Streams,
    /// When the last reading began that came to something.
    read: Option<Duration>,
    /// When the last one began.
    begun: Option<Duration>,
    due: Option<Duration>,
    tries: u32,
    problem: Option<Status>,
    is_stopped: bool,
    is_looked_at: bool,
    is_new: bool,
    walk: Option<Walk>,
    definitions: Definitions,
    /// When a definition changed last that no reading since is sure to have.
    changed: Option<Duration>,
    chance: Chance,
    last: u64,
    /// Whose each open request is, and its number there.
    open: Vec<(Request, Whose, Request)>,
    closing: VecDeque<Request>,
}

/// The definitions of the cluster's own kinds.
#[derive(Debug)]
enum Definitions {
    /// Nobody knows yet whether there are any.
    Unknown,
    Followed {
        follow: Box<Follow>,
        are_listed: bool,
    },
    /// They can't be watched here.
    Refused,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Whose {
    Walk,
    Definitions,
}

impl Cluster {
    /// `seed`: any number, another for each.
    pub fn new(seed: u64) -> Self {
        Self {
            version: None,
            discovery: None,
            streams: Streams::default(),
            read: None,
            begun: None,
            due: Some(Duration::ZERO),
            tries: 0,
            problem: None,
            is_stopped: false,
            is_looked_at: true,
            is_new: false,
            walk: None,
            definitions: Definitions::Unknown,
            changed: None,
            chance: Chance::new(seed),
            last: 0,
            open: Vec::new(),
            closing: VecDeque::new(),
        }
    }

    pub fn version(&self) -> Option<&Version> {
        self.version.as_ref()
    }

    /// What it serves, as it was read last; `None` before the first time.
    pub fn discovery(&self) -> Option<&Discovery> {
        self.discovery.as_ref()
    }

    /// What it makes of lists that stream. A list that is followed before the
    /// version is there comes in pages.
    pub fn streams(&self) -> &Streams {
        &self.streams
    }

    /// Learns what a [`Follow`] of this cluster found out.
    pub fn heed(&mut self, found: Found) {
        self.streams.heed(found);
    }

    /// Why it wasn't read the last time. What was read before stands.
    pub fn problem(&self) -> Option<&Status> {
        self.problem.as_ref()
    }

    /// Whether nothing more is asked before [`retry`](Self::retry).
    pub fn is_stopped(&self) -> bool {
        self.is_stopped
    }

    /// Whether anything of this is new, once.
    pub fn news(&mut self) -> bool {
        std::mem::take(&mut self.is_new)
    }

    /// Whether somebody looks. While nobody does nothing is asked.
    pub fn look(&mut self, is_looked_at: bool, now: Now) {
        let comes_back = is_looked_at && !self.is_looked_at;
        self.is_looked_at = is_looked_at;
        if comes_back && self.read.is_some_and(|read| now.since >= read + FRESH) {
            self.read_by(now.since);
        }
        self.go(now);
    }

    /// A list was answered with a 404, or a person asks for it: what is served
    /// is read again. How the kind stands then, [`Discovery::stands`] says.
    pub fn read_again(&mut self, now: Now) {
        self.read_by(now.since.max(self.apart()));
    }

    /// Reads now what would wait: on a [`Press`](Occasion::Press) all of it, else
    /// only what nothing answered. Why: [`Follow::retry`].
    pub fn retry(&mut self, on: Occasion, now: Now) {
        if on != Occasion::Press {
            let is_cut_off = self.problem.as_ref().is_some_and(|status| status.code == 0);
            if is_cut_off && self.walk.is_none() {
                self.tries = 0;
                self.read_by(now.since);
            }
            if let Definitions::Followed { follow, .. } = &mut self.definitions {
                follow.retry(on);
            }
            return self.go(now);
        }
        (self.is_stopped, self.tries) = (false, 0);
        if self.problem.is_some() {
            self.read_by(now.since);
        }
        match &mut self.definitions {
            Definitions::Followed { follow, .. } => follow.retry(on),
            Definitions::Refused => {
                // They may be allowed by now: a reading asks.
                self.definitions = Definitions::Unknown;
                self.read_again(now);
            }
            Definitions::Unknown => {}
        }
        self.go(now);
    }

    fn is_going(&self) -> bool {
        self.is_looked_at && !self.is_stopped
    }

    /// Goes on, or leaves everything as it is.
    fn go(&mut self, now: Now) {
        let is_going = self.is_going();
        if !is_going {
            self.drop_walk(now);
        }
        if let Definitions::Followed { follow, .. } = &mut self.definitions {
            follow.look(is_going, now);
        }
    }

    pub fn wakes(&self) -> Option<Duration> {
        if !self.closing.is_empty() {
            return Some(Duration::ZERO);
        }
        let ours = match &self.walk {
            Some(walk) => walk.wakes(),
            None => self.due.filter(|_| self.is_going()),
        };
        let theirs = match &self.definitions {
            Definitions::Followed { follow, .. } => follow.wakes(),
            _ => None,
        };
        ours.into_iter().chain(theirs).min()
    }

    pub fn next(&mut self, now: Now) -> Option<Step> {
        if let Some(request) = self.closing.pop_front() {
            return Some(Step::Close(request));
        }
        if self.is_going() && self.walk.is_none() && self.due.is_some_and(|due| due <= now.since) {
            (self.due, self.begun) = (None, Some(now.since));
            self.walk = Some(Walk::new(self.chance.seed()));
        }
        while let Some(step) = self.walk.as_mut().and_then(|walk| walk.next(now)) {
            if let Some(step) = self.ours(Whose::Walk, step) {
                return Some(step);
            }
        }
        self.settle(now);
        while let Definitions::Followed { follow, .. } = &mut self.definitions
            && let Some(step) = follow.next(now)
        {
            if let Some(step) = self.ours(Whose::Definitions, step) {
                return Some(step);
            }
        }
        self.look_through(now);
        // What was open is to be closed, if one of them was given up just now.
        self.closing.pop_front().map(Step::Close)
    }

    pub fn heard(&mut self, request: Request, heard: Heard, now: Now) {
        let Some(at) = self.open.iter().position(|open| open.0 == request) else { return };
        let (_, whose, its) = self.open[at];
        let goes_on = matches!(heard, Heard::Began | Heard::Bytes(_));
        if !goes_on {
            self.open.swap_remove(at);
        }
        match (whose, &mut self.walk, &mut self.definitions) {
            (Whose::Walk, Some(walk), _) => {
                walk.heard(its, heard, now);
                self.is_stopped |= matches!(heard, Heard::Stopped(_) | Heard::TooLong(_));
                self.settle(now);
            }
            (Whose::Definitions, _, Definitions::Followed { follow, .. }) => {
                follow.heard(its, heard, now);
                self.look_through(now);
            }
            _ => {}
        }
    }

    /// The step as whoever holds the connection is told it; none to close what
    /// is over by itself.
    fn ours(&mut self, whose: Whose, step: Step) -> Option<Step> {
        match step {
            Step::Ask { request: its, ask, streams } => {
                self.last += 1;
                let request = Request(self.last);
                self.open.push((request, whose, its));
                Some(Step::Ask { request, ask, streams })
            }
            Step::Close(its) => {
                let at = self.open.iter().position(|open| (open.1, open.2) == (whose, its))?;
                Some(Step::Close(self.open.swap_remove(at).0))
            }
        }
    }

    /// Takes what came of the reading, if it is over.
    fn settle(&mut self, now: Now) {
        let Some(outcome) = self.walk.as_mut().and_then(Walk::outcome) else { return };
        self.walk = None;
        self.close_all(Whose::Walk);
        match outcome {
            Ok(read) => {
                if let Some(minor) = read.version.as_ref().and_then(|version| version.minor) {
                    self.streams.learn(minor);
                }
                let discovery = Some(read.discovery);
                self.is_new |= self.problem.is_some()
                    || self.discovery != discovery
                    || (read.version.is_some() && self.version != read.version);
                self.version = read.version.or(self.version.take());
                (self.discovery, self.problem, self.tries) = (discovery, None, 0);
                self.read = self.begun;
                self.follow_definitions();
                self.changed = self.changed.filter(|at| self.read < Some(*at + SERVED));
                if let Some(changed) = self.changed {
                    self.read_by(self.apart().max(changed + SERVED));
                }
                self.keep_reading();
            }
            Err(status) => {
                self.is_new = true;
                self.is_stopped |= status.code == 401;
                self.tries += 1;
                let is_first = self.discovery.is_none();
                let longest = if is_first { LONGEST_FIRST_WAIT } else { FRESH };
                // Some seconds at first, then twice as long each time.
                let wait = self.chance.wait(self.tries.saturating_add(5), longest, None);
                let wait = if status.is_passing() { wait } else { FRESH };
                self.read_by(now.since + wait);
                self.problem = Some(status);
                self.go(now);
            }
        }
    }

    /// In five minutes, where nobody would say that something is new.
    fn keep_reading(&mut self) {
        let failed = self.discovery.as_ref().is_some_and(|of| !of.failed().is_empty());
        let is_told = matches!(self.definitions, Definitions::Followed { .. });
        if let Some(read) = self.read.filter(|_| failed || !is_told) {
            self.read_by(read + FRESH);
        }
    }

    /// Follows the definitions of the cluster's own kinds, if they can be.
    fn follow_definitions(&mut self) {
        let Definitions::Unknown = self.definitions else { return };
        let kind = Kind::new("apiextensions.k8s.io", "v1", "customresourcedefinitions", false);
        let discovery = self.discovery.as_ref().expect("it was just read");
        self.definitions = match discovery.stands(&kind) {
            Stands::Served(served) if served.is_followed() => {
                let list = List::new(served.kind.clone(), Scope::all());
                let follow = Follow::new(list, self.chance.seed()).knowing(&self.streams);
                Definitions::Followed { follow: Box::new(follow), are_listed: false }
            }
            Stands::Unknown => return,
            _ => Definitions::Refused,
        };
    }

    /// Takes what is new of the definitions.
    fn look_through(&mut self, now: Now) {
        let Definitions::Followed { follow, are_listed } = &mut self.definitions else { return };
        let has_rows = follow.news() == News::Rows;
        if let Some(status) = follow.stopped().filter(|status| matches!(status.code, 0 | 401)) {
            (self.is_stopped, self.is_new) = (true, true);
            self.problem = Some(status.clone());
            return self.go(now);
        }
        if follow.stopped().is_some() || follow.list().is_refused() || follow.is_read_again() {
            self.definitions = Definitions::Refused;
            self.close_all(Whose::Definitions);
            return self.keep_reading();
        }
        let Some(rows) = follow.list().rows().filter(|_| has_rows) else { return };
        if !std::mem::replace(are_listed, true) {
            self.streams.heed(follow.found());
            // Of the first list only what came since the reading is news. One
            // that was gone by then can't be told from a kind that never had a
            // definition here: its own list gets a 404, and that is told.
            let kinds = self.discovery.iter().flat_map(Discovery::kinds);
            let known: HashSet<String> = kinds.map(|served| served.kind.to_string()).collect();
            let is_soon = self.read.is_some_and(|read| now.since <= read + SERVED);
            if is_soon && rows.iter().all(|row| known.contains(row.id().name)) {
                return;
            }
        }
        self.changed = Some(now.since);
        self.read_by(self.apart().max(now.since + MOMENT));
    }

    /// When the next reading may begin.
    fn apart(&self) -> Duration {
        self.begun.map_or(Duration::ZERO, |begun| begun + APART)
    }

    /// Reads it by then, or sooner if it is due sooner.
    fn read_by(&mut self, at: Duration) {
        self.due = Some(self.due.map_or(at, |due| due.min(at)));
    }

    fn drop_walk(&mut self, now: Now) {
        if self.walk.take().is_some() {
            self.read_by(now.since);
        }
        self.close_all(Whose::Walk);
    }

    fn close_all(&mut self, whose: Whose) {
        let is_its = |open: &mut (Request, Whose, Request)| open.1 == whose;
        self.closing.extend(self.open.extract_if(.., is_its).map(|open| open.0));
    }
}
