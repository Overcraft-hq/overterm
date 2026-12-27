//! Which marked objects are asked for one by one, and when, because their rows
//! can't say how they are.
//!
//! A Deployment that is stuck has all its cells ready while its old pod serves,
//! and what became of a CronJob's last run, or of an Argo Rollout, no cell says
//! at all. A list of whole objects would, and of a big cluster that is hundreds of
//! megabytes. So each is asked for by itself, within the cluster's [`Minute`], and
//! until then what its row says is said to be only that.
//!
//! In this order ([`Turn`]):
//!
//! - **What was changed**: its generation moved since it was read, or it came
//!   while somebody looks. Never what only became ready or not: a row says that as
//!   well as the object does, and a node that is drained moves a thousand rows.
//! - **What may hide something**, of what was never read: not well by its cells, or
//!   changed within the last hour. For these the first lists are waited for, so
//!   that they are the first of all kinds and not of the kind that came first.
//! - **What isn't over**: what goes on, once a minute and then more seldom, and
//!   what failed, every five minutes. Neither moves a generation when it ends.
//! - **The rest** of what was never read, the last changed first. These two take
//!   turns: a cluster where much goes on would never come to it.
//!
//! How it is driven: [`wire`](overterm_kube_rows::wire).

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use overterm_kube_rows::ask::Ask;
use overterm_kube_rows::kind::Kind as Listed;
use overterm_kube_rows::row::{Id, Row};
use overterm_kube_rows::rows::Rows;
use overterm_kube_rows::status::Status;
use overterm_kube_rows::table::Columns;
use overterm_kube_rows::time::duration;
use overterm_kube_rows::wire::{Heard, Now, Occasion, Request, Step};

use crate::app::{AppKey, Member, MemberKey};
use crate::apps::Place;
use crate::health::{Health, Kind, Since, Told};
use crate::minute::{Minute, Place as Held};
use crate::tracking::is_name;
use crate::workload::Workload;

/// How many requests are open at once.
const AT_ONCE: usize = 4;
/// A request that nothing is heard of is given up.
const OVERDUE: Duration = Duration::from_secs(90);
/// What was read this long ago needn't be read again for a page that is opened.
const FRESH: Duration = Duration::from_secs(15);
/// How long the first lists of all kinds are waited for once one is there: one
/// that a server can't give would hold up all the others.
const PATIENCE: Duration = Duration::from_secs(10);
/// What goes on is asked for again after so long, and more seldom the longer it
/// goes on.
const SOON: Duration = Duration::from_secs(60);
const SELDOM: Duration = Duration::from_secs(300);
/// The first wait after a server that was busy, or that there was no way to.
const BUSY: Duration = Duration::from_secs(5);
/// A change this recent may still be stuck behind cells that are all ready, in
/// milliseconds.
const RECENT: i64 = 3_600_000;
/// A longer answer isn't read. No object a server stores is half as long.
const LONGEST: usize = 4 * 1024 * 1024;
/// Cells that say how long ago something was, or how long it took so far. They
/// are others in every list, and nothing has happened.
const AGES: [&str; 3] = ["Age", LAST_RUN, "Duration"];
const LAST_RUN: &str = "Last Schedule";

/// Whose turn it is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Turn {
    Changed,
    MayHide,
    NotOver,
    Rest,
}

/// The marked objects of one cluster, as their rows and they themselves say them.
#[derive(Debug, Default)]
pub struct Reads {
    objects: BTreeMap<MemberKey, Object>,
    /// Each kind that was listed, as the API has it, and its cells.
    lists: HashMap<Kind, (Listed, Arc<Columns>)>,
    /// The kinds whose first list is still to come, and how long that is waited
    /// for.
    awaited: BTreeSet<Kind>,
    patience: Option<Duration>,
    /// Only these apps' objects; `None`: every app's.
    only: Option<BTreeSet<AppKey>>,
    /// What is new since [`news`](Self::news).
    touched: BTreeSet<MemberKey>,
    open: Vec<Open>,
    closing: VecDeque<Request>,
    last: Request,
    is_hidden: bool,
    is_stopped: bool,
    /// Nothing is asked before then, for the server was busy.
    quiet: Duration,
    failures: u32,
    /// The last failure was no answer at all.
    is_cut_off: bool,
    is_rests_turn: bool,
}

