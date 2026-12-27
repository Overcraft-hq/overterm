//! The one walk under every figure: a folder and all that is in it, from the
//! disk, by as few questions as each system allows.
//!
//! A link is an entry and never followed, but for the folder that the person
//! named. What is on another disk is a row and not looked into. What is in the
//! cloud is not fetched. What can't be read is said to be so.
//!
//! It takes the thread for as long as it takes, up to its [`Limits`], and asks
//! every few thousand entries whether it is still wanted.

use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use jiff::Timestamp;

use crate::shared::{self, Member, Shared};
use crate::system::{Entry, Files, Kind, Look, Os, Reader, Trouble};
use crate::tree::{FILES_OF_A_FOLDER, File, Folder, Identity, KEPT_FROM, Scan, Smaller};

/// Where a walk stops by itself. What it has by then is said to be a part.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    pub time: Duration,
    pub entries: u64,
    pub depth: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Self { time: Duration::from_secs(180), entries: 8_000_000, depth: 48 }
    }
}

impl Limits {
    /// A checkout's.
    pub const CHECKOUT: Self =
        Self { time: Duration::from_secs(60), entries: 2_000_000, depth: 48 };
    /// A cache's, of which only the sum is wanted: no folder of it is kept, so
    /// it may go as deep as a path can.
    pub const CACHE: Self =
        Self { time: Duration::from_secs(60), entries: 2_000_000, depth: 4_096 };
}

/// Nobody wanted it any more.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Stopped;

/// How far it is, told now and then; the answer is whether to go on.
pub type Going<'a> = &'a mut dyn FnMut(Seen) -> ControlFlow<()>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Seen {
    pub files: u64,
    pub size: u64,
}

/// So many entries lie between two times that it is asked and told.
const STEP: u64 = 4_096;

/// Folders of the home that macOS asks the person about, or refuses without a
/// word, when a program lists them.
const PROTECTED: [&str; 24] = [
    "Desktop",
    "Documents",
    "Downloads",
    "Pictures",
    "Movies",
    "Music",
    ".Trash",
    "Library/Mobile Documents",
    "Library/CloudStorage",
    "Library/Containers",
    "Library/Group Containers",
    "Library/Mail",
    "Library/Messages",
    "Library/Safari",
    "Library/Calendars",
    "Library/Application Support/AddressBook",
    "Library/Application Support/CallHistoryDB",
    "Library/Application Support/com.apple.TCC",
    "Library/HomeKit",
    "Library/IdentityServices",
    "Library/Metadata/CoreSpotlight",
    "Library/Suggestions",
    "Library/Cookies",
    "Library/Reminders",
];

/// The folders of the home that a scan leaves alone and says so, unless it
/// starts in one. Only macOS has them.
pub fn protected(os: Os, home: &Path) -> Vec<PathBuf> {
    match os {
        Os::Mac => PROTECTED.iter().map(|folder| home.join(folder)).collect(),
        Os::Linux | Os::Windows => Vec::new(),
    }
}

/// What a scan that left them alone calls them: `Desktop`, `iCloud Drive`.
pub fn spoken(passed_over: &[PathBuf], home: &Path) -> Vec<String> {
    let said = |path: &PathBuf| match path.strip_prefix(home) {
        Ok(inside) if inside == Path::new("Library/Mobile Documents") => "iCloud Drive".to_owned(),
        Ok(inside) if inside == Path::new("Library/CloudStorage") => "cloud folders".to_owned(),
        Ok(inside) => crate::text::shown(&inside.to_string_lossy()),
        Err(_) => crate::text::path(path, home),
    };
    passed_over.iter().map(said).collect()
}

/// Never looked into, wherever a scan starts: other disks by another way, and
/// what is no file at all.
fn excluded(os: Os) -> &'static [&'static str] {
    match os {
        Os::Mac => &["/Volumes", "/System/Volumes", "/dev", "/net", "/home", "/private/var/vm"],
        Os::Linux => &["/proc", "/sys", "/dev", "/run"],
        Os::Windows => &[],
    }
}

/// Walks `root`. `apart` are the folders to leave alone, unless it starts in
/// one of them.
pub fn scan(
    files: &dyn Files,
    os: Os,
    root: &Path,
    apart: &[PathBuf],
    limits: Limits,
    going: Going,
) -> Result<Scan, Stopped> {
    let mut met = Met::default();
    let walk = Walk {
        excluded: excluded(os).iter().map(PathBuf::from).collect(),
        apart: apart.iter().filter(|folder| !root.starts_with(folder)).cloned().collect(),
        ..Walk::new(files, limits, Some(Shared::default()), going, &mut met)
    };
    let mut scan = walk.run(root)?;
    shared::annotate(&mut scan);
    Ok(scan)
}

