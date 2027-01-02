//! What is read of one Prometheus while somebody looks: the numbers of each page that is
//! shown, again and again.
//!
//! First it is asked what it holds. Then each page is read in rounds. In a round it may have to
//! be counted how much there is, and found out which are the largest, before the last charts
//! can be asked for; the others are asked at once. An answer is there to be drawn as soon as
//! it came, and what fails leaves the one before.
//!
//! What nobody shows isn't asked for, and what two windows show is asked once. The answers
//! themselves are kept five minutes longer, for whoever comes back.
//!
//! How this is driven: [`wire`](overterm_kube_rows::wire). There is one for each cluster, or
//! rather for each Prometheus: another service is another of these.

mod round;

use std::borrow::Cow;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::Arc;
use std::time::Duration;

use overterm_kube_rows::wire::{Heard, Now, Occasion, Request, Step};

use crate::answer::{Answer, Failed, Failure, Series};
use crate::kept::Kept;
use crate::page::{Plan, Ranking, Subject, Topic};
use crate::profile::{LIFETIME, Outcome, Probe, Profile};
use crate::service::Service;
use crate::sizing;
use crate::span::{Range, Span};
use crate::turns::{Asker, Place, Ticket, Turns};

use round::Round;

/// Who shows something: a window, by whatever number it has, or an agent's question.
pub type Who = u64;

