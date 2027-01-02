#![allow(
    unsafe_code,
    reason = "a folder's changes, and the queue they come by, have no safe wrapper"
)]

use std::ffi::OsString;
use std::fs::OpenOptions;
use std::io;
use std::mem::offset_of;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::OwnedHandle;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{
    ERROR_INVALID_FUNCTION, ERROR_INVALID_PARAMETER, ERROR_NOT_SUPPORTED, ERROR_NOTIFY_ENUM_DIR,
    INVALID_HANDLE_VALUE,
};
use windows::Win32::Storage::FileSystem::{
    FILE_ACTION, FILE_ACTION_ADDED, FILE_ACTION_MODIFIED, FILE_ACTION_REMOVED,
    FILE_ACTION_RENAMED_NEW_NAME, FILE_ACTION_RENAMED_OLD_NAME, FILE_ATTRIBUTE_DIRECTORY,
    FILE_ATTRIBUTE_REPARSE_POINT, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OVERLAPPED,
    FILE_LIST_DIRECTORY, FILE_NAME_NORMALIZED, FILE_NOTIFY_CHANGE, FILE_NOTIFY_CHANGE_ATTRIBUTES,
    FILE_NOTIFY_CHANGE_DIR_NAME, FILE_NOTIFY_CHANGE_FILE_NAME, FILE_NOTIFY_CHANGE_LAST_WRITE,
    FILE_NOTIFY_CHANGE_SECURITY, FILE_NOTIFY_CHANGE_SIZE, FILE_NOTIFY_EXTENDED_INFORMATION,
    FILE_NOTIFY_INFORMATION, FILE_STANDARD_INFO, FileStandardInfo, GetFileInformationByHandleEx,
    GetFinalPathNameByHandleW, GetLongPathNameW, ReadDirectoryChangesExW, ReadDirectoryChangesW,
    ReadDirectoryNotifyExtendedInformation,
};
use windows::Win32::System::IO::{
    CreateIoCompletionPort, GetQueuedCompletionStatus, PostQueuedCompletionStatus,
};
use windows::core::PCWSTR;

use super::{Change, Detail, Item, Pending, Skip, Watch, WatchError};
use crate::win32::{Transfer, error, milliseconds, owned, raw};

type Tell = Box<dyn FnMut(Vec<Change>) + Send>;

pub(super) struct System {
    stopped: Arc<AtomicBool>,
    queue: Arc<Queue>,
}

impl System {
    pub(super) fn start(
        roots: Vec<PathBuf>,
        watch: &Watch,
        tell: Tell,
    ) -> Result<Self, WatchError> {
        let failed = |error: io::Error| WatchError::Failed(error.to_string());
        let queue = Arc::new(Queue::new().map_err(failed)?);
        let stopped = Arc::new(AtomicBool::new(false));
        let mut watched = Vec::new();
        #[cfg(test)]
        let is_told_more = !watch.is_told_less;
        #[cfg(not(test))]
        let is_told_more = true;
        for (place, path) in roots.into_iter().enumerate() {
            match Root::new(&path, &queue, place, is_told_more) {
                Ok(root) => watched.push(Some(root)),
                Err(error) => return Err(WatchError::Root { root: path, why: error.to_string() }),
            }
        }
        let listener = Listener {
            watched,
            detail: watch.detail,
            skip: watch.skip.clone(),
            latency: watch.latency,
            pending: Pending::default(),
            queue: queue.clone(),
            stopped: stopped.clone(),
            tell,
        };
        std::thread::Builder::new()
            .name("overterm-watch".to_owned())
            .spawn(move || listener.listen())
            .map_err(failed)?;
        Ok(Self { stopped, queue })
    }
}

impl Drop for System {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::Release);
        self.queue.stop();
    }
}

/// Where the ends of all the asking come, each with the number of what was
/// asked.
struct Queue(OwnedHandle);

impl Queue {
    const STOP: usize = usize::MAX;

    fn new() -> io::Result<Self> {
        // SAFETY: no file yet, and the new handle is nobody else's.
        unsafe {
            let queue = CreateIoCompletionPort(INVALID_HANDLE_VALUE, None, 0, 1).map_err(error)?;
            Ok(Self(owned(queue)))
        }
    }

    fn add(&self, folder: &OwnedHandle, number: usize) -> io::Result<()> {
        // SAFETY: both are open. The answer is the queue itself once more.
        unsafe { CreateIoCompletionPort(raw(folder), Some(raw(&self.0)), number, 0) }
            .map_err(error)?;
        Ok(())
    }

