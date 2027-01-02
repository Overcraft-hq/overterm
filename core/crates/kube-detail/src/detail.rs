//! One object while somebody looks at it: which requests that takes, and what came of them.
//!
//! It asks for what the tab that shows needs, and for nothing while none does. The object
//! is asked for once and then watched by its name. A Secret is never asked for, not even
//! for its metadata: its values would come with it.

#[cfg(test)]
mod tests;

use std::collections::VecDeque;
use std::sync::Arc;
use std::time::Duration;

use overterm_kube_gitops::object::Key;
use overterm_kube_rows::ask::Ask;
use overterm_kube_rows::discovery::{Discovery, Stands, Verb};
use overterm_kube_rows::kind::escaped;
use overterm_kube_rows::selectors::Selectors;
use overterm_kube_rows::status::Status;
use overterm_kube_rows::wire::{Heard, Now, Request, Step};
use serde_json::Value;

use overterm_kube_gitops::brief::Brief;

use crate::JSON;
use crate::brief;
use crate::changes::{self, Changes};
use crate::events::{self, Event};
use crate::gitops::{self, Deploys, Header};
use crate::health::{self, Finding};
use crate::history::{self, History, Source};
use crate::log::{self, Log, Merged, Wants};
use crate::object::{Object, Place, asked};
use crate::reach::{self, Reach};
use crate::runs::Runs;
use crate::schedule::{self, Next};
use crate::tab::Tab;
use crate::tree::{self, Root, Tree};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum State {
    Loading,
    There,
    /// It was there: what is shown is how it was last.
    Gone,
    Failed(String),
    /// A Secret: it isn't asked for.
    Withheld,
}

/// Its events, as they were read last.
#[derive(Clone, Debug, Default)]
pub struct Events {
    pub all: Vec<Event>,
    /// There are more than were asked for.
    pub is_more: bool,
    /// When, in milliseconds since 1970.
    pub read: Option<i64>,
    pub problem: Option<String>,
    due: Option<Duration>,
}

/// How often what has changed is counted, by what draws it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct News {
    pub object: u32,
    pub events: u32,
    pub tree: u32,
    pub history: u32,
    pub runs: u32,
}