#[derive(Debug)]
struct Object {
    row: Row,
    /// `None`: nothing marks it.
    known: Option<Box<Known>>,
}

#[derive(Debug)]
struct Known {
    /// As its row says it.
    member: Member,
    /// The app whose own mark it carries.
    app: Option<AppKey>,
    /// When its row was first read here, or last changed.
    changed: Now,
    /// It came after its kind's first list, or changed before it was ever read.
    is_new: bool,
    read: Option<Read>,
    /// It can't be read, at this generation: not allowed, or no sense in it.
    denied: Option<Option<i64>>,
    /// When it was asked for in vain.
    failed: Option<Duration>,
}

/// What a request for it came back with.
#[derive(Debug)]
struct Read {
    object: Workload,
    /// When it was asked for: what a row says since then is newer.
    at: Now,
    /// Since when it is as it is.
    since: Duration,
}

#[derive(Debug)]
struct Open {
    request: Request,
    object: MemberKey,
    place: Held,
    asked: Now,
}

/// What is to be [merged](crate::apps::Apps::merge) into the apps.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct News {
    pub changed: Vec<Member>,
    pub gone: Vec<MemberKey>,
}

impl Reads {
    /// `awaited`: the kinds that are listed. Those of which none is ever asked for
    /// by itself aren't waited for.
    pub fn new(awaited: impl IntoIterator<Item = Kind>) -> Self {
        Self { awaited: awaited.into_iter().filter(is_ever_read).collect(), ..Self::default() }
    }

    /// `kind`'s rows as they are now, all of them, whether listed or changed.
    pub fn rows(&mut self, kind: &Kind, rows: &Rows, now: Now) {
        let columns = rows.columns();
        let before = self.lists.insert(kind.clone(), (rows.kind().clone(), columns.clone()));
        let is_first = before.is_none();
        let is_laid_out_anew = before.is_some_and(|(_, before)| before != *columns);
        self.listed(kind, now);

        let ages: Vec<_> = AGES.iter().filter_map(|name| columns.find(name)).collect();
        let last_run = columns.find(LAST_RUN);

        let first = MemberKey { kind: kind.clone(), namespace: None, name: String::new() };
        let mut there =
            self.objects.range_mut(first..).take_while(|(key, _)| key.kind == *kind).peekable();
        let (mut came, mut gone) = (Vec::new(), Vec::new());
        let mut rows = rows.iter().map(|listed| listed.row()).peekable();
        loop {
            let order = match (there.peek(), rows.peek()) {
                (None, None) => break,
                (Some(_), None) => Ordering::Less,
                (None, Some(_)) => Ordering::Greater,
                (Some((key, _)), Some(row)) => id(key).cmp(&row.id()),
            };
            match order {
                Ordering::Less => gone.extend(there.next().map(|(key, _)| key.clone())),
                Ordering::Greater => came.extend(rows.next()),
                Ordering::Equal => {
                    let (Some((key, object)), Some(row)) = (there.next(), rows.next()) else {
                        break;
                    };
                    if object.row == *row && !is_laid_out_anew {
                        continue;
                    }
                    let changed = row.changed_from(&object.row);
                    let changed = ages.iter().fold(changed, |changed, at| changed.without(*at));
                    let has_run = || {
                        let ago = duration(row.cell(last_run?).text)?.saturating_mul(1_000);
                        Some(object.known.as_ref()?.is_read_before(now.clock.saturating_sub(ago)))
                    };
                    let is_changed =
                        is_laid_out_anew || !changed.is_nothing() || has_run() == Some(true);
                    object.row = row.clone();
                    if is_changed {
                        let before = object.known.take();
                        let was_marked = before.is_some();
                        object.known = Known::of(kind, row, columns, before, now);
                        if was_marked || object.known.is_some() {
                            self.touched.insert(key.clone());
                        }
                    }
                }
            }
        }
        for key in gone {
            let was_marked = self.objects.remove(&key).is_some_and(|object| object.known.is_some());
            if was_marked {
                self.touched.insert(key);
            }
        }
        for row in came {
            let mut known = Known::of(kind, row, columns, None, now);
            let namespace = row.namespace().map(Into::into);
            let key = MemberKey { kind: kind.clone(), namespace, name: row.name().into() };
            if let Some(known) = &mut known {
                known.is_new = !is_first;
                self.touched.insert(key.clone());
            }
            self.objects.insert(key, Object { row: row.clone(), known });
        }
    }

