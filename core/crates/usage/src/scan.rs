//! The replies in the agents' logs, and how each file is remembered.
//!
//! A log is read from its end backwards until it is older than what was asked
//! for ([`crate::lines`]). What was found stays: the next time only what was
//! written since is read, and when somebody asks for a longer time it goes on
//! from where it stopped. No length is too long for it, and a file that nobody
//! wrote to isn't opened.
//!
//! Only a reply may say that a log is old enough. The other lines aren't in the
//! order of their times, by hours, and one reply is not enough either: a clock
//! that was wrong for a moment leaves one behind.

use std::collections::{HashMap, HashSet};
use std::fs::{self, File, Metadata};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::io;
use std::marker::PhantomData;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::SystemTime;

use crate::lines::{self, Ended, Sizes};
use crate::tokens::Tokens;

/// So many replies in a row are older than what was asked for: so is all that
/// is before them.
const OLD: usize = 8;
/// So much before where a file was read to says whether it is still the same
/// file. The end of a line alone may be like another's: a branch, a version.
const MARK: u64 = 1024;

/// How the lines of an agent are read.
pub(crate) trait Format {
    fn said(line: &[u8]) -> Option<Said>;
}

/// What a line says of usage.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Said {
    Spent(Spent),
    /// From here on this model answers, where a reply doesn't name its own.
    Model(String),
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Spent {
    /// The same wherever this reply is written down again.
    pub id: u64,
    /// Seconds since 1970.
    pub at: u32,
    pub kind: Kind,
    pub model: By,
    pub tokens: Tokens,
}

#[derive(Debug, Clone, PartialEq)]
pub(crate) enum By {
    Model(String),
    /// The one that the line before it names ([`Said::Model`]).
    Context,
    /// An agent talks to itself: nothing to charge it to.
    Nobody,
}

/// An agent may write the same usage in two ways.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Kind {
    Reply,
    /// Codex's older way, beside a running total.
    Counted,
}

/// A number that stands for these.
pub(crate) fn id(of: impl Hash) -> u64 {
    let mut hasher = DefaultHasher::new();
    of.hash(&mut hasher);
    hasher.finish()
}

/// A reply as it is remembered: there are hundreds of thousands in a month.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Reply {
    pub id: u64,
    pub at: u32,
    model: u16,
    pub kind: Kind,
    tokens: [u32; 5],
}

const NOBODY: u16 = 0;
/// Its model stands further up in the file.
const TO_FIND: u16 = u16::MAX;

impl Reply {
    /// One of the model at `model` in a list of them.
    #[cfg(test)]
    pub fn made(id: u64, at: u32, model: Option<usize>, tokens: [u32; 5]) -> Self {
        let model = model.map_or(NOBODY, |place| place as u16 + 1);
        Self { id, at, model, kind: Kind::Reply, tokens }
    }

    pub fn tokens(&self) -> Tokens {
        let [input, output, cache_read, cache_write_5m, cache_write_1h] =
            self.tokens.map(u64::from);
        Tokens { input, output, cache_read, cache_write_5m, cache_write_1h }
    }

    pub fn model_in<'a>(&self, models: &'a [String]) -> Option<&'a str> {
        models.get(usize::from(self.model).checked_sub(1)?).map(String::as_str)
    }

    pub fn with_id(self, id: u64) -> Self {
        Self { id, ..self }
    }

    /// The same reply, written down again: once for each part of its answer,
    /// and the first ones before all of it was counted.
    pub fn merge(&mut self, again: &Self) {
        self.at = self.at.min(again.at);
        for (one, other) in self.tokens.iter_mut().zip(again.tokens) {
            *one = other.max(*one);
        }
        if self.model == NOBODY {
            self.model = again.model;
        }
    }

    /// The same, met on the way back. Whose it is was said the first time, also
    /// that it is nobody's: Codex says a count again after a model was chosen.
    fn is_first_said_by(&mut self, first: Self) {
        let again = std::mem::replace(self, first);
        self.merge(&again);
        self.model = first.model;
    }
}

/// What a file looks like from outside. While it stays the same nobody wrote to
/// it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Stamp {
    pub size: u64,
    modified: Option<SystemTime>,
    /// Another file may have taken its place. Not known on Windows.
    number: u64,
}

