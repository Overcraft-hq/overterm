//! macOS: `getattrlistbulk` gives a folder's entries with all that is asked of
//! them, some hundreds in one call.

#![allow(unsafe_code, reason = "getattrlistbulk, getattrlist and setiopolicy_np are C's")]

use std::cell::RefCell;
use std::ffi::{CString, OsStr, c_int};
use std::io;
use std::marker::PhantomData;
use std::ops::ControlFlow;
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;

use objc2_foundation::{
    NSArray, NSDictionary, NSNumber, NSString, NSURL, NSURLIsPackageKey, NSURLResourceKey,
    NSURLVolumeAvailableCapacityForImportantUsageKey,
    NSURLVolumeAvailableCapacityForOpportunisticUsageKey, NSURLVolumeAvailableCapacityKey,
    NSURLVolumeLocalizedNameKey, NSURLVolumeTotalCapacityKey,
};
use rustix::fs::{Mode, OFlags};
use rustix::io::Errno;

use super::unix;
pub use super::unix::look;
use super::{Entry, Kind, Look, Sharing, Trouble};
use crate::space::{Space, Volume};
use crate::tree::Identity;

/// `SF_DATALESS`: what it holds is in the cloud.
pub const DATALESS: u32 = 0x4000_0000;

/// `EF_MAY_SHARE_BLOCKS` and `EF_SHARES_ALL_BLOCKS`.
const MAY_SHARE: u64 = 0x01;
const SHARES_ALL: u64 = 0x40;
/// `ATTR_CMN_ERROR` and `ATTR_CMNEXT_CLONE_REFCNT`.
const ERROR: u32 = 0x2000_0000;
const CLONES: u32 = 0x1000;

/// Room for the entries of one call.
const ROOM: usize = 128 << 10;

/// Reads folders without fetching what is in the cloud: the system is told so
/// for this thread, for as long as this is there.
pub struct Reader {
    room: RefCell<Vec<u64>>,
    entries: RefCell<Vec<Entry>>,
    before: c_int,
    /// The thread is the one it was made on.
    _here: PhantomData<*const ()>,
}

/// `IOPOL_TYPE_VFS_MATERIALIZE_DATALESS_FILES`, `IOPOL_SCOPE_THREAD`, and
/// "off".
const FETCHING: c_int = 3;
const THREAD: c_int = 1;
const OFF: c_int = 1;

unsafe extern "C" {
    safe fn getiopolicy_np(kind: c_int, scope: c_int) -> c_int;
    safe fn setiopolicy_np(kind: c_int, scope: c_int, policy: c_int) -> c_int;
}

impl Reader {
    pub fn new() -> Self {
        let before = getiopolicy_np(FETCHING, THREAD);
        setiopolicy_np(FETCHING, THREAD, OFF);
        Self {
            room: RefCell::new(vec![0; ROOM / 8]),
            entries: RefCell::default(),
            before: before.max(0),
            _here: PhantomData,
        }
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        setiopolicy_np(FETCHING, THREAD, self.before);
    }
}

/// What is mounted has a disk of its own here.
pub fn is_mount(_: &Path) -> bool {
    false
}

pub fn is_package(folder: &Path) -> bool {
    let Some(url) = NSURL::from_directory_path(folder) else { return false };
    let mut value = None;
    // SAFETY: the value of this key is a number, as is checked.
    let asked = unsafe { url.getResourceValue_forKey_error(&mut value, NSURLIsPackageKey) };
    let number = value.and_then(|value| value.downcast::<NSNumber>().ok());
    asked.is_ok() && number.is_some_and(|number| number.as_bool())
}

fn wants(common: u32, folder: u32, file: u32, more: u32) -> libc::attrlist {
    libc::attrlist {
        bitmapcount: libc::ATTR_BIT_MAP_COUNT,
        reserved: 0,
        commonattr: common | libc::ATTR_CMN_RETURNED_ATTRS,
        volattr: 0,
        dirattr: folder,
        fileattr: file,
        forkattr: more,
    }
}

/// The answer to `wants`, one attribute after the other as far as there are
/// any. Each is where the one before it ends.
struct Fields<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Fields<'a> {
    fn take<const N: usize>(&mut self) -> Option<[u8; N]> {
        let found = self.bytes.get(self.at..)?.first_chunk().copied();
        self.at += N;
        found
    }

    fn u32(&mut self) -> Option<u32> {
        self.take().map(u32::from_ne_bytes)
    }

    fn u64(&mut self) -> Option<u64> {
        self.take().map(u64::from_ne_bytes)
    }

    /// A text lies further on, so far from here.
    fn text(&mut self) -> Option<&'a [u8]> {
        let from = self.at;
        let offset = i32::from_ne_bytes(self.take()?);
        let length = self.u32()? as usize;
        let from = from.checked_add_signed(offset as isize)?;
        let text = self.bytes.get(from..from.checked_add(length)?)?;
        Some(text.strip_suffix(&[0]).unwrap_or(text))
    }
}

