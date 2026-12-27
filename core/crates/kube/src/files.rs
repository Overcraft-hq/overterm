//! Which kubeconfigs are read, and the only way to read one.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::fmt;
use std::fs::{DirEntry, File, Metadata};
use std::io::{self, Read};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use overterm_platform::process::Environment;
use overterm_platform::{Folder, Platform};
use zeroize::Zeroizing;

use crate::context::Contexts;
use crate::kubeconfig::{Kubeconfig, NotOne};
use crate::settings::ContextSettings;

/// Longer than any kubeconfig: what is longer isn't one.
const LONGEST: u64 = 16 << 20;

/// How many files are read at most. A folder may be named, and it may be the
/// wrong one.
const MOST_FILES: usize = 500;

/// For how long a file has to be left alone before what is in it counts.
/// `kubectl` writes it in place: for a moment it is empty, then half there, and
/// half a kubeconfig is a kubeconfig too.
const STILL: Duration = Duration::from_secs(1);

/// The person's kubeconfigs, in `kubectl`'s order.
///
/// There is one way to have any, [`of`](Self::of) the [`Platform`], and a test's
/// isn't the person's. So no test and no isolated run can read theirs, whatever
/// variable or setting names it: there only files in the run's own home are
/// opened, links followed. And with no [`Contexts`] but from here, nothing can
/// start a `kubectl` for one of them either.
#[derive(Debug)]
pub struct Kubeconfigs {
    /// Those `KUBECONFIG` names; without it, `~/.kube/config` of the first of
    /// `homes` that has one.
    named: Option<Vec<PathBuf>>,
    /// Never empty.
    homes: Vec<PathBuf>,
    more: Vec<PathBuf>,
    /// The only folder files are read from; `None` for the person's own run.
    only: Option<PathBuf>,
    known: HashMap<PathBuf, Known>,
}

/// What the files say, and what they didn't.
#[derive(Debug)]
pub struct Reading {
    pub contexts: Contexts,
    pub unread: Vec<Unread>,
    /// One of the files is being written: until it is done, what it said before
    /// counts. It is to be read again after so long.
    pub again: Option<Duration>,
}

/// A file that was named, and isn't read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Unread {
    pub file: PathBuf,
    pub why: Why,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// This run may not: the file isn't in its own folder.
    NotThisRuns,
    /// A folder, or something that is read only once, as a pipe is.
    NoFile,
    TooLong,
    Refused(io::ErrorKind),
    /// From this line on it is no YAML.
    Broken {
        line: usize,
    },
    /// It is something else than a kubeconfig.
    Another,
    /// More than are read; this is the first that wasn't.
    TooMany,
}

/// A file as it was when it was last looked at.
#[derive(Debug)]
struct Known {
    mark: Option<Mark>,
    /// Since when it is as it is, as far as we know.
    since: SystemTime,
    /// `None` when there is no such file.
    said: Option<Result<Arc<Kubeconfig>, Why>>,
    /// What it said before counts, for it is being written.
    is_held: bool,
}

/// Another one means that somebody wrote.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Mark {
    length: u64,
    modified: Option<SystemTime>,
}

impl Kubeconfigs {
    /// Those `KUBECONFIG` of `environment` names, else `~/.kube/config`; then
    /// `more` of a person's own, where a folder stands for the files in it.
    /// `environment` is what a program is started with: the login shell's, in an
    /// app that wasn't started from one.
    pub fn of(platform: &Platform, environment: &Environment, more: &[String]) -> Self {
        let home = platform.folders().path(Folder::Home);
        let named = environment.get("KUBECONFIG").filter(|list| !list.is_empty());
        let named = named
            .map(|list| std::env::split_paths(list).filter_map(|path| full(&path, home)).collect());
        let more = more.iter().filter_map(|path| full(Path::new(path.trim()), home));
        let mut homes = homes(environment);
        if homes.is_empty() {
            homes.push(home.to_owned());
        }
        Self {
            named,
            homes,
            more: more.collect(),
            only: platform.is_isolated().then(|| home.to_owned()),
            known: HashMap::new(),
        }
    }