impl Stamp {
    pub fn of(data: &Metadata) -> Self {
        #[cfg(unix)]
        let number = std::os::unix::fs::MetadataExt::ino(data);
        #[cfg(not(unix))]
        let number = 0;
        Self { size: data.len(), modified: data.modified().ok(), number }
    }

    pub fn written(&self) -> Option<SystemTime> {
        self.modified
    }

    /// When it was last written to, in seconds since 1970.
    pub fn modified(&self) -> Option<u32> {
        self.modified.and_then(crate::moment::of_disk).map(crate::moment::seconds)
    }
}

/// A log on the disk, as it is now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Listed {
    pub path: PathBuf,
    pub stamp: Stamp,
    /// When it was made: of two that hold the same reply it is the older's.
    pub made: Option<SystemTime>,
}

impl Listed {
    /// `None` for what is no file: opening another thing may never end.
    pub fn at(path: PathBuf) -> Option<Self> {
        // Asked of the file, not of the folder that it is in: there Windows
        // says how long it was when somebody last closed it.
        let data = fs::metadata(&path).ok().filter(Metadata::is_file)?;
        let made = data.created().or_else(|_| data.modified()).ok();
        Some(Self { path, stamp: Stamp::of(&data), made })
    }

    /// When it was last written to, in seconds since 1970.
    pub fn modified(&self) -> Option<u32> {
        self.stamp.modified()
    }

    /// Whether there may be something in it that was written since then. The
    /// disk's clock may be another computer's, and while a program keeps a file
    /// open Windows is late to say that it was written to.
    pub fn may_reach(&self, since: u32) -> bool {
        const LATE: u32 = if cfg!(windows) { 24 * 3600 } else { 3600 };
        self.modified().is_none_or(|modified| modified.saturating_add(LATE) >= since)
    }
}

/// What reading took.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Work {
    pub files: u64,
    pub bytes: u64,
    /// Lines of no use to anybody: too long to be held.
    pub skipped: u64,
}

/// One log, read.
#[derive(Debug, Clone)]
pub(crate) struct Known {
    stamp: Stamp,
    /// Read up to here: the end of its last whole line.
    covered: u64,
    /// Of the bytes before `covered`.
    mark: u64,
    /// Read down to here.
    floor: u64,
    /// All since then is in `replies`.
    since: u32,
    /// The one that was named last.
    model: Option<u16>,
    /// The newest first.
    replies: Vec<Reply>,
}

impl Known {
    fn new(stamp: Stamp) -> Self {
        let replies = Vec::new();
        Self { stamp, covered: 0, mark: 0, floor: 0, since: u32::MAX, model: None, replies }
    }

    fn reaches(&self, since: u32) -> bool {
        self.floor == 0 || self.since <= since
    }

    /// Read down to its first line.
    pub fn is_whole(&self) -> bool {
        self.floor == 0
    }

    /// The newest first.
    pub fn replies(&self) -> &[Reply] {
        &self.replies
    }
}

/// What the beginnings of the files say. It is read once, but for one that didn't
/// say all of it yet: that is read again when somebody wrote to it.
pub(crate) struct Heads<H> {
    known: HashMap<PathBuf, (Stamp, H)>,
    read: fn(&Path) -> H,
    is_all: fn(&H) -> bool,
}

impl<H> Heads<H> {
    pub fn new(read: fn(&Path) -> H, is_all: fn(&H) -> bool) -> Self {
        Self { known: HashMap::new(), read, is_all }
    }

    /// Those of files that are no longer there.
    pub fn forget_all_but<'a>(&mut self, files: impl Iterator<Item = &'a Listed>) {
        let there: HashSet<&Path> = files.map(|file| file.path.as_path()).collect();
        self.known.retain(|path, _| there.contains(path.as_path()));
    }

    pub fn of(&mut self, file: &Listed) -> &H {
        let is_known = |(stamp, head): &(Stamp, H)| {
            let has_grown = stamp.number == file.stamp.number && stamp.size <= file.stamp.size;
            *stamp == file.stamp || has_grown && (self.is_all)(head)
        };
        if !self.known.get(&file.path).is_some_and(is_known) {
            self.known.insert(file.path.clone(), (file.stamp, (self.read)(&file.path)));
        }
        &self.known[&file.path].1
    }
}