/// Which attributes an answer has: common, volume, folder, file, more.
type Has = [u32; 5];

fn has(fields: &mut Fields) -> Option<Has> {
    let mut has = [0; 5];
    for group in &mut has {
        *group = fields.u32()?;
    }
    Some(has)
}

/// One entry of a listing; an error if it couldn't be looked at.
fn entry(bytes: &[u8]) -> Option<Result<Entry, Errno>> {
    let mut fields = Fields { bytes, at: 4 };
    let [common, _, folder, file, more] = has(&mut fields)?;
    let is = |group: u32, attribute: u32| group & attribute != 0;
    if is(common, ERROR) {
        let error = fields.u32()?;
        if error != 0 {
            return Some(Err(Errno::from_raw_os_error(error.cast_signed())));
        }
    }
    let name = if is(common, libc::ATTR_CMN_NAME) { fields.text()? } else { return None };
    let volume = if is(common, libc::ATTR_CMN_DEVID) { fields.u32()? } else { 0 };
    let kind = if is(common, libc::ATTR_CMN_OBJTYPE) { fields.u32()? } else { 0 };
    let changed = if is(common, libc::ATTR_CMN_MODTIME) {
        let seconds = fields.u64()?.cast_signed();
        fields.u64()?;
        seconds
    } else {
        0
    };
    let flags = if is(common, libc::ATTR_CMN_FLAGS) { fields.u32()? } else { 0 };
    let number = if is(common, libc::ATTR_CMN_FILEID) { fields.u64()? } else { 0 };
    let is_mount =
        is(folder, libc::ATTR_DIR_MOUNTSTATUS) && fields.u32()? & libc::DIR_MNTSTATUS_MNTPOINT != 0;
    let own = if is(folder, libc::ATTR_DIR_ALLOCSIZE) { fields.u64()? } else { 0 };
    let names = if is(file, libc::ATTR_FILE_LINKCOUNT) { fields.u32()? } else { 1 };
    let size = if is(file, libc::ATTR_FILE_ALLOCSIZE) { fields.u64()? } else { own };
    let more = if is(more, libc::ATTR_CMNEXT_EXT_FLAGS) { fields.u64()? } else { 0 };
    // As `vnode.h` numbers them.
    let kind = match kind {
        1 => Kind::File,
        2 => Kind::Folder,
        5 => Kind::Link,
        _ => Kind::Other,
    };
    let look = Look {
        kind,
        identity: Identity::new(device(volume), number.into()),
        size,
        names: Some(names.into()),
        changed,
        is_in_the_cloud: flags & DATALESS != 0,
    };
    let name = OsStr::from_bytes(name).to_owned();
    Some(Ok(Entry { name, look, may_share: more & MAY_SHARE != 0, is_mount }))
}

/// As `stat` gives it, which has a sign.
fn device(number: u32) -> u64 {
    i64::from(number.cast_signed()).cast_unsigned()
}

impl super::Reader for Reader {
    fn list(
        &self,
        folder: &Path,
        is_top: bool,
        each: &mut dyn FnMut(&[Entry]) -> ControlFlow<()>,
    ) -> Result<u64, Trouble> {
        let mut flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
        if !is_top {
            flags |= OFlags::NOFOLLOW;
        }
        let open = rustix::fs::open(folder, flags, Mode::empty());
        let open: OwnedFd = open.map_err(|error| unix::trouble(error, is_top))?;
        let mut wants = wants(
            ERROR
                | libc::ATTR_CMN_NAME
                | libc::ATTR_CMN_DEVID
                | libc::ATTR_CMN_OBJTYPE
                | libc::ATTR_CMN_MODTIME
                | libc::ATTR_CMN_FLAGS
                | libc::ATTR_CMN_FILEID,
            libc::ATTR_DIR_MOUNTSTATUS | libc::ATTR_DIR_ALLOCSIZE,
            libc::ATTR_FILE_LINKCOUNT | libc::ATTR_FILE_ALLOCSIZE,
            libc::ATTR_CMNEXT_EXT_FLAGS,
        );
        let mut room = self.room.borrow_mut();
        let mut entries = self.entries.borrow_mut();
        let mut unread = 0;
        loop {
            // SAFETY: the folder is open; the list and the room are there for
            // the call, and the room is as long as is said.
            let count = unsafe {
                libc::getattrlistbulk(
                    open.as_raw_fd(),
                    (&raw mut wants).cast(),
                    room.as_mut_ptr().cast(),
                    ROOM,
                    u64::from(libc::FSOPT_ATTR_CMN_EXTENDED),
                )
            };
            if count == 0 {
                return Ok(unread);
            }
            if count < 0 {
                let error = io::Error::last_os_error().raw_os_error().unwrap_or(0);
                return Err(unix::trouble(Errno::from_raw_os_error(error), is_top));
            }
            // SAFETY: the bytes of the numbers, all of which were set.
            let bytes = unsafe { std::slice::from_raw_parts(room.as_ptr().cast::<u8>(), ROOM) };
            entries.clear();
            let mut rest = bytes;
            for _ in 0..count {
                let Some(length) = rest.first_chunk().map(|length| u32::from_ne_bytes(*length))
                else {
                    break;
                };
                let Some((one, after)) = rest.split_at_checked(length as usize) else { break };
                rest = after;
                match entry(one) {
                    Some(Ok(entry)) => entries.push(entry),
                    Some(Err(Errno::NOENT)) => {}
                    Some(Err(_)) | None => unread += 1,
                }
            }
            if each(&entries).is_break() {
                return Ok(unread);
            }
        }
    }

