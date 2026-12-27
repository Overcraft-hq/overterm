//! One time through the queries of a page.

use std::borrow::Cow;
use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::Duration;

use overterm_kube_rows::wire::Now;

use super::{AGAIN, NOTES, RANKED, RankedBy, Ranks, Read, Shown, What};
use crate::answer::{Answer, Failed, Failure};
use crate::kept::Kept;
use crate::overview::{self, Overview, Volume};
use crate::page::{Counted, Page, Plan, Query, Ranked, Ranking, Topic, read_ranking};
use crate::profile::Profile;
use crate::query::Resource;
use crate::service::Service;
use crate::sizing::{self, WHOSE};
use crate::span::Span;
use crate::turns::{Place, Ticket, Turns, What as Rank};

#[derive(Debug)]
pub(super) struct Round {
    span: Span,
    pub(super) waiting: Vec<(Ticket, For)>,
    /// The queries that were asked, by their ids.
    asked: BTreeSet<Cow<'static, str>>,
    /// Its namespace couldn't be counted this time.
    is_uncounted: bool,
    count: Count,
    of: RankedBy,
    ranks: Option<Ranks>,
    /// Which the largest were before, until it is known anew.
    before: Option<Ranks>,
    ranking: Asked,
    problem: Option<String>,
    notes: Vec<String>,
    was_answered: bool,
}

#[derive(Clone, Copy, Debug, PartialEq)]
enum Asked {
    Not,
    /// `has_failed`: a part of it.
    Is {
        has_failed: bool,
    },
    Over,
}

#[derive(Debug, PartialEq)]
enum Count {
    Not,
    Asked,
    Is(Option<Counted>),
}

/// What an answer is for.
#[derive(Debug)]
pub(super) enum For {
    Namespace(String),
    Count,
    Largest(Topic),
    /// `asked`: which part of the span, of a line.
    Query {
        query: Query,
        asked: Option<Span>,
    },
}

impl Round {
    pub(super) fn has(&self, ticket: Ticket) -> bool {
        self.waiting.iter().any(|(its, _)| *its == ticket)
    }

    fn failed(&mut self, failure: &Failure) {
        self.problem.get_or_insert_with(|| failure.why.clone());
    }

    /// All of the ranking is over. What failed of it is as it was before, and is asked for
    /// again in the next round.
    fn ranked(&mut self, has_failed: bool) {
        self.ranking = Asked::Over;
        if !has_failed {
            return;
        }
        let before = self.before.take();
        match (&mut self.ranks, before) {
            (Some(ranks), before) => {
                let before = before.into_iter().flat_map(|before| before.ranking.names);
                for (topic, names) in before {
                    ranks.ranking.names.entry(topic).or_insert(names);
                }
                ranks.rounds = RANKED;
            }
            (ranks, before) => *ranks = before,
        }
    }

    fn waits_for(&self, is_it: fn(&For) -> bool) -> bool {
        self.waiting.iter().any(|(_, of)| is_it(of))
    }
}

impl From<Overview> for Plan {
    fn from(overview: Overview) -> Self {
        let topic = |resource| match resource {
            Resource::Cpu => (Topic::Cpu, "cpu"),
            Resource::Memory => (Topic::Memory, "memory"),
        };
        let query = |(resource, text)| {
            let (topic, id) = topic(resource);
            Query { id: id.into(), topic, text, is_instant: false }
        };
        let refused = overview.refused.into_iter();
        let refused = refused.flat_map(|why| [(Topic::Cpu, why.clone()), (Topic::Memory, why)]);
        Self {
            queries: overview.queries.into_iter().map(query).collect(),
            refused: refused.collect(),
            source: overview.source,
            ..Self::default()
        }
    }
}