    /// Reads what changed since the last time. `now` is the clock on the wall,
    /// which files are marked with.
    ///
    /// Blocks: not on the interface's thread.
    pub fn read(
        &mut self,
        settings: &BTreeMap<String, ContextSettings>,
        now: SystemTime,
    ) -> Reading {
        let mut files = self.files();
        let left_out = (files.len() > MOST_FILES).then(|| files.swap_remove(MOST_FILES));
        files.truncate(MOST_FILES);
        let (mut found, mut unread, mut again) = (Vec::new(), Vec::new(), None);
        let mut before = std::mem::take(&mut self.known);
        for file in files {
            let (known, left) = self.look(&file, before.remove(&file), now);
            again = again.max(left);
            match &known.said {
                Some(Ok(kubeconfig)) => found.push((file.clone(), kubeconfig.clone())),
                Some(Err(why)) => unread.push(Unread { file: file.clone(), why: why.clone() }),
                // One that isn't there says nothing, as `kubectl` has it.
                None => {}
            }
            self.known.insert(file, known);
        }
        unread.extend(left_out.map(|file| Unread { file, why: Why::TooMany }));
        Reading { contexts: Contexts::of(&found, settings), unread, again }
    }

    /// Each once, in the order they count in.
    fn files(&self) -> Vec<PathBuf> {
        let mut files = self.named.clone().unwrap_or_else(|| {
            let mut homes = self.homes.iter().map(|home| home.join(".kube").join("config"));
            let first = homes.clone().find(|config| config.exists());
            first.or_else(|| homes.next()).into_iter().collect()
        });
        for path in &self.more {
            // Of a folder it may not read, a run doesn't list the names either.
            match is_within(path, self.only.as_deref()).then(|| files_in(path)).flatten() {
                Some(found) => files.extend(found),
                None => files.push(path.clone()),
            }
        }
        let mut seen = HashSet::new();
        files.retain(|path| seen.insert(path.clone()));
        files
    }

    /// Reads one file, if it isn't as it was, and says how long to wait for it.
    fn look(
        &self,
        file: &Path,
        before: Option<Known>,
        now: SystemTime,
    ) -> (Known, Option<Duration>) {
        let mark = std::fs::metadata(file).ok().map(|facts| Mark::of(&facts));
        let before = match before {
            Some(mut before) if before.mark == mark && !before.is_held => {
                // The clock may have been set back since.
                before.since = before.since.min(now);
                let left = before.left(now);
                return (before, left);
            }
            before => before,
        };
        let (mark, said) = read(file, self.only.as_deref());
        let since = match (&before, mark.and_then(|mark| mark.modified)) {
            (Some(before), _) if before.mark == mark => before.since,
            // One from tomorrow is of a clock that is wrong.
            (_, Some(modified)) => modified.min(now),
            _ => now,
        };
        let mut known = Known { mark, since, said, is_held: false };
        let old = before.and_then(|before| before.said).filter(Result::is_ok);
        if known.is_young(now) && old.is_some() {
            (known.said, known.is_held) = (old, true);
        }
        let left = known.left(now);
        (known, left)
    }
}

impl Known {
    fn is_young(&self, now: SystemTime) -> bool {
        now.duration_since(self.since).unwrap_or_default() < STILL
    }

    /// How long until it was left alone for long enough. One that isn't there has
    /// nothing to wait for.
    fn left(&self, now: SystemTime) -> Option<Duration> {
        let still = now.duration_since(self.since).unwrap_or_default();
        (self.said.is_some() && self.is_young(now)).then(|| STILL - still)
    }
}

impl Mark {
    fn of(facts: &Metadata) -> Self {
        Self { length: facts.len(), modified: facts.modified().ok() }
    }
}

