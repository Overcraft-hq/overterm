//! Which files of a checkout an agent changed, and why it said that it did.
//!
//! An agent writes down each change that it makes, and what became of it. Why it made it
//! is what it said last before that; where it said nothing, what it was asked; and where
//! nobody asked it either, a command, what its session is called. What it thought is no
//! reason: it isn't shown to anybody.
//!
//! A change can only be told with what stood before it, so a log is read from its
//! beginning, once, and after that only where it grew.

mod claude;
mod codex;
#[cfg(test)]
mod tests;

use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use jiff::Timestamp;

use crate::doing::shown;
use crate::doing::turns::told;
use crate::lines::{self, Ended, Sizes};
use crate::logs::{Logs, Whose, with_links_followed};
use crate::moment;
use crate::place;
use crate::places::Places;
use crate::scan::{Listed, Stamp, mark};
use crate::spending::Agent;

/// A change of a file that an agent made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    pub agent: Agent,
    /// The conversation. That of an agent which another one started is the other's.
    pub session: String,
    /// `None`: the log doesn't say.
    pub at: Option<Timestamp>,
    /// Where in the file, as it was then. Empty where the log doesn't say: Codex's
    /// doesn't, nor that of an agent which Claude Code started.
    pub hunks: Vec<Hunk>,
    /// There was no such file before.
    pub is_new: bool,
    pub reason: Arc<Reason>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Reason {
    /// As it may be shown, on as many lines as it had.
    pub text: String,
    pub source: Source,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Source {
    /// The agent said it.
    Said,
    /// It was asked to.
    Asked,
    /// What the session is called.
    Title,
}

/// Lines that took others' place, as a patch counts them: from 1.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Hunk {
    pub old_start: u32,
    pub old_lines: u32,
    pub new_start: u32,
    pub new_lines: u32,
}

/// A folder that git knows.
#[derive(Debug, Clone, Copy)]
pub struct Checkout<'a> {
    pub folder: &'a str,
    /// All of the repository's, the main one first, as git lists them. An agent that was
    /// started in one inside this one is that one's. One that was started in the main one
    /// may have gone on to this one.
    pub worktrees: &'a [String],
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Found {
    /// By the file as git names it, from the checkout's top. The newest first.
    pub files: HashMap<String, Vec<Edit>>,
    /// It was told to stop: there may be more.
    pub is_cancelled: bool,
}

/// So many of the newest sessions are read, of a checkout's own and of the main one's.
const SESSIONS: usize = 60;
/// So many edits of a file: only the newest still cover lines that changed.
const EDITS: usize = 200;
/// Characters of a reason. What was asked may be a pasted log.
const REASON: usize = 2_000;

/// The agents' logs, and what is known of each.
pub struct Edits {
    logs: Logs,
    known: HashMap<PathBuf, Known>,
    bytes: u64,
}

struct Known {
    /// `None`: it wasn't read to its end.
    stamp: Option<Stamp>,
    /// Read up to here: where a line begins.
    covered: u64,
    /// Of the bytes before `covered`: is it still the same file?
    mark: u64,
    log: Log,
}

enum Log {
    Claude(claude::Log),
    Codex(codex::Log),
}

impl Log {
    fn new(agent: Agent, folder: &str) -> Self {
        match agent {
            Agent::Claude => Self::Claude(claude::Log::default()),
            Agent::Codex => Self::Codex(codex::Log::new(folder)),
        }
    }

    fn take(&mut self, line: &[u8]) {
        match self {
            Self::Claude(log) => log.take(line),
            Self::Codex(log) => log.take(line),
        }
    }

    fn made(&self) -> &[Made] {
        match self {
            Self::Claude(log) => &log.made,
            Self::Codex(log) => &log.made,
        }
    }

    fn title(&self) -> Option<&str> {
        match self {
            Self::Claude(log) => log.title(),
            Self::Codex(_) => None,
        }
    }
}

