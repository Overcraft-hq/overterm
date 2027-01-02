//! A container's log, followed while somebody looks: its last lines, then what comes. A
//! stream that ends, by a restart, a network that went away or a proxy's own limit, goes on
//! from the last line's second, and no line comes twice. Whether it is worth it the pod
//! says, which is asked after each end.
//!
//! A log can't be asked for from a place in it, so older lines are the same log again with
//! a longer end.

mod container;
mod filter;
mod merged;
mod reader;
#[cfg(test)]
mod tests;

use std::time::{Duration, Instant};

pub use container::{Container, Now as State, Role, containers, default_container};
pub use filter::{Filter, PARTS, expression};
pub use merged::{Merged, Plan, Stream};
use overterm_kube_rows::ask::Ask;
use overterm_kube_rows::kind::{Kind, escaped};
use overterm_kube_rows::status::Status;
use overterm_kube_rows::wire::{Heard, Now};
use overterm_logs::feed::{KEEP, LogFeed};
use overterm_logs::line::{LogLine, Stream as From};
use overterm_logs::stamp::sortable;
pub(crate) use reader::{Reader, Wants};
use serde_json::Value;

use crate::object::text;

/// How far back a log goes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Since {
    FiveMinutes,
    Hour,
    SixHours,
    Day,
    #[default]
    All,
}

impl Since {
    pub const ALL: [Self; 5] =
        [Self::FiveMinutes, Self::Hour, Self::SixHours, Self::Day, Self::All];

    pub fn title(self) -> &'static str {
        match self {
            Self::FiveMinutes => "Last 5 minutes",
            Self::Hour => "Last hour",
            Self::SixHours => "Last 6 hours",
            Self::Day => "Last 24 hours",
            Self::All => "All",
        }
    }

    pub fn seconds(self) -> Option<u32> {
        match self {
            Self::FiveMinutes => Some(300),
            Self::Hour => Some(3_600),
            Self::SixHours => Some(6 * 3_600),
            Self::Day => Some(24 * 3_600),
            Self::All => None,
        }
    }
}

/// How a log is read now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Reading {
    /// Nobody looks.
    #[default]
    Idle,
    Following,
    /// The stream ended, and it is asked whether to go on.
    Resuming,
    /// Why there is nothing to follow now.
    Waiting(String),
    /// Nothing more comes, and why; `None` when all of it is there.
    Ended(Option<String>),
}

/// Which container's log it is.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct Key {
    pub pod: String,
    pub container: String,
}

impl std::fmt::Display for Key {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        write!(f, "{}/{}", self.pod, self.container)
    }
}

/// What of a log is asked for.
#[derive(Clone, Copy, Debug, Default)]
struct Query<'a> {
    is_previous: bool,
    is_followed: bool,
    since: Since,
    /// Its last line's time: from its second on, which is all that a server heeds.
    after: Option<&'a str>,
    /// All from a time on, to its end, and followed no further.
    from: Option<&'a str>,
    tail: usize,
}

/// What is read from a time on: the kept lines at more than a kilobyte each. A tail would
/// bring the newest since then, and not those that somebody asks for.
const MOST: usize = 8 << 20;

impl Query<'_> {
    fn ask(self, namespace: &str, key: &Key) -> Ask {
        let pods = Kind::pods().path(Some(namespace));
        let mut path =
            format!("{pods}/{}/log?container={}", escaped(&key.pod), escaped(&key.container));
        if self.is_followed {
            path += "&follow=true";
        }
        if self.is_previous {
            path += "&previous=true";
        }
        if let Some(from) = self.from {
            path += &format!("&sinceTime={}&limitBytes={MOST}&timestamps=true", escaped(from));
            return Ask { path, accept: "*/*" };
        }
        if let Some(after) = self.after {
            path = format!("{path}&sinceTime={}", escaped(&second(after)));
        } else if let Some(seconds) = self.since.seconds() {
            path = format!("{path}&sinceSeconds={seconds}");
        }
        Ask { path: format!("{path}&tailLines={}&timestamps=true", self.tail), accept: "*/*" }
    }
}