/// Opens a file, if this run may, and reads it.
fn read(file: &Path, only: Option<&Path>) -> (Option<Mark>, Option<Result<Arc<Kubeconfig>, Why>>) {
    let mut mark = None;
    let said = (|| {
        let real = file.canonicalize()?;
        if !is_within(&real, only) {
            return Ok(Err(Why::NotThisRuns));
        }
        let facts = std::fs::metadata(&real)?;
        mark = Some(Mark::of(&facts));
        // Opening a pipe would wait for somebody to write into it.
        if !facts.is_file() {
            return Ok(Err(Why::NoFile));
        }
        let mut open = File::open(&real)?;
        // With room to spare, so that no part of it is left behind where the
        // bytes were before they were moved.
        let mut bytes = Zeroizing::new(Vec::with_capacity(facts.len().min(LONGEST) as usize + 64));
        open.by_ref().take(LONGEST + 1).read_to_end(&mut bytes)?;
        // As it is now: written to while it was read, it was changed just now.
        mark = Some(Mark::of(&open.metadata()?));
        if bytes.len() as u64 > LONGEST {
            return Ok(Err(Why::TooLong));
        }
        // Paths in it go on from where it is named, not from where a link leads.
        let folder = file.parent().unwrap_or(file);
        Ok(Kubeconfig::read(bytes, folder).map(Arc::new).map_err(Why::from))
    })();
    match said {
        Ok(said) => (mark, Some(said)),
        Err(error) if is_missing(&error) => (None, None),
        Err(error) => (mark, Some(Err(Why::Refused(error.kind())))),
    }
}

/// Whether `path` leads into `only`, links followed.
fn is_within(path: &Path, only: Option<&Path>) -> bool {
    only.is_none_or(|only| match (path.canonicalize(), only.canonicalize()) {
        (Ok(path), Ok(only)) => path.starts_with(only),
        _ => false,
    })
}

fn is_missing(error: &io::Error) -> bool {
    matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory)
}

/// The first files of a folder, by name; `None` when it isn't one.
fn files_in(path: &Path) -> Option<Vec<PathBuf>> {
    let entries = std::fs::read_dir(path).ok()?;
    let is_shown = |entry: &DirEntry| !entry.file_name().as_encoded_bytes().starts_with(b".");
    let shown = entries.flatten().filter(is_shown).map(|entry| entry.path());
    // They come in no order, so more are taken than are read: but not all of a
    // folder that is no place for kubeconfigs.
    let mut files: Vec<_> = shown.take(100 * MOST_FILES).collect();
    files.sort();
    Some(files.into_iter().filter(|path| path.is_file()).take(MOST_FILES + 1).collect())
}

/// Where `kubectl` looks for a `.kube`: on Windows in three places.
fn homes(environment: &Environment) -> Vec<PathBuf> {
    let named = |name: &str| environment.get(name).map(PathBuf::from);
    let mut homes = vec![named("HOME")];
    if cfg!(windows) {
        let drive = environment.get("HOMEDRIVE").zip(environment.get("HOMEPATH"));
        homes.push(drive.map(|(drive, path)| {
            let mut whole = drive.to_owned();
            whole.push(path);
            whole.into()
        }));
        homes.push(named("USERPROFILE"));
    }
    homes.into_iter().flatten().filter(|home| home.is_absolute()).collect()
}

/// A path as a person writes it. An app stands in no folder that a path could go
/// on from, so one that isn't a full one is none.
pub(crate) fn full(path: &Path, home: &Path) -> Option<PathBuf> {
    let mut parts = path.components();
    let first = parts.next()?.as_os_str();
    let is_home = ["~", "$HOME", "${HOME}"].iter().any(|name| first == *name)
        || cfg!(windows) && first.eq_ignore_ascii_case("%USERPROFILE%");
    let path = if is_home { home.join(parts.as_path()) } else { path.to_owned() };
    path.is_absolute().then(|| path.components().collect())
}

impl From<NotOne> for Why {
    fn from(why: NotOne) -> Self {
        match why {
            NotOne::Broken { line } => Self::Broken { line },
            NotOne::Another => Self::Another,
        }
    }
}

/// Never with anything out of the file: a line that is no YAML may be a token.
impl fmt::Display for Unread {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let file = self.file.display();
        match &self.why {
            Why::NotThisRuns => {
                write!(f, "{file} isn't in this run's own folder, so it isn't read.")
            }
            Why::NoFile => write!(f, "{file} isn't a file that can be read more than once."),
            Why::TooLong => write!(f, "{file} is too long for a kubeconfig."),
            Why::Refused(kind) => write!(f, "{file} couldn't be read: {kind}."),
            Why::Broken { line } => write!(f, "{file} isn't YAML from line {line} on."),
            Why::Another => write!(f, "{file} isn't a kubeconfig."),
            Why::TooMany => {
                write!(f, "Only the first {MOST_FILES} kubeconfigs are read, not {file}.")
            }
        }
    }
}