    fn sharing(&self, file: &Path, look: &Look) -> Option<Sharing> {
        let path = CString::new(file.as_os_str().as_bytes()).ok()?;
        let mut wants = wants(
            0,
            0,
            0,
            libc::ATTR_CMNEXT_PRIVATESIZE
                | libc::ATTR_CMNEXT_CLONEID
                | libc::ATTR_CMNEXT_EXT_FLAGS
                | CLONES,
        );
        let mut room = [0_u8; 128];
        // SAFETY: a path with its end, and room as long as is said.
        let answer = unsafe {
            libc::getattrlist(
                path.as_ptr(),
                (&raw mut wants).cast(),
                room.as_mut_ptr().cast(),
                room.len(),
                libc::FSOPT_ATTR_CMN_EXTENDED | libc::FSOPT_NOFOLLOW,
            )
        };
        let read = || {
            let mut fields = Fields { bytes: &room, at: 4 };
            let more = has(&mut fields)?[4];
            let is = |attribute| more & attribute != 0;
            let own = if is(libc::ATTR_CMNEXT_PRIVATESIZE) { fields.u64()? } else { 0 };
            let family = if is(libc::ATTR_CMNEXT_CLONEID) { fields.u64()? } else { 0 };
            let flags = if is(libc::ATTR_CMNEXT_EXT_FLAGS) { fields.u64()? } else { 0 };
            let count = if is(CLONES) { fields.u32()? } else { return None };
            Some(Sharing {
                family,
                count: Some(count.into()),
                own,
                is_whole: flags & SHARES_ALL != 0,
            })
        };
        // It may share, and nobody says what: nothing is promised of it.
        let unknown =
            Sharing { family: look.identity.file() as u64, count: None, own: 0, is_whole: false };
        let sharing = if answer == 0 { read() } else { None };
        let sharing = sharing.unwrap_or(unknown);
        // The flag stays when the other one is gone.
        (sharing.count != Some(0)).then_some(sharing)
    }

    fn names(&self, file: &Path) -> Option<u64> {
        look(file, false).ok()?.names
    }

    /// Those that share blocks are APFS', which tells all of it.
    fn tells_sharing(&self, _: &Path) -> bool {
        true
    }
}

pub fn volume(path: &Path) -> io::Result<Volume> {
    let id = look(path, true)?.identity.volume;
    let plain = rustix::fs::statvfs(path)?;
    let (free, total) = (plain.f_bavail * plain.f_frsize, plain.f_blocks * plain.f_frsize);
    // SAFETY: names that the system gives, there for as long as the program.
    let [name, whole, available, important, patient] = unsafe {
        [
            NSURLVolumeLocalizedNameKey,
            NSURLVolumeTotalCapacityKey,
            NSURLVolumeAvailableCapacityKey,
            NSURLVolumeAvailableCapacityForImportantUsageKey,
            NSURLVolumeAvailableCapacityForOpportunisticUsageKey,
        ]
    };
    let keys = NSArray::from_slice(&[name, whole, available, important, patient]);
    let url = path.to_str().map(|path| NSURL::fileURLWithPath(&NSString::from_str(path)));
    let values = url.and_then(|url| url.resourceValuesForKeys_error(&keys).ok());
    let number = |key: &NSURLResourceKey| {
        let value = values.as_deref()?.objectForKey(key)?;
        value.downcast::<NSNumber>().ok().map(|value| value.as_u64())
    };
    let plain = number(available).unwrap_or(free);
    // Nothing for a disk that isn't the system's kind.
    let important = number(important).filter(|bytes| *bytes > 0);
    let name = values.as_deref().and_then(|values: &NSDictionary<_, _>| values.objectForKey(name));
    Ok(Volume {
        id,
        name: name.and_then(|name| name.downcast::<NSString>().ok()).map(|name| name.to_string()),
        space: Space {
            available: important.unwrap_or(plain),
            total: number(whole).unwrap_or(total),
            plain: Some(plain),
        },
        patient: number(patient).filter(|bytes| *bytes > 0),
    })
}

/// Of the lowest priority but one: what the person waits for goes first, on the
/// processor and on the disk.
pub fn quiet() {
    // SAFETY: it changes nothing but the calling thread's priority.
    unsafe { libc::pthread_set_qos_class_self_np(libc::qos_class_t::QOS_CLASS_UTILITY, 0) };
}
