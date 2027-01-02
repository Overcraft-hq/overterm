//! One server for one checkout: what it knows, what it is to be told, and what
//! it was asked. [`run`](crate::run) is the program that goes with it, which
//! comes and goes; this stays.
//!
//! Everything a caller does here is done at once: it changes the state and
//! leaves the rest to the threads of the run. No callback is called and no
//! answer given while the state is locked.

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::fmt;
use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use overterm_text::{Rope, Splice};
use serde_json::{Value, json};

use crate::abilities::Abilities;
use crate::answer::Fault;
use crate::documents::{Document, Edited, Wake};
use crate::host::Host;
use crate::line::{Out, cancel};
use crate::list::Spec;
use crate::lock;
use crate::place::Encoding;
use crate::watched::{self, Watched};

/// How it stands with a text's server.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Status {
    /// Not running. It starts when it is needed.
    Off,
    Starting,
    Running,
    /// There is none for this language on this computer.
    Missing,
    /// It ended twice, and this is why. It isn't started again.
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Stage {
    Off,
    Starting,
    Running,
    /// It was told to end.
    Ending,
    Missing,
    Failed,
}

/// How a run ended.
pub(crate) enum End {
    Missing,
    /// As it was to.
    Quiet,
    Died(String),
}

/// Of its stderr.
const MOST_LINES: usize = 200;

/// A question of any kind.
pub(crate) trait Question: Send {
    fn method(&self) -> &'static str;
    fn is_possible(&self, abilities: &Abilities) -> bool;
    /// Called when it is written: the open texts are as the server has them.
    fn params(&mut self, abilities: &Abilities, texts: &Texts) -> Value;
    fn answer(self: Box<Self>, outcome: Outcome);
}

pub(crate) enum Outcome {
    Said(Value, Encoding),
    /// This server doesn't do it.
    Impossible,
    Fault(Fault),
}

pub(crate) type Texts = HashMap<Arc<str>, Document>;

pub(crate) struct Asked {
    pub(crate) question: Box<dyn Question>,
    pub(crate) uri: Arc<str>,
    version: i32,
    pub(crate) is_written: bool,
    /// None before the server runs: starting has its own limit.
    deadline: Option<Instant>,
}

pub(crate) const INITIALIZE: i64 = 1;
pub(crate) const SHUTDOWN: i64 = 2;

pub(crate) struct State {
    pub(crate) stage: Stage,
    /// Its number. What an earlier run's threads still bring is passed over.
    pub(crate) run: u64,
    /// This run's threads are to end.
    pub(crate) is_cut: bool,
    pub(crate) texts: Texts,
    pub(crate) abilities: Abilities,
    /// Before all others: replies, and what is said when it doesn't run yet.
    pub(crate) urgent: VecDeque<Vec<u8>>,
    pub(crate) urgent_bytes: usize,
    /// Only while it runs.
    pub(crate) queue: VecDeque<Out>,
    /// The writer closes the server's stdin once `urgent` is empty.
    pub(crate) is_last: bool,
    pub(crate) writing_since: Option<Instant>,
    pub(crate) asked: BTreeMap<i64, Asked>,
    next: i64,
    /// `initialize`'s answer, and that `shutdown` has one.
    pub(crate) greeting: Option<Result<Value, Fault>>,
    pub(crate) has_said_goodbye: bool,
    /// Its stderr was read to the end.
    pub(crate) has_said_all: bool,
    /// Its stdout or its stdin is closed.
    pub(crate) is_gone: bool,
    /// Why it has to be ended.
    pub(crate) fault: Option<String>,
    /// It is to end and to start again.
    pub(crate) is_to_restart: bool,
    /// It is to end at once, and never to start again.
    pub(crate) is_held: bool,
    idle_since: Option<Instant>,
    pub(crate) watched: Arc<Watched>,
    /// How often `watched` changed in this run.
    pub(crate) watched_count: u64,
    pub(crate) name: Option<String>,
    /// Why the last one that died did.
    why: String,
    log: VecDeque<String>,
}