/// The log of a pod, or of many.
#[derive(Debug)]
pub enum Logs {
    None,
    One(Box<Log>),
    Many(Box<Merged>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
enum Job {
    Object,
    Watch,
    Events,
    /// Another one that an object of Argo CD's or Flux's names.
    Peer(Key),
    Tree(tree::Read),
    /// What changed in a namespace.
    Changes(changes::List),
    /// A CronJob's Jobs.
    Runs(tree::Read),
    /// Who may reach a pod.
    Network(reach::List),
    Revisions,
    /// The events about itself, for its history.
    Told,
    Warnings(&'static str),
    Log(log::Job),
}

#[derive(Debug, Default)]
struct TreeRead {
    reads: tree::Reads,
    waits: VecDeque<tree::Read>,
    out: usize,
    is_second: bool,
    tree: Option<Tree>,
    /// What its lists say of the object.
    findings: Vec<Finding>,
}

#[derive(Debug, Default)]
struct HistoryRead {
    reads: history::Reads,
    out: usize,
    history: Option<History>,
}

#[derive(Debug, Default)]
struct ChangesRead {
    reads: changes::Reads,
    waits: VecDeque<changes::List>,
    out: usize,
    /// And when they were read.
    changes: Option<(Changes, i64)>,
}

#[derive(Debug, Default)]
struct NetworkRead {
    reads: reach::Reads,
    /// How many answers are still to come.
    out: usize,
    reach: Option<Result<Reach, String>>,
}

#[derive(Debug, Default)]
struct RunsRead {
    /// It has changed since they were asked for.
    is_old: bool,
    runs: Option<Runs>,
}

pub struct Detail {
    pub place: Place,
    pub news: News,
    discovery: Option<Arc<Discovery>>,
    tab: Tab,
    is_shown: bool,
    /// It isn't followed, for whoever wants it once.
    is_once: bool,
    state: State,
    /// Why it isn't followed now, though it is there.
    problem: Option<String>,
    object: Option<Object>,
    /// What it says of what it deploys, if that is what it does.
    deploys: Option<Deploys>,
    /// When the object is asked for again.
    due: Option<Duration>,
    pause: Duration,
    events: Events,
    /// An agent is to be told of it, and its events with it, whatever shows.
    is_asked_about: bool,
    tree: Option<TreeRead>,
    history: Option<HistoryRead>,
    runs: RunsRead,
    changes: Option<ChangesRead>,
    network: Option<NetworkRead>,
    logs: Logs,
    /// Of a watch's answer, what isn't a whole line yet.
    rest: Vec<u8>,
    out: Vec<(Request, Job)>,
    last: Request,
    wants: VecDeque<(Job, Ask, bool)>,
    closes: Vec<Request>,
}

const EVENTS: Duration = Duration::from_secs(30);
/// Of an object that can't be watched.
const AGAIN: Duration = Duration::from_secs(30);
const PAUSE: Duration = Duration::from_secs(1);
const LONGEST: Duration = Duration::from_secs(30);
/// As many of a tree's lists are asked for at once.
const LISTS: usize = 4;
/// No object is as large in its server.
const LINE: usize = 8 << 20;

impl Detail {
    /// `streams` is how many logs are followed at once where there are many.
    pub fn new(place: Place, discovery: Option<Arc<Discovery>>, streams: usize) -> Self {
        let is_logged = Tab::of(&place).any(|it| it == Tab::Logs);
        let logs = match &place.namespace {
            Some(namespace) if is_logged && place.is_pod() => {
                Logs::One(Box::new(Log::new(namespace, &place.name)))
            }
            Some(namespace) if is_logged => Logs::Many(Box::new(Merged::new(namespace, streams))),
            _ => Logs::None,
        };
        let state = if place.is_secret() { State::Withheld } else { State::Loading };
        Self {
            place,
            news: News::default(),
            discovery,
            tab: Tab::Overview,
            is_shown: false,
            is_once: false,
            state,
            problem: None,
            object: None,
            deploys: None,
            due: None,
            pause: PAUSE,
            events: Events::default(),
            is_asked_about: false,
            tree: None,
            history: None,
            runs: RunsRead { is_old: true, runs: None },
            changes: None,
            network: None,
            logs,
            rest: Vec::new(),
            out: Vec::new(),
            last: Request::default(),
            wants: VecDeque::new(),
            closes: Vec::new(),
        }
    }

    /// The same for somebody who takes what comes of it and goes: it isn't watched.
    pub fn once(self) -> Self {
        Self { is_once: true, ..self }
    }

    pub fn state(&self) -> &State {
        &self.state
    }

    pub fn problem(&self) -> Option<&str> {
        self.problem.as_deref()
    }

    pub fn object(&self) -> Option<&Object> {
        self.object.as_ref()
    }

    pub fn tab(&self) -> Tab {
        self.tab
    }

    pub fn events(&self) -> &Events {
        &self.events
    }

    /// An agent is to be told of it: [`Detail::brief`] has it once it was read.
    pub fn ask(&mut self) {
        self.is_asked_about = true;
    }

    /// What an agent is told, once and after [`Detail::ask`]; `None` while it is still being
    /// read. The error says why there is nothing to ask.
    pub fn brief(&mut self, place: &str, now: i64) -> Option<Result<Brief, String>> {
        if !self.is_asked_about {
            return None;
        }
        let is_read = self.events.read.is_some() || self.events.problem.is_some();
        let brief = match &self.state {
            State::Loading => return None,
            State::There | State::Gone if !is_read => return None,
            State::There | State::Gone => match &self.deploys {
                Some(deploys) => deploys.brief(place, now),
                None => brief::of(self, place, now),
            },
            State::Failed(why) => Err(why.clone()),
            State::Withheld => Err(brief::NEVER.into()),
        };
        self.is_asked_about = false;
        Some(brief)
    }

    /// `None` until all of it was read, or of a kind that has none.
    pub fn tree(&self) -> Option<&Tree> {
        self.tree.as_ref()?.tree.as_ref()
    }

    /// What is wrong with it, the worst first; with what its tree's lists say, once they
    /// were read.
    pub fn findings(&self, now: i64) -> Vec<Finding> {
        let Some(object) = &self.object else { return Vec::new() };
        let related = self.tree.as_ref().map_or(&[][..], |it| &it.findings);
        health::joined(health::of(object.json(), now), related)
    }

    /// What an object of Argo CD's or Flux's says above all else.
    pub fn deploys(&self, now: i64) -> Option<Header> {
        Some(self.deploys.as_ref()?.header(now))
    }

    pub fn has_tree(&self) -> bool {
        Root::of(&self.place).is_some()
    }

    pub fn history(&self) -> Option<&History> {
        self.history.as_ref()?.history.as_ref()
    }

    /// What changed in a namespace, and when that was read.
    pub fn changes(&self) -> Option<&(Changes, i64)> {
        self.changes.as_ref()?.changes.as_ref()
    }

    /// Who may reach it and where it may reach, or why that isn't known.
    pub fn reach(&self) -> Option<Result<&Reach, &str>> {
        Some(self.network.as_ref()?.reach.as_ref()?.as_ref().map_err(|it| &**it))
    }

    /// `None` until they were read.
    pub fn runs(&self) -> Option<&Runs> {
        self.runs.runs.as_ref()
    }

    /// When a CronJob runs next.
    pub fn next_run(&self, now: i64) -> Option<Next> {
        schedule::next(self.object.as_ref()?.json(), now)
    }

    pub fn logs(&mut self) -> &mut Logs {
        &mut self.logs
    }

    /// Which pods are its own, for a list of them. `None` where it has none, or its selector
    /// can't be asked with.
    pub fn pods(&self) -> Option<Selectors> {
        let is_plain = self.place.is("", "services");
        let spec = &self.object.as_ref()?.json()["spec"]["selector"];
        (is_plain || Tab::of(&self.place).any(|it| it == Tab::Logs) && !self.place.is_pod())
            .then(|| asked(spec))?
    }

    /// Which tab shows, and whether anybody sees it.
    pub fn look(&mut self, tab: Tab, is_shown: bool) {
        (self.tab, self.is_shown) = (tab, is_shown);
        if !self.is_followed() {
            self.close(|job| *job == Job::Watch);
        }
        let is_read = is_shown && tab == Tab::Logs;
        match &mut self.logs {
            Logs::None => {}
            Logs::One(log) => log.show(is_read),
            Logs::Many(merged) => merged.show(is_read),
        }
    }

    pub fn discovered(&mut self, discovery: Arc<Discovery>) {
        self.discovery = Some(discovery);
    }

    /// Reads again what shows, and the rest when it does.
    pub fn refresh(&mut self) {
        self.close(|job| !matches!(job, Job::Log(_)));
        if self.state != State::Withheld {
            self.due = Some(Duration::ZERO);
            if self.object.is_none() {
                self.state = State::Loading;
            }
        }
        self.pause = PAUSE;
        self.events.due = None;
        self.tree = None;
        self.deploys.iter_mut().for_each(Deploys::refresh);
        self.history = None;
        self.changes = None;
        self.network = None;
        self.runs = RunsRead { is_old: true, runs: None };
        self.news.runs += 1;
        self.news.tree += 1;
        self.news.history += 1;
    }

    /// While the object itself shows, or what is read off it.
    fn is_followed(&self) -> bool {
        self.is_shown
            && !self.is_once
            && matches!(
                self.tab,
                Tab::Overview | Tab::Runs | Tab::Yaml | Tab::Metrics | Tab::Network
            )
            && matches!(self.state, State::There)
    }

    /// Whether its history says more than who wrote it.
    fn has_revisions(&self) -> bool {
        let source = Source::of(&self.place);
        matches!(source, Some(Source::ReplicaSets | Source::ControllerRevisions))
    }

    /// On the charts is marked what changed: a workload's history, which has its events in
    /// it, and of anything else its events.
    fn reads_events(&self) -> bool {
        self.is_asked_about
            || self.tab == Tab::Events
            || self.tab == Tab::Metrics && !self.has_revisions()
    }

    fn close(&mut self, is_it: impl Fn(&Job) -> bool) {
        self.wants.retain(|(job, ..)| !is_it(job));
        let over = self.out.extract_if(.., |(_, job)| is_it(job));
        self.closes.extend(over.map(|it| it.0));
    }

    fn is_out(&self, job: &Job) -> bool {
        self.out.iter().any(|it| it.1 == *job) || self.wants.iter().any(|it| it.0 == *job)
    }

    /// Whether the server says that these can be watched.
    fn is_watched(&self) -> bool {
        match self.discovery.as_ref().map(|it| it.stands(&self.place.kind)) {
            Some(Stands::Served(it)) => it.verbs.has(Verb::Watch),
            _ => true,
        }
    }

    pub fn next(&mut self, now: Now) -> Option<Step> {
        if let Some(request) = self.closes.pop() {
            return Some(Step::Close(request));
        }
        if !self.is_shown {
            // A log has something to give up.
            self.turn_logs(now);
            return self.closes.pop().map(Step::Close);
        }
        self.want(now);
        if let Some(request) = self.closes.pop() {
            return Some(Step::Close(request));
        }
        let (job, ask, streams) = self.wants.pop_front()?;
        self.last = self.last.after();
        self.out.push((self.last, job));
        Some(Step::Ask { request: self.last, ask, streams })
    }

    /// Puts down what is wanted now and isn't asked for yet.
    fn want(&mut self, now: Now) {
        let is_due = |due: Option<Duration>| due.is_none_or(|due| due <= now.since);
        let is_new = self.object.is_none() && self.state == State::Loading;
        let is_again = self.due.is_some() && is_due(self.due);
        if (is_new && is_due(self.due) || is_again) && !self.is_out(&Job::Object) {
            self.due = None;
            self.close(|job| *job == Job::Watch);
            self.wants.push_back((Job::Object, self.get(), false));
        }
        if self.is_followed() && self.due.is_none() && !self.is_out(&Job::Object) {
            if !self.is_watched() {
                self.due = Some(now.since + AGAIN);
            } else if !self.is_out(&Job::Watch)
                && let Some(ask) = self.watch(now)
            {
                self.rest.clear();
                self.wants.push_back((Job::Watch, ask, true));
            }
        }
        // Of whom the events are its uid tells, which comes with the object.
        let is_known = !is_new;
        if self.reads_events() && is_known && is_due(self.events.due) && !self.is_out(&Job::Events)
        {
            self.events.due = Some(now.since + EVENTS);
            self.wants.push_back((Job::Events, self.about(), false));
        }
        if self.tab == Tab::Overview {
            self.want_peer(now);
            self.want_tree();
        }
        if self.tab == Tab::Runs {
            self.want_runs();
        }
        if self.tab == Tab::History || self.tab == Tab::Metrics && self.has_revisions() {
            self.want_history();
        }
        if self.tab == Tab::History && self.place.is("", "namespaces") {
            self.want_changes(now);
        }
        if self.tab == Tab::Network {
            self.want_network();
        }
        self.turn_logs(now);
    }

    fn get(&self) -> Ask {
        Ask { path: self.place.path(), accept: JSON }
    }

    fn watch(&self, now: Now) -> Option<Ask> {
        let version = escaped(self.object.as_ref()?.version()?);
        let all = self.place.kind.path(self.place.namespace.as_deref());
        let name = escaped(&format!("metadata.name={}", self.place.name));
        // Of many none ends at once with another.
        let seconds = 300 + now.since.subsec_millis() / 10;
        let what = "watch=1&allowWatchBookmarks=true";
        let path = format!(
            "{all}?{what}&timeoutSeconds={seconds}&fieldSelector={name}&resourceVersion={version}"
        );
        Some(Ask { path, accept: JSON })
    }

    fn about(&self) -> Ask {
        let kind = self.object.as_ref().map(Object::kind).filter(|it| !it.is_empty());
        let uid = self.object.as_ref().and_then(Object::uid);
        let Place { title, namespace, name, .. } = &self.place;
        events::about(kind.unwrap_or(title), name, namespace.as_deref(), uid)
    }

    /// One at a time: whom to ask for next is often in the answer.
    fn want_peer(&mut self, now: Now) {
        if self.out.iter().any(|it| matches!(it.1, Job::Peer(_)))
            || self.wants.iter().any(|it| matches!(it.0, Job::Peer(_)))
        {
            return;
        }
        let Some(discovery) = self.discovery.clone() else { return };
        let Some(deploys) = &mut self.deploys else { return };
        while let Some(key) = deploys.wants(now.clock) {
            if let Some(path) = gitops::path(&key, &discovery) {
                self.wants.push_back((Job::Peer(key), Ask { path, accept: JSON }, false));
                return;
            }
            deploys.came(key, None, now.clock, now.since);
        }
    }

    fn want_tree(&mut self) {
        let (Some(root), Some(object)) = (Root::of(&self.place), &self.object) else { return };
        let discovery = self.discovery.as_deref();
        let read = self.tree.get_or_insert_with(|| TreeRead {
            waits: tree::first(root, object.json(), discovery).into(),
            ..TreeRead::default()
        });
        if read.tree.is_some() {
            return;
        }
        if read.waits.is_empty() && read.out == 0 && !read.is_second {
            read.is_second = true;
            read.waits = read.reads.second(root, object.json(), discovery).into();
        }
        if read.waits.is_empty() && read.out == 0 {
            read.tree = Some(tree::build(root, object.json(), &read.reads));
            read.findings = health::related(root, object.json(), &read.reads);
            self.news.tree += 1;
            return;
        }
        while read.out < LISTS
            && let Some(list) = read.waits.pop_front()
        {
            read.out += 1;
            let ask = list.ask();
            self.wants.push_back((Job::Tree(list), ask, false));
        }
    }

    fn want_changes(&mut self, now: Now) {
        let read = self.changes.get_or_insert_with(|| ChangesRead {
            waits: changes::List::FIRST.into(),
            ..ChangesRead::default()
        });
        while read.out < LISTS
            && let Some(list) = read.waits.pop_front()
        {
            read.out += 1;
            self.wants.push_back((Job::Changes(list), list.ask(&self.place.name), false));
        }
        if read.out == 0 && read.changes.is_none() {
            let reads = std::mem::take(&mut read.reads);
            read.changes = Some((reads.changes(&self.place.name), now.clock));
            self.news.history += 1;
        }
    }

    fn want_network(&mut self) {
        let Some(namespace) = self.place.namespace.as_deref() else { return };
        if self.network.is_some() || self.object.is_none() {
            return;
        }
        self.network = Some(NetworkRead { out: reach::List::ALL.len(), ..NetworkRead::default() });
        for list in reach::List::ALL {
            self.wants.push_back((Job::Network(list), list.ask(namespace), false));
        }
    }

    fn reached(&mut self) {
        let (Some(read), Some(object)) = (&mut self.network, &self.object) else { return };
        if read.out == 0 {
            let is_service = self.place.is("", "services");
            read.reach = Some(read.reads.reach(object.json(), is_service));
        }
    }

    /// Anew whenever the object says that one began or ended.
    fn want_runs(&mut self) {
        let is_out = |it: &Job| matches!(it, Job::Runs(_));
        if !self.runs.is_old || self.out.iter().any(|it| is_out(&it.1)) {
            return;
        }
        let Some(object) = &self.object else { return };
        self.runs.is_old = false;
        if self.wants.iter().any(|it| is_out(&it.0)) {
            return;
        }
        let lists = tree::first(Root::CronJob, object.json(), self.discovery.as_deref());
        if let Some(list) = lists.into_iter().find(|it| it.what == tree::What::Jobs) {
            let ask = list.ask();
            self.wants.push_back((Job::Runs(list), ask, false));
        } else {
            let notes = vec!["This cluster serves no Jobs to list.".into()];
            self.runs.runs = Some(Runs { notes, ..Runs::default() });
            self.news.runs += 1;
        }
    }

    fn want_history(&mut self) {
        let (Some(source), Some(object)) = (Source::of(&self.place), &self.object) else { return };
        if self.history.is_some() {
            return;
        }
        let mut read = HistoryRead { out: 1, ..HistoryRead::default() };
        let told = self.about();
        self.wants.push_back((Job::Told, told, false));
        if let Some(ask) = source.ask(object) {
            read.out += 1;
            self.wants.push_back((Job::Revisions, ask, false));
        } else if source != Source::Writers {
            let why = "its selector can't be asked with";
            read.reads.revisions(source, object, Err(why));
        }
        self.history = Some(read);
    }

    fn turn_logs(&mut self, now: Now) {
        loop {
            let wants = match &mut self.logs {
                Logs::None => None,
                Logs::One(log) => log.next(now),
                Logs::Many(merged) => merged.next(now),
            };
            match wants {
                None => return,
                Some(Wants::CloseAll) => self.close(|job| matches!(job, Job::Log(_))),
                Some(Wants::Ask(job, ask, streams)) => {
                    self.wants.push_back((Job::Log(job), ask, streams));
                }
            }
        }
    }

    pub fn wakes(&self) -> Option<Duration> {
        if !self.is_shown {
            return None;
        }
        let object = self.due.filter(|_| !self.is_out(&Job::Object));
        let is_events = self.reads_events() && !self.is_out(&Job::Events);
        let events = self.events.due.filter(|_| is_events);
        let logs = match &self.logs {
            Logs::None => None,
            Logs::One(log) => log.wakes(),
            Logs::Many(merged) => merged.wakes(),
        };
        [object, events, logs].into_iter().flatten().min()
    }

    pub fn heard(&mut self, request: Request, heard: Heard, now: Now) {
        let Some(at) = self.out.iter().position(|it| it.0 == request) else { return };
        let job = self.out[at].1.clone();
        if !matches!(heard, Heard::Began | Heard::Bytes(_)) {
            self.out.remove(at);
        }
        match job {
            Job::Object => self.got(heard, now),
            Job::Watch => self.watched(heard, now),
            Job::Events => self.told(heard, now),
            Job::Tree(list) => {
                let Some(read) = &mut self.tree else { return };
                read.out = read.out.saturating_sub(1);
                match log::answered(heard) {
                    Ok(answer) => read.reads.came(&list, answer),
                    Err(why) => read.reads.failed(&list, &why.message),
                }
            }
            Job::Changes(list) => {
                let Some(read) = &mut self.changes else { return };
                read.out = read.out.saturating_sub(1);
                let answer = log::answered(heard);
                let answer = answer.as_ref().map(|it| *it).map_err(|it| &*it.message);
                read.waits.extend(read.reads.came(list, answer, &self.place.name));
            }
            Job::Network(list) => {
                let Some(read) = &mut self.network else { return };
                read.out = read.out.saturating_sub(1);
                let answer = log::answered(heard);
                let answer = answer.as_ref().map(|it| *it).map_err(|it| &*it.message);
                read.reads.came(list, answer);
                self.reached();
                self.news.object += 1;
            }
            Job::Runs(list) => {
                let Some(object) = &self.object else { return };
                let mut reads = tree::Reads::default();
                match log::answered(heard) {
                    Ok(answer) => reads.came(&list, answer),
                    Err(why) => reads.failed(&list, &why.message),
                }
                self.runs.runs = Some(Runs::read(object.json(), &reads));
                self.news.runs += 1;
            }
            Job::Peer(key) => {
                let Some(deploys) = &mut self.deploys else { return };
                deploys.came(key, log::answered(heard).ok(), now.clock, now.since);
                self.news.object += 1;
            }
            Job::Log(job) => match &mut self.logs {
                Logs::None => {}
                Logs::One(log) => log.heard(&job, heard, now),
                Logs::Many(merged) => merged.heard(&job, heard, now),
            },
            Job::Revisions | Job::Told | Job::Warnings(_) => self.remembered(&job, heard),
        }
    }

    fn got(&mut self, heard: Heard, now: Now) {
        let is_over = matches!(heard, Heard::Stopped(_));
        match log::answered(heard) {
            Ok(answer) => match Object::read(answer) {
                Ok(object) => {
                    self.pause = PAUSE;
                    self.is(object, now);
                }
                Err(why) => self.fails(why.to_string()),
            },
            Err(status) if status.code == 404 && self.object.is_some() => self.goes(),
            Err(status) => {
                let is_passing = status.is_passing() && !is_over && self.object.is_some();
                self.fails(status.message);
                if is_passing {
                    self.later(now);
                }
            }
        }
    }

    fn is(&mut self, object: Object, now: Now) {
        self.problem = None;
        self.state = State::There;
        let is_same = self
            .object
            .as_ref()
            .is_some_and(|it| it.version().is_some() && it.version() == object.version());
        if is_same {
            return;
        }
        if let Logs::One(log) = &mut self.logs {
            log.pod(object.json());
        }
        self.runs.is_old = true;
        let last = self.deploys.take();
        self.deploys = Deploys::of(object.json(), last, now.clock, now.since);
        self.object = Some(object);
        self.reached();
        self.news.object += 1;
    }

    fn goes(&mut self) {
        self.state = State::Gone;
        self.due = None;
        self.news.object += 1;
    }

    /// What there is stays, and why it isn't new is said beside it.
    fn fails(&mut self, why: String) {
        if self.object.is_some() {
            self.problem = Some(why);
        } else {
            self.state = State::Failed(why);
        }
        self.news.object += 1;
    }

    fn later(&mut self, now: Now) {
        self.due = Some(now.since + self.pause);
        self.pause = (self.pause * 2).min(LONGEST);
    }

    fn watched(&mut self, heard: Heard, now: Now) {
        match heard {
            Heard::Began => {}
            Heard::Bytes(bytes) => {
                self.rest.extend_from_slice(bytes);
                while let Some(end) = self.rest.iter().position(|it| *it == b'\n') {
                    let line: Vec<u8> = self.rest.drain(..=end).collect();
                    if !self.changed(&line, now) {
                        self.close(|job| *job == Job::Watch);
                        self.later(now);
                        return;
                    }
                }
                if self.rest.len() > LINE {
                    self.rest.clear();
                    self.close(|job| *job == Job::Watch);
                    self.later(now);
                }
            }
            Heard::Stopped(why) => self.fails(why.into()),
            Heard::Answer { code: 403, .. } => {
                // Who may get it but not watch it has it read now and then.
                self.due = Some(now.since + AGAIN);
            }
            // The object is asked for anew, and tells whether anything is wrong.
            _ => self.later(now),
        }
    }

    /// Whether the watch goes on.
    fn changed(&mut self, line: &[u8], now: Now) -> bool {
        let Ok(mut change) = serde_json::from_slice::<Value>(line) else { return false };
        match change["type"].as_str() {
            Some("BOOKMARK") => true,
            Some("ADDED" | "MODIFIED") => {
                let Ok(object) = Object::of(change["object"].take()) else { return false };
                // Whatever a server makes of a field selector.
                if object.name() == self.place.name {
                    self.pause = PAUSE;
                    self.is(object, now);
                }
                true
            }
            Some("DELETED") => {
                if change["object"]["metadata"]["name"] == *self.place.name {
                    self.goes();
                    self.close(|job| *job == Job::Watch);
                }
                true
            }
            _ => false,
        }
    }

    fn told(&mut self, heard: Heard, now: Now) {
        self.news.events += 1;
        let answer = log::answered(heard).map_err(|it| it.message);
        match answer.and_then(|it| events::read(it).ok_or_else(|| "The answer is no list.".into()))
        {
            Ok((all, is_more)) => {
                (self.events.all, self.events.is_more) = (all, is_more);
                (self.events.read, self.events.problem) = (Some(now.clock), None);
            }
            Err(why) => self.events.problem = Some(why),
        }
    }

    fn remembered(&mut self, job: &Job, heard: Heard) {
        let (Some(read), Some(object)) = (&mut self.history, &self.object) else { return };
        let Some(source) = Source::of(&self.place) else { return };
        read.out = read.out.saturating_sub(1);
        let answer = log::answered(heard);
        let answer = answer.as_ref().map(|it| *it).map_err(|it: &Status| &*it.message);
        match job {
            Job::Revisions => {
                read.reads.revisions(source, object, answer);
                for kind in source.owned() {
                    let ask = events::warnings(kind, object.namespace().unwrap_or(""));
                    read.out += 1;
                    self.wants.push_back((Job::Warnings(kind), ask, false));
                }
            }
            Job::Warnings(kind) => read.reads.warnings(kind, object, answer),
            _ => read.reads.events(answer),
        }
        if read.out == 0 {
            read.history = Some(read.reads.history(source, object));
            self.news.history += 1;
        }
    }
}