    /// The number of what has ended, however it did. `None` when the time was
    /// over before.
    fn wait(&self, left: Option<Duration>) -> Option<usize> {
        let (mut count, mut number, mut whose) = (0, 0, std::ptr::null_mut());
        // SAFETY: the queue is open, and the three are there to write to.
        let ended = unsafe {
            GetQueuedCompletionStatus(
                raw(&self.0),
                &raw mut count,
                &raw mut number,
                &raw mut whose,
                milliseconds(left),
            )
        };
        // One that failed is an end too, and has a `whose`.
        (ended.is_ok() || !whose.is_null()).then_some(number)
    }

    fn stop(&self) {
        // SAFETY: the queue is open; nothing is pointed at.
        let _ = unsafe { PostQueuedCompletionStatus(raw(&self.0), 0, Self::STOP, None) };
    }
}

/// A folder whose changes are asked for, again after each answer. Between the
/// two the system gathers as much as the answer has room for.
struct Folder<const ROOM: usize> {
    handle: Arc<OwnedHandle>,
    transfer: Transfer<ROOM>,
    what: FILE_NOTIFY_CHANGE,
    with_all_below: bool,
    /// Each change with the attributes of what changed: not every disk can.
    is_told_more: bool,
}

/// What happened to one thing in it.
struct Told {
    action: FILE_ACTION,
    /// From the folder.
    path: PathBuf,
    is_folder: Option<bool>,
}

impl<const ROOM: usize> Folder<ROOM> {
    fn open(
        path: &Path,
        what: FILE_NOTIFY_CHANGE,
        with_all_below: bool,
        is_told_more: bool,
    ) -> io::Result<Self> {
        let handle = OpenOptions::new()
            .access_mode(FILE_LIST_DIRECTORY.0)
            .custom_flags((FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OVERLAPPED).0)
            .open(path)?;
        let handle = Arc::new(OwnedHandle::from(handle));
        let transfer = Transfer::new(handle.clone())?;
        Ok(Self { handle, transfer, what, with_all_below, is_told_more })
    }

    fn ask(&mut self) -> io::Result<()> {
        const { assert!(ROOM.is_multiple_of(4)) };
        let room = u32::try_from(ROOM).unwrap_or(u32::MAX);
        let (below, what) = (self.with_all_below, self.what);
        let buffer = self.transfer.bytes().cast();
        if self.is_told_more {
            let asked = self.transfer.begin(|folder, overlapped| {
                // SAFETY: the buffer is `ROOM` long and aligned as `Transfer`
                // says; both stay where they are until the answer has come.
                unsafe {
                    ReadDirectoryChangesExW(
                        folder,
                        buffer,
                        room,
                        below,
                        what,
                        None,
                        Some(overlapped),
                        None,
                        ReadDirectoryNotifyExtendedInformation,
                    )
                }
            });
            let is_unknown = |error: &io::Error| {
                let code = error.raw_os_error().map(i32::cast_unsigned);
                [ERROR_INVALID_FUNCTION, ERROR_INVALID_PARAMETER, ERROR_NOT_SUPPORTED]
                    .iter()
                    .any(|one| code == Some(one.0))
            };
            match asked {
                Err(error) if is_unknown(&error) => self.is_told_more = false,
                asked => return asked,
            }
        }
        self.transfer.begin(|folder, overlapped| {
            // SAFETY: as above.
            unsafe {
                ReadDirectoryChangesW(
                    folder,
                    buffer,
                    room,
                    below,
                    what,
                    None,
                    Some(overlapped),
                    None,
                )
            }
        })
    }

    /// What the asking brought, if it has ended: `Ok(None)` when more happened
    /// than there was room for.
    fn answer(&mut self) -> Option<io::Result<Option<Vec<Told>>>> {
        let count = match self.transfer.collect(false)? {
            Ok(0) => return Some(Ok(None)),
            Ok(count) => count,
            Err(error) if error.raw_os_error() == Some(ERROR_NOTIFY_ENUM_DIR.0.cast_signed()) => {
                return Some(Ok(None));
            }
            Err(error) => return Some(Err(error)),
        };
        // SAFETY: the answer has come and is so long; the next asking needs
        // `self` again.
        let answer = unsafe { std::slice::from_raw_parts(self.transfer.bytes(), count) };
        Some(Ok(Some(read(answer, self.is_told_more))))
    }
}