impl Shown {
    fn page(&self, span: Span) -> Option<Page<'_>> {
        match &self.what {
            What::Page { subject, topics, saved } => Some(Page { subject, topics, span, saved }),
            _ => None,
        }
    }

    fn plan(&self, profile: &Profile, span: Span, ranking: &Ranking) -> Plan {
        let one = |id: &'static str, topic, text, is_instant| Query {
            id: id.into(),
            topic,
            text,
            is_instant,
        };
        let of = |queries| Plan { queries, ..Plan::default() };
        match &self.what {
            What::Page { .. } => {
                let page = self.page(span);
                page.map(|page| page.plan(profile, Some(ranking))).unwrap_or_default()
            }
            What::Cluster => profile.cluster(&span).into(),
            What::Nodes => profile.nodes(&span).into(),
            What::Namespaces(among) => {
                let largest = ranking.names(Topic::Cpu).unwrap_or_default();
                profile.namespaces(&span, among, largest).into()
            }
            What::Volume { namespace, claim } => {
                let volume = Volume { namespace, claim };
                of(vec![
                    one("filled", Topic::Storage, volume.filled(), false),
                    one("fills", Topic::Idle, volume.fills(), true),
                ])
            }
            What::Inodes { namespace, claim } => {
                let volume = Volume { namespace, claim };
                of(vec![one("inodes", Topic::Storage, volume.inodes(), false)])
            }
            What::Volumes(names) => match overview::volumes(names) {
                Ok(text) => of(vec![one("volumes", Topic::Storage, text, true)]),
                Err(why) => {
                    Plan { refused: [(Topic::Storage, why)].into_iter().collect(), ..of(vec![]) }
                }
            },
            What::Sizing(subject) => sizing::plan(subject, profile, span, ranking),
            What::Shares(name) => of(vec![one("shares", Topic::Quota, profile.shares(name), true)]),
        }
    }

    /// How to find the largest, if there is anything to find.
    fn ranked(&self, profile: &Profile, span: Span, counted: Option<Counted>) -> Option<Ranked> {
        match &self.what {
            What::Page { .. } => self.page(span)?.ranking(profile, counted),
            What::Namespaces(among) => {
                let (text, note) = profile.largest_namespaces(&span, among)?;
                let (id, topic) = ("cpu".into(), Topic::Cpu);
                let queries = vec![Query { id, topic, text, is_instant: true }];
                let notes = note.map(|note| format!("The largest are {note}."));
                Some(Ranked { queries, notes: notes.into_iter().collect() })
            }
            What::Sizing(subject) => {
                let (text, note) = sizing::whose(subject, profile, span)?;
                let query = Query { id: WHOSE.into(), topic: Topic::Pods, text, is_instant: true };
                let notes = note.map(str::to_owned).into_iter().collect();
                Some(Ranked { queries: vec![query], notes })
            }
            _ => None,
        }
    }

    fn read_ranking(&self, answer: &Answer) -> Vec<String> {
        match &self.what {
            What::Page { subject, .. } => read_ranking(answer, subject),
            What::Sizing(_) => sizing::pods(&answer.series),
            _ => {
                let names = answer.series.iter().map(|series| series.label("namespace").to_owned());
                names.filter(|name| !name.is_empty()).take(8).collect()
            }
        }
    }
}

impl Read {
    pub(super) fn begin(&mut self, profile: &Profile, now: Now) {
        let span = self.shown.span(profile, now);
        let plan = self.shown.plan(profile, span, &Ranking::default());
        let of = RankedBy { when: self.shown.when, by: plan.by, source: plan.source };
        let mut ranks = self.ranked.take().filter(|ranks| ranks.of == of);
        let before = ranks.take_if(|ranks| ranks.rounds >= RANKED);
        self.reading.refused.clear();
        // Points at other times would stand between the new ones.
        if self.reading.span.is_some_and(|before| before.step != span.step) {
            self.reading.answers.clear();
        }
        self.round = Some(Round {
            span,
            waiting: Vec::new(),
            asked: BTreeSet::new(),
            is_uncounted: false,
            count: Count::Not,
            of,
            ranking: if ranks.is_some() { Asked::Over } else { Asked::Not },
            ranks: ranks.map(|ranks| Ranks { rounds: ranks.rounds + 1, ..ranks }),
            before,
            problem: None,
            notes: Vec::new(),
            was_answered: false,
        });
    }