/// An edit as a log has it.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Made {
    /// The whole path.
    file: String,
    at: Option<Timestamp>,
    hunks: Vec<Hunk>,
    is_new: bool,
    /// `None`: nothing was said or asked. The session may have a title.
    reason: Option<Arc<Reason>>,
}

/// What was said or asked last.
#[derive(Default)]
struct Turn {
    words: Option<(Source, String)>,
    /// The same, once somebody wanted to know.
    reason: Option<Arc<Reason>>,
}

impl Turn {
    fn is(&mut self, source: Source, text: String) {
        if !text.trim().is_empty() {
            *self = Self { words: Some((source, text)), reason: None };
        }
    }

    fn reason(&mut self) -> Option<Arc<Reason>> {
        if let Some((source, text)) = self.words.take() {
            self.reason = told(&text, REASON).map(|text| Arc::new(Reason { text, source }));
        }
        self.reason.clone()
    }
}

impl Edits {
    pub fn new(places: Places) -> Self {
        Self { logs: Logs::new(places), known: HashMap::new(), bytes: 0 }
    }

    /// Those that were made in a checkout since then: since its branch left the one that
    /// it came from. It asks the disk: not for a thread that draws.
    pub fn made(&mut self, checkout: Checkout, since: Timestamp, cancel: &AtomicBool) -> Found {
        let own = with_links_followed(&[checkout.folder.to_owned()]);
        let main = with_links_followed(checkout.worktrees.get(..1).unwrap_or_default());
        let roots = with_links_followed(checkout.worktrees);
        let roots: Vec<String> = own.iter().cloned().chain(roots).collect();
        let names = |folders: &[String], folder: &str| {
            folders.iter().any(|it| place::key(it) == place::key(folder))
        };
        let mut found = Files::new(checkout.folder, since);
        let mut left = [SESSIONS; 2];
        let mut read = HashSet::new();
        for (agent, log) in self.logs.list(&[&own[..], &main[..]].concat()) {
            if cancel.load(Ordering::Relaxed) || left == [0; 2] {
                break;
            }
            if !log.may_reach(moment::seconds(since)) {
                continue;
            }
            let Some(Whose { session, folder, .. }) = self.logs.whose(agent, &log) else {
                continue;
            };
            let left = match () {
                () if names(&own, place::root(&folder, &roots)) => &mut left[0],
                () if names(&main, &folder) => &mut left[1],
                () => continue,
            };
            let Some(one_less) = left.checked_sub(1) else { continue };
            *left = one_less;
            let Some(known) = self.read(agent, &log, &folder, cancel) else { continue };
            let title = known.title().and_then(|title| shown(title, 160));
            let title = title.map(|text| Arc::new(Reason { text, source: Source::Title }));
            found.add(agent, &session, known.made(), title.as_ref());
            read.insert(log.path.clone());
            if agent == Agent::Claude {
                for log in crate::claude::started_by(&log.path) {
                    if !log.may_reach(moment::seconds(since)) {
                        continue;
                    }
                    let Some(known) = self.read(agent, &log, &folder, cancel) else { continue };
                    found.add(agent, &session, known.made(), title.as_ref());
                    read.insert(log.path);
                }
            }
        }
        let is_cancelled = cancel.load(Ordering::Relaxed);
        if !is_cancelled {
            self.known.retain(|log, _| read.contains(log));
        }
        Found { files: found.newest_first(), is_cancelled }
    }

    /// So many bytes were read in all.
    pub fn bytes(&self) -> u64 {
        self.bytes
    }

    /// What is known of a log after it was read as far as it goes. One that can't be read
    /// any more is as it was.
    fn read(
        &mut self,
        agent: Agent,
        log: &Listed,
        folder: &str,
        cancel: &AtomicBool,
    ) -> Option<&Log> {
        if self.known.get(&log.path).is_none_or(|known| known.stamp != Some(log.stamp)) {
            // The next time, then.
            let _ = self.read_on(agent, &log.path, folder, cancel);
        }
        self.known.get(&log.path).map(|known| &known.log)
    }