impl State {
    pub(crate) fn is_running(&self) -> bool {
        matches!(self.stage, Stage::Starting | Stage::Running | Stage::Ending)
    }
}

pub(crate) struct Server {
    pub(crate) host: Arc<Host>,
    pub(crate) spec: &'static Spec,
    pub(crate) root: PathBuf,
    /// The same with `/`, as given and as a real path.
    pub(crate) written_root: String,
    pub(crate) real_root: String,
    /// The checkout's top, a real path: what a rename may change files in.
    pub(crate) checkout: PathBuf,
    state: Mutex<State>,
    /// For the writer.
    work: Condvar,
    /// For all other threads.
    changed: Condvar,
}

impl fmt::Debug for Server {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut server = f.debug_struct("Server");
        server.field("id", &self.spec.id).field("root", &self.root).finish_non_exhaustive()
    }
}

impl Server {
    pub(crate) fn new(host: Arc<Host>, spec: &'static Spec, root: PathBuf) -> Self {
        let written_root = watched::slashed(&root).unwrap_or_default();
        let checkout = crate::list::checkout(&root).unwrap_or_else(|| root.clone());
        Self {
            host,
            spec,
            real_root: watched::real(&written_root),
            written_root,
            checkout: checkout.canonicalize().unwrap_or(checkout),
            root,
            state: Mutex::new(State {
                stage: Stage::Off,
                run: 0,
                is_cut: true,
                texts: Texts::new(),
                abilities: Abilities::default(),
                urgent: VecDeque::new(),
                urgent_bytes: 0,
                queue: VecDeque::new(),
                is_last: false,
                writing_since: None,
                asked: BTreeMap::new(),
                next: SHUTDOWN + 1,
                greeting: None,
                has_said_goodbye: false,
                has_said_all: false,
                is_gone: false,
                fault: None,
                is_to_restart: false,
                is_held: false,
                idle_since: None,
                watched: Arc::default(),
                watched_count: 0,
                name: None,
                why: String::new(),
                log: VecDeque::new(),
            }),
            work: Condvar::new(),
            changed: Condvar::new(),
        }
    }

