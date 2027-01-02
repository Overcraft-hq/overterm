//! Argo CD's and Flux's objects themselves, for what their rows don't say: why one
//! failed, where it deploys to and from.
//!
//! Each kind's list is read once, a few objects a page, for one alone may be a
//! megabyte. After that their rows, which are followed, tell which became another, and
//! that one is asked for by itself:
//!
//! - Its cells are others, or its `spec` was changed: no cell says of a
//!   Kustomization that somebody suspended it.
//! - Anything about it is another while it isn't well: how far it has come, what
//!   stops it now. Of one that is well that would be a request every few minutes for
//!   nothing: Argo CD writes down when it last looked.
//! - It came. Or its row says otherwise than the object did, or that its `spec` was changed
//!   since: the object may be of a moment that no row told of. That is looked at until both were of the same version
//!   once, for a server may say something in another way in its cells.
//! - It was at work when it was read, and a minute has passed: its cells may be the same
//!   when that is over.
//!
//! None is asked for more often than every fifteen seconds, whatever came of it. Only
//! after one in vain needn't a press wait, or a way that is there again. Those that
//! aren't well are first, and those that were at work last. Where many of a kind changed at
//! once, for they all deploy the same commit, or are at work, their list is read again in
//! place of each of them.
//!
//! A kind that nobody follows, a HelmRepository say, is listed every five minutes. How
//! this is driven: [`wire`](overterm_kube_rows::wire).

