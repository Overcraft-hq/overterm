//! What the page of one app asks for while it is open: its objects, then what is
//! under them.
//!
//! First each object whose row doesn't say it all, of no more than fifty members;
//! then, by what those say of their pods, their ReplicaSets and pods, and the Jobs
//! of its CronJobs. All of it once, as the page opens, and again when a person asks
//! for it or the members are others. Nothing is followed, nothing is asked for a
//! second time by itself, and what couldn't be read is said
//! ([`notes`](Opened::notes)).
//!
//! An object that comes is handed on, for the section to show the same
//! ([`Reads::read`](crate::reads::Reads::read)). The page doesn't wait for a place
//! in the cluster's [`minute`](crate::minute): a person looks at this one app.
//!
//! How it is driven: [`wire`](overterm_kube_rows::wire).

use std::collections::{HashMap, HashSet, VecDeque};
use std::time::Duration;

use overterm_kube_rows::ask::{Ask, Listing};
use overterm_kube_rows::discovery::Discovery;
use overterm_kube_rows::kind::Kind as Listed;
use overterm_kube_rows::status::Status;
use overterm_kube_rows::wire::{Heard, Now, Request, Step};

use crate::about::About;
use crate::app::{App, AppKey, Member, MemberKey};
use crate::brief::{Brief, Read};
use crate::children::{Child, Found, Left, List, What, lists};
use crate::health::Kind;
use crate::hover::lines;
use crate::lists::{Looked, looked, looked_in};
use crate::message;
use crate::plain::plain;
use crate::workload::Workload;

/// How many objects are read.
const OBJECTS: usize = 50;
/// How many requests are open at once.
const AT_ONCE: usize = 4;
/// A request that nothing is heard of is given up.
const OVERDUE: Duration = Duration::from_secs(90);
/// What was read this long ago is shown when the page is opened again.
const YOUNG: Duration = Duration::from_secs(30);
/// A longer list isn't read. Two hundred pods' rows are a tenth of it.
const LONGEST: usize = 8 * 1024 * 1024;

/// The page of an app.
#[derive(Debug, Default)]
pub struct Opened {
    /// The kinds, as the server has them.
    kinds: HashMap<Kind, Listed>,
    app: Option<AppKey>,
    members: Vec<MemberKey>,
    /// The objects, and once they are all there the lists.
    parts: Vec<Part>,
    has_lists: bool,
    /// How many members are past the first fifty.
    past: usize,
    /// What was shown before it was read again.
    before: Option<Vec<Child>>,
    closing: VecDeque<Request>,
    last: Request,
    is_shown: bool,
    /// Why nothing more can be asked, in words.
    stopped: Option<String>,
    /// When all of it was there.
    read_at: Option<Duration>,
}

#[derive(Debug)]
struct Part {
    what: Asked,
    state: State,
}

#[derive(Debug)]
enum Asked {
    Object(MemberKey),
    List(List),
}

#[derive(Debug)]
enum State {
    Waiting,
    Open(Request, Now),
    Object(Box<Workload>),
    Found(Found),
    Not(Why),
}

/// Why something couldn't be read.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Why {
    /// The server has no such lists, or didn't say that it has.
    Unlisted,
    Refused,
    Gone,
    Said(String),
}

impl Why {
    fn of(status: &Status) -> Self {
        match status.code {
            403 => Self::Refused,
            404 => Self::Gone,
            _ if status.message.is_empty() => {
                Self::Said(format!("the server answered {}", status.code))
            }
            _ => Self::said(&status.message),
        }
    }

    fn said(text: &str) -> Self {
        Self::Said(message::line(&plain(text)))
    }
}

impl Opened {
    pub fn new(discovery: &Discovery) -> Self {
        let of = |(what, resource): (What, _)| looked(discovery, what.kind(), resource);
        let below = [(What::ReplicaSet, "replicasets"), (What::Pod, "pods")];
        let looked = looked_in(discovery).into_iter().chain(below.into_iter().filter_map(of));
        let kinds = looked.filter_map(|Looked { kind, list }| Some((kind, list?))).collect();
        Self { kinds, ..Self::default() }
    }

