use std::collections::{BTreeMap, HashMap};
use std::ffi::OsStr;
use std::io;
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::fs::inotify::{self, CreateFlags, ReadFlags, WatchFlags};
use rustix::io::Errno;

use super::{Change, Detail, Item, Pending, Skip, Watch, WatchError};

type Tell = Box<dyn FnMut(Vec<Change>) + Send>;

pub(super) struct System {
    stopped: Arc<AtomicBool>,
    /// Closed with this, which wakes the thread.
    _ring: OwnedFd,
}

impl System {
    pub(super) fn start(
        roots: Vec<PathBuf>,
        watch: &Watch,
        tell: Tell,
    ) -> Result<Self, WatchError> {
        let queue = inotify::init(CreateFlags::CLOEXEC | CreateFlags::NONBLOCK).map_err(
            |error| match error {
                Errno::MFILE => WatchError::TooManyWatchers,
                error => WatchError::Failed(error.to_string()),
            },
        )?;
        let failed = |error: io::Error| WatchError::Failed(error.to_string());
        let (stop, ring) = io::pipe().map_err(failed)?;
        let stopped = Arc::new(AtomicBool::new(false));
        let mut tree = Tree {
            queue,
            roots,
            detail: watch.detail,
            skip: watch.skip.clone(),
            paths: HashMap::new(),
            numbers: BTreeMap::new(),
            pending: Pending::default(),
            #[cfg(test)]
            most_folders: watch.most_folders,
        };
        for root in tree.roots.clone() {
            tree.add(&root, false)?;
        }
        let latency = watch.latency;
        let listener =
            Listener { tree, stop: stop.into(), stopped: stopped.clone(), latency, tell };
        std::thread::Builder::new()
            .name("overterm-watch".to_owned())
            .spawn(move || listener.listen())
            .map_err(failed)?;
        Ok(Self { stopped, _ring: ring.into() })
    }
}

impl Drop for System {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
    }
}

/// The watched folders. `paths` and `numbers` are each other's reverse.
struct Tree {
    queue: OwnedFd,
    roots: Vec<PathBuf>,
    detail: Detail,
    skip: Option<Skip>,
    paths: HashMap<i32, PathBuf>,
    /// Sorted, a folder's subfolders right behind it.
    numbers: BTreeMap<PathBuf, i32>,
    pending: Pending,
    #[cfg(test)]
    most_folders: usize,
}

/// The system's limit, for the message.
fn limit() -> Option<u64> {
    std::fs::read_to_string("/proc/sys/fs/inotify/max_user_watches").ok()?.trim().parse().ok()
}

impl Tree {
    /// Watches `top` and all below it. `found`: it came while its parent was
    /// watched, so what is in it is told as created, for it may have come
    /// before the watch.
    ///
    /// An error only for the limit, or for a root itself; anything else that
    /// can't be watched is [`Change::Unwatched`].
    fn add(&mut self, top: &Path, found: bool) -> Result<(), WatchError> {
        let is_root = self.roots.iter().any(|root| root == top);
        let what = WatchFlags::CREATE
            | WatchFlags::DELETE
            | WatchFlags::MOVED_FROM
            | WatchFlags::MOVED_TO
            | WatchFlags::MODIFY
            | WatchFlags::ATTRIB
            | WatchFlags::DELETE_SELF
            | WatchFlags::MOVE_SELF
            | WatchFlags::ONLYDIR
            | WatchFlags::DONT_FOLLOW
            | WatchFlags::EXCL_UNLINK;
        let mut folders = vec![top.to_owned()];
        while let Some(folder) = folders.pop() {
            if folder != top && self.skip.as_ref().is_some_and(|skip| skip(&folder)) {
                continue;
            }
            // Watched first, listed after: what comes in between is seen
            // twice, never missed.
            let number = match self.watch(&folder, what) {
                Ok(number) => number,
                Err(Errno::NOSPC) => {
                    return Err(WatchError::TooManyFolders { root: folder, limit: limit() });
                }
                Err(error) if is_root && folder == top => {
                    return Err(WatchError::Root { root: folder, why: error.to_string() });
                }
                // Gone again, or not a folder any more.
                Err(Errno::NOENT | Errno::NOTDIR) => continue,
                Err(error) => {
                    self.pending.unwatched.insert(folder, error.to_string());
                    continue;
                }
            };
            // The same folder under another name: it was moved, and the news
            // of that is still in the queue.
            if let Some(before) = self.paths.insert(number, folder.clone()) {
                self.numbers.remove(&before);
            }
            self.numbers.insert(folder.clone(), number);
            let entries = match std::fs::read_dir(&folder) {
                Ok(entries) => entries,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => {
                    self.pending.unwatched.insert(folder, error.to_string());
                    continue;
                }
            };
            for entry in entries.flatten() {
                let is_folder = entry.file_type().is_ok_and(|kind| kind.is_dir());
                if found {
                    let item = Item { created: true, ..Item::new(entry.path(), is_folder) };
                    self.pending.add(self.detail, item, &self.roots);
                }
                if is_folder {
                    folders.push(entry.path());
                }
            }
        }
        Ok(())
    }

    fn watch(&self, folder: &Path, what: WatchFlags) -> Result<i32, Errno> {
        #[cfg(test)]
        if self.numbers.len() >= self.most_folders {
            return Err(Errno::NOSPC);
        }
        inotify::add_watch(&self.queue, folder, what)
    }

    /// The same, later: there is nobody to give an error to but the listener.
    fn add_later(&mut self, folder: &Path, found: bool) {
        if self.skip.as_ref().is_some_and(|skip| skip(folder))
            && !self.roots.iter().any(|root| root == folder)
        {
            return;
        }
        if let Err(error) = self.add(folder, found) {
            // From the folder that came: some below it may be watched.
            self.pending.unwatched.insert(folder.to_owned(), error.to_string());
        }
    }