/// An answer: entries, each with the distance to the next one.
fn read(mut answer: &[u8], is_told_more: bool) -> Vec<Told> {
    type More = FILE_NOTIFY_EXTENDED_INFORMATION;
    type Less = FILE_NOTIFY_INFORMATION;
    /// A link to a folder is no folder: nothing of it is below here.
    const STANDS_FOR_ANOTHER: u32 = 0x2000_0000;

    let mut told = Vec::new();
    loop {
        let number = |at: usize| {
            let bytes = answer.get(at..)?.first_chunk()?;
            Some(u32::from_ne_bytes(*bytes))
        };
        let (action, length, name) = if is_told_more {
            (offset_of!(More, Action), offset_of!(More, FileNameLength), offset_of!(More, FileName))
        } else {
            (offset_of!(Less, Action), offset_of!(Less, FileNameLength), offset_of!(Less, FileName))
        };
        let (Some(next), Some(action), Some(length)) = (number(0), number(action), number(length))
        else {
            return told;
        };
        let Some(name) = answer.get(name..).and_then(|rest| rest.get(..length as usize)) else {
            return told;
        };
        let (name, _) = name.as_chunks();
        let name: Vec<u16> = name.iter().map(|unit| u16::from_ne_bytes(*unit)).collect();
        let is_folder = is_told_more.then(|| {
            let attributes = number(offset_of!(More, FileAttributes)).unwrap_or_default();
            let tag = number(offset_of!(More, Anonymous)).unwrap_or_default();
            let is_link =
                attributes & FILE_ATTRIBUTE_REPARSE_POINT.0 != 0 && tag & STANDS_FOR_ANOTHER != 0;
            attributes & FILE_ATTRIBUTE_DIRECTORY.0 != 0 && !is_link
        });
        told.push(Told {
            action: FILE_ACTION(action),
            path: OsString::from_wide(&name).into(),
            is_folder,
        });
        match answer.get(next as usize..) {
            Some(rest) if next != 0 => answer = rest,
            _ => return told,
        }
    }
}

struct Root {
    path: PathBuf,
    /// No network disk gives more room than this.
    itself: Folder<{ 64 << 10 }>,
    /// The folder it is in: a folder isn't told of its own new name. None for
    /// a disk's top, and where that folder can't be read.
    above: Option<Folder<{ 4 << 10 }>>,
}

impl Root {
    fn new(path: &Path, queue: &Queue, place: usize, is_told_more: bool) -> io::Result<Self> {
        let what = FILE_NOTIFY_CHANGE_FILE_NAME
            | FILE_NOTIFY_CHANGE_DIR_NAME
            | FILE_NOTIFY_CHANGE_ATTRIBUTES
            | FILE_NOTIFY_CHANGE_SIZE
            | FILE_NOTIFY_CHANGE_LAST_WRITE
            | FILE_NOTIFY_CHANGE_SECURITY;
        let mut itself = Folder::open(path, what, true, is_told_more)?;
        queue.add(&itself.handle, place * 2)?;
        itself.ask()?;
        let above = path.parent().and_then(|above| {
            let mut above = Folder::open(above, FILE_NOTIFY_CHANGE_DIR_NAME, false, false).ok()?;
            queue.add(&above.handle, place * 2 + 1).ok()?;
            above.ask().ok()?;
            Some(above)
        });
        Ok(Self { path: path.to_owned(), itself, above })
    }

    /// Whether what is watched still has the name it was found by, and isn't
    /// on its way out: a folder deleted while a handle is open to it (ours)
    /// keeps its name until the last one is closed, and the watch ends with
    /// "Access is denied" meanwhile.
    fn is_in_place(&self) -> bool {
        let mut standard = FILE_STANDARD_INFO::default();
        // SAFETY: the handle is open, and the call is told how long `standard` is.
        let is_read = unsafe {
            GetFileInformationByHandleEx(
                raw(&*self.itself.handle),
                FileStandardInfo,
                (&raw mut standard).cast(),
                u32::try_from(size_of::<FILE_STANDARD_INFO>()).unwrap_or(u32::MAX),
            )
        };
        if is_read.is_ok() && standard.DeletePending {
            return false;
        }
        let mut name = vec![0; 32 << 10];
        // SAFETY: the handle is open, and the call is told how long `name` is.
        let length = unsafe {
            GetFinalPathNameByHandleW(raw(&*self.itself.handle), &mut name, FILE_NAME_NORMALIZED)
        };
        let name = name.get(..length as usize).unwrap_or_default();
        !name.is_empty() && self.path.as_os_str().encode_wide().eq(name.iter().copied())
    }
}