/// What some paths hold together.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Total {
    pub size: u64,
    pub files: u64,
    /// What removing all of them gives back: a file with a name outside them
    /// stays. A package manager's store has thousands of those.
    pub frees: u64,
    /// It came to a bound: at least this much.
    pub is_partial: bool,
    /// So many folders and files couldn't be read: at least this much too.
    pub unreadable: u64,
}

impl Total {
    pub fn is_at_least(&self) -> bool {
        self.is_partial || self.unreadable > 0
    }
}

/// The size of `paths` together, a file with several names once in all of
/// them. `None` when none of them is there.
pub fn total(
    files: &dyn Files,
    paths: &[PathBuf],
    limits: Limits,
    going: Going,
) -> Result<Option<Total>, Stopped> {
    let start = Instant::now();
    let mut total = Total::default();
    let mut met = Met { asks_names: true, ..Met::default() };
    let mut is_there = false;
    for path in paths {
        let Ok(look) = files.look(path) else { continue };
        is_there = true;
        if look.kind != Kind::Folder {
            total.size += look.size;
            total.files += 1;
            continue;
        }
        let limits = Limits {
            time: limits.time.saturating_sub(start.elapsed()),
            entries: limits.entries.saturating_sub(total.files).max(1),
            ..limits
        };
        let mut told = |seen: Seen| {
            going(Seen { files: total.files + seen.files, size: total.size + seen.size })
        };
        let scan = Walk::new(files, limits, None, &mut told, &mut met).run(path)?;
        total.size += scan.root.size;
        total.files += scan.root.file_count;
        total.unreadable += scan.unreadable;
        if scan.is_partial {
            total.is_partial = true;
            break;
        }
    }
    let held: u64 =
        met.linked.values().filter(|file| file.seen < file.names).map(|file| file.size).sum();
    total.frees = total.size.saturating_sub(held);
    Ok(is_there.then_some(total))
}

/// A file with several names.
struct Linked {
    size: u64,
    names: u64,
    /// So many of them were met.
    seen: u64,
}

/// What was met so far, in all folders walked together.
#[derive(Default)]
struct Met {
    linked: HashMap<Identity, Linked>,
    /// Where a listing doesn't say how many names a file has: the folder that
    /// each was first met in. One that is met again has two at least.
    once: HashMap<Identity, u32>,
    folders: Vec<Arc<Path>>,
    /// Every file is asked, not only one that is met again.
    asks_names: bool,
}

/// A folder of which not all is seen yet.
struct Open {
    folder: Folder,
    /// Those in it that are still to be walked.
    below: std::vec::IntoIter<(OsString, Look, bool)>,
}

struct Walk<'a> {
    files: &'a dyn Files,
    reader: Box<dyn Reader + 'a>,
    excluded: HashSet<PathBuf>,
    apart: HashSet<PathBuf>,
    /// The folder that is looked at.
    path: PathBuf,
    open: Vec<Open>,
    volume: u64,
    passed_over: Vec<PathBuf>,
    done: Option<Folder>,
    count: Count<'a>,
}

/// What is counted as the files go by.
struct Count<'a> {
    limits: Limits,
    start: Instant,
    going: Going<'a>,
    is_stopped: bool,
    is_partial: bool,
    entries: u64,
    seen: Seen,
    met: &'a mut Met,
    /// `None`: not asked for.
    shared: Option<Shared>,
    top: Vec<(OsString, u64)>,
    unreadable: u64,
    in_the_cloud: u64,
}

impl Count<'_> {
    /// Whether one more entry may be looked at.
    fn goes_on(&mut self) -> bool {
        if self.entries.is_multiple_of(STEP) {
            self.is_stopped |= (self.going)(self.seen).is_break();
            self.is_partial |= self.start.elapsed() >= self.limits.time;
        }
        self.is_partial |= self.entries >= self.limits.entries;
        self.entries += 1;
        !self.is_partial && !self.is_stopped
    }
}

impl<'a> Walk<'a> {
    fn new(
        files: &'a dyn Files,
        limits: Limits,
        shared: Option<Shared>,
        going: Going<'a>,
        met: &'a mut Met,
    ) -> Self {
        let count = Count {
            limits,
            start: Instant::now(),
            going,
            is_stopped: false,
            is_partial: false,
            entries: 0,
            seen: Seen::default(),
            met,
            shared,
            top: Vec::new(),
            unreadable: 0,
            in_the_cloud: 0,
        };
        Self {
            files,
            reader: files.reader(),
            excluded: HashSet::new(),
            apart: HashSet::new(),
            path: PathBuf::new(),
            open: Vec::new(),
            volume: 0,
            passed_over: Vec::new(),
            done: None,
            count,
        }
    }

