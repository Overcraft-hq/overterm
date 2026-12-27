#![allow(unsafe_code, reason = "FSEvents is a C interface")]

use std::ffi::{CStr, OsStr, c_char, c_void};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use dispatch2::{DispatchQueue, DispatchQueueAttr, DispatchRetained};
use objc2_core_foundation::{CFArray, CFString};
use objc2_core_services as fs;

use super::{Change, Detail, Item, Pending, Skip, Watch, WatchError};

type Tell = Box<dyn FnMut(Vec<Change>) + Send>;

pub(super) struct System {
    stream: Stream,
    queue: DispatchRetained<DispatchQueue>,
    heard: Arc<Heard>,
}

/// What the stream's callback works with. It is freed after the stream, on
/// the stream's own queue, so never under a callback.
struct Heard {
    stopped: AtomicBool,
    detail: Detail,
    skip: Option<Skip>,
    /// Each root, and the folder it was at the start.
    roots: Vec<(PathBuf, Option<(u64, u64)>)>,
    tell: Mutex<Tell>,
}

#[derive(Clone, Copy)]
struct Stream(fs::FSEventStreamRef);

// SAFETY: FSEvents has no thread of its own to be used from, and this one is
// used by one at a time: by its maker, then by the block that ends it.
unsafe impl Send for Stream {}
// SAFETY: nothing is done with it through a shared reference.
unsafe impl Sync for Stream {}

impl System {
    pub(super) fn start(
        roots: Vec<PathBuf>,
        watch: &Watch,
        tell: Tell,
    ) -> Result<Self, WatchError> {
        let failed = |why: &str| WatchError::Failed(why.to_owned());
        let paths = roots
            .iter()
            .map(|root| root.to_str().map(CFString::from_str))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| failed("a folder's name isn't one macOS can be told"))?;
        let paths = CFArray::from_retained_objects(&paths);
        let heard = Arc::new(Heard {
            stopped: AtomicBool::new(false),
            detail: watch.detail,
            skip: watch.skip.clone(),
            roots: roots.into_iter().map(|root| (root.clone(), identity(&root))).collect(),
            tell: Mutex::new(tell),
        });
        let mut context = fs::FSEventStreamContext {
            version: 0,
            info: Arc::as_ptr(&heard).cast_mut().cast(),
            // `System` and the block that ends the stream hold it.
            retain: None,
            release: None,
            copyDescription: None,
        };
        let mut flags = fs::kFSEventStreamCreateFlagNoDefer | fs::kFSEventStreamCreateFlagWatchRoot;
        if watch.detail == Detail::Files {
            flags |= fs::kFSEventStreamCreateFlagFileEvents;
        }
        let queue = DispatchQueue::new("overterm.watch", DispatchQueueAttr::SERIAL);
        // SAFETY: the context is copied by the call; the array is of strings;
        // the callback is one, and what it is given lives as long as the
        // stream. A stream is started once and ended in `drop`.
        unsafe {
            let stream = fs::FSEventStreamCreate(
                None,
                Some(on_events),
                &raw mut context,
                paths.as_opaque(),
                // From this moment, not from whenever the stream is ready.
                fs::FSEventsGetCurrentEventId(),
                watch.latency.as_secs_f64(),
                flags,
            );
            if stream.is_null() {
                return Err(failed("macOS made no event stream"));
            }
            fs::FSEventStreamSetDispatchQueue(stream, Some(&queue));
            let system = Self { stream: Stream(stream), queue, heard };
            if fs::FSEventStreamStart(stream) {
                Ok(system)
            } else {
                Err(failed("macOS started no event stream"))
            }
        }
    }
}

impl Drop for System {
    fn drop(&mut self) {
        self.heard.stopped.store(true, Ordering::Release);
        let (stream, heard) = (self.stream, self.heard.clone());
        // On its queue: after any callback, also when dropped inside one.
        self.queue.exec_async(move || {
            let stream = stream;
            // SAFETY: the one place that ends it, once. After the
            // invalidation no callback comes.
            unsafe {
                fs::FSEventStreamStop(stream.0);
                fs::FSEventStreamInvalidate(stream.0);
                fs::FSEventStreamRelease(stream.0);
            }
            drop(heard);
        });
    }
}