    /// `kind`'s list came, or won't: it was refused, say.
    pub fn listed(&mut self, kind: &Kind, now: Now) {
        self.awaited.remove(kind);
        self.patience.get_or_insert(now.since + PATIENCE);
    }

    /// Asks only for the objects of these apps, those that no Application says
    /// ([`Marks::unsaid`](crate::beside::Marks::unsaid)); for every app's with
    /// `None`.
    pub fn only(&mut self, apps: Option<BTreeSet<AppKey>>) {
        self.only = apps;
    }

    /// An object that somebody else asked for, the app's own page say, at `at`.
    pub fn read(&mut self, object: Workload, at: Now) {
        let Workload { kind, namespace, name, .. } = &object;
        let key =
            MemberKey { kind: kind.clone(), namespace: namespace.clone(), name: name.clone() };
        self.took(&key, object, at);
    }

    /// An object as it was read just now, for whoever would ask for it again.
    pub fn fresh(&self, key: &MemberKey, now: Now) -> Option<&Workload> {
        let known = self.objects.get(key)?.known.as_deref()?;
        let read = known.read.as_ref().filter(|read| now.since < read.at.since + FRESH)?;
        known.is_still(read).then_some(&read.object)
    }

    /// What is new, once.
    pub fn news(&mut self) -> News {
        let mut news = News::default();
        for key in std::mem::take(&mut self.touched) {
            let known = self.objects.get(&key).and_then(|object| object.known.as_deref());
            match known {
                Some(known) => news.changed.push(known.member()),
                None => news.gone.push(key),
            }
        }
        news
    }

    /// How many of those whose rows don't say it all were read, and of how many.
    /// One that can't be read counts too, for nobody waits for it.
    pub fn progress(&self) -> (usize, usize) {
        let ours = self.objects.iter().filter_map(|(key, object)| {
            let known = object.known.as_deref()?;
            (known.is_unsaid(&key.kind) && self.is_ours(known)).then_some(known)
        });
        ours.fold((0, 0), |(read, all), known| {
            (read + usize::from(known.read.is_some() || known.denied.is_some()), all + 1)
        })
    }

    /// Whether somebody looks at the apps. While nobody does nothing is asked, and
    /// what was read stays: its generation says whether it still holds.
    ///
    /// To be called too before this is let go of. A request that is open has a
    /// place in the cluster's minute, which has to be given back.
    pub fn look(&mut self, is_looked_at: bool, minute: &mut Minute, now: Now) {
        if !is_looked_at {
            for open in self.open.drain(..) {
                minute.answered(open.place, now.since);
                self.closing.push_back(open.request);
            }
        }
        self.is_hidden = !is_looked_at;
    }

    /// Whether nothing is asked before a person has done something, signed in say.
    pub fn is_stopped(&self) -> bool {
        self.is_stopped
    }

    /// Asks again for what would wait. Only a press asks for what stopped, for what
    /// couldn't be read, and before a busy server said to.
    pub fn retry(&mut self, on: Occasion) {
        if on != Occasion::Press && !self.is_cut_off {
            return;
        }
        (self.quiet, self.failures) = (Duration::ZERO, 0);
        for known in self.objects.values_mut().filter_map(|object| object.known.as_mut()) {
            known.failed = None;
            if on == Occasion::Press {
                known.denied = None;
            }
        }
        if on == Occasion::Press {
            self.is_stopped = false;
        }
    }