    /// The page shows `app`, for the first time or as it is now. `fresh`: an object
    /// that was read just now anyway ([`Reads::fresh`](crate::reads::Reads::fresh)).
    pub fn show<'a>(
        &mut self,
        app: &App,
        fresh: impl Fn(&MemberKey) -> Option<&'a Workload>,
        now: Now,
    ) {
        let is_same = self.app.as_ref() == Some(&app.key)
            && self.members.iter().eq(app.members.iter().map(|member| &member.key));
        let is_young = || self.read_at.is_some_and(|at| now.since < at + YOUNG);
        if !(is_same && (self.is_shown || is_young())) {
            self.begin(app, fresh, now);
        }
        self.is_shown = true;
    }

    /// A person wants it read again, whatever was read before.
    pub fn refresh(&mut self, app: &App, now: Now) {
        self.begin(app, |_| None, now);
        self.is_shown = true;
    }

    /// The page is closed, or nobody sees it. What was read stays a while.
    pub fn hide(&mut self) {
        self.close_all();
        self.is_shown = false;
    }

    /// Whether something is still to come.
    pub fn is_reading(&self) -> bool {
        self.is_shown && self.read_at.is_none()
    }

    /// What was found under its workloads; while it is read again, what was found
    /// before.
    pub fn children(&self) -> impl Iterator<Item = &Child> {
        let found = self.parts.iter().filter_map(|part| match &part.state {
            State::Found(found) => Some(&found.children),
            _ => None,
        });
        let found = found.flatten().filter(|_| self.before.is_none());
        self.before.iter().flatten().chain(found)
    }

    /// What an agent is told of it, by what was read for this page. `None` while that is
    /// still being read. What happened to its objects isn't read here, and that is said.
    pub fn brief(&self, about: &About, place: &str, now: i64) -> Option<Result<Brief, String>> {
        if self.is_reading() {
            return None;
        }
        let objects = self.parts.iter().filter_map(|part| match (&part.what, &part.state) {
            (Asked::Object(key), State::Object(object)) => Some((key.clone(), &**object)),
            _ => None,
        });
        let mut pods: HashMap<MemberKey, Vec<&Child>> = HashMap::new();
        for part in &self.parts {
            if let (Asked::List(list), State::Found(found)) = (&part.what, &part.state)
                && list.what == What::Pod
            {
                pods.entry(list.of.clone()).or_default().extend(&found.children);
            }
        }
        let mut notes = self.notes(about.app);
        notes.push("the events of its objects".into());
        let read = Read {
            context: about.context,
            of: None,
            objects: &objects.collect(),
            pods: &pods,
            events: &HashMap::new(),
            notes: &notes,
        };
        Some(Brief::of_app(about, &read, place, now))
    }

    /// What couldn't be read of `app`, or not all of it, a sentence each.
    pub fn notes(&self, app: &App) -> Vec<String> {
        let is_spread = app.is_spread();
        let by_row: HashSet<&MemberKey> = app
            .members
            .iter()
            .filter(|member| member.finding.as_ref().is_some_and(|finding| finding.is_from_row))
            .map(|member| &member.key)
            .collect();
        let mut notes = Vec::new();
        if self.past > 0 {
            notes.push(format!("objects: the first {OBJECTS} read, {} more not", self.past));
        }
        for part in &self.parts {
            let note = match (&part.what, &part.state) {
                (Asked::Object(key), State::Not(why)) => {
                    let why = match why {
                        Why::Unlisted => format!("{} aren't listed here", key.kind.plural()),
                        Why::Refused => "forbidden".into(),
                        Why::Gone => "gone since its row was read".into(),
                        Why::Said(why) => why.clone(),
                    };
                    let row = if by_row.contains(key) { "; from its row" } else { "" };
                    format!("{}: not read — {why}{row}", key.said(is_spread))
                }
                (Asked::List(list), state) => {
                    let what = match state {
                        State::Found(Found { left: Left::Some(more), .. }) => {
                            format!("the first {} read, {more} more not", list.what.most())
                        }
                        State::Found(Found { left: Left::More, .. }) => {
                            format!("the first {} read, more not", list.what.most())
                        }
                        State::Not(Why::Unlisted | Why::Gone) => "not listed here".into(),
                        State::Not(Why::Refused) => "refused".into(),
                        State::Not(Why::Said(why)) => format!("not read — {why}"),
                        _ => continue,
                    };
                    format!("{} of {}: {what}", list.what.called(2), list.of.said(is_spread))
                }
                _ => continue,
            };
            notes.push(lines([note]));
        }
        notes
    }

    fn begin<'a>(
        &mut self,
        app: &App,
        fresh: impl Fn(&MemberKey) -> Option<&'a Workload>,
        now: Now,
    ) {
        self.close_all();
        let is_same = self.app.as_ref() == Some(&app.key);
        self.before = is_same.then(|| self.children().cloned().collect());
        let wanted: Vec<_> = app.members.iter().filter(|member| is_read(member)).collect();
        self.past = wanted.len().saturating_sub(OBJECTS);
        let part = |member: &&Member| {
            let key = &member.key;
            let state = match fresh(key) {
                Some(object) => State::Object(object.clone().into()),
                None if self.path(key).is_none() => State::Not(Why::Unlisted),
                None => State::Waiting,
            };
            Part { what: Asked::Object(key.clone()), state }
        };
        let parts = wanted.iter().take(OBJECTS).map(part).collect();
        self.parts = parts;
        self.app = Some(app.key.clone());
        self.members = app.members.iter().map(|member| member.key.clone()).collect();
        (self.has_lists, self.stopped, self.read_at) = (false, None, None);
        self.go_on(now);
    }

    fn close_all(&mut self) {
        for part in &mut self.parts {
            if let State::Open(request, _) = part.state {
                self.closing.push_back(request);
                part.state = State::Waiting;
            }
        }
    }

    /// Where an object is asked for; `None` for one of a kind that isn't served,
    /// or whose name is none.
    fn path(&self, key: &MemberKey) -> Option<String> {
        key.path(self.kinds.get(&key.kind)?)
    }

    fn object(&self, key: &MemberKey) -> Option<&Workload> {
        self.parts.iter().find_map(|part| match (&part.what, &part.state) {
            (Asked::Object(of), State::Object(object)) if of == key => Some(&**object),
            _ => None,
        })
    }

    /// Comes to the lists once every object is there or won't be, and to the end
    /// once every list is.
    fn go_on(&mut self, now: Now) {
        let is_over = |part: &Part| !matches!(part.state, State::Waiting | State::Open(..));
        if !self.has_lists && self.parts.iter().all(is_over) {
            let part = |list: List| {
                let state = match &self.stopped {
                    Some(why) => State::Not(Why::Said(why.clone())),
                    None if !self.kinds.contains_key(&list.what.kind()) => {
                        State::Not(Why::Unlisted)
                    }
                    None => State::Waiting,
                };
                Part { what: Asked::List(list), state }
            };
            let lists: Vec<Part> =
                lists(&self.members, |key| self.object(key)).into_iter().map(part).collect();
            self.parts.extend(lists);
            self.has_lists = true;
        }
        if self.has_lists && self.read_at.is_none() && self.parts.iter().all(is_over) {
            self.read_at = Some(now.since);
            self.before = None;
        }
    }

    fn listing(&self, list: &List) -> Option<Listing> {
        Some(list.listing(self.kinds.get(&list.what.kind())?.clone()))
    }

    fn waiting(&self) -> Option<usize> {
        let open = self.parts.iter().filter(|part| matches!(part.state, State::Open(..)));
        if !self.is_shown || open.count() >= AT_ONCE {
            return None;
        }
        self.parts.iter().position(|part| matches!(part.state, State::Waiting))
    }

    /// When `next` has something to say, if nothing is heard before.
    pub fn wakes(&self) -> Option<Duration> {
        if !self.closing.is_empty() || self.waiting().is_some() {
            return Some(Duration::ZERO);
        }
        let due = self.parts.iter().filter_map(|part| match part.state {
            State::Open(_, asked) => Some(asked.since + OVERDUE),
            _ => None,
        });
        due.min()
    }

    /// The next thing to do, until there is none.
    pub fn next(&mut self, now: Now) -> Option<Step> {
        for part in &mut self.parts {
            if let State::Open(request, asked) = part.state
                && asked.since + OVERDUE <= now.since
            {
                self.closing.push_back(request);
                part.state = State::Not(Why::Said("no answer".into()));
            }
        }
        self.go_on(now);
        if let Some(request) = self.closing.pop_front() {
            return Some(Step::Close(request));
        }
        let at = self.waiting()?;
        let ask = match &self.parts[at].what {
            Asked::Object(key) => Ask { path: self.path(key)?, accept: "application/json" },
            Asked::List(list) => self.listing(list)?.first(list.what.most()),
        };
        self.last = self.last.after();
        self.parts[at].state = State::Open(self.last, now);
        Some(Step::Ask { request: self.last, ask, streams: false })
    }

    /// Something is heard of a request. What comes back is an object that was read,
    /// and when it was asked for.
    pub fn heard(&mut self, request: Request, heard: Heard, now: Now) -> Option<(Workload, Now)> {
        let is_it = |part: &Part| matches!(part.state, State::Open(open, _) if open == request);
        let at = self.parts.iter().position(is_it)?;
        let State::Open(_, asked) = self.parts[at].state else { return None };
        let state = match heard {
            // No stream was asked for: its end says that it failed.
            Heard::Began | Heard::Bytes(_) => return None,
            Heard::Ended => State::Not(Why::Said("no answer".into())),
            Heard::Broke(why) | Heard::TooLong(why) => State::Not(Why::said(why)),
            // Each request would run their program again.
            Heard::Stopped(why) => {
                self.parts[at].state = State::Waiting;
                self.stop(why, now);
                return None;
            }
            Heard::Answer { code: 401, .. } => {
                self.parts[at].state = State::Waiting;
                self.stop("not signed in", now);
                return None;
            }
            Heard::Answer { code: 200..300, body, .. } => self.read(at, body),
            Heard::Answer { code, retry_after, body } => {
                State::Not(Why::of(&Status::of_answer(code, retry_after, body)))
            }
        };
        let object = match &state {
            State::Object(object) => Some((Workload::clone(object), asked)),
            _ => None,
        };
        self.parts[at].state = state;
        self.go_on(now);
        object
    }

    fn read(&self, at: usize, body: &[u8]) -> State {
        if body.len() > LONGEST {
            return State::Not(Why::Said("its answer is too long".into()));
        }
        let read = match &self.parts[at].what {
            Asked::Object(key) => {
                let object = Workload::read(body).ok().flatten();
                object.filter(|object| key.is_of(object)).map(|it| State::Object(it.into()))
            }
            Asked::List(list) => {
                let listing = self.listing(list);
                listing.and_then(|of| list.read(&of, body).ok()).map(State::Found)
            }
        };
        read.unwrap_or_else(|| State::Not(Why::Said("its answer can't be read".into())))
    }

    /// Nothing else would be answered either, until a person has done something.
    fn stop(&mut self, why: &str, now: Now) {
        self.close_all();
        self.stopped = Some(message::line(&plain(why)));
        for part in &mut self.parts {
            if matches!(part.state, State::Waiting) {
                part.state = State::Not(Why::said(why));
            }
        }
        self.go_on(now);
    }
}

/// Whether it is asked for: its row doesn't say how it is, or not what is under it.
/// An autoscaler's row says all there is, unless one of its cells isn't known.
fn is_read(member: &Member) -> bool {
    let is_said = || member.finding.as_ref().is_some_and(|finding| finding.health.is_some());
    match &member.key.kind {
        Kind::CronJob | Kind::Job => true,
        Kind::Autoscaler => !is_said(),
        kind => kind.may_hide(),
    }
}