/// `path` as it is written in full: who changed a file by its short name
/// (`PROGRA~1`) has it told by that one.
fn in_full(path: PathBuf) -> PathBuf {
    if !path.as_os_str().to_string_lossy().contains('~') {
        return path;
    }
    let short: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut full = vec![0; 32 << 10];
    // SAFETY: `short` ends with a zero, and the call is told how long `full`
    // is.
    let length = unsafe { GetLongPathNameW(PCWSTR(short.as_ptr()), Some(&mut full)) };
    match full.get(..length as usize) {
        // It may be gone again.
        None | Some([]) => path,
        Some(full) => OsString::from_wide(full).into(),
    }
}

struct Listener {
    /// By their place; `None` once it is gone.
    watched: Vec<Option<Root>>,
    detail: Detail,
    skip: Option<Skip>,
    latency: Duration,
    pending: Pending,
    queue: Arc<Queue>,
    stopped: Arc<AtomicBool>,
    tell: Tell,
}

impl Listener {
    fn listen(mut self) {
        // At once after a quiet time, then no more often than the latency.
        let mut not_before = Instant::now();
        loop {
            if !self.pending.is_empty() && Instant::now() >= not_before {
                if self.stopped.load(Ordering::Acquire) {
                    return;
                }
                (self.tell)(self.pending.take());
                not_before = Instant::now() + self.latency;
            }
            let left = (!self.pending.is_empty())
                .then(|| not_before.saturating_duration_since(Instant::now()));
            let ended = self.queue.wait(left);
            if ended == Some(Queue::STOP) || self.stopped.load(Ordering::Acquire) {
                return;
            }
            if let Some(number) = ended {
                self.hear(number);
            }
        }
    }

    fn hear(&mut self, number: usize) {
        let place = number / 2;
        // Of one that is gone, its last end.
        let Some(Some(root)) = self.watched.get_mut(place) else { return };
        if number % 2 == 1 {
            let Some(above) = &mut root.above else { return };
            let Some(answer) = above.answer() else { return };
            if answer.is_err() || above.ask().is_err() {
                root.above = None;
            }
            if !root.is_in_place() {
                self.lose(place, None);
            }
            return;
        }
        let Some(answer) = root.itself.answer() else { return };
        match answer {
            Ok(Some(told)) => {
                for told in told {
                    self.pending.hear(told, &root.path, self.detail, self.skip.as_ref());
                }
            }
            Ok(None) => {
                self.pending.rescans.insert(root.path.clone());
            }
            Err(error) => return self.lose(place, Some(&error)),
        }
        if let Err(error) = root.itself.ask() {
            self.lose(place, Some(&error));
        }
    }

    /// Nothing more is told of a root.
    fn lose(&mut self, place: usize, error: Option<&io::Error>) {
        let Some(root) = self.watched.get_mut(place).and_then(Option::take) else { return };
        match error {
            Some(error) if root.is_in_place() => {
                self.pending.unwatched.insert(root.path.clone(), error.to_string());
            }
            _ => {
                self.pending.gone.insert(root.path.clone());
            }
        }
    }
}

impl Pending {
    fn hear(&mut self, told: Told, root: &PathBuf, detail: Detail, skip: Option<&Skip>) {
        let path = in_full(root.join(told.path));
        let is_folder = told
            .is_folder
            .unwrap_or_else(|| std::fs::symlink_metadata(&path).is_ok_and(|facts| facts.is_dir()));
        let is = |action| told.action == action;
        // Its time, as something came into it or went: of that itself is told.
        if is_folder && is(FILE_ACTION_MODIFIED) {
            return;
        }
        // A folder is told of here only as it comes or goes.
        let is_skipped = skip.is_some_and(|skip| {
            path.ancestors().take_while(|above| above != root).skip(1).any(|above| skip(above))
        });
        if is_skipped {
            return;
        }
        let item = Item {
            created: is(FILE_ACTION_ADDED),
            removed: is(FILE_ACTION_REMOVED),
            modified: is(FILE_ACTION_MODIFIED),
            renamed: is(FILE_ACTION_RENAMED_OLD_NAME) || is(FILE_ACTION_RENAMED_NEW_NAME),
            ..Item::new(path, is_folder)
        };
        self.add(detail, item, std::slice::from_ref(root));
    }
}