/// What [`Reader::read_all`] didn't read.
#[derive(Debug, Default)]
pub(crate) struct Left<'a> {
    pub is_cancelled: bool,
    pub unreadable: Vec<&'a Listed>,
}

/// How a file was read.
#[derive(Debug, PartialEq, Eq)]
enum Outcome {
    Read,
    Cancelled,
}

/// The logs of one agent.
pub(crate) struct Reader<F> {
    known: HashMap<PathBuf, Known>,
    models: Vec<String>,
    pub work: Work,
    pub sizes: Sizes,
    format: PhantomData<fn() -> F>,
}

impl<F: Format> Reader<F> {
    pub fn new() -> Self {
        Self {
            known: HashMap::new(),
            models: Vec::new(),
            work: Work::default(),
            sizes: Sizes::default(),
            format: PhantomData,
        }
    }

    /// Of those that aren't there any more nothing has to be known.
    pub fn forget_all_but<'a>(&mut self, files: impl Iterator<Item = &'a Listed>) {
        let there: HashSet<&Path> = files.map(|file| file.path.as_path()).collect();
        self.known.retain(|path, _| there.contains(path.as_path()));
    }

    /// Reads all of these that may have something since then, and gives each to
    /// `each`.
    pub fn read_all<'a>(
        &mut self,
        files: impl Iterator<Item = &'a Listed>,
        since: u32,
        cancel: &AtomicBool,
        mut each: impl FnMut(&'a Listed, &Known),
    ) -> Left<'a> {
        let mut left = Left::default();
        for file in files.filter(|file| file.may_reach(since)) {
            match self.read(file, since, cancel) {
                Ok(Outcome::Read) => {}
                Ok(Outcome::Cancelled) => {
                    left.is_cancelled = true;
                    break;
                }
                // Removed or moved since it was listed.
                Err(_) if !file.path.exists() => continue,
                // What was read of it before still counts.
                Err(_) => left.unreadable.push(file),
            }
            if let Some(known) = self.known.get(&file.path) {
                each(file, known);
            }
        }
        left
    }

    /// The names that the replies' models stand for ([`Reply::model_in`]).
    pub fn models(&self) -> &[String] {
        &self.models
    }

    /// Reads what is needed to know all that was written in `file` since then.
    /// An error leaves what is known as it is.
    fn read(&mut self, file: &Listed, since: u32, cancel: &AtomicBool) -> io::Result<Outcome> {
        let known = self.known.get(&file.path);
        if known.is_some_and(|known| known.stamp == file.stamp && known.reaches(since)) {
            return Ok(Outcome::Read);
        }
        match self.read_on(file, since, cancel) {
            // It was made shorter while it was read.
            Err(error) if error.kind() == io::ErrorKind::UnexpectedEof => {
                self.read_on(file, since, cancel)
            }
            other => other,
        }
    }

    fn read_on(&mut self, listed: &Listed, since: u32, cancel: &AtomicBool) -> io::Result<Outcome> {
        let mut file = File::open(&listed.path)?;
        // Of the file that is read, which may not be the one that was listed.
        let stamp = Stamp::of(&file.metadata()?);
        self.work.files += 1;
        let mut known = match self.known.get_mut(&listed.path) {
            Some(known) if is_same(&mut file, known, stamp.size)? => {
                std::mem::replace(known, Known::new(stamp))
            }
            _ => Known::new(stamp),
        };
        let read = self.read_both_ways(&mut file, &mut known, stamp, since, cancel);
        self.known.insert(listed.path.clone(), known);
        read
    }

    /// What was written since, and then what is older than what was read.
    fn read_both_ways(
        &mut self,
        file: &mut File,
        known: &mut Known,
        stamp: Stamp,
        since: u32,
        cancel: &AtomicBool,
    ) -> io::Result<Outcome> {
        let end = lines::last_end(file, known.covered..stamp.size, self.sizes)?;
        if end > known.covered {
            let mark = mark(file, end)?;
            let mut newer = Known { covered: end, mark, floor: end, ..Known::new(stamp) };
            if known.covered > 0 {
                match self.down(file, &mut newer, known.covered, since, cancel)? {
                    Ended::Cancelled => return Ok(Outcome::Cancelled),
                    Ended::Beginning => newer.go_on_with(known),
                    // So much was written since that nothing older is asked for.
                    Ended::Enough => newer.since = since,
                }
            }
            *known = newer;
        }
        known.stamp = stamp;
        if !known.reaches(since) || known.waits() {
            // What was read until then stays, and it goes on from there.
            if self.down(file, known, 0, since, cancel)? == Ended::Cancelled {
                return Ok(Outcome::Cancelled);
            }
            known.since = known.since.min(since);
        }
        if known.floor == 0 {
            known
                .replies
                .iter_mut()
                .filter(|it| it.model == TO_FIND)
                .for_each(|it| it.model = NOBODY);
        }
        known.replies.shrink_to_fit();
        Ok(Outcome::Read)
    }

    /// From `known.floor` down to `floor`, or to where it is old enough.
    fn down(
        &mut self,
        file: &mut File,
        known: &mut Known,
        floor: u64,
        since: u32,
        cancel: &AtomicBool,
    ) -> io::Result<Ended> {
        let is_old = |reply: &&Reply| reply.at < since;
        let mut old = known.replies.iter().rev().take_while(is_old).count();
        // From this one on some have a model that is to be found.
        let mut waiting = known.replies.iter().position(|it| it.model == TO_FIND);
        if old >= OLD && waiting.is_none() {
            return Ok(Ended::Enough);
        }
        let from = known.floor;
        let (sizes, models) = (self.sizes, &mut self.models);
        let mut skipped = 0;
        let ended =
            lines::backwards(file, floor..from, sizes, cancel, &mut skipped, |at, line| {
                match F::said(line) {
                    None => {}
                    Some(Said::Model(name)) => {
                        let model = number(models, name);
                        known.model.get_or_insert(model);
                        if let Some(first) = waiting.take() {
                            let those = known.replies[first..].iter_mut();
                            those.filter(|it| it.model == TO_FIND).for_each(|it| it.model = model);
                        }
                    }
                    Some(Said::Spent(spent)) => {
                        let reply = stored(models, spent);
                        match known.replies.last_mut() {
                            Some(last) if last.id == reply.id => last.is_first_said_by(reply),
                            _ => {
                                old = if reply.at < since { old + 1 } else { 0 };
                                known.replies.push(reply);
                            }
                        }
                        if reply.model == TO_FIND {
                            waiting.get_or_insert(known.replies.len() - 1);
                        }
                    }
                }
                known.floor = at;
                let is_enough = old >= OLD && waiting.is_none();
                if is_enough { ControlFlow::Break(()) } else { ControlFlow::Continue(()) }
            })?;
        if ended == Ended::Beginning {
            known.floor = floor;
        }
        self.work.bytes += from - known.floor;
        self.work.skipped += skipped;
        Ok(ended)
    }
}

