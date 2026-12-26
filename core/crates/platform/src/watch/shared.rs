//! One watcher for all who want to know of the same folder.

use std::collections::HashMap;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};

use super::{Change, Detail, Watch, WatchError, Watcher, roots};

/// How much of a folder is followed.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Reach {
    /// What is directly in it.
    Itself,
    /// All below it. On Linux that is a watch for every folder there is: see
    /// [`watch`](super) before asking for a whole checkout.
    All,
}

/// The watchers there are, each shared by everyone who follows the same folder
/// and gone with the last of them. An editor, a tree of files and a language
/// server that follow one checkout are one watcher to the system, and on
/// Windows one hold on that folder. Clones are the same one.
#[derive(Clone, Default)]
pub struct Watchers(Arc<Mutex<All>>);

type All = HashMap<(PathBuf, Reach), Weak<Shared>>;

type Tell = Box<dyn Fn(&[Change]) + Send + Sync>;

impl Watchers {
    /// Has `tell` hear of each file and folder that changes in `root`, until
    /// what comes back is dropped. What changes after this returns is told.
    ///
    /// `tell` is called on the watcher's thread, which is everybody's: it sees
    /// whether a change is its own ([`Change::concerns`]) and hands that on.
    /// It hears of all changes, others' too. As with a [`Watcher`], no call
    /// begins once it is dropped, and it may be dropped inside one.
    ///
    /// It blocks as [`Watcher::start`] does, and others who begin meanwhile.
    pub fn follow(
        &self,
        root: &Path,
        reach: Reach,
        tell: impl Fn(&[Change]) + Send + Sync + 'static,
    ) -> Result<Following, WatchError> {
        let listener = Arc::new(Listener { tell: Box::new(tell), stopped: AtomicBool::new(false) });
        let root = roots(&[root.to_owned()])?.remove(0);
        let mut all = lock(&self.0);
        all.retain(|_, shared| shared.strong_count() > 0);
        let key = (root, reach);
        // One that lost something tells no more of it, and a newcomer would
        // not know: it gets another, which says so again if it is still so.
        if let Some(shared) = all.get(&key).and_then(Weak::upgrade)
            && shared.heard.is_whole.load(Ordering::Acquire)
        {
            lock(&shared.heard.listeners).push(listener.clone());
            return Ok(Following { listener, shared });
        }
        let heard = Arc::new(Heard {
            listeners: Mutex::new(vec![listener.clone()]),
            is_whole: AtomicBool::new(true),
        });
        let mut watch = Watch::new(&key.0, Detail::Files);
        if reach == Reach::Itself {
            watch = watch.skipping(|_| true);
        }
        let hearing = heard.clone();
        let watcher = Watcher::start(watch, move |changes| hearing.hear(&changes))?;
        let shared = Arc::new(Shared { heard, _watcher: watcher });
        all.insert(key, Arc::downgrade(&shared));
        Ok(Following { listener, shared })
    }

    /// The folders that are followed now.
    pub fn roots(&self) -> Vec<PathBuf> {
        let all = lock(&self.0);
        let followed = all.iter().filter(|(_, shared)| shared.strong_count() > 0);
        let mut roots: Vec<_> = followed.map(|((root, _), _)| root.clone()).collect();
        roots.sort();
        roots
    }
}

impl fmt::Debug for Watchers {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_tuple("Watchers").field(&self.roots()).finish()
    }
}

struct Shared {
    heard: Arc<Heard>,
    _watcher: Watcher,
}

struct Heard {
    listeners: Mutex<Vec<Arc<Listener>>>,
    /// Nothing was lost for good so far.
    is_whole: AtomicBool,
}

struct Listener {
    tell: Tell,
    stopped: AtomicBool,
}

impl Heard {
    fn hear(&self, changes: &[Change]) {
        let is_lost =
            |change: &Change| matches!(change, Change::RootGone(_) | Change::Unwatched { .. });
        if changes.iter().any(is_lost) {
            self.is_whole.store(false, Ordering::Release);
        }
        // Not while they are locked: one may leave, or another come, inside.
        let listeners = lock(&self.listeners).clone();
        for listener in listeners {
            if !listener.stopped.load(Ordering::Acquire) {
                (listener.tell)(changes);
            }
        }
    }
}