/// Something that is shown, and of when.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Shown {
    pub what: What,
    pub when: When,
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum What {
    Page {
        subject: Subject,
        topics: BTreeSet<Topic>,
        /// The person's own queries for this context, as they are written.
        saved: Vec<String>,
    },
    /// What the cluster uses against what it has.
    Cluster,
    /// The CPU of these namespaces, or of all with none named, and of the largest each.
    Namespaces(Vec<String>),
    /// A row of cells for each node.
    Nodes,
    Volume {
        namespace: String,
        claim: String,
    },
    /// Which part of a volume's places for files is taken.
    Inodes {
        namespace: String,
        claim: String,
    },
    /// What is in the volumes of these namespaces, or of all. Only as it is now.
    Volumes(Vec<String>),
    /// What a namespace's pods ask for. Only as it is now.
    Shares(String),
    /// What a pod's, a workload's or a namespace's containers should ask for, as of a time.
    /// It reads a week, and so only when a person asks.
    Sizing(Subject),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum When {
    /// Until now, and so again and again.
    Last(Range),
    /// One that was picked: it is read once.
    Between { start: i64, end: i64 },
}

/// What was read of something, and how it stands.
#[derive(Clone, Debug, Default)]
pub struct Reading {
    /// The answers, by their query's `id`. A line that was kept from before may begin before
    /// the span.
    pub answers: BTreeMap<Cow<'static, str>, Arc<Vec<Series>>>,
    /// What was asked for them, and what wasn't and why.
    pub plan: Plan,
    pub ranking: Ranking,
    /// Of when it is.
    pub span: Option<Span>,
    /// When it was read last, all or a part of it.
    pub at: Option<Duration>,
    /// Why there is nothing newer.
    pub problem: Option<String>,
    /// What is to be said beside the charts.
    pub notes: Vec<String>,
    /// The queries that Prometheus wouldn't have. Whoever tells us of one needs its text.
    pub refused: BTreeSet<String>,
}

impl Reading {
    /// An answer's series; none while there is no answer.
    pub fn series(&self, id: &str) -> &[Series] {
        self.answers.get(id).map_or(&[], |series| series)
    }
}

/// How many notes are shown beside a page.
const NOTES: usize = 3;
/// How long the answers are kept that nobody looks at.
const KEPT: Duration = Duration::from_secs(300);
/// When a server is asked again what it holds that couldn't say it.
const AGAIN: Duration = Duration::from_secs(60);
/// A ranking stands for so many rounds.
const RANKED: u32 = 10;
/// How often what there is only of now is read again.
const VOLUMES: Duration = Duration::from_secs(60);
const SHARES: Duration = Duration::from_secs(300);

#[derive(Debug)]
pub struct Reads {
    service: Service,
    turns: Turns,
    kept: Kept,
    shown: BTreeMap<Who, (Asker, Vec<Shown>)>,
    reads: Vec<Read>,
    profile: Option<Profile>,
    probe: Option<(Probe, Ticket)>,
    /// When it is asked again what it holds.
    probe_due: Duration,
    /// Why it can't be asked at all.
    unavailable: Option<String>,
    /// Why it couldn't be asked, for now.
    problem: Option<String>,
    /// When the answers go that are kept for nobody.
    kept_until: Option<Duration>,
}

#[derive(Debug)]
struct Read {
    shown: Shown,
    asker: Asker,
    /// Where it stands on the page, from the top.
    order: u32,
    due: Duration,
    round: Option<Round>,
    reading: Reading,
    ranked: Option<Ranks>,
    /// The person's own queries that Prometheus wouldn't have, and why.
    rejected: HashMap<String, String>,
}

/// Which are the largest, and how long that stands.
#[derive(Clone, Debug)]
struct Ranks {
    of: RankedBy,
    ranking: Ranking,
    notes: Vec<String>,
    rounds: u32,
}

/// Ranked otherwise it would be others.
#[derive(Clone, Copy, Debug, PartialEq)]
struct RankedBy {
    when: When,
    by: Option<crate::page::By>,
    source: Option<crate::overview::Source>,
}

impl Shown {
    /// The object it is about, whatever is known of that.
    fn object(&self) -> Option<String> {
        match &self.what {
            What::Page { subject, .. } => Some(subject.to_string()),
            _ => None,
        }
    }

    /// The same object at the same time: what was read for the one stands for the other until
    /// that is read. Somebody found its autoscaler, say.
    fn is_like(&self, other: &Self) -> bool {
        self.when == other.when && self.object().is_some_and(|it| other.object() == Some(it))
    }

    /// Whether it is the cluster's as a whole, or a volume's. The others are of one object.
    fn is_of_cluster(&self) -> bool {
        !matches!(self.what, What::Page { .. } | What::Sizing(_))
    }

    fn span(&self, profile: &Profile, now: Now) -> Span {
        let (scrape, clock) = (profile.scrape(), now.clock.div_euclid(1_000));
        if matches!(self.what, What::Sizing(_)) {
            let end = if let When::Between { end, .. } = self.when { end } else { clock };
            return sizing::span(profile, end);
        }
        let span = match self.when {
            When::Last(range) if self.is_of_cluster() => range.span_of_cluster(clock),
            When::Last(range) => range.span(scrape, clock),
            When::Between { start, end } => Span::picked(start, end, scrape)
                // It is too short for a line: its end, and a point before.
                .unwrap_or(Span { start: end.saturating_sub(60), end, step: 60 }),
        };
        if self.what == What::Nodes { span.in_cells() } else { span }
    }

    /// Whether the span goes on with the time, on the same points. Those of a row of cells
    /// don't: one is of many minutes, and the last is of now.
    fn goes_on(&self) -> bool {
        matches!(self.when, When::Last(_)) && self.what != What::Nodes
    }

    /// When it is read again after a round that went well.
    fn again(&self, scrape: i64) -> Option<Duration> {
        match (&self.what, self.when) {
            (What::Volumes(_), _) => Some(VOLUMES),
            (What::Shares(_), _) => Some(SHARES),
            (What::Sizing(_), _) => None,
            (_, When::Last(range)) if self.is_of_cluster() => {
                Some(Duration::from_secs(range.again_of_cluster() as u64))
            }
            (_, When::Last(range)) => Some(Duration::from_secs(range.again(scrape) as u64)),
            (_, When::Between { .. }) => None,
        }
    }
}

impl Reads {
    pub fn new(service: Service) -> Self {
        Self {
            service,
            turns: Turns::default(),
            kept: Kept::default(),
            shown: BTreeMap::new(),
            reads: Vec::new(),
            profile: None,
            probe: None,
            probe_due: Duration::ZERO,
            unavailable: None,
            problem: None,
            kept_until: None,
        }
    }

    pub fn service(&self) -> &Service {
        &self.service
    }

    /// What it holds, once it said so.
    pub fn profile(&self) -> Option<&Profile> {
        self.profile.as_ref()
    }

    /// What `who` shows from now on, from the top; nothing, once its window is closed or
    /// hidden, or an agent has its answer.
    pub fn show(&mut self, who: Who, asker: Asker, shown: Vec<Shown>, now: Now) {
        if shown.is_empty() {
            self.shown.remove(&who);
        } else {
            self.shown.insert(who, (asker, shown));
        }
        let mut wanted: Vec<(Shown, Asker, u32)> = Vec::new();
        for (asker, shown) in self.shown.values() {
            for (order, shown) in shown.iter().enumerate() {
                let order = order as u32;
                match wanted.iter_mut().find(|(other, ..)| other == shown) {
                    // A person's comes first.
                    Some((_, its, at)) => (*its, *at) = (*its, *at).min((*asker, order)),
                    None => wanted.push((shown.clone(), *asker, order)),
                }
            }
        }
        let mut before = std::mem::take(&mut self.reads);
        for (shown, asker, order) in wanted {
            let read = match before.iter().position(|read| read.shown == shown) {
                Some(at) => Read { asker, order, ..before.swap_remove(at) },
                None => {
                    let like = before.iter().find(|read| read.shown.is_like(&shown));
                    let reading = like.map(|read| read.reading.clone()).unwrap_or_default();
                    let ranked = like.and_then(|read| read.ranked.clone());
                    let rejected = like.map(|read| read.rejected.clone()).unwrap_or_default();
                    let (due, round) = (now.since, None);
                    Read { shown, asker, order, due, round, reading, ranked, rejected }
                }
            };
            self.reads.push(read);
        }
        for round in before.into_iter().filter_map(|read| read.round) {
            round.waiting.iter().for_each(|(ticket, _)| self.turns.give_up(*ticket));
        }
        if self.reads.is_empty() {
            if let Some((_, ticket)) = self.probe.take() {
                self.turns.give_up(ticket);
            }
            self.kept_until.get_or_insert(now.since + KEPT);
        } else {
            self.kept_until = None;
        }
    }

    /// What was read for something that is shown.
    pub fn reading(&self, shown: &Shown) -> Option<&Reading> {
        self.reads.iter().find(|read| read.shown == *shown).map(|read| &read.reading)
    }

    /// Whether something is on its way for it, or will be.
    pub fn is_reading(&self, shown: &Shown) -> bool {
        let read = self.reads.iter().find(|read| read.shown == *shown);
        let is_first = |read: &Read| read.reading.at.is_none() && read.reading.problem.is_none();
        self.why_not().is_none() && read.is_some_and(|it| it.round.is_some() || is_first(it))
    }

    /// Why nothing at all is read here.
    pub fn why_not(&self) -> Option<&str> {
        let stopped = self.turns.stopped().map(|failure| &*failure.why);
        stopped.or(self.unavailable.as_deref()).or(self.problem.as_deref())
    }

    /// Asks again for what would wait.
    pub fn retry(&mut self, on: Occasion, now: Now) {
        self.turns.retry(on);
        let is_press = on == Occasion::Press;
        if is_press {
            self.unavailable = None;
        }
        if self.profile.is_none() && (is_press || self.problem.is_some()) {
            self.probe_due = now.since;
        }
        for read in self.reads.iter_mut().filter(|read| read.round.is_none()) {
            if is_press {
                read.rejected.clear();
                read.ranked = None;
            }
            let is_asked_once = matches!(read.shown.what, What::Sizing(_));
            if is_press || (read.reading.problem.is_some() && !is_asked_once) {
                read.due = now.since;
            }
        }
    }

    fn is_shut(&self) -> bool {
        self.turns.stopped().is_some() || self.unavailable.is_some()
    }

    /// Whether it is to be asked again what it holds.
    fn wants_probe(&self) -> bool {
        !self.reads.is_empty() && self.probe.is_none() && self.turns.stopped().is_none()
    }

    /// When `next` has something to say, if nothing is heard before.
    pub fn wakes(&self) -> Option<Duration> {
        let probe = self.wants_probe().then_some(self.probe_due);
        let can_read = self.profile.is_some() && !self.is_shut();
        let is_due = |read: &&Read| can_read && read.round.is_none() && read.due < Duration::MAX;
        let due = self.reads.iter().filter(is_due).map(|read| read.due).min();
        [probe, due, self.kept_until, self.turns.wakes()].into_iter().flatten().min()
    }

    /// The next thing to do, until there is none.
    pub fn next(&mut self, now: Now) -> Option<Step> {
        if self.kept_until.is_some_and(|until| until <= now.since) {
            self.kept_until = None;
            self.kept.clear();
        }
        if self.wants_probe() && self.probe_due <= now.since {
            self.probe_next(Probe::new());
        }
        loop {
            self.begin(now);
            let step = self.turns.next(now);
            // What was given up is an answer too, and may lead to another question.
            let was_answered = self.answered(now);
            if step.is_some() || !was_answered {
                return step;
            }
        }
    }

    /// Something is heard of a request.
    pub fn heard(&mut self, request: Request, heard: Heard, now: Now) {
        self.turns.heard(request, heard, now);
        self.answered(now);
    }

    fn answered(&mut self, now: Now) -> bool {
        let mut was_answered = false;
        while let Some((ticket, answer)) = self.turns.answered() {
            was_answered = true;
            self.take(ticket, answer.as_deref(), now);
        }
        was_answered
    }

    fn probe_next(&mut self, probe: Probe) {
        let Some(query) = probe.query() else { return };
        let ask = self.service.instant(&query, None);
        self.probe = Some((probe, self.turns.ask(ask, Place::default())));
    }

    fn take(&mut self, ticket: Ticket, answer: Result<&Answer, &Failure>, now: Now) {
        if let Some((mut probe, _)) = self.probe.take_if(|(_, its)| *its == ticket) {
            match probe.heard(answer) {
                None => self.probe_next(probe),
                Some(outcome) => self.probed(outcome, now),
            }
            return;
        }
        let has_it = |read: &Read| read.round.as_ref().is_some_and(|round| round.has(ticket));
        let Some(at) = self.reads.iter().position(has_it) else { return };
        if let Err(failure) = answer
            && matches!(failure.kind, Failed::NotThere | Failed::Unworkable)
        {
            // It may be another one than it was. But not over and over.
            self.probe_due = self.probe_due.min(now.since + AGAIN);
        }
        let Some(profile) = &mut self.profile else { return };
        let mut read = self.reads.swap_remove(at);
        read.take(ticket, answer, profile, &mut self.kept);
        read.go_on(profile, &self.service, &mut self.turns, &mut self.kept, now);
        self.reads.push(read);
    }

    fn probed(&mut self, outcome: Outcome, now: Now) {
        self.probe_due = now.since + AGAIN;
        match outcome {
            Outcome::Profile { profile, problem } => {
                if problem.is_none() {
                    self.probe_due = now.since + Duration::from_secs(LIFETIME as u64);
                }
                // One that said nothing now, and did before, is the same still.
                if problem.is_none() || self.profile.is_none() {
                    self.profile = Some(*profile);
                }
                (self.unavailable, self.problem) = (None, None);
            }
            Outcome::Agent => {
                self.probe_due = now.since + Duration::from_secs(LIFETIME as u64);
                let service = &self.service;
                self.unavailable = Some(format!(
                    "This Prometheus only forwards metrics (agent mode); point this context's \
                     Prometheus at the one that stores them (it answers at {service} now)."
                ));
            }
            // What it held is still known.
            Outcome::Not(_) if self.profile.is_some() => {}
            Outcome::Not(failure) => self.problem = Some(failure.why),
        }
    }

    /// Begins a round for all that is due.
    fn begin(&mut self, now: Now) {
        let Some(profile) = self.profile.as_mut().filter(|_| self.turns.stopped().is_none()) else {
            return;
        };
        if self.unavailable.is_some() {
            return;
        }
        for read in &mut self.reads {
            if read.round.is_none() && read.due <= now.since {
                read.begin(profile, now);
                read.go_on(profile, &self.service, &mut self.turns, &mut self.kept, now);
            }
        }
    }
}

#[cfg(test)]
mod tests;