    /// When `next` has something to say, if nothing is heard before.
    pub fn wakes(&self, minute: &Minute, now: Now) -> Option<Duration> {
        if !self.closing.is_empty() {
            return Some(Duration::ZERO);
        }
        let overdue = self.open.iter().map(|open| open.asked.since + OVERDUE).min();
        if !self.may_ask() {
            return overdue;
        }
        let free = minute.free(now.since).max(self.quiet);
        let due = self.waiting(now).map(|(_, due, key)| due.max(minute.again(key)));
        due.min().map(|due| due.max(free)).into_iter().chain(overdue).min()
    }

    /// The next thing to do, until there is none.
    pub fn next(&mut self, minute: &mut Minute, now: Now) -> Option<Step> {
        let is_overdue = |open: &Open| open.asked.since + OVERDUE <= now.since;
        while let Some(at) = self.open.iter().position(is_overdue) {
            let open = self.open.swap_remove(at);
            minute.answered(open.place, now.since);
            self.closing.push_back(open.request);
            self.failed(&open.object, true, None, now);
        }
        if let Some(request) = self.closing.pop_front() {
            return Some(Step::Close(request));
        }
        let is_quiet = self.quiet > now.since || minute.free(now.since) > now.since;
        if is_quiet || !self.may_ask() {
            return None;
        }
        let is_due = |due: Duration, key| due.max(minute.again(key)) <= now.since;
        let waiting = self.waiting(now).filter(|(_, due, key)| is_due(*due, key));
        let order = |(turn, order): (Turn, i64)| match turn {
            Turn::NotOver if self.is_rests_turn => (Turn::Rest, true, order),
            turn => (turn, false, order),
        };
        let first = waiting.min_by(|a, b| (order(a.0), a.2).cmp(&(order(b.0), b.2)))?;
        let ((turn, _), object) = (first.0, first.2.clone());
        let path = object.path(&self.lists.get(&object.kind)?.0)?;
        let place = minute.take(&object, now.since)?;
        if turn >= Turn::NotOver {
            self.is_rests_turn = turn == Turn::NotOver;
        }
        self.last = self.last.after();
        self.open.push(Open { request: self.last, object, place, asked: now });
        let ask = Ask { path, accept: "application/json" };
        Some(Step::Ask { request: self.last, ask, streams: false })
    }

    /// Something is heard of a request.
    pub fn heard(&mut self, request: Request, heard: Heard, minute: &mut Minute, now: Now) {
        let Some(at) = self.open.iter().position(|open| open.request == request) else { return };
        if matches!(heard, Heard::Began | Heard::Bytes(_)) {
            // No stream was asked for: its end says that it failed.
            return;
        }
        let Open { object: key, place, asked, .. } = self.open.swap_remove(at);
        minute.answered(place, now.since);
        match heard {
            Heard::Stopped(_) => self.is_stopped = true,
            Heard::TooLong(_) => self.denied(&key),
            Heard::Answer { code: 200..300, body, .. } => {
                self.failures = 0;
                let whole = Some(body).filter(|body| body.len() <= LONGEST);
                match whole.and_then(|body| Workload::read(body).ok()?) {
                    Some(object) if key.is_of(&object) => self.took(&key, object, asked),
                    _ => self.denied(&key),
                }
            }
            // Who asks isn't known to it: nobody who asks for another one is.
            Heard::Answer { code: 401, .. } => self.is_stopped = true,
            Heard::Answer { code, retry_after, body } => {
                let status = Status::of_answer(code, retry_after, body);
                if status.is_passing() {
                    self.failed(&key, false, status.retry_after, now);
                } else {
                    self.failures = 0;
                    self.denied(&key);
                }
            }
            _ => self.failed(&key, true, None, now),
        }
    }

    fn may_ask(&self) -> bool {
        !self.is_hidden && !self.is_stopped && self.open.len() < AT_ONCE
    }

    /// Whether it is asked for at all. A name that is none, `..` say, is asked for
    /// of nobody.
    fn is_ours(&self, known: &Known) -> bool {
        let is_one = |app| self.only.as_ref().is_none_or(|only| only.contains(app));
        let key = &known.member.key;
        let is_named = is_name(&key.name) && key.namespace.as_deref().is_none_or(is_name);
        is_named && known.app.as_ref().is_some_and(is_one)
    }