use std::collections::{BTreeMap, HashSet, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use overterm_kube_rows::ask::Ask;
use overterm_kube_rows::discovery::{Discovery, Served};
use overterm_kube_rows::follow::Follow;
use overterm_kube_rows::kind::{Kind, escaped};
use overterm_kube_rows::list::List as Listed;
use overterm_kube_rows::row::{Id, Row};
use overterm_kube_rows::rows::{Limits, Rows};
use overterm_kube_rows::scope::{ONE_BY_ONE, Scope};
use overterm_kube_rows::status::Status;
use overterm_kube_rows::table::Columns;
use overterm_kube_rows::wire::{Heard, Now, Occasion, Request, Step};
use serde_json::value::RawValue;

use crate::controllers::home;
use crate::ladder::State;
use crate::object::{Condition, Key, Object, Page, Role};
use crate::section;
use crate::summary::served;
use crate::tracking::is_name;

/// How many objects a page has, and how many bytes are read of a kind, and how many
/// objects: of more, those are read that aren't well by their rows.
const PAGE: usize = 20;
const MOST: usize = 500;
const MOST_BYTES: usize = 64 << 20;
/// How many lists are read at once, and how many objects.
const LISTS_AT_ONCE: usize = 2;
const AT_ONCE: usize = 4;
/// How often a list is read that nobody follows.
const EVERY: Duration = Duration::from_secs(300);
/// The least between two requests for the same object.
const SOON: Duration = Duration::from_secs(15);
/// How long one that was at work is left alone.
const AT_WORK: Duration = Duration::from_secs(60);
/// More than so many of a kind are read as its list, once a minute at the most.
const MANY: usize = 40;
const AGAIN: Duration = Duration::from_secs(60);
/// A request that nothing is heard of is given up.
const OVERDUE: Duration = Duration::from_secs(90);
/// The first wait after a server that was busy, and the longest.
const BUSY: Duration = Duration::from_secs(5);
const LONGEST_WAIT: Duration = Duration::from_secs(60);
/// How often a list is begun again whose next page the server forgot.
const RESTARTS: u32 = 3;

/// The kinds whose rows are followed; the others change seldom.
const FOLLOWED: [Role; 5] = [
    Role::Application,
    Role::Kustomization,
    Role::HelmRelease,
    Role::GitRepository,
    Role::OciRepository,
];

/// The rows to follow of a cluster that serves this, each across the cluster.
/// `seed`: any number.
pub fn follow(discovery: &Discovery, seed: u64) -> Vec<(Role, Follow)> {
    let kinds = served(discovery).filter(|(role, _)| FOLLOWED.contains(role));
    let follow = |(at, (role, served)): (usize, (Role, &Served))| {
        let list = Listed::within(served.kind.clone(), Scope::all(), Limits::default());
        (role, Follow::new(list, seed.wrapping_add(at as u64)).keeping(keep))
    };
    kinds.enumerate().map(follow).collect()
}

/// The same where it was refused across the cluster: in `places`, what
/// [`Objects::places`] says. Watched where `watches` are enough for that.
pub fn instead(refused: &Follow, places: &[String], watches: usize, seed: u64) -> Option<Follow> {
    let list = refused.list();
    let scope = Scope::of(places);
    if !list.is_refused() || !list.scope().is_all() || scope.is_all() {
        return None;
    }
    let is_watched = places.len() <= watches;
    let list = Listed::by(list.kind().clone(), scope, Limits::default(), ONE_BY_ONE);
    let follow = Follow::new(list, seed).keeping(keep);
    Some(if is_watched { follow } else { follow.listed_every(EVERY) })
}

/// What a row keeps of an object's metadata: which one it is, and when somebody last
/// changed what it is to be.
fn keep(metadata: &RawValue) -> Vec<Option<String>> {
    let (version, changed) = Object::version(metadata);
    vec![version, changed.map(|at| at.to_string())]
}

/// Those of one cluster.
#[derive(Debug, Default)]
pub struct Objects {
    lists: Vec<List>,
    known: BTreeMap<Key, Known>,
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
    is_new: bool,
}

/// A kind's list, and how far it is read.
#[derive(Debug)]
struct List {
    role: Role,
    kind: Kind,
    /// Where it is read; across the cluster with `None`, unless that is refused.
    places: Vec<Option<String>>,
    /// Where it is read then.
    instead: Vec<String>,
    is_refused: bool,
    /// Whether its rows came yet, and what they say.
    has_rows: bool,
    columns: Arc<Columns>,
    /// When it is read again.
    due: Option<Duration>,
    /// When it was read last, from its beginning.
    began: Option<Duration>,
    reading: Reading,
    /// What came of it the last time.
    result: Outcome,
}

#[derive(Clone, Debug, Default)]
struct Reading {
    /// The first of the places that isn't read yet.
    place: usize,
    next: Option<String>,
    /// How many objects a page may have, where fewer than usual.
    page: Option<usize>,
    restarts: u32,
    count: usize,
    bytes: usize,
    refused: Vec<String>,
}

#[derive(Debug, Default)]
struct Outcome {
    /// Read to its end, whatever came of it.
    is_there: bool,
    refused: Vec<String>,
    /// How many were read, and of how many, where not all were.
    cut: Option<(usize, Option<i64>)>,
    failed: Option<String>,
}

/// An object by its name.
#[derive(Debug, Default)]
struct Known {
    object: Option<Object>,
    /// When that was asked for: what its row says since is newer.
    asked: Option<Duration>,
    row: Option<Row>,
    /// Whether its row was of the object's own version, then or since.
    is_met: bool,
    /// When its row last became another.
    changed: Duration,
    /// Whether it is well by its row.
    is_well: bool,
    /// It is to be read again.
    is_due: bool,
    /// It can't be read, as it is now.
    is_denied: bool,
    /// When it was asked for in vain, or that was heard: the server was busy, or it won't.
    failed: Option<Duration>,
}

#[derive(Debug)]
struct Open {
    request: Request,
    asked: Duration,
    of: Of,
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Of {
    /// A page of this one of the lists.
    Page(usize),
    Object(Key),
}

impl Objects {
    /// `may`: the namespaces that somebody said may be read, where the cluster as a
    /// whole can't be. Else it is looked where Argo CD and Flux are at home, and in
    /// `scope`.
    pub fn new(discovery: &Discovery, may: &[String], scope: &Scope) -> Self {
        let list = |(role, served): (Role, &Served)| List {
            role,
            kind: served.kind.clone(),
            places: vec![None],
            instead: places(role, may, scope),
            is_refused: false,
            has_rows: false,
            columns: Arc::default(),
            due: Some(Duration::ZERO),
            began: None,
            reading: Reading::default(),
            result: Outcome::default(),
        };
        Self { lists: served(discovery).map(list).collect(), ..Self::default() }
    }

    /// Another scope was picked, or other namespaces may be read: what is refused across
    /// the cluster is read where it may be now.
    pub fn look_in(&mut self, may: &[String], scope: &Scope, now: Now) {
        for at in 0..self.lists.len() {
            let list = &mut self.lists[at];
            let instead = places(list.role, may, scope);
            if list.instead == instead {
                continue;
            }
            list.instead = instead;
            if list.is_refused {
                list.read_instead(now);
                self.give_up(|of| *of == Of::Page(at));
            }
        }
    }

    /// Where `role` is read once it is refused across the cluster.
    pub fn places(&self, role: Role) -> &[String] {
        self.lists.iter().find(|list| list.role == role).map_or(&[], |list| &list.instead)
    }

    /// All that were read, for [`judged`](crate::summary::judged).
    pub fn iter(&self) -> impl Iterator<Item = &Object> {
        self.known.values().filter_map(|known| known.object.as_ref())
    }

    /// Those that can't be read one by one.
    pub fn refused(&self) -> HashSet<Key> {
        let refused = self.known.iter().filter(|(_, known)| known.is_denied);
        refused.map(|(key, _)| key.clone()).collect()
    }

    /// Whether anything is another since this was last asked.
    pub fn news(&mut self) -> bool {
        std::mem::take(&mut self.is_new)
    }

    /// Whether a list is read for the first time.
    pub fn is_reading(&self) -> bool {
        self.lists.iter().any(|list| !list.result.is_there)
    }

    /// What isn't in the lists, and why; a line for each.
    pub fn notes(&self) -> Vec<String> {
        self.lists.iter().flat_map(List::said).collect()
    }

    /// The rows of `role` as they are now, listed where the objects are: across the
    /// cluster, or in the [same places](Self::places).
    pub fn rows(&mut self, role: Role, rows: &Rows, now: Now) {
        let columns = rows.columns();
        let is_age = |at: &usize| {
            let column = &columns[*at];
            column.kind == "date" || column.name.eq_ignore_ascii_case("Age")
        };
        let ages: Vec<_> = (0..columns.len()).filter(is_age).collect();
        let Some(list) = self.lists.iter_mut().find(|list| list.role == role) else { return };
        // What is in the first rows comes with the list, unless that was read before.
        let is_missed = std::mem::replace(&mut list.has_rows, true) || list.is_whole();
        list.columns = columns.clone();

        if !rows.is_cut() {
            let is_there = |key: &Key| {
                let id = Id { namespace: key.namespace.as_deref(), name: &key.name };
                key.role != role || rows.get(id).is_some()
            };
            let before = self.known.len();
            self.known.retain(|key, _| is_there(key));
            self.is_new |= self.known.len() < before;
        }
        for listed in rows.iter() {
            let (id, row) = (listed.id(), listed.row());
            let known = self.known.entry(Key::new(role, id.namespace, id.name)).or_default();
            if known.row.as_ref() == Some(row) {
                continue;
            }
            known.is_well = section::state_by_cells(role, listed) == State::Ready;
            let before = known.row.replace(row.clone());
            let is_same = known.is_same();
            known.is_met |= is_same;
            let says_more = match &before {
                None => known.object.is_none() && is_missed,
                Some(before) => {
                    let changed = row.changed_from(before);
                    let cells = ages.iter().fold(changed, |changed, at| changed.without(*at));
                    let spec = |row: &Row| row.kept().nth(1).flatten().map(str::to_owned);
                    !known.is_well
                        || (0..columns.len()).any(|at| cells.has(at))
                        || spec(row) != spec(before)
                }
            };
            let is_another = !is_same && (says_more || known.is_other(columns));
            known.changed = now.since;
            known.is_due = !is_same && known.is_due || is_another;
            known.is_denied &= !is_another;
            self.is_new = true;
        }
    }

    /// An object that somebody else asked for, its own page say, at `at`.
    pub fn read(&mut self, object: Object, at: Now) {
        self.took(object, at.since);
    }

    /// Whether somebody looks at them. While nobody does nothing is asked, and what
    /// was read stays: the rows say what has changed since.
    pub fn look(&mut self, is_looked_at: bool) {
        self.is_hidden = !is_looked_at;
        if self.is_hidden {
            self.closing.extend(self.open.drain(..).map(|open| open.request));
        }
    }

    /// Whether nothing is asked before a person has done something, signed in say.
    pub fn is_stopped(&self) -> bool {
        self.is_stopped
    }

    /// Asks again for what would wait. A press reads all of it again.
    pub fn retry(&mut self, on: Occasion, now: Now) {
        if on != Occasion::Press && !self.is_cut_off {
            return;
        }
        (self.quiet, self.failures) = (Duration::ZERO, 0);
        let cut = self.lists.iter().filter(|list| list.result.cut.is_some());
        let cut: HashSet<_> = cut.map(|list| list.role).collect();
        for (key, known) in &mut self.known {
            known.failed = None;
            if on == Occasion::Press {
                known.is_denied = false;
                // Its list may end before it.
                known.is_due |= cut.contains(&key.role) && !known.is_well;
            }
        }
        if on == Occasion::Press {
            self.is_stopped = false;
            for list in &mut self.lists {
                list.due = Some(now.since);
                (list.places, list.is_refused) = (vec![None], false);
            }
            self.give_up(|of| matches!(of, Of::Page(_)));
            self.lists.iter_mut().for_each(|list| list.reading = Reading::default());
        }
    }

    /// When `next` has something to say, if nothing is heard before.
    pub fn wakes(&self) -> Option<Duration> {
        if !self.closing.is_empty() {
            return Some(Duration::ZERO);
        }
        let overdue = self.open.iter().map(|open| open.asked + OVERDUE).min();
        let page = self.may_ask(true).then(|| self.pages().map(|(_, due)| due).min()).flatten();
        let object =
            self.may_ask(false).then(|| self.waiting().map(|(due, ..)| due).min()).flatten();
        let due = page.into_iter().chain(object).min().map(|due| due.max(self.quiet));
        due.into_iter().chain(overdue).min()
    }

    /// The next thing to do, until there is none.
    pub fn next(&mut self, now: Now) -> Option<Step> {
        while let Some(at) = self.open.iter().position(|open| open.asked + OVERDUE <= now.since) {
            let open = self.open.swap_remove(at);
            self.closing.push_back(open.request);
            self.failed(&open.of, true, None, now);
        }
        if let Some(request) = self.closing.pop_front() {
            return Some(Step::Close(request));
        }
        if self.quiet > now.since {
            return None;
        }
        let is_due = |(at, due): (usize, Duration)| (due <= now.since).then_some(at);
        let page = self.may_ask(true).then(|| self.pages().find_map(is_due)).flatten();
        if let Some(at) = page {
            let list = &mut self.lists[at];
            if list.is_at_its_beginning() {
                list.began = Some(now.since);
            }
            list.due = Some(now.since);
            let ask = list.ask();
            return Some(self.ask(ask, Of::Page(at), now));
        }
        if !self.may_ask(false) {
            return None;
        }
        let waiting = self.waiting().filter(|(due, ..)| *due <= now.since);
        let first = waiting.min_by(|a, b| (a.1, a.0, a.2).cmp(&(b.1, b.0, b.2)))?;
        let key = first.2.clone();
        let list = self.lists.iter().find(|list| list.role == key.role)?;
        let path = list.kind.path(key.namespace.as_deref()) + "/" + &escaped(&key.name);
        let ask = Ask { path, accept: "application/json" };
        Some(self.ask(ask, Of::Object(key), now))
    }

    /// Something is heard of a request.
    pub fn heard(&mut self, request: Request, heard: Heard, now: Now) {
        let Some(at) = self.open.iter().position(|open| open.request == request) else { return };
        if matches!(heard, Heard::Began | Heard::Bytes(_)) {
            // No stream was asked for: its end says that it failed.
            return;
        }
        let Open { of, asked, .. } = self.open.swap_remove(at);
        match (heard, &of) {
            (Heard::Stopped(_), _) | (Heard::Answer { code: 401, .. }, _) => {
                self.is_stopped = true;
            }
            (Heard::TooLong(_), Of::Page(at)) => self.lists[*at].fewer(now),
            (Heard::TooLong(_), Of::Object(key)) => self.denied(key, asked),
            (Heard::Answer { code: 200..300, body, .. }, of) => {
                (self.failures, self.is_cut_off) = (0, false);
                match of {
                    Of::Page(at) => self.page(*at, body, asked, now),
                    Of::Object(key) => match Object::read(body, now.clock) {
                        Ok(Some(object)) if object.key == *key => self.took(object, asked),
                        _ => self.denied(key, asked),
                    },
                }
            }
            (Heard::Answer { code, retry_after, body }, of) => {
                let status = Status::of_answer(code, retry_after, body);
                if status.is_passing() {
                    self.failed(of, false, status.retry_after, now);
                    return;
                }
                self.failures = 0;
                match of {
                    Of::Page(at) => {
                        self.lists[*at].refused(&status, now);
                        self.is_new = true;
                    }
                    Of::Object(key) => self.denied(key, asked),
                }
            }
            (_, of) => self.failed(of, true, None, now),
        }
    }

    fn ask(&mut self, ask: Ask, of: Of, now: Now) -> Step {
        self.last = self.last.after();
        self.open.push(Open { request: self.last, asked: now.since, of });
        Step::Ask { request: self.last, ask, streams: false }
    }

    fn may_ask(&self, is_page: bool) -> bool {
        let open = self.open.iter().filter(|open| matches!(open.of, Of::Page(_)) == is_page);
        let most = if is_page { LISTS_AT_ONCE } else { AT_ONCE };
        !self.is_hidden && !self.is_stopped && open.count() < most
    }

    fn give_up(&mut self, which: impl Fn(&Of) -> bool) {
        let (closed, open): (Vec<_>, Vec<_>) =
            std::mem::take(&mut self.open).into_iter().partition(|open| which(&open.of));
        self.open = open;
        self.closing.extend(closed.into_iter().map(|open| open.request));
    }

    /// The lists to be read a page of, and when: as they are, or because too many of
    /// their objects are to be read again.
    fn pages(&self) -> impl Iterator<Item = (usize, Duration)> {
        self.lists.iter().enumerate().filter_map(|(at, list)| {
            let is_open = self.open.iter().any(|open| open.of == Of::Page(at));
            let due = list.due.or_else(|| {
                let is_many = self.are_many(list);
                is_many.then(|| list.began.map_or(Duration::ZERO, |began| began + AGAIN))
            });
            due.filter(|_| !is_open).map(|due| (at, due))
        })
    }

    fn are_many(&self, list: &List) -> bool {
        let is_its = |(key, known): &(&Key, &Known)| {
            key.role == list.role
                && known.object.as_ref().is_some_and(|it| known.is_due || is_at_work(it))
        };
        list.result.cut.is_none() && self.known.iter().filter(is_its).nth(MANY).is_some()
    }

    /// The objects to be read: when, in which turn, the lowest first, and which.
    fn waiting(&self) -> impl Iterator<Item = (Duration, u8, &Key)> {
        // While a list is read its objects may be in the next page.
        let is_open = |at: usize| self.open.iter().any(|open| open.of == Of::Page(at));
        let is_read = |(at, list): &(usize, &List)| {
            list.result.is_there && list.is_at_its_beginning() && !is_open(*at)
        };
        let lists = self.lists.iter().enumerate();
        let roles: HashSet<Role> = lists.filter(is_read).map(|(_, list)| list.role).collect();
        self.known.iter().filter_map(move |(key, known)| {
            let is_named = is_name(&key.name) && key.namespace.as_deref().is_none_or(is_name);
            let is_open = || self.open.iter().any(|open| open.of == Of::Object(key.clone()));
            // One that the list was too long for is read where it isn't well.
            let is_wanted =
                known.is_due || known.object.is_none() && known.row.is_some() && !known.is_well;
            let is_at_work = known.object.as_ref().is_some_and(is_at_work);
            let is_asked =
                roles.contains(&key.role) && (is_wanted || is_at_work) && !known.is_denied;
            if !is_asked || !is_named || is_open() {
                return None;
            }
            let after = known.asked.into_iter().chain(known.failed).max();
            let (pause, turn) = match is_wanted {
                true => (SOON, u8::from(known.is_well)),
                false => (AT_WORK, 2),
            };
            Some((after.map_or(Duration::ZERO, |at| at + pause), turn, key))
        })
    }

    fn page(&mut self, at: usize, body: &[u8], asked: Duration, now: Now) {
        let list = &mut self.lists[at];
        match Page::read(body, &list.kind, now.clock) {
            Ok(page) => {
                let role = list.role;
                let is_over = list.took(&page, body.len(), now);
                let (began, is_whole) = (list.began, list.is_whole());
                for object in page.objects {
                    if object.key.role == role {
                        self.took(object, asked);
                    }
                }
                if is_over && is_whole {
                    // What isn't in it any more is gone, unless its row is there: that
                    // came since.
                    self.known.retain(|key, known| {
                        key.role != role || known.row.is_some() || known.asked >= began
                    });
                    let its = self.known.iter_mut().filter(|(key, _)| key.role == role);
                    its.for_each(|(_, known)| known.is_due |= known.object.is_none());
                }
            }
            Err(malformed) => list.over(Some(malformed.to_string()), now),
        }
        self.is_new = true;
    }

    fn took(&mut self, object: Object, asked: Duration) {
        let known = self.known.entry(object.key.clone()).or_default();
        if known.asked.is_some_and(|before| before > asked) {
            // Two asked for it, and the first to ask was answered last.
            return;
        }
        let list = self.lists.iter().find(|list| list.role == object.key.role);
        known.object = Some(object);
        known.asked = Some(asked);
        known.is_met = known.is_same();
        // A change that came while it was asked for may not be in it.
        known.is_due = known.changed > asked
            && !known.is_met
            && (known.is_due || list.is_some_and(|list| known.is_other(&list.columns)));
        (known.is_denied, known.failed) = (false, None);
        self.is_new = true;
    }

    /// It can't be read. That holds until its row is another, which may be at once.
    fn denied(&mut self, key: &Key, asked: Duration) {
        if let Some(known) = self.known.get_mut(key) {
            (known.is_denied, known.is_due, known.failed) = (true, false, Some(asked));
            self.is_new = true;
        }
    }

    /// The server is busy, or there is no way to it: nothing more is asked for a
    /// while, as long as it said, and this one not for longer.
    fn failed(&mut self, of: &Of, is_cut_off: bool, asked: Option<u32>, now: Now) {
        let ours = BUSY.saturating_mul(1 << self.failures.min(4));
        let wait = asked.map_or(ours, |asked| Duration::from_secs(asked.into()).max(ours));
        self.quiet = now.since + wait.min(LONGEST_WAIT);
        self.failures += 1;
        self.is_cut_off = is_cut_off;
        if let Of::Object(key) = of
            && let Some(known) = self.known.get_mut(key)
        {
            known.failed = Some(now.since);
        }
    }
}

impl Known {
    /// Whether the object is of the version that its row is of.
    fn is_same(&self) -> bool {
        let row = self.row.as_ref().and_then(|row| row.kept().next().flatten());
        let object = self.object.as_ref().and_then(|object| object.resource_version.as_deref());
        row.is_some() && row == object
    }

    /// Whether its row says otherwise than the object, and not only in another way.
    fn is_other(&self, columns: &Columns) -> bool {
        let both = self.object.as_ref().zip(self.row.as_ref());
        !self.is_met && both.is_some_and(|(object, row)| is_other(object, row, columns))
    }
}

/// Whether Argo CD or Flux was doing something with it as it was read.
fn is_at_work(object: &Object) -> bool {
    let operation = object.application().and_then(|app| app.operation.as_ref());
    operation.is_some_and(|it| matches!(&*it.phase, "Running" | "Terminating"))
        || object.condition("Reconciling").is_some_and(Condition::is_true)
}

/// Whether `row` says otherwise than `object`.
fn is_other(object: &Object, row: &Row, columns: &Columns) -> bool {
    // No cell says that somebody suspended it. Any other newer version of it is no news.
    let changed = row.kept().nth(1).flatten().and_then(|at| at.parse::<i64>().ok());
    if changed.zip(object.spec_changed).is_some_and(|(row, object)| row > object) {
        return true;
    }
    let is_other = |name: &str, said: Option<&str>| {
        let cell = columns.find(name).map(|at| row.cell(at).text).unwrap_or_default();
        !cell.is_empty() && Some(cell) != said
    };
    match object.application() {
        Some(app) => {
            is_other("Sync Status", app.sync.as_deref())
                || is_other("Health Status", app.health.as_deref())
                || is_other("Revision", object.revisions.wanted.first().map(|first| &**first))
        }
        None => is_other("Ready", object.condition("Ready").map(|ready| &*ready.status)),
    }
}

/// Where a kind that is refused across the cluster is read.
fn places(role: Role, may: &[String], scope: &Scope) -> Vec<String> {
    let home = home(role.tool());
    let picked = scope.names().filter(|name| *name != home);
    let mut places: Vec<String> = match may {
        [] => std::iter::once(home).chain(picked).map(Into::into).collect(),
        may => may.to_vec(),
    };
    places.truncate(ONE_BY_ONE);
    places
}

impl List {
    /// Whether all there is was in it the last time.
    fn is_whole(&self) -> bool {
        let Outcome { is_there, cut, failed, .. } = &self.result;
        *is_there && cut.is_none() && failed.is_none()
    }

    fn is_at_its_beginning(&self) -> bool {
        self.reading.place == 0 && self.reading.next.is_none() && self.reading.count == 0
    }

    fn ask(&self) -> Ask {
        let place = self.places.get(self.reading.place).and_then(|place| place.as_deref());
        let left = MOST.saturating_sub(self.reading.count).max(1);
        let page = self.reading.page.unwrap_or(PAGE).min(left);
        let mut path = format!("{}?limit={page}", self.kind.path(place));
        if let Some(next) = &self.reading.next {
            path = path + "&continue=" + &escaped(next);
        }
        Ask { path, accept: "application/json" }
    }

    /// A page came. Whether it was the last.
    fn took(&mut self, page: &Page, bytes: usize, now: Now) -> bool {
        let reading = &mut self.reading;
        reading.count += page.objects.len();
        reading.bytes += bytes;
        reading.next = page.next.clone().filter(|next| !next.is_empty());
        let is_more = reading.next.is_some() || reading.place + 1 < self.places.len();
        if is_more && (reading.count >= MOST || reading.bytes >= MOST_BYTES) {
            let all = page.remaining.filter(|_| self.places.len() == 1);
            let all = all.map(|more| more.saturating_add(reading.count as i64));
            let cut = Some((reading.count, all));
            self.over(None, now);
            self.result.cut = cut;
            return true;
        }
        if reading.next.is_none() {
            return self.next_place(now);
        }
        // The server says how many there are before it says that there is no more.
        self.due = Some(now.since);
        false
    }

    fn next_place(&mut self, now: Now) -> bool {
        self.reading.place += 1;
        (self.reading.next, self.reading.restarts) = (None, 0);
        self.due = Some(now.since);
        let is_over = self.reading.place >= self.places.len();
        if is_over {
            self.over(None, now);
        }
        is_over
    }

    /// Its answer was longer than is taken.
    fn fewer(&mut self, now: Now) {
        let page = self.reading.page.unwrap_or(PAGE);
        if page > 1 {
            self.reading.page = Some(page / 2);
            return;
        }
        let cut = Some((self.reading.count, None));
        self.over(None, now);
        self.result.cut = cut;
    }

    /// The server won't, for a reason that stays.
    fn refused(&mut self, status: &Status, now: Now) {
        let is_begun = self.reading.next.is_some();
        if status.is_gone() && is_begun && self.reading.restarts < RESTARTS {
            // It forgot where the next page begins, after some minutes.
            self.reading = Reading { restarts: self.reading.restarts + 1, ..Reading::default() };
            return;
        }
        let place = self.places.get(self.reading.place).cloned().flatten();
        match (status.code, place) {
            (403, None) if !self.instead.is_empty() => {
                self.is_refused = true;
                self.read_instead(now);
            }
            (403, Some(place)) => {
                self.reading.refused.push(place);
                self.next_place(now);
            }
            (404, _) => self.over(None, now),
            _ => self.over(Some(status.to_string()), now),
        }
    }

    fn read_instead(&mut self, now: Now) {
        self.places = self.instead.iter().cloned().map(Some).collect();
        self.reading = Reading::default();
        self.due = Some(now.since);
    }

    fn over(&mut self, failed: Option<String>, now: Now) {
        let reading = std::mem::take(&mut self.reading);
        let refused = reading.refused;
        // What couldn't be read may be by then.
        let is_read = failed.is_none() && refused.is_empty();
        let is_followed = FOLLOWED.contains(&self.role);
        self.due = (!is_read || !is_followed).then(|| now.since + EVERY);
        self.result = Outcome { is_there: true, refused, cut: None, failed };
    }

    fn said(&self) -> Vec<String> {
        let kind = self.role.kind();
        let kinds = match kind.strip_suffix('y') {
            Some(stem) => format!("{stem}ies"),
            None => format!("{kind}s"),
        };
        let mut said = Vec::new();
        let Outcome { refused, cut, failed, .. } = &self.result;
        if self.is_refused {
            let read = self.places.iter().flatten().filter(|place| !refused.contains(place));
            let read: Vec<_> = read.map(|place| &**place).collect();
            let read = if read.is_empty() { "nowhere".into() } else { read.join(", ") };
            said.push(format!("{kinds} refused across the cluster; read in {read}"));
        }
        if let Some((read, all)) = cut {
            let of = all.map_or("more".into(), |all| all.to_string());
            said.push(format!("{kinds}: {read} of {of} read; the others say what their rows do"));
        }
        if let Some(failed) = failed {
            said.push(format!("{kinds} not read: {failed}"));
        }
        said
    }
}