/// The last lines of a log, asked for once: no more of them than 64 KB.
pub(crate) fn last(namespace: &str, key: &Key, is_previous: bool, lines: usize) -> Ask {
    let query = Query { is_previous, tail: lines, ..Query::default() };
    let Ask { path, accept } = query.ask(namespace, key);
    Ask { path: format!("{path}&limitBytes={}", 64 << 10), accept }
}

/// `2026-01-01T00:00:00.123Z` without its fraction.
fn second(stamp: &str) -> String {
    match stamp.split_once('.') {
        Some((second, rest)) => {
            format!("{second}{}", rest.trim_start_matches(|it: char| it.is_ascii_digit()))
        }
        None => stamp.to_owned(),
    }
}

/// Lines of whole bytes, split where a line feed is and nowhere else: a bare carriage
/// return belongs to its line, and what comes after it has no time of its own.
pub(crate) fn lines(bytes: &[u8], source: Option<&str>) -> Vec<LogLine> {
    let line = |line: &[u8]| {
        let line = line.strip_suffix(b"\r").unwrap_or(line);
        let text = String::from_utf8_lossy(line);
        (!line.is_empty()).then(|| LogLine::parse(&text, From::Stdout, true, source, source))
    };
    bytes.split(|it| *it == b'\n').filter_map(line).collect()
}

/// What of `fetched` is before `shown`: up to where that begins in it, told by its first
/// lines and not by one, for a line may be there twice; else by the time.
fn older(mut fetched: Vec<LogLine>, shown: &[LogLine]) -> Vec<LogLine> {
    let Some(first) = shown.first() else { return fetched };
    let begins = |at: &usize| {
        fetched[*at..].iter().zip(shown.iter().take(5)).all(|(fetched, shown)| fetched == shown)
    };
    if let Some(at) = (0..fetched.len()).find(begins) {
        fetched.truncate(at);
    } else {
        let stamp = |it: &LogLine| sortable(it.timestamp.as_deref().unwrap_or(""));
        let first = stamp(first);
        fetched.retain(|it| stamp(it) < first);
    }
    fetched
}

/// A feed on the clock of who asks.
#[derive(Debug)]
pub struct Feed {
    pub feed: LogFeed,
    start: Instant,
    due: Option<Duration>,
}

impl Default for Feed {
    fn default() -> Self {
        Self { feed: LogFeed::new(), start: Instant::now(), due: None }
    }
}

impl Feed {
    fn at(&self, now: Now) -> Instant {
        self.start + now.since
    }

    fn take(&mut self, lines: Vec<LogLine>, is_merging: bool, now: Now) {
        if !lines.is_empty()
            && let Some(wait) = self.feed.take(lines, is_merging, self.at(now))
        {
            self.due = Some(now.since + wait);
        }
    }

    /// Lets in what waited, when it is time.
    fn turn(&mut self, now: Now) {
        if self.due.is_some_and(|due| due <= now.since) {
            self.due = None;
            self.feed.flush(self.at(now));
        }
    }

    /// Lines from before the first one, read elsewhere. How many there was room for.
    pub fn prepend(&mut self, older: Vec<LogLine>, now: Now) -> usize {
        let at = self.at(now);
        self.feed.flush(at);
        let before = self.feed.lines().len();
        self.feed.prepend(older, at);
        self.feed.lines().len().saturating_sub(before)
    }

    /// What is there is gone, and what comes is shown.
    pub fn clear(&mut self) {
        self.feed.clear();
        self.due = None;
    }
}

const FIRST: usize = 500;

/// What a [`Log`] or a [`Merged`] asks for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Job {
    Follow(Key),
    /// Its pod, to know whether to go on.
    Pod(Key),
    /// The same log with a longer end.
    Older(Key, usize),
    /// A pod of many, for its containers.
    Read(String),
}