    /// What is to be asked for: its turn, when it is due, and which it is.
    fn waiting(&self, now: Now) -> impl Iterator<Item = ((Turn, i64), Duration, &MemberKey)> {
        let lists = match self.patience {
            _ if self.awaited.is_empty() => Duration::ZERO,
            // There is no object before the first list.
            patience => patience.unwrap_or_default(),
        };
        self.objects.iter().filter_map(move |(key, object)| {
            let known = object.known.as_deref().filter(|known| self.is_ours(known))?;
            if self.open.iter().any(|open| open.object == *key) {
                return None;
            }
            let (turn, due) = known.turn(&key.kind, now)?;
            let due = due.max(known.failed.map_or(Duration::ZERO, |failed| failed + SOON));
            Some(match turn {
                // The one that wasn't asked for the longest.
                Turn::NotOver => ((turn, due.as_millis() as i64), due, key),
                Turn::Changed => ((turn, known.newest_first()), due, key),
                _ => ((turn, known.newest_first()), due.max(lists), key),
            })
        })
    }

    fn known(&mut self, key: &MemberKey) -> Option<&mut Known> {
        self.objects.get_mut(key)?.known.as_deref_mut()
    }

    fn took(&mut self, key: &MemberKey, object: Workload, at: Now) {
        let Some(known) = self.known(key) else { return };
        if known.read.as_ref().is_some_and(|read| read.at.since > at.since) {
            // Two asked for it, and the first to ask was answered last.
            return;
        }
        let mut read = Read { object, at, since: at.since };
        if let Some(before) = &known.read {
            let is_as_before = before.object.generation == read.object.generation
                && before.health() == read.health();
            if is_as_before {
                read.since = before.since;
            }
        }
        known.read = Some(read);
        (known.denied, known.failed) = (None, None);
        self.touched.insert(key.clone());
    }

    /// It can't be read. That holds until it is changed.
    fn denied(&mut self, key: &MemberKey) {
        if let Some(known) = self.known(key) {
            known.denied = Some(known.member.marks.generation);
        }
    }

    /// The server is busy, or there is no way to it: nothing more is asked for a
    /// while, as long as it said, and this one not for longer.
    fn failed(&mut self, key: &MemberKey, is_cut_off: bool, asked: Option<u32>, now: Now) {
        let ours = BUSY.saturating_mul(1 << self.failures.min(4));
        let wait = asked.map_or(ours, |asked| Duration::from_secs(asked.into()).max(ours));
        self.quiet = now.since + wait.min(SOON);
        self.failures += 1;
        self.is_cut_off = is_cut_off;
        if let Some(known) = self.known(key) {
            known.failed = Some(now.since);
        }
    }
}

impl Read {
    fn health(&self) -> Option<Health> {
        self.object.finding.as_ref()?.health
    }
}

impl Known {
    /// What `row` says; `before`: what was known of the object.
    fn of(
        kind: &Kind,
        row: &Row,
        columns: &Columns,
        before: Option<Box<Self>>,
        now: Now,
    ) -> Option<Box<Self>> {
        let mut member = Member::of_row(kind, row, columns)?;
        let place = Place::of(&member.marks);
        if place == Place::Nowhere {
            return None;
        }
        let app = if let Place::App { app, .. } = place { Some(app) } else { None };
        // One that was made anew has the name, and nothing else of the one before.
        let was_there = before.is_some();
        let is_same = |before: &Self| before.member.created == member.created;
        let before = before.map(|before| *before).filter(is_same);
        let since = before.as_ref().and_then(|before| before.member.finding.as_ref()?.since);
        let since = since.unwrap_or(Since { at: now.clock, by: Told::FirstRead });
        member.finding = member.finding.map(|finding| finding.or_since(Some(since)));
        let (is_new, read, denied, failed) = match before {
            None => (was_there, None, None, None),
            Some(before) => {
                let is_changed = before.member.marks.generation != member.marks.generation;
                (before.is_new || is_changed, before.read, before.denied, before.failed)
            }
        };
        Some(Box::new(Self { member, app, changed: now, is_new, read, denied, failed }))
    }