impl Known {
    fn waits(&self) -> bool {
        self.floor > 0 && self.replies.iter().any(|it| it.model == TO_FIND)
    }

    /// This is what was written behind `older`, all of it.
    fn go_on_with(&mut self, older: &mut Known) {
        let model = older.model.unwrap_or(if older.floor == 0 { NOBODY } else { TO_FIND });
        self.replies.iter_mut().filter(|it| it.model == TO_FIND).for_each(|it| it.model = model);
        self.model = self.model.or(older.model);
        let mut replies = std::mem::take(&mut older.replies);
        // Its parts may stand on both sides of where the file ended.
        if let (Some(last), Some(first)) = (self.replies.last_mut(), replies.first())
            && last.id == first.id
        {
            last.is_first_said_by(*first);
            replies.remove(0);
        }
        self.replies.append(&mut replies);
        (self.floor, self.since) = (older.floor, older.since);
    }
}

fn number(models: &mut Vec<String>, name: String) -> u16 {
    let place = models.iter().position(|it| *it == name).unwrap_or_else(|| {
        models.push(name);
        models.len() - 1
    });
    // Nobody has so many: those beyond are charged to nobody.
    u16::try_from(place + 1).ok().filter(|&number| number != TO_FIND).unwrap_or(NOBODY)
}