/// A pod's log: one container's at a time.
#[derive(Debug)]
pub struct Log {
    namespace: String,
    pod: String,
    pub containers: Vec<Container>,
    pub container: Option<String>,
    pub is_previous: bool,
    pub since: Since,
    /// Only what was logged from this time on is there, as Kubernetes writes a time.
    pub from: Option<String>,
    /// More was logged since then than is kept: these are the first of it.
    pub is_cut: bool,
    pub feed: Feed,
    /// Older lines are asked for.
    pub is_loading: bool,
    /// There are no older ones.
    pub is_start: bool,
    /// Why there are no older ones, though there may be.
    pub problem: Option<String>,
    is_shown: bool,
    reader: Option<Reader>,
    tail: usize,
    wants: Vec<(Job, Ask, bool)>,
    /// Whatever is out is to be given up.
    is_over: bool,
}

impl Log {
    pub(crate) fn new(namespace: &str, pod: &str) -> Self {
        Self {
            namespace: namespace.into(),
            pod: pod.into(),
            containers: Vec::new(),
            container: None,
            is_previous: false,
            since: Since::All,
            from: None,
            is_cut: false,
            feed: Feed::default(),
            is_loading: false,
            is_start: false,
            problem: None,
            is_shown: false,
            reader: None,
            tail: FIRST,
            wants: Vec::new(),
            is_over: false,
        }
    }

    pub fn reading(&self) -> Reading {
        self.reader.as_ref().map(|it| it.reading.clone()).unwrap_or_default()
    }

    pub fn pod_name(&self) -> &str {
        &self.pod
    }

    /// The container that is shown.
    pub fn shown(&self) -> Option<&Container> {
        self.containers.iter().find(|it| Some(&it.name) == self.container.as_ref())
    }

    /// Its pod was read, the first time or again.
    pub(crate) fn pod(&mut self, pod: &Value) {
        self.containers = containers(pod);
        if self.shown().is_none() {
            self.container = default_container(pod);
            self.restart();
        }
    }

    pub(crate) fn show(&mut self, is_shown: bool) {
        if self.is_shown == is_shown {
            return;
        }
        self.is_shown = is_shown;
        if !is_shown {
            self.is_over = true;
            self.wants.clear();
            self.is_loading = false;
            if let Some(reader) = &mut self.reader {
                reader.pause();
            }
        } else if self.from.is_some() && self.reading() == Reading::Idle {
            // Half of it is of no use, and it can't go on where it was.
            self.restart();
        } else if let Some(reader) = &mut self.reader {
            reader.resume();
        } else {
            self.start();
        }
    }

    /// Another container; the log of its last instance, if there was one before this.
    pub fn pick(&mut self, container: &str, is_previous: bool) {
        let Some(picked) = self.containers.iter().find(|it| it.name == container) else { return };
        let is_previous = is_previous && picked.has_previous();
        if self.container.as_deref() != Some(container) || self.is_previous != is_previous {
            (self.container, self.is_previous) = (Some(container.into()), is_previous);
            // An instance that is over ended before then.
            self.from = self.from.take().filter(|_| !is_previous);
            self.restart();
        }
    }

    pub fn since(&mut self, since: Since) {
        if self.since != since {
            self.since = since;
            self.from = None;
            self.restart();
        }
    }

    /// What `container` logged from `time` on, to now.
    pub fn read_from(&mut self, container: Option<&str>, time: &str) {
        if let Some(picked) = self.containers.iter().find(|it| Some(&*it.name) == container) {
            self.container = Some(picked.name.clone());
        }
        (self.from, self.is_previous) = (Some(time.into()), false);
        self.restart();
    }

    /// The whole log again, from any time.
    pub fn read_whole(&mut self) {
        if self.from.take().is_some() {
            self.restart();
        }
    }

    fn restart(&mut self) {
        self.is_over = true;
        self.wants.clear();
        self.reader = None;
        self.feed.clear();
        (self.is_loading, self.is_start, self.problem) = (false, false, None);
        self.is_cut = false;
        self.tail = FIRST;
        if self.is_shown {
            self.start();
        }
    }