    fn remove(&mut self, folder: &Path) {
        let below: Vec<(PathBuf, i32)> = self
            .numbers
            .range(folder.to_owned()..)
            .take_while(|(path, _)| path.starts_with(folder))
            .map(|(path, number)| (path.clone(), *number))
            .collect();
        for (path, number) in below {
            // Already gone with its folder, most often.
            let _ = inotify::remove_watch(&self.queue, number);
            self.numbers.remove(&path);
            self.paths.remove(&number);
        }
    }

    /// Reads what the queue has now. False when it can't be read any more.
    fn read(&mut self) -> bool {
        let mut buffer = [const { MaybeUninit::<u8>::uninit() }; 16 << 10];
        // Own numbers, so that handling an event may change the tree.
        let mut events = Vec::new();
        let mut reader = inotify::Reader::new(self.queue.as_fd(), &mut buffer);
        let mut is_fine = true;
        loop {
            match reader.next() {
                Ok(event) => {
                    let name =
                        event.file_name().map(|name| OsStr::from_bytes(name.to_bytes()).to_owned());
                    events.push((event.wd(), event.events(), name));
                }
                Err(Errno::INTR) => {}
                Err(Errno::AGAIN) => break,
                Err(_) => {
                    is_fine = false;
                    break;
                }
            }
            if reader.is_buffer_empty() {
                break;
            }
        }
        for (number, flags, name) in events {
            self.hear(number, flags, name.as_deref());
        }
        is_fine
    }

    fn hear(&mut self, number: i32, flags: ReadFlags, name: Option<&OsStr>) {
        if flags.contains(ReadFlags::QUEUE_OVERFLOW) {
            // Folders that came are among what was lost: all of it anew.
            for root in self.roots.clone() {
                self.remove(&root);
                self.add_later(&root, false);
                self.pending.rescans.insert(root);
            }
            return;
        }
        // One of a watch that was removed.
        let Some(folder) = self.paths.get(&number).cloned() else { return };
        let is_root = self.roots.contains(&folder);
        if flags.intersects(
            ReadFlags::DELETE_SELF | ReadFlags::MOVE_SELF | ReadFlags::UNMOUNT | ReadFlags::IGNORED,
        ) {
            // Of any other folder its parent tells, but not of an unmounted
            // one, whose parent is there on another disk.
            if is_root {
                self.remove(&folder);
                self.roots.retain(|root| *root != folder);
                self.pending.gone.insert(folder);
            } else if flags.contains(ReadFlags::UNMOUNT) {
                self.remove(&folder);
                self.pending.rescans.insert(folder);
            }
            return;
        }
        let is_folder = flags.contains(ReadFlags::ISDIR);
        // The folder's own attributes come without a name.
        let path = match name {
            Some(name) => folder.join(name),
            None if is_root => folder,
            None => return,
        };
        let item = Item {
            created: flags.contains(ReadFlags::CREATE),
            removed: flags.contains(ReadFlags::DELETE),
            modified: flags.contains(ReadFlags::MODIFY),
            renamed: flags.intersects(ReadFlags::MOVED_FROM | ReadFlags::MOVED_TO),
            metadata: flags.contains(ReadFlags::ATTRIB),
            ..Item::new(path.clone(), is_folder)
        };
        if is_folder
            && !item.came_or_went()
            && self.skip.as_ref().is_some_and(|skip| skip(&path))
            && !self.roots.contains(&path)
        {
            return;
        }
        self.pending.add(self.detail, item, &self.roots);
        if is_folder {
            if flags.intersects(ReadFlags::DELETE | ReadFlags::MOVED_FROM) {
                self.remove(&path);
            }
            if flags.intersects(ReadFlags::CREATE | ReadFlags::MOVED_TO) {
                self.add_later(&path, true);
            }
        }
    }
}

struct Listener {
    tree: Tree,
    stop: OwnedFd,
    stopped: Arc<AtomicBool>,
    latency: Duration,
    tell: Tell,
}

impl Listener {
    fn listen(mut self) {
        // As FSEvents without its delay: at once after a quiet time, then no
        // more often than the latency.
        let mut not_before = Instant::now();
        loop {
            let now = Instant::now();
            if !self.tree.pending.is_empty() && now >= not_before {
                if self.stopped.load(Ordering::Acquire) {
                    return;
                }
                (self.tell)(self.tree.pending.take());
                not_before = Instant::now() + self.latency;
            }
            let left = (!self.tree.pending.is_empty()).then(|| {
                let left = not_before.saturating_duration_since(Instant::now());
                Timespec {
                    tv_sec: left.as_secs().cast_signed(),
                    tv_nsec: left.subsec_nanos().into(),
                }
            });
            let mut watched = [
                PollFd::from_borrowed_fd(self.tree.queue.as_fd(), PollFlags::IN),
                PollFd::from_borrowed_fd(self.stop.as_fd(), PollFlags::IN),
            ];
            let _ = poll(&mut watched, left.as_ref());
            let (has_news, is_over) =
                (!watched[0].revents().is_empty(), !watched[1].revents().is_empty());
            if is_over || self.stopped.load(Ordering::Acquire) {
                return;
            }
            if has_news && !self.tree.read() {
                for root in std::mem::take(&mut self.tree.roots) {
                    self.tree
                        .pending
                        .unwatched
                        .insert(root, "the system's queue of changes broke".to_owned());
                }
                (self.tell)(self.tree.pending.take());
                return;
            }
        }
    }
}