/// Which folder this is, whatever its name.
fn identity(folder: &Path) -> Option<(u64, u64)> {
    std::fs::symlink_metadata(folder).ok().map(|facts| (facts.dev(), facts.ino()))
}

unsafe extern "C-unwind" fn on_events(
    _: fs::ConstFSEventStreamRef,
    heard: *mut c_void,
    count: usize,
    paths: NonNull<c_void>,
    flags: NonNull<fs::FSEventStreamEventFlags>,
    _: NonNull<fs::FSEventStreamEventId>,
) {
    // SAFETY: what `start` gave, alive until the stream has ended; without
    // `UseCFTypes`, `paths` is an array of `count` C strings; `flags` as long.
    let (heard, paths, flags) = unsafe {
        (
            &*heard.cast::<Heard>(),
            std::slice::from_raw_parts(paths.cast::<*const c_char>().as_ptr(), count),
            std::slice::from_raw_parts(flags.as_ptr(), count),
        )
    };
    let events = paths.iter().zip(flags).map(|(path, flags)| {
        // SAFETY: a C string that lives for this call.
        let path = unsafe { CStr::from_ptr(*path) };
        // Folders are told with a slash at the end.
        (Path::new(OsStr::from_bytes(path.to_bytes())).components().as_path(), *flags)
    });
    // A panic must not run through the system's code: it ends the watching.
    if catch_unwind(AssertUnwindSafe(|| heard.hear(events))).is_err() {
        heard.stopped.store(true, Ordering::Release);
    }
}

impl Heard {
    fn hear<'a>(&self, events: impl Iterator<Item = (&'a Path, u32)>) {
        if self.stopped.load(Ordering::Acquire) {
            return;
        }
        let mut pending = Pending::default();
        let roots: Vec<PathBuf> = self.roots.iter().map(|(root, _)| root.clone()).collect();
        for (path, flags) in events {
            let has = |flag| flags & flag != 0;
            if has(fs::kFSEventStreamEventFlagRootChanged) {
                // Told for what is above it too, and when it comes back.
                for (root, was) in self.roots.iter().filter(|(root, _)| root == path) {
                    if identity(root) != *was {
                        pending.gone.insert(root.clone());
                    }
                }
                continue;
            }
            let came_or_went = has(fs::kFSEventStreamEventFlagItemCreated
                | fs::kFSEventStreamEventFlagItemRemoved
                | fs::kFSEventStreamEventFlagItemRenamed);
            let is_about_itself = self.detail == Detail::Folders
                || has(fs::kFSEventStreamEventFlagItemIsDir) && !came_or_went;
            if self.is_skipped(path, is_about_itself, &roots) {
                continue;
            }
            if has(fs::kFSEventStreamEventFlagMustScanSubDirs) {
                pending.rescans.insert(path.to_owned());
                continue;
            }
            match self.detail {
                // It is the folder already.
                Detail::Folders => {
                    pending.add(self.detail, Item::new(path.join("_"), false), &roots)
                }
                Detail::Files => {
                    let item = Item {
                        path: path.to_owned(),
                        is_folder: has(fs::kFSEventStreamEventFlagItemIsDir),
                        created: has(fs::kFSEventStreamEventFlagItemCreated),
                        removed: has(fs::kFSEventStreamEventFlagItemRemoved),
                        modified: has(fs::kFSEventStreamEventFlagItemModified),
                        renamed: has(fs::kFSEventStreamEventFlagItemRenamed),
                        metadata: has(fs::kFSEventStreamEventFlagItemInodeMetaMod
                            | fs::kFSEventStreamEventFlagItemFinderInfoMod
                            | fs::kFSEventStreamEventFlagItemChangeOwner
                            | fs::kFSEventStreamEventFlagItemXattrMod),
                    };
                    pending.add(self.detail, item, &roots);
                }
            }
        }
        if !pending.is_empty() {
            (self.tell.lock().unwrap_or_else(PoisonError::into_inner))(pending.take());
        }
    }

    /// Whether it is in a skipped folder, or is one of which something else is
    /// told than that it came or went: below its root only.
    fn is_skipped(&self, path: &Path, is_about_itself: bool, roots: &[PathBuf]) -> bool {
        let Some(skip) = &self.skip else { return false };
        path.ancestors()
            .take_while(|above| !roots.iter().any(|root| root == above))
            .skip(usize::from(!is_about_itself))
            .any(|above| skip(above))
    }
}