    /// Asks for whatever can be asked now, and ends the round where nothing is left.
    pub(super) fn go_on(
        &mut self,
        profile: &Profile,
        service: &Service,
        turns: &mut Turns,
        kept: &mut Kept,
        now: Now,
    ) {
        let Some(round) = &mut self.round else { return };
        let span = round.span;
        let (asker, order) = (self.asker, self.order * 100);
        let place = |what, order| Place { asker, what, order };
        let mut uncounted = None;
        let page = self.shown.page(span);
        if let Some(page) = &page
            && let Some((name, count)) = page.count_namespace(profile)
        {
            if !round.is_uncounted {
                if round.waiting.is_empty() {
                    let ask = service.instant(&count, None);
                    let ticket = turns.ask(ask, place(Rank::Seen, order));
                    round.waiting.push((ticket, For::Namespace(name.into())));
                }
                return;
            }
            let mut without = profile.clone();
            without.uncounted.insert(name.into());
            uncounted = Some(without);
        }
        let profile = uncounted.as_ref().unwrap_or(profile);

        if round.ranking == Asked::Not {
            let count = page.as_ref().filter(|_| round.count == Count::Not);
            let count = count.and_then(|page| page.count(profile));
            if let Some(count) = count {
                let ask = service.instant(&count, Some(span.end));
                round.waiting.push((turns.ask(ask, place(Rank::Ranking, order)), For::Count));
                round.count = Count::Asked;
            } else if round.count != Count::Asked {
                let counted = if let Count::Is(counted) = round.count { counted } else { None };
                round.ranking = Asked::Is { has_failed: false };
                let ranked = self.shown.ranked(profile, span, counted).unwrap_or_default();
                round.notes.extend(ranked.notes);
                for query in ranked.queries {
                    let ask = service.instant(&query.text, Some(span.end));
                    let ticket = turns.ask(ask, place(Rank::Ranking, order));
                    round.waiting.push((ticket, For::Largest(query.topic)));
                }
            }
        }
        if let Asked::Is { has_failed } = round.ranking
            && !round.waits_for(|of| matches!(of, For::Largest(_)))
        {
            round.ranked(has_failed);
        }
        let is_ranking = round.ranking != Asked::Over;
        // Its one chart is of the largest.
        if is_ranking && matches!(self.shown.what, What::Namespaces(_)) {
            return;
        }

        // Only once all of them are known, or a chart would be asked for twice.
        let found = round.ranks.as_ref().filter(|_| !is_ranking);
        let found = found.map(|ranks| ranks.ranking.clone()).unwrap_or_default();
        let mut plan = self.shown.plan(profile, span, &found);
        plan.queries.retain(|query| match self.rejected.get(&query.text) {
            Some(why) => {
                self.reading.refused.insert(query.text.clone());
                let at = query.id.strip_prefix("saved-").and_then(|at| at.parse().ok());
                plan.refused_saved.extend(at.map(|at| (at, why.clone())));
                false
            }
            None => true,
        });
        for (at, query) in plan.queries.iter().enumerate() {
            if !round.asked.insert(query.id.clone()) {
                continue;
            }
            let (ask, asked) = if query.is_instant {
                let is_of_now = matches!(self.shown.what, What::Volumes(_) | What::Shares(_));
                (service.instant(&query.text, (!is_of_now).then_some(span.end)), None)
            } else {
                let goes_on = self.shown.goes_on();
                // Who comes back sees what was there.
                if let Some(series) = kept.series(&query.text, span, goes_on) {
                    self.reading.answers.insert(query.id.clone(), series);
                }
                let Some(asked) = kept.ask(&query.text, span, goes_on, profile.scrape()) else {
                    // It was asked for less than a point ago.
                    round.was_answered = true;
                    continue;
                };
                (service.range(&query.text, &asked), Some(asked))
            };
            let what = match query.topic {
                _ if matches!(self.shown.what, What::Sizing(_)) => Rank::Beside,
                Topic::CpuPeaks | Topic::Idle => Rank::Beside,
                _ => Rank::Seen,
            };
            let ticket = turns.ask(ask, place(what, order + at as u32));
            round.waiting.push((ticket, For::Query { query: query.clone(), asked }));
        }
        self.reading.plan = plan;
        if round.waiting.is_empty() {
            self.end(profile.scrape(), now);
        }
    }