    fn read_on(
        &mut self,
        agent: Agent,
        path: &Path,
        folder: &str,
        cancel: &AtomicBool,
    ) -> io::Result<()> {
        let mut file = File::open(path)?;
        // Of the file that is read, which may not be the one that was listed.
        let stamp = Stamp::of(&file.metadata()?);
        let known = self.known.remove(path).filter(|known| {
            known.covered <= stamp.size
                && mark(&mut file, known.covered).is_ok_and(|mark| mark == known.mark)
        });
        let (from, mut log) = match known {
            Some(known) => (known.covered, known.log),
            None => (0, Log::new(agent, folder)),
        };
        let sizes = Sizes { step: 1 << 20, ..Sizes::default() };
        let (covered, ended) =
            lines::onwards(&mut file, from..stamp.size, sizes, cancel, &mut 0, |line| {
                log.take(line);
            })?;
        self.bytes += covered - from;
        let mark = mark(&mut file, covered)?;
        let stamp = (ended == Ended::Beginning).then_some(stamp);
        self.known.insert(path.to_owned(), Known { stamp, covered, mark, log });
        Ok(())
    }
}

/// The edits by file, while they are found.
struct Files {
    /// What the checkout is called. Links followed, first, where it is there.
    tops: Vec<String>,
    since: Timestamp,
    /// What each folder really is.
    folders: HashMap<String, String>,
    /// With how many came before it: of two at the same time the later one is newer.
    files: HashMap<String, Vec<(usize, Edit)>>,
    count: usize,
}

impl Files {
    fn new(checkout: &str, since: Timestamp) -> Self {
        let tops = vec![followed(checkout), checkout.to_owned()];
        Self { tops, since, folders: HashMap::new(), files: HashMap::new(), count: 0 }
    }

    fn add(&mut self, agent: Agent, session: &str, made: &[Made], title: Option<&Arc<Reason>>) {
        for one in made {
            if one.at.is_some_and(|at| at < self.since) {
                continue;
            }
            // Without a reason there is nothing to say of it.
            let Some(reason) = one.reason.as_ref().or(title) else { continue };
            let Some(file) = self.named(&one.file) else { continue };
            self.count += 1;
            let edit = Edit {
                agent,
                session: session.to_owned(),
                at: one.at,
                hunks: one.hunks.clone(),
                is_new: one.is_new,
                reason: reason.clone(),
            };
            self.files.entry(file).or_default().push((self.count, edit));
        }
    }

    /// A file as git names it. Of a link git has the link, so only the folder that it is
    /// in is followed. That may be gone, and the file with it.
    fn named(&mut self, file: &str) -> Option<String> {
        let (folder, name) = file.rsplit_once(place::separators(file))?;
        let real = self.folders.entry(folder.to_owned()).or_insert_with(|| followed(folder));
        let real = place::joined(real, name);
        self.tops.iter().find_map(|top| place::from(&real, top))
    }

    fn newest_first(self) -> HashMap<String, Vec<Edit>> {
        let sorted = self.files.into_iter().map(|(file, mut edits)| {
            edits.sort_by_key(|(place, edit)| std::cmp::Reverse((edit.at, *place)));
            edits.truncate(EDITS);
            (file, edits.into_iter().map(|(_, edit)| edit).collect())
        });
        sorted.collect()
    }
}

/// What links in `folder` lead to, as far down as there is something. Another system's is
/// as it is written.
fn followed(folder: &str) -> String {
    let path = Path::new(if folder.is_empty() { "/" } else { folder });
    if !path.is_absolute() {
        return folder.to_owned();
    }
    let real = path.ancestors().find_map(|above| {
        let below = path.strip_prefix(above).ok()?.to_str()?;
        Some(place::joined(fs::canonicalize(above).ok()?.to_str()?, below))
    });
    real.unwrap_or_else(|| folder.to_owned())
}