    pub(crate) fn state(&self) -> MutexGuard<'_, State> {
        lock(&self.state)
    }

    pub(crate) fn notify_writer(&self) {
        self.work.notify_all();
    }

    pub(crate) fn wait_for_work<'a>(
        &self,
        state: MutexGuard<'a, State>,
        most: Option<Duration>,
    ) -> MutexGuard<'a, State> {
        wait(&self.work, state, most)
    }

    /// Waits for something to change, for `most` at most.
    pub(crate) fn wait<'a>(
        &self,
        state: MutexGuard<'a, State>,
        most: Option<Duration>,
    ) -> MutexGuard<'a, State> {
        wait(&self.changed, state, most)
    }

    pub(crate) fn notify(&self) {
        self.work.notify_all();
        self.changed.notify_all();
    }

    pub(crate) fn open(
        self: &Arc<Self>,
        path: PathBuf,
        uri: &Arc<str>,
        language: &'static str,
        text: &Rope,
        owner: (u64, Wake),
    ) {
        // Not while others wait for the state.
        let real = path.canonicalize().unwrap_or_else(|_| path.clone());
        let mut state = self.state();
        if let Some(document) = state.texts.get_mut(uri) {
            let id = owner.0;
            document.own(owner.0, owner.1);
            self.edit_in(&mut state, uri, id, &[], text);
        } else {
            let document = Document::new(path, real, uri.clone(), language, text, owner);
            state.texts.insert(uri.clone(), document);
            self.tell(&mut state, uri, None);
        }
        // What wasn't there may be by now.
        if state.stage == Stage::Missing {
            state.stage = Stage::Off;
        }
        self.start(&mut state);
    }

    pub(crate) fn edit(
        self: &Arc<Self>,
        uri: &Arc<str>,
        owner: u64,
        splices: &[Splice],
        text: &Rope,
    ) {
        let mut state = self.state();
        self.edit_in(&mut state, uri, owner, splices, text);
        self.start(&mut state);
    }

    fn edit_in(
        &self,
        state: &mut State,
        uri: &Arc<str>,
        owner: u64,
        splices: &[Splice],
        text: &Rope,
    ) {
        let Some(document) = state.texts.get_mut(uri) else { return };
        let before = document.text.clone();
        let steps = match document.edit(owner, splices, text) {
            Edited::Not => return,
            Edited::By(step) => Some(vec![step]),
            Edited::Whole => None,
        };
        self.tell(state, uri, Some((before, steps)));
    }

    pub(crate) fn save(self: &Arc<Self>, uri: &Arc<str>) {
        let mut state = self.state();
        let State { stage: Stage::Running, texts, abilities, queue, .. } = &mut *state else {
            return;
        };
        if let Some(document) = texts.get(uri).filter(|text| text.is_told && abilities.saves) {
            let text = abilities.save_has_text.then(|| document.text.clone());
            queue.push_back(Out::Save { uri: uri.clone(), text });
            self.pushed(&mut state);
        }
    }

    pub(crate) fn close(&self, uri: &Arc<str>, owner: u64) {
        let mut state = self.state();
        let Some(document) = state.texts.get_mut(uri) else { return };
        if document.disown(owner) {
            return;
        }
        let is_told = document.is_told;
        state.texts.remove(uri);
        if is_told && state.stage == Stage::Running {
            state.queue.push_back(Out::Close { uri: uri.clone() });
            self.pushed(&mut state);
        }
        // The last one: the time until it is ended begins.
        self.changed.notify_all();
    }

    /// Puts a question of this text, as it is now; its number, to take it back
    /// with.
    pub(crate) fn ask(self: &Arc<Self>, uri: &Arc<str>, question: Box<dyn Question>) -> i64 {
        let mut state = self.state();
        self.start(&mut state);
        let version = state.texts.get(uri).map(|document| document.version);
        let is_over = state.is_held || self.host.is_over();
        let is_lost = matches!(state.stage, Stage::Missing | Stage::Failed) || is_over;
        let Some(version) = version.filter(|_| !is_lost) else {
            drop(state);
            question.answer(Outcome::Fault(Fault::NoServer));
            return 0;
        };
        let id = state.next;
        state.next += 1;
        let deadline =
            (state.stage == Stage::Running).then(|| Instant::now() + self.host.limits.answer);
        let asked = Asked { question, uri: uri.clone(), version, is_written: false, deadline };
        state.asked.insert(id, asked);
        if deadline.is_some() {
            state.queue.push_back(Out::Ask(id));
            self.pushed(&mut state);
            self.changed.notify_all();
        }
        id
    }

    pub(crate) fn take_back(&self, id: i64) {
        let mut state = self.state();
        let asked = state.asked.remove(&id);
        if asked.as_ref().is_some_and(|asked| asked.is_written) {
            state.queue.push_back(Out::Said(cancel(id)));
            self.pushed(&mut state);
        }
        drop(state);
        drop(asked);
    }

    pub(crate) fn status(&self) -> Status {
        let state = self.state();
        match state.stage {
            Stage::Ending if state.is_to_restart => Status::Starting,
            Stage::Off | Stage::Ending => Status::Off,
            Stage::Starting => Status::Starting,
            Stage::Running => Status::Running,
            Stage::Missing => Status::Missing,
            Stage::Failed => Status::Failed(state.why.clone()),
        }
    }

    pub(crate) fn last_end(&self) -> Option<String> {
        Some(self.state().why.clone()).filter(|why| !why.is_empty())
    }

    /// Ends it, if it runs, and starts another, also where none was to start
    /// any more. What is asked meanwhile waits for that one.
    pub(crate) fn restart(self: &Arc<Self>) {
        self.host.forgive(self.spec.id);
        let mut state = self.state();
        if state.is_running() {
            state.is_to_restart = true;
        } else {
            state.stage = Stage::Off;
            self.start(&mut state);
        }
        let wakes = all_wakes(&mut state);
        drop(state);
        self.notify();
        wakes.iter().for_each(|wake| wake());
    }

    pub(crate) fn hold(&self) {
        self.state().is_held = true;
        self.notify();
    }

    pub(crate) fn log(&self) -> Vec<String> {
        self.state().log.iter().cloned().collect()
    }

    pub(crate) fn note(&self, line: &str) {
        let mut state = self.state();
        if state.log.len() == MOST_LINES {
            state.log.pop_front();
        }
        state.log.push_back(line.to_owned());
    }

    /// Whether nothing of it is left that anyone needs.
    pub(crate) fn is_unused(&self) -> bool {
        let state = self.state();
        state.texts.is_empty() && matches!(state.stage, Stage::Off | Stage::Missing | Stage::Failed)
    }

    fn start(self: &Arc<Self>, state: &mut State) {
        let is_over = state.is_held || self.host.is_over();
        if state.stage != Stage::Off || state.texts.is_empty() || is_over {
            return;
        }
        if let Some(why) = self.host.given_up(self.spec) {
            state.stage = Stage::Failed;
            state.why = why;
            return;
        }
        state.stage = Stage::Starting;
        state.run += 1;
        state.is_cut = false;
        state.is_last = false;
        state.is_gone = false;
        state.has_said_goodbye = false;
        state.has_said_all = false;
        state.greeting = None;
        state.fault = None;
        state.is_to_restart = false;
        state.watched_count = 0;
        state.idle_since = None;
        let run = state.run;
        if !self.thread("minder", move |server| server.mind(run)) {
            state.stage = Stage::Failed;
            state.is_cut = true;
            "no thread can be started".clone_into(&mut state.why);
        }
    }

    pub(crate) fn thread(
        self: &Arc<Self>,
        what: &str,
        work: impl FnOnce(Arc<Self>) + Send + 'static,
    ) -> bool {
        let server = self.clone();
        let name = format!("overterm-lsp-{what}");
        std::thread::Builder::new().name(name).spawn(move || work(server)).is_ok()
    }

    /// It said what it can do: from here it is told of the texts, and asked
    /// what waited.
    pub(crate) fn begin(&self, abilities: Abilities) {
        let mut state = self.state();
        state.stage = Stage::Running;
        state.abilities = abilities;
        let State { texts, asked, queue, .. } = &mut *state;
        queue.clear();
        let method = "initialized";
        queue.push_back(Out::Said(json!({"jsonrpc": "2.0", "method": method, "params": {}})));
        // An answer would be of a text that nobody sees any more.
        let is_stale = |asked: &Asked| {
            texts.get(&asked.uri).is_none_or(|document| document.version != asked.version)
        };
        let stale: Vec<i64> =
            asked.iter().filter(|(_, one)| is_stale(one)).map(|(&id, _)| id).collect();
        let stale: Vec<Asked> = stale.iter().filter_map(|id| asked.remove(id)).collect();
        let uris: Vec<_> = texts.keys().cloned().collect();
        for uri in &uris {
            self.tell(&mut state, uri, None);
        }
        let deadline = Instant::now() + self.host.limits.answer;
        let State { asked, queue, .. } = &mut *state;
        for (&id, asked) in asked.iter_mut() {
            (asked.deadline, asked.is_written) = (Some(deadline), false);
            queue.push_back(Out::Ask(id));
        }
        self.pushed(&mut state);
        let wakes = all_wakes(&mut state);
        drop(state);
        wakes.iter().for_each(|wake| wake());
        for asked in stale {
            let (code, message) = (-32801, String::new());
            asked.question.answer(Outcome::Fault(Fault::Refused { code, message }));
        }
    }

    /// Looks after it until it is to be ended, or has.
    pub(crate) fn serve(&self, is_running: impl Fn() -> bool) -> End {
        let limits = &self.host.limits;
        loop {
            let mut late: Vec<Asked> = Vec::new();
            {
                let mut state = self.state();
                let now = Instant::now();
                if let Some(end) = self.end_of(&mut state, now, &is_running) {
                    return end;
                }
                let is_late =
                    |asked: &Asked| asked.deadline.is_some_and(|deadline| deadline <= now);
                let ids: Vec<i64> =
                    state.asked.iter().filter(|(_, one)| is_late(one)).map(|(&id, _)| id).collect();
                for id in ids {
                    let Some(asked) = state.asked.remove(&id) else { continue };
                    if asked.is_written {
                        state.queue.push_back(Out::Said(cancel(id)));
                    }
                    late.push(asked);
                }
                if late.is_empty() {
                    let deadlines = state.asked.values().filter_map(|asked| asked.deadline);
                    // A server that died and left a program that holds its
                    // stdout doesn't show, so one that was asked is looked
                    // at.
                    let look = (!state.asked.is_empty()).then(|| now + Duration::from_secs(1));
                    // The writer doesn't say when it begins, so this looks
                    // now and then.
                    let hung = state.writing_since.unwrap_or(now) + limits.hung;
                    let idle = state.idle_since.map(|since| since + limits.idle);
                    let next = deadlines.chain(look).chain([hung]).chain(idle).min();
                    let most = next.map(|next| next.saturating_duration_since(now));
                    drop(self.wait(state, most));
                } else {
                    self.pushed(&mut state);
                }
            }
            for asked in late {
                asked.question.answer(Outcome::Fault(Fault::TimedOut));
            }
        }
    }

    fn end_of(
        &self,
        state: &mut State,
        now: Instant,
        is_running: impl Fn() -> bool,
    ) -> Option<End> {
        let limits = &self.host.limits;
        if self.host.is_over() || state.is_to_restart || state.is_held {
            return Some(End::Quiet);
        }
        if let Some(why) = state.fault.take() {
            return Some(End::Died(why));
        }
        if state.is_gone || !is_running() {
            return Some(End::Died(String::new()));
        }
        if state.writing_since.is_some_and(|since| now.duration_since(since) >= limits.hung) {
            return Some(End::Died("it stopped reading".to_owned()));
        }
        if state.texts.is_empty() && state.asked.is_empty() {
            let since = *state.idle_since.get_or_insert(now);
            return (now.duration_since(since) >= limits.idle).then_some(End::Quiet);
        }
        state.idle_since = None;
        None
    }

    /// The run is over, and everything of it.
    pub(crate) fn over(self: &Arc<Self>, end: End, ran: Duration) {
        let mut state = self.state();
        state.is_cut = true;
        state.queue.clear();
        state.urgent.clear();
        state.urgent_bytes = 0;
        state.writing_since = None;
        state.watched = Arc::default();
        state.texts.values_mut().for_each(Document::forget);
        let mut fault = Fault::NoServer;
        state.stage = match end {
            End::Missing => Stage::Missing,
            End::Quiet => Stage::Off,
            End::Died(why) => {
                self.host.count_death(self.spec, ran, &why);
                fault = Fault::Ended(why.clone());
                state.why = why;
                match self.host.given_up(self.spec) {
                    Some(_) => Stage::Failed,
                    None => Stage::Off,
                }
            }
        };
        // A text was opened while the last run was told to end, or another is
        // wanted: what waits waits for the next.
        if state.stage == Stage::Off && (fault == Fault::NoServer || state.is_to_restart) {
            self.start(&mut state);
        }
        let lost = match state.stage {
            Stage::Starting => BTreeMap::new(),
            _ => std::mem::take(&mut state.asked),
        };
        let wakes = all_wakes(&mut state);
        drop(state);
        self.notify();
        for asked in lost.into_values() {
            asked.question.answer(Outcome::Fault(fault.clone()));
        }
        wakes.iter().for_each(|wake| wake());
    }
}

fn all_wakes(state: &mut State) -> Vec<Wake> {
    state.texts.values_mut().flat_map(Document::wakes).collect()
}

fn wait<'a>(
    on: &Condvar,
    state: MutexGuard<'a, State>,
    most: Option<Duration>,
) -> MutexGuard<'a, State> {
    match most {
        Some(most) => on.wait_timeout(state, most).unwrap_or_else(PoisonError::into_inner).0,
        None => on.wait(state).unwrap_or_else(PoisonError::into_inner),
    }
}