    fn start(&mut self) {
        let Some(container) = self.container.clone() else { return };
        let key = Key { pod: self.pod.clone(), container };
        let mut reader = Reader::new(&self.namespace, key, self.is_previous, self.since, FIRST);
        reader.from = self.from.clone();
        reader.resume();
        self.reader = Some(reader);
    }

    /// Somebody looks at the first line: asks for twice as many.
    pub fn older(&mut self) {
        let shown = self.feed.feed.lines().len();
        let Some(reader) = self.reader.as_ref().filter(|_| self.is_shown) else { return };
        if self.from.is_some()
            || self.is_loading
            || self.is_start
            || self.tail >= KEEP
            || shown >= KEEP
        {
            return;
        }
        let tail = (self.tail.max(shown) * 2).min(KEEP);
        let (is_previous, since) = (self.is_previous, self.since);
        let query = Query { is_previous, since, tail, ..Query::default() };
        let ask = query.ask(&self.namespace, &reader.key);
        self.wants.push((Job::Older(reader.key.clone(), tail), ask, false));
        self.is_loading = true;
        self.problem = None;
    }

    pub(crate) fn next(&mut self, now: Now) -> Option<Wants> {
        self.feed.turn(now);
        if std::mem::take(&mut self.is_over) {
            return Some(Wants::CloseAll);
        }
        if let Some((job, ask, streams)) = self.wants.pop() {
            return Some(Wants::Ask(job, ask, streams));
        }
        self.reader.as_mut()?.next(now)
    }

    pub(crate) fn wakes(&self) -> Option<Duration> {
        let reader = self.reader.as_ref().and_then(Reader::wakes);
        [self.feed.due, reader].into_iter().flatten().min()
    }

    pub(crate) fn heard(&mut self, job: &Job, heard: Heard, now: Now) {
        if let Job::Older(_, tail) = job {
            self.is_loading = false;
            match answered(heard) {
                Ok(body) => {
                    let fetched = lines(body, None);
                    self.is_start = fetched.len() < *tail;
                    self.tail = *tail;
                    let at = self.feed.at(now);
                    self.feed.feed.flush(at);
                    let older = older(fetched, self.feed.feed.lines());
                    self.feed.feed.prepend(older, at);
                }
                Err(why) => self.problem = Some(why.message),
            }
            return;
        }
        let Some(reader) = &mut self.reader else { return };
        let mut heard = reader.heard(job, heard, now);
        if self.from.is_some() {
            let left = KEEP.saturating_sub(reader.lines - heard.lines.len());
            self.is_cut |= heard.lines.len() > left || reader.bytes >= MOST / 10 * 9;
            heard.lines.truncate(left);
        }
        self.feed.take(heard.lines, false, now);
        if let Some(pod) = heard.pod {
            self.containers = containers(&pod);
        }
    }
}

/// The whole of a good answer, or why there is none.
pub(crate) fn answered(heard: Heard<'_>) -> Result<&[u8], Status> {
    match heard {
        Heard::Answer { code: 200..300, body, .. } => Ok(body),
        Heard::Answer { code, retry_after, body } => {
            Err(Status::of_answer(code, retry_after, body))
        }
        Heard::Broke(why) | Heard::Stopped(why) | Heard::TooLong(why) => {
            Err(Status::unanswered(why))
        }
        Heard::Began | Heard::Bytes(_) | Heard::Ended => Err(Status::unanswered("no answer")),
    }
}

/// `web-7d9-app-previous.log`.
pub fn file_name(pod: &str, container: Option<&str>, is_previous: bool) -> String {
    let previous = is_previous.then_some("previous");
    let parts: Vec<_> = [Some(pod), container, previous].into_iter().flatten().collect();
    format!("{}.log", parts.join("-").replace(['/', ':', '\\'], "_"))
}

fn is_waiting_to_start(status: &Status) -> bool {
    status.code == 400 && status.message.contains("waiting to start")
}

fn named<'a>(pod: &'a Value, key: &str) -> Option<&'a str> {
    text(&pod["metadata"]["annotations"][key]).map(str::trim)
}