/// Follows a folder until it is dropped, and the watcher goes with the last.
pub struct Following {
    listener: Arc<Listener>,
    shared: Arc<Shared>,
}

impl Drop for Following {
    fn drop(&mut self) {
        self.listener.stopped.store(true, Ordering::Release);
        lock(&self.shared.heard.listeners).retain(|one| !Arc::ptr_eq(one, &self.listener));
    }
}

impl fmt::Debug for Following {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Following")
    }
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::mpsc::{Receiver, channel};
    use std::time::{Duration, Instant};

    use super::super::Concern;
    use super::*;

    fn follow(watchers: &Watchers, root: &Path, reach: Reach) -> (Following, Receiver<Change>) {
        let (sender, news) = channel();
        let tell = move |changes: &[Change]| {
            changes.iter().for_each(|change| drop(sender.send(change.clone())));
        };
        (watchers.follow(root, reach, tell).unwrap(), news)
    }

    #[track_caller]
    fn until(news: &Receiver<Change>, path: &Path) {
        let deadline = Instant::now() + Duration::from_secs(10);
        loop {
            let left = deadline.saturating_duration_since(Instant::now());
            if news.recv_timeout(left).expect("told of it").concerns(path) != Concern::None {
                return;
            }
        }
    }

    fn is_told(news: &Receiver<Change>, path: &Path) -> bool {
        news.try_iter().any(|change| matches!(change, Change::Item(item) if item.path == path))
    }

    #[test]
    fn those_who_follow_one_folder_share_a_watcher_until_the_last_is_gone() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        fs::create_dir(root.join("in")).unwrap();
        let watchers = Watchers::default();
        let (one, first) = follow(&watchers, &root, Reach::All);
        let (two, second) = follow(&watchers.clone(), folder.path(), Reach::All);
        assert!(Arc::ptr_eq(&one.shared, &two.shared));
        fs::write(root.join("in/a"), "").unwrap();
        until(&first, &root.join("in/a"));
        until(&second, &root.join("in/a"));
        drop(one);
        fs::write(root.join("in/b"), "").unwrap();
        until(&second, &root.join("in/b"));
        assert!(!is_told(&first, &root.join("in/b")));
        assert_eq!(watchers.roots(), std::slice::from_ref(&root));
        // The folder alone is another matter.
        let (alone, news) = follow(&watchers, &root, Reach::Itself);
        assert!(!Arc::ptr_eq(&alone.shared, &two.shared));
        fs::write(root.join("in/c"), "").unwrap();
        fs::write(root.join("d"), "").unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut all = Vec::new();
        while !all.contains(&root.join("d")) {
            let left = deadline.saturating_duration_since(Instant::now());
            match news.recv_timeout(left).expect("told of the file") {
                Change::Item(item) => all.push(item.path),
                other => panic!("{other:?}"),
            }
        }
        assert!(!all.contains(&root.join("in/c")), "{all:?}");
        until(&second, &root.join("d"));
        drop((alone, two));
        assert!(watchers.roots().is_empty());
    }

    #[test]
    fn one_whose_folder_went_is_not_given_to_a_newcomer() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap().join("root");
        fs::create_dir(&root).unwrap();
        let watchers = Watchers::default();
        let (old, news) = follow(&watchers, &root, Reach::All);
        fs::remove_dir(&root).unwrap();
        until(&news, &root);
        fs::create_dir(&root).unwrap();
        let (new, news) = follow(&watchers, &root, Reach::All);
        assert!(!Arc::ptr_eq(&old.shared, &new.shared));
        fs::write(root.join("a"), "").unwrap();
        until(&news, &root.join("a"));
    }

    #[test]
    fn it_can_be_left_inside_its_own_call() {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        let watchers = Watchers::default();
        let itself: Arc<Mutex<Option<Following>>> = Arc::default();
        let (sender, left) = channel();
        let inside = itself.clone();
        let following = watchers.follow(&root, Reach::Itself, move |_| {
            if let Some(following) = lock(&inside).take() {
                drop(following);
                let _ = sender.send(());
            }
        });
        *lock(&itself) = Some(following.unwrap());
        fs::write(root.join("a"), "").unwrap();
        left.recv_timeout(Duration::from_secs(10)).unwrap();
        assert!(watchers.roots().is_empty());
    }
}