fn stored(models: &mut Vec<String>, spent: Spent) -> Reply {
    let Spent { id, at, kind, model, tokens } = spent;
    let model = match model {
        By::Model(name) => number(models, name),
        By::Context => TO_FIND,
        By::Nobody => NOBODY,
    };
    let Tokens { input, output, cache_read, cache_write_5m, cache_write_1h } = tokens;
    let tokens = [input, output, cache_read, cache_write_5m, cache_write_1h];
    // One reply never takes so many.
    let tokens = tokens.map(|count| u32::try_from(count).unwrap_or(u32::MAX));
    Reply { id, at, model, kind, tokens }
}

/// Whether a file goes on from what is known of it. It may have been replaced,
/// even by a longer one, or made shorter and written on.
fn is_same(file: &mut File, known: &Known, size: u64) -> io::Result<bool> {
    Ok(known.covered <= size && mark(file, known.covered)? == known.mark)
}

pub(crate) fn mark(file: &mut File, before: u64) -> io::Result<u64> {
    let mut bytes = Vec::new();
    lines::read_at(file, before.saturating_sub(MARK)..before, &mut bytes)?;
    Ok(id(bytes))
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;
    use std::fs::OpenOptions;
    use std::io::Write;

    use proptest::prelude::*;
    use tempfile::TempDir;

    use super::*;

    static NEVER: AtomicBool = AtomicBool::new(false);

    /// `r <id> <at> <tokens> <model>`, `c` the same of the model that an `m`
    /// before it names. All else says nothing.
    enum Plain {}

    impl Format for Plain {
        fn said(line: &[u8]) -> Option<Said> {
            let line = std::str::from_utf8(line).ok()?;
            let words: Vec<&str> = line.split(' ').collect();
            let spent = |kind, model| {
                let number = |at: usize| words.get(at)?.parse::<u32>().ok();
                let tokens = Tokens { input: number(3)?.into(), ..Tokens::default() };
                let id = number(1)?.into();
                Some(Said::Spent(Spent { id, at: number(2)?, kind, model, tokens }))
            };
            match *words.first()? {
                "r" => spent(Kind::Reply, By::Model((*words.get(4)?).to_owned())),
                "c" => spent(Kind::Counted, By::Context),
                "m" => Some(Said::Model((*words.get(1)?).to_owned())),
                _ => None,
            }
        }
    }

    struct Made {
        folder: TempDir,
        reader: Reader<Plain>,
    }

    impl Made {
        fn new(text: &str) -> Self {
            let mut reader = Reader::new();
            reader.sizes = Sizes { step: 50, longest: 1000 };
            let made = Self { folder: tempfile::tempdir().unwrap(), reader };
            std::fs::write(made.path(), text).unwrap();
            made
        }

        fn path(&self) -> PathBuf {
            self.folder.path().join("log")
        }

        fn write(&self, text: impl AsRef<[u8]>) {
            let mut file = OpenOptions::new().append(true).open(self.path()).unwrap();
            file.write_all(text.as_ref()).unwrap();
        }

        fn read(&mut self, since: u32) -> Outcome {
            let listed = Listed::at(self.path()).unwrap();
            self.reader.read(&listed, since, &NEVER).unwrap()
        }

        /// The tokens since then, by the models.
        fn since(&mut self, since: u32) -> BTreeMap<String, u64> {
            assert_eq!(self.read(since), Outcome::Read);
            let mut all = BTreeMap::new();
            for reply in self.reader.known[&self.path()].replies() {
                if reply.at >= since {
                    let model = reply.model_in(self.reader.models()).unwrap_or("nobody").to_owned();
                    *all.entry(model).or_default() += reply.tokens().total();
                }
            }
            all
        }

        /// The bytes that this read.
        fn bytes(&mut self, then: impl FnOnce(&mut Self)) -> u64 {
            let before = self.reader.work.bytes;
            then(self);
            self.reader.work.bytes - before
        }
    }

    fn is(of: &[(&str, u64)]) -> BTreeMap<String, u64> {
        of.iter().map(|&(model, tokens)| (model.to_owned(), tokens)).collect()
    }

    /// A hundred replies, one a second from 1000 on, of one token each.
    fn hundred() -> String {
        (0..100).map(|n| format!("r {n} {} 1 a\n", 1000 + n)).collect()
    }

    #[test]
    fn only_what_is_asked_for_is_counted_and_little_more_is_read() {
        let mut made = Made::new(&hundred());
        let bytes = made.bytes(|made| assert_eq!(made.since(1090), is(&[("a", 10)])));
        assert!(bytes < 19 * 14, "{bytes}");
        assert_eq!(made.since(1095), is(&[("a", 5)]));
        assert_eq!(made.bytes(|made| drop(made.since(1090))), 0);
        // It goes on from where it stopped.
        let more = made.bytes(|made| assert_eq!(made.since(1050), is(&[("a", 50)])));
        assert!(more < 41 * 14, "{more}");
        let rest = made.bytes(|made| assert_eq!(made.since(0), is(&[("a", 100)])));
        assert_eq!(bytes + more + rest, hundred().len() as u64);
        assert_eq!(made.bytes(|made| drop(made.since(1))), 0);
    }

    #[test]
    fn a_file_that_nobody_wrote_to_is_not_opened() {
        let mut made = Made::new(&hundred());
        made.since(0);
        let files = made.reader.work.files;
        assert_eq!(made.since(0), is(&[("a", 100)]));
        assert_eq!(made.reader.work.files, files);
    }

    #[test]
    fn of_a_file_that_grew_only_the_new_lines_are_read() {
        let mut made = Made::new(&hundred());
        made.since(1050);
        // The last one again, one that is new, and half of another.
        made.write("r 99 1099 1 a\nr 100 1100 1 b\nr 101 11");
        let bytes = made.bytes(|made| assert_eq!(made.since(1050), is(&[("a", 50), ("b", 1)])));
        assert_eq!(bytes, 29);
        made.write("01 5 b\n");
        let bytes = made.bytes(|made| assert_eq!(made.since(1050), is(&[("a", 50), ("b", 6)])));
        assert_eq!(bytes, 15);
        // Touched, and nothing written.
        let file = OpenOptions::new().append(true).open(made.path()).unwrap();
        file.set_modified(SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(5)).unwrap();
        assert_eq!(made.bytes(|made| drop(made.since(1050))), 0);
    }

    /// The parts of a reply say what it took each time, the first ones less.
    #[test]
    fn the_same_reply_counts_once_with_all_that_it_took() {
        let mut made = Made::new("r 1 1000 5 a\nr 1 1001 8 a\n");
        assert_eq!(made.since(0), is(&[("a", 8)]));
        made.write("r 1 1002 9 a\nr 2 1003 1 a\n");
        assert_eq!(made.since(0), is(&[("a", 10)]), "on both sides of where it was read to");
        let replies = made.reader.known[&made.path()].replies().to_vec();
        assert_eq!(replies.iter().map(|reply| reply.at).collect::<Vec<_>>(), [1003, 1000]);
    }

    #[test]
    fn a_file_that_was_replaced_or_made_shorter_is_read_again() {
        let mut made = Made::new(&hundred());
        made.since(0);
        // Longer than before, and another's.
        let other: String = hundred().replace(" 1 a", " 2 b");
        std::fs::write(made.path(), format!("{other}r 500 2000 1 c\n")).unwrap();
        assert_eq!(made.since(0), is(&[("b", 200), ("c", 1)]));
        std::fs::write(made.path(), "r 7 1000 3 a\n").unwrap();
        assert_eq!(made.since(0), is(&[("a", 3)]));
        // Made shorter, and written on past where it was read to.
        std::fs::write(made.path(), "r 8 1000 4 a\nr 9 1001 4 a\nr 10 1002 4 a\n").unwrap();
        assert_eq!(made.since(0), is(&[("a", 12)]));
        std::fs::write(made.path(), "").unwrap();
        assert_eq!(made.since(0), is(&[]));
        made.write("r 11 1000 1 a\n");
        assert_eq!(made.since(0), is(&[("a", 1)]));
    }

    #[test]
    fn one_that_is_shorter_than_it_was_said_to_be_is_read_as_it_is() {
        let mut made = Made::new(&hundred());
        let listed = Listed::at(made.path()).unwrap();
        std::fs::write(made.path(), "r 7 1000 3 a\n").unwrap();
        assert_eq!(made.reader.read(&listed, 0, &NEVER).unwrap(), Outcome::Read);
        assert_eq!(made.since(0), is(&[("a", 3)]));
        std::fs::remove_file(made.path()).unwrap();
        let listed = Listed { stamp: Stamp { size: 1, ..listed.stamp }, ..listed };
        assert!(made.reader.read(&listed, 0, &NEVER).is_err());
        assert_eq!(made.reader.known[&made.path()].replies().len(), 1, "as it was");
        let others: [Listed; 0] = [];
        made.reader.forget_all_but(others.iter());
        made.reader.read_all(others.iter(), 0, &NEVER, |_, _| unreachable!());
        assert!(made.reader.known.is_empty());
    }

    /// Written late and dated early: of the other lines many are, by hours. Of
    /// the replies some, when the clock was wrong.
    #[test]
    fn a_wrong_time_does_not_end_the_reading() {
        let mut made = Made::new("r 1 1000 1 a\nr 2 1001 1 a\n");
        made.write("x 3 5 1 a\n".repeat(50));
        made.write("r 3 5 1 a\nr 4 6 1 a\nr 5 9999 1 a\nr 6 1002 1 a\n");
        assert_eq!(made.since(1000), is(&[("a", 4)]));
    }

    #[test]
    fn a_reply_is_the_models_that_was_named_before_it() {
        let mut made = Made::new("c 0 999 1\nm a\nc 1 1000 1\nc 2 1001 1\nm b\nc 3 1002 1\n");
        assert_eq!(made.since(0), is(&[("nobody", 1), ("a", 2), ("b", 1)]));
        // The new lines name none: it is still the last one.
        made.write("c 4 1003 5\n");
        assert_eq!(made.since(0), is(&[("nobody", 1), ("a", 2), ("b", 6)]));
        made.write("c 5 1004 1\nm c\nc 6 1005 1\n");
        assert_eq!(made.since(0), is(&[("nobody", 1), ("a", 2), ("b", 7), ("c", 1)]));
    }

    /// Codex says its last count again when the limits change, also after
    /// another model was chosen.
    #[test]
    fn a_reply_that_is_said_again_is_still_the_first_models() {
        let mut made = Made::new("m a\nc 1 1000 1\nm b\nc 1 1001 1\nc 2 1002 5\n");
        assert_eq!(made.since(0), is(&[("a", 1), ("b", 5)]));
        // Where it was read to stands between the two.
        made.write("m c\nc 2 1003 5\nc 3 1004 7\n");
        assert_eq!(made.since(0), is(&[("a", 1), ("b", 5), ("c", 7)]));
        let mut made = Made::new("m a\nc 1 1000 1\nm b\nc 1 1001 1\n");
        assert_eq!(made.since(1001), is(&[]), "it was used before then");
    }

    /// Nobody's is said the first time too: no model was named before it. So it
    /// stays, whether the file is read in one go or was read in between.
    #[test]
    fn a_reply_before_any_model_is_nobodys_however_often_it_is_said() {
        let (before, again) = ("c 1 1000 1\nm b\n", "c 1 1001 1\nc 2 1002 5\n");
        let expected = is(&[("nobody", 1), ("b", 5)]);
        assert_eq!(Made::new(&format!("{before}{again}")).since(0), expected);
        let mut made = Made::new(before);
        assert_eq!(made.since(0), is(&[("nobody", 1)]));
        made.write(again);
        assert_eq!(made.since(0), expected);
    }

    /// All that is asked for was read, but not whose it is.
    #[test]
    fn it_goes_on_until_the_model_is_found() {
        let old: String = (0..50).map(|n| format!("c {n} {} 1\n", 1000 + n)).collect();
        let mut made = Made::new(&format!("m a\n{old}c 50 2000 1\n"));
        assert_eq!(made.since(2000), is(&[("a", 1)]));
        assert!(made.reader.known[&made.path()].is_whole());
    }

    #[test]
    fn a_reading_that_was_cancelled_goes_on_from_there() {
        let mut made = Made::new(&hundred());
        let listed = Listed::at(made.path()).unwrap();
        let cancelled = AtomicBool::new(true);
        assert_eq!(made.reader.read(&listed, 0, &cancelled).unwrap(), Outcome::Cancelled);
        assert_eq!(made.since(1090), is(&[("a", 10)]));
        assert_eq!(made.reader.read(&listed, 0, &cancelled).unwrap(), Outcome::Cancelled);
        assert_eq!(made.bytes(|made| assert_eq!(made.since(1090), is(&[("a", 10)]))), 0);
        assert_eq!(made.since(0), is(&[("a", 100)]));
        made.write("r 100 1100 1 a\n");
        let listed = Listed::at(made.path()).unwrap();
        assert_eq!(made.reader.read(&listed, 0, &cancelled).unwrap(), Outcome::Cancelled);
        assert_eq!(made.since(0), is(&[("a", 101)]));
    }

    #[test]
    fn much_more_than_was_asked_for_was_written_since() {
        let mut made = Made::new("r 900 10 1 a\nr 901 11 1 a\n");
        made.since(0);
        made.write(hundred());
        assert_eq!(made.since(1095), is(&[("a", 5)]));
        assert_eq!(made.since(0), is(&[("a", 102)]), "and what was known before is found again");
    }

    #[test]
    fn what_is_no_file_is_never_opened() {
        let folder = tempfile::tempdir().unwrap();
        assert!(Listed::at(folder.path().to_owned()).is_none());
        assert!(Listed::at(folder.path().join("none")).is_none());
        #[cfg(unix)]
        {
            let pipe = folder.path().join("pipe");
            let made = std::process::Command::new("mkfifo").arg(&pipe).status().unwrap();
            assert!(made.success());
            assert!(Listed::at(pipe).is_none());
        }
    }

    #[derive(Debug, Clone)]
    enum Step {
        /// Lines, and how many bytes of the last one are still missing.
        Write(Vec<(u8, bool)>, usize),
        Read(u32),
    }

    fn steps() -> impl Strategy<Value = Vec<Step>> {
        let line = (0u8..6, any::<bool>());
        let step = prop_oneof![
            (proptest::collection::vec(line, 1..30), 0usize..12)
                .prop_map(|(lines, missing)| Step::Write(lines, missing)),
            (0u32..200).prop_map(Step::Read),
        ];
        proptest::collection::vec(step, 1..12)
    }

    /// What one finds who reads the whole lines from the beginning.
    fn forwards(text: &str, since: u32) -> BTreeMap<String, u64> {
        let mut model = "nobody";
        let mut whose = BTreeMap::new();
        for line in text[..text.rfind('\n').map_or(0, |at| at + 1)].lines() {
            let words: Vec<&str> = line.split(' ').collect();
            match words[0] {
                "m" => model = words[1],
                "x" => {}
                kind => {
                    let at: u32 = words[2].parse().unwrap();
                    // Said again, it is still the first one's.
                    whose.entry(at).or_insert(if kind == "r" { "a" } else { model });
                }
            }
        }
        let mut all = BTreeMap::new();
        for (_, model) in whose.range(since..) {
            *all.entry((*model).to_owned()).or_default() += 1;
        }
        all
    }

    proptest! {
        /// However a file grew and in whatever order the times were asked for.
        #[test]
        fn it_is_as_if_read_forwards(steps in steps()) {
            let mut made = Made::new("");
            let (mut text, mut written, mut n) = (String::new(), 0, 0u32);
            for step in steps {
                match step {
                    Step::Write(lines, missing) => {
                        for (what, is_new) in lines {
                            n += u32::from(is_new);
                            text += &match what {
                                0 => "x something else\n".to_owned(),
                                1 => format!("m model{}\n", n % 3),
                                _ if n % 2 == 0 => format!("c {n} {n} 1\n"),
                                _ => format!("r {n} {n} 1 a\n"),
                            };
                        }
                        let end = text.len().saturating_sub(missing).max(written);
                        made.write(&text[written..end]);
                        written = end;
                    }
                    Step::Read(since) => {
                        prop_assert_eq!(made.since(since), forwards(&text[..written], since));
                    }
                }
            }
        }
    }
}