    fn run(mut self, root: &Path) -> Result<Scan, Stopped> {
        self.path = root.to_owned();
        let name = root.file_name().unwrap_or(root.as_os_str()).to_owned();
        let look = self.files.look_through(root).ok().filter(|look| look.kind == Kind::Folder);
        match look {
            Some(look) => {
                self.volume = look.identity.volume;
                let tells = self.count.shared.is_none() || self.reader.tells_sharing(root);
                if let Some(shared) = self.count.shared.as_mut().filter(|_| !tells) {
                    shared.unknown();
                }
                self.enter(name, &look);
            }
            None => {
                self.count.unreadable += 1;
                self.done = Some(Folder { name, is_unreadable: true, ..Folder::default() });
            }
        }
        while let Some(open) = self.open.last_mut() {
            if self.count.is_stopped {
                return Err(Stopped);
            }
            let next = if self.count.is_partial { None } else { open.below.next() };
            match next {
                Some((name, look, is_mount)) => self.folder(name, &look, is_mount),
                None => self.close(),
            }
        }
        if (self.count.going)(self.count.seen).is_break() {
            return Err(Stopped);
        }
        self.passed_over.sort();
        let folder = self.done.unwrap_or_default();
        Ok(Scan {
            path: root.to_owned(),
            is_partial: self.count.is_partial || folder.is_cut,
            root: folder,
            unreadable: self.count.unreadable,
            at: Timestamp::now(),
            passed_over: self.passed_over,
            shared: self.count.shared.unwrap_or_default(),
            top: self.count.top,
            in_the_cloud: self.count.in_the_cloud,
        })
    }

    /// One that lies in the folder that is open.
    fn folder(&mut self, name: OsString, look: &Look, is_mount: bool) {
        self.path.push(&name);
        if self.excluded.contains(&self.path) {
            // Not even a row.
        } else if self.apart.contains(&self.path) {
            self.passed_over.push(self.path.clone());
        } else if is_mount || look.identity.volume != self.volume {
            let identity = Some(look.identity);
            self.settle(Folder { name, identity, is_other_volume: true, ..Folder::default() });
        } else if self.open.len() > self.count.limits.depth {
            // Those beside it are walked all the same.
            if let Some(open) = self.open.last_mut() {
                open.folder.is_cut = true;
            }
        } else if look.is_in_the_cloud {
            self.count.in_the_cloud += 1;
        } else if self.enter(name, look) {
            return;
        }
        self.path.pop();
    }

    /// Lists a folder: its files are counted at once, the folders in it wait.
    /// `false`: it isn't there any more.
    fn enter(&mut self, name: OsString, look: &Look) -> bool {
        let is_top = self.open.is_empty();
        // What the folder itself takes: nothing on APFS, a block or more
        // elsewhere. Beside what is listed, so that the rows add up.
        let mut folder = Folder {
            name,
            identity: Some(look.identity),
            size: look.size,
            smaller: Smaller { count: 0, size: look.size },
            ..Folder::default()
        };
        let mut below = Vec::new();
        let (reader, path, count) = (&*self.reader, &*self.path, &mut self.count);
        let mut here = Here { reader, path, is_top, shared: None, index: None };
        let listed = reader.list(path, is_top, &mut |entries| {
            for entry in entries {
                if !count.goes_on() {
                    folder.is_cut = true;
                    return ControlFlow::Break(());
                }
                match entry.look.kind {
                    Kind::Folder => below.push((entry.name.clone(), entry.look, entry.is_mount)),
                    Kind::File => here.file(count, &mut folder, entry),
                    Kind::Link | Kind::Other => {}
                }
            }
            ControlFlow::Continue(())
        });
        match listed {
            Ok(unread) => self.count.unreadable += unread,
            // It went while the others were read, and what it had with it.
            Err(Trouble::Gone) if !is_top => return false,
            Err(Trouble::InTheCloud) => self.count.in_the_cloud += 1,
            Err(Trouble::Gone | Trouble::Refused) => {
                self.count.unreadable += 1;
                folder.is_unreadable = true;
            }
        }
        self.count.seen.size += look.size;
        self.open.push(Open { folder, below: below.into_iter() });
        true
    }

    /// The folder that is open has all that will be seen of it.
    fn close(&mut self) {
        let Some(Open { mut folder, below }) = self.open.pop() else { return };
        // Cut short with some of its folders not walked.
        folder.is_cut |= below.len() > 0;
        fold(&mut folder);
        folder.folders.sort_by_key(|child| Reverse(child.size));
        self.settle(folder);
        self.path.pop();
    }