    fn end(&mut self, scrape: i64, now: Now) {
        let Some(round) = self.round.take() else { return };
        let reading = &mut self.reading;
        let is_asked = |id: &Cow<str>| reading.plan.queries.iter().any(|query| query.id == *id);
        reading.answers.retain(|id, _| id == WHOSE || is_asked(id));
        reading.span = Some(round.span);
        if round.was_answered || reading.plan.queries.is_empty() {
            reading.at = Some(now.since);
        }
        let ranks = round.ranks.as_ref();
        reading.ranking = ranks.map(|ranks| ranks.ranking.clone()).unwrap_or_default();
        let mut notes: Vec<String> = Vec::new();
        let of_ranking = ranks.map(|ranks| &*ranks.notes).unwrap_or_default();
        for note in reading.plan.notes.iter().chain(of_ranking).chain(&round.notes) {
            if notes.len() < NOTES && !notes.contains(note) {
                notes.push(note.clone());
            }
        }
        reading.notes = notes;
        let again = self.shown.again(scrape);
        let is_asked_once = matches!(self.shown.what, What::Sizing(_));
        self.due = match (&round.problem, again) {
            _ if is_asked_once => Duration::MAX,
            (None, None) => Duration::MAX,
            (_, again) => now.since + again.unwrap_or(AGAIN),
        };
        reading.problem = round.problem;
        self.ranked = round.ranks;
    }

    pub(super) fn take(
        &mut self,
        ticket: Ticket,
        answer: Result<&Answer, &Failure>,
        profile: &mut Profile,
        kept: &mut Kept,
    ) {
        let Some(round) = &mut self.round else { return };
        let Some(at) = round.waiting.iter().position(|(its, _)| *its == ticket) else { return };
        let (_, of) = round.waiting.swap_remove(at);
        match (of, answer) {
            (For::Namespace(name), Ok(answer)) => {
                let count = answer.number().unwrap_or(0.0).max(0.0).round() as usize;
                profile.namespaces.insert(name, count);
            }
            (For::Namespace(_), Err(failure)) => {
                round.is_uncounted = true;
                round.failed(failure);
            }
            (For::Count, answer) => {
                if let Err(failure) = answer {
                    round.failed(failure);
                }
                round.count = Count::Is(answer.ok().map(Counted::read));
            }
            (For::Largest(topic), answer) => match answer {
                Ok(answer) => {
                    let names = self.shown.read_ranking(answer);
                    if matches!(self.shown.what, What::Sizing(_)) {
                        // Whose they are is a part of what is shown.
                        let series = Arc::new(answer.series.clone());
                        self.reading.answers.insert(WHOSE.into(), series);
                    }
                    let ranks = round.ranks.get_or_insert_with(|| Ranks {
                        of: round.of,
                        ranking: Ranking::default(),
                        notes: std::mem::take(&mut round.notes),
                        rounds: 0,
                    });
                    ranks.ranking.names.insert(topic, names);
                }
                Err(failure) => {
                    round.failed(failure);
                    round.ranking = Asked::Is { has_failed: true };
                }
            },
            (For::Query { query, asked }, Ok(answer)) => {
                let series = match asked {
                    None => Some(Arc::new(answer.series.clone())),
                    Some(asked) => {
                        let goes_on = self.shown.goes_on();
                        let series = answer.series.clone();
                        kept.take(&query.text, round.span, goes_on, asked, series)
                    }
                };
                match series {
                    Some(series) => drop(self.reading.answers.insert(query.id, series)),
                    // The rest of it is gone since: all of it is asked for.
                    None => drop(round.asked.remove(&query.id)),
                }
                round.notes.extend(answer.notes.iter().cloned());
                round.was_answered = true;
            }
            (For::Query { query, .. }, Err(failure)) => {
                let is_refused = matches!(failure.kind, Failed::Refused | Failed::Filtered);
                if is_refused {
                    self.reading.refused.insert(query.text.clone());
                }
                let is_its = is_refused || failure.kind == Failed::Unworkable;
                if query.topic == Topic::Saved && is_its {
                    // It is the person's to mend.
                    self.reading.answers.remove(&query.id);
                    self.rejected.insert(query.text, failure.why.clone());
                } else {
                    round.failed(failure);
                }
            }
        }
    }
}