    /// As it is known now: with what it said itself, for as long as that holds.
    fn member(&self) -> Member {
        match &self.read {
            Some(read) if self.is_still(read) => {
                self.member.clone().settled(read.object.clone(), Some(self.changed.clock))
            }
            _ => self.member.clone(),
        }
    }

    fn by_row(&self) -> Option<Health> {
        self.member.finding.as_ref()?.health
    }

    fn is_read_before(&self, clock: i64) -> bool {
        self.read.as_ref().is_some_and(|read| read.at.clock < clock)
    }

    /// Whether its cells leave something out that it says itself.
    fn is_unsaid(&self, kind: &Kind) -> bool {
        match kind {
            // Its cells say all there is, unless one of them says it isn't known.
            Kind::Autoscaler => self.by_row().is_none(),
            kind => is_ever_read(kind),
        }
    }

    /// Whether its row was changed since `read` in what it is to be. A row may be
    /// behind the object that was read, never the other way round.
    fn is_changed_since(&self, read: &Read) -> bool {
        let generations = (self.member.marks.generation, read.object.generation);
        matches!(generations, (Some(row), Some(read)) if row > read)
    }

    /// Whether what was read still says how it is.
    fn is_still(&self, read: &Read) -> bool {
        if self.is_changed_since(read) {
            return false;
        }
        if self.member.key.kind == Kind::Autoscaler {
            return self.by_row().is_none();
        }
        let is_newer = self.changed.since > read.at.since;
        match (self.by_row(), read.health()) {
            // It isn't ready any more, or not yet again: its row says how far. One
            // that failed, or is paused, still is as long as nothing else is asked
            // of it.
            (Some(row), said) if is_newer && row != Health::Healthy => {
                matches!(said, Some(Health::Degraded | Health::Suspended))
            }
            _ => true,
        }
    }

    /// Whether there is a reason to ask for it, and when.
    fn turn(&self, kind: &Kind, now: Now) -> Option<(Turn, Duration)> {
        let is_denied = self.denied.is_some_and(|at| at == self.member.marks.generation);
        if is_denied || !self.is_unsaid(kind) {
            return None;
        }
        let Some(read) = &self.read else {
            let turn = match self.may_hide(kind, now) {
                _ if self.is_new && kind.may_hide() => Turn::Changed,
                true => Turn::MayHide,
                false => Turn::Rest,
            };
            return Some((turn, Duration::ZERO));
        };
        let has_moved = self.changed.since > read.at.since;
        if !kind.may_hide() {
            // Its row moves when there is something new.
            return has_moved.then_some((Turn::NotOver, self.changed.since));
        }
        if self.is_changed_since(read) {
            return Some((Turn::Changed, Duration::ZERO));
        }
        // A Rollout's cells say that something moved, and never what.
        let is_rollout = *kind == Kind::Rollout;
        let goes_on = read.at.since.saturating_sub(read.since).clamp(SOON, SELDOM);
        let wait = match read.health() {
            health if has_moved && (is_rollout || health == Some(Health::Degraded)) => SOON,
            Some(Health::Progressing | Health::Unknown) => goes_on,
            Some(Health::Degraded) => SELDOM,
            Some(Health::Suspended) if is_rollout => SELDOM,
            _ => return None,
        };
        Some((Turn::NotOver, read.at.since + wait))
    }

    /// Whether it may be other than its row makes it look.
    fn may_hide(&self, kind: &Kind, now: Now) -> bool {
        let is_recent = self.last_change().is_some_and(|at| now.clock.saturating_sub(at) < RECENT);
        self.by_row() != Some(Health::Healthy) || kind.may_hide() && is_recent
    }

    fn last_change(&self) -> Option<i64> {
        self.member.marks.argo_changed.or(self.member.created)
    }

    fn newest_first(&self) -> i64 {
        self.last_change().map_or(i64::MAX, i64::saturating_neg)
    }
}

/// Whether an object of `kind` is ever asked for by itself.
fn is_ever_read(kind: &Kind) -> bool {
    kind.may_hide() || matches!(kind, Kind::CronJob | Kind::Autoscaler)
}

fn id(key: &MemberKey) -> Id<'_> {
    Id { namespace: key.namespace.as_deref(), name: &key.name }
}