    /// Adds a folder to the one that it lies in.
    fn settle(&mut self, folder: Folder) {
        let is_top = self.open.len() == 1;
        let Some(open) = self.open.last_mut() else {
            self.done = Some(folder);
            return;
        };
        if is_top {
            self.count.top.push((folder.name.clone(), folder.size));
        }
        let parent = &mut open.folder;
        parent.size += folder.size;
        parent.file_count += folder.file_count;
        parent.newest = parent.newest.max(folder.newest);
        parent.is_cut |= folder.is_cut;
        parent.unreadable_below += folder.unreadable_below + u64::from(folder.is_unreadable);
        let is_row = folder.is_other_volume || (folder.is_unreadable && is_top);
        if folder.size >= KEPT_FROM || is_row {
            parent.folders.push(folder);
        } else {
            parent.smaller.count += 1;
            parent.smaller.size += folder.size;
        }
    }
}

/// Keeps the largest files by name and counts the rest.
fn fold(folder: &mut Folder) {
    folder.files.sort_by_key(|file| Reverse(file.size));
    for file in folder.files.drain(FILES_OF_A_FOLDER.min(folder.files.len())..) {
        folder.smaller.count += 1;
        folder.smaller.size += file.size;
    }
}

/// The folder that is being listed.
struct Here<'a> {
    reader: &'a dyn Reader,
    path: &'a Path,
    is_top: bool,
    /// Its path, once one of its files shares something.
    shared: Option<Arc<Path>>,
    /// Its place in [`Met::folders`].
    index: Option<usize>,
}

impl Here<'_> {
    fn file(&mut self, count: &mut Count, folder: &mut Folder, entry: &Entry) {
        let look = &entry.look;
        folder.file_count += 1;
        folder.newest = folder.newest.max(Some(look.changed));
        count.in_the_cloud += u64::from(look.is_in_the_cloud);
        let size = if self.is_met(count, entry) { 0 } else { look.size };
        if size > 0 && entry.may_share && !look.is_in_the_cloud {
            self.shares(count, entry);
        }
        count.seen.files += 1;
        count.seen.size += size;
        folder.size += size;
        if self.is_top {
            count.top.push((entry.name.clone(), size));
        }
        if size < KEPT_FROM {
            folder.smaller.count += 1;
            folder.smaller.size += size;
            return;
        }
        folder.files.push(File { name: entry.name.clone(), size, identity: look.identity });
        // A folder may have a million of them.
        if folder.files.len() >= FILES_OF_A_FOLDER * 32 {
            fold(folder);
        }
    }

    /// Whether it was counted by another of its names. Notes this one of a file
    /// that has several.
    fn is_met(&mut self, count: &mut Count, entry: &Entry) -> bool {
        let look = &entry.look;
        let mut first = None;
        let known = count.met.linked.get(&look.identity).map(|file| file.names);
        let names = match look.names.or(known) {
            Some(names) => names,
            None if count.met.asks_names => self.names(entry).unwrap_or(1),
            None => {
                let met = &mut *count.met;
                let index = *self.index.get_or_insert_with(|| {
                    met.folders.push(self.path.into());
                    met.folders.len() - 1
                });
                let before = met.once.insert(look.identity, index as u32);
                first = before.map(|before| met.folders[before as usize].clone());
                // Of one that is met again, two are here at least.
                if first.is_some() { self.names(entry).unwrap_or(2).max(2) } else { 1 }
            }
        };
        if names < 2 {
            return false;
        }
        let file = Linked { size: look.size, names, seen: 0 };
        count.met.linked.entry(look.identity).or_insert(file).seen +=
            1 + u64::from(first.is_some());
        let is_met = known.is_some() || first.is_some();
        if let Some(shared) = &mut count.shared {
            if let Some(first) = &first {
                shared.link(look.identity, look.size, names, first);
            }
            shared.link(look.identity, look.size, names, &self.folder());
        }
        is_met
    }

    fn names(&self, entry: &Entry) -> Option<u64> {
        self.reader.names(&self.path.join(&entry.name))
    }

    fn folder(&mut self) -> Arc<Path> {
        self.shared.get_or_insert_with(|| self.path.into()).clone()
    }

    fn shares(&mut self, count: &mut Count, entry: &Entry) {
        let Some(shared) = &mut count.shared else { return };
        let file = self.path.join(&entry.name);
        let Some(sharing) = self.reader.sharing(&file, &entry.look) else { return };
        let member = Member {
            folder: self.folder(),
            size: entry.look.size,
            own: sharing.own.min(entry.look.size),
            is_whole: sharing.is_whole,
        };
        shared.clone_of(sharing.family, sharing.count, member);
    }
}

#[cfg(test)]
mod tests;
