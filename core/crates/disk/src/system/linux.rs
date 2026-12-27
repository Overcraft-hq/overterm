//! Linux: a folder's names by `getdents64`, and each by one `statx`.
//!
//! Which blocks a file shares is told by `FIEMAP`, on the file systems that
//! share any and say so: Btrfs, XFS and bcachefs. How many share them isn't
//! told, so that what a clone frees is said to be at least so much. ZFS shares
//! blocks and doesn't say.

#![allow(unsafe_code, reason = "FIEMAP is asked by ioctl")]

use std::cell::RefCell;
use std::ffi::{OsStr, OsString};
use std::io;
use std::mem::MaybeUninit;
use std::ops::ControlFlow;
use std::os::fd::{AsRawFd, BorrowedFd};
use std::os::unix::ffi::{OsStrExt, OsStringExt};
use std::path::{Path, PathBuf};

use rustix::fs::{AtFlags, FileType, Mode, OFlags, RawDir, Statx, StatxAttributes, StatxFlags};
use rustix::io::Errno;

pub use super::unix::look;
use super::unix::{self, BLOCK};
use super::{Entry, Kind, Look, Sharing, Trouble};
use crate::space::{Space, Volume};
use crate::tree::Identity;

/// Room for the names of one call.
const ROOM: usize = 32 << 10;
/// So many entries are told at a time.
const AT_A_TIME: usize = 256;

pub struct Reader {
    room: RefCell<Vec<MaybeUninit<u8>>>,
    /// Whether files share blocks where this walk began.
    shares: std::cell::Cell<bool>,
}

impl Reader {
    pub fn new() -> Self {
        Self { room: RefCell::new(vec![MaybeUninit::uninit(); ROOM]), shares: false.into() }
    }
}

/// As the kernel numbers them in `magic.h`.
fn kind_of_disk(path: &Path) -> Option<u32> {
    // It has a sign on some machines, and 32 bits that matter on all.
    rustix::fs::statfs(path).ok().map(|found| found.f_type as u32)
}

const BTRFS: u32 = 0x9123_683e;
const XFS: u32 = 0x5846_5342;
const BCACHEFS: u32 = 0xca45_1a4e;
const ZFS: u32 = 0x2fc1_2fc1;

fn entry(name: &OsStr, found: &Statx, shares: bool) -> Entry {
    let kind = match FileType::from_raw_mode(found.stx_mode.into()) {
        FileType::RegularFile => Kind::File,
        FileType::Directory => Kind::Folder,
        FileType::Symlink => Kind::Link,
        _ => Kind::Other,
    };
    let volume = rustix::fs::makedev(found.stx_dev_major, found.stx_dev_minor);
    let look = Look {
        kind,
        identity: Identity::new(volume, found.stx_ino.into()),
        size: found.stx_blocks * BLOCK,
        names: Some(if kind == Kind::Folder { 1 } else { found.stx_nlink.into() }),
        changed: found.stx_mtime.tv_sec,
        is_in_the_cloud: false,
    };
    // Set only by kernels that know it; another disk has another number too.
    let is_mount = found.stx_attributes.contains(StatxAttributes::MOUNT_ROOT);
    Entry { name: name.to_owned(), look, may_share: shares && look.size > 0, is_mount }
}

fn ask(folder: BorrowedFd, name: &std::ffi::CStr) -> Result<Statx, Errno> {
    // Nothing is mounted for it, and no server asked again.
    let flags = AtFlags::SYMLINK_NOFOLLOW | AtFlags::NO_AUTOMOUNT | AtFlags::STATX_DONT_SYNC;
    let wants = StatxFlags::TYPE
        | StatxFlags::MODE
        | StatxFlags::NLINK
        | StatxFlags::INO
        | StatxFlags::BLOCKS
        | StatxFlags::MTIME;
    rustix::fs::statx(folder, name, flags, wants)
}

/// A part of the same disk may be mounted there, which has the same number.
pub fn is_mount(path: &Path) -> bool {
    is_mount_in(rustix::fs::CWD, path.as_os_str())
}

pub fn is_mount_in(folder: BorrowedFd<'_>, name: &OsStr) -> bool {
    let flags = AtFlags::SYMLINK_NOFOLLOW | AtFlags::NO_AUTOMOUNT;
    let found = rustix::fs::statx(folder, name, flags, StatxFlags::empty());
    found.is_ok_and(|found| found.stx_attributes.contains(StatxAttributes::MOUNT_ROOT))
}

impl super::Reader for Reader {
    fn list(
        &self,
        folder: &Path,
        is_top: bool,
        each: &mut dyn FnMut(&[Entry]) -> ControlFlow<()>,
    ) -> Result<u64, Trouble> {
        use std::os::fd::AsFd;
        let mut flags = OFlags::RDONLY | OFlags::DIRECTORY | OFlags::CLOEXEC;
        if !is_top {
            flags |= OFlags::NOFOLLOW;
        }
        let open = rustix::fs::open(folder, flags, Mode::empty());
        let open = open.map_err(|error| unix::trouble(error, is_top))?;
        let mut room = self.room.borrow_mut();
        let mut names = RawDir::new(open.as_fd(), &mut room);
        let mut entries = Vec::with_capacity(AT_A_TIME);
        let mut unread = 0;
        while let Some(name) = names.next() {
            let name = name.map_err(|error| unix::trouble(error, is_top))?;
            let name = name.file_name();
            if matches!(name.to_bytes(), b"." | b"..") {
                continue;
            }
            match ask(open.as_fd(), name) {
                Ok(found) => {
                    let name = OsStr::from_bytes(name.to_bytes());
                    entries.push(entry(name, &found, self.shares.get()));
                }
                Err(Errno::NOENT) => {}
                Err(_) => unread += 1,
            }
            if entries.len() == AT_A_TIME {
                if each(&entries).is_break() {
                    return Ok(unread);
                }
                entries.clear();
            }
        }
        if !entries.is_empty() {
            let _ = each(&entries);
        }
        Ok(unread)
    }

    fn sharing(&self, file: &Path, look: &Look) -> Option<Sharing> {
        // One that can't be asked may share all it has.
        let shared = shared_bytes(file).unwrap_or(u64::MAX);
        (shared > 0).then(|| Sharing {
            family: look.identity.file() as u64,
            count: None,
            own: look.size.saturating_sub(shared),
            is_whole: false,
        })
    }

    fn names(&self, file: &Path) -> Option<u64> {
        look(file, false).ok()?.names
    }

    fn tells_sharing(&self, folder: &Path) -> bool {
        let kind = kind_of_disk(folder);
        self.shares.set(matches!(kind, Some(BTRFS | XFS | BCACHEFS)));
        kind != Some(ZFS)
    }
}

/// How much of a file other files have too.
fn shared_bytes(file: &Path) -> Option<u64> {
    /// `FS_IOC_FIEMAP`, which has the same number on x86 and ARM.
    const FIEMAP: libc::Ioctl = 0xc020_660b_u32 as libc::Ioctl;
    const LAST: u32 = 0x1;
    const SHARED: u32 = 0x2000;
    /// Of the question, and of each part in the answer, in eights of bytes.
    const HEAD: usize = 4;
    const PART: usize = 7;
    const PARTS: usize = 128;
    let flags = OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC;
    let open = rustix::fs::open(file, flags, Mode::empty()).ok()?;
    let mut shared = 0_u64;
    let mut from = 0_u64;
    // A file in more parts than this is shared as far as anybody needs to know.
    for _ in 0..256 {
        let mut map = [0_u64; HEAD + PART * PARTS];
        map[0] = from;
        map[1] = u64::MAX - from;
        halves(&mut map[3], PARTS as u32);
        // SAFETY: the file is open; the question says how many parts there is
        // room for behind it, and there is.
        if unsafe { libc::ioctl(open.as_raw_fd(), FIEMAP, map.as_mut_ptr()) } != 0 {
            return None;
        }
        let count = second_half(map[2]) as usize;
        if count == 0 {
            return Some(shared);
        }
        for part in map[HEAD..].as_chunks::<PART>().0.iter().take(count) {
            let (at, length, flags) = (part[0], part[2], first_half(part[5]));
            if flags & SHARED != 0 {
                shared = shared.saturating_add(length);
            }
            if flags & LAST != 0 {
                return Some(shared);
            }
            from = at.saturating_add(length);
        }
    }
    None
}

/// Two numbers of four bytes lie in one of eight, in the machine's order.
fn first_half(both: u64) -> u32 {
    let [a, b, c, d, ..] = both.to_ne_bytes();
    u32::from_ne_bytes([a, b, c, d])
}

fn second_half(both: u64) -> u32 {
    let [.., a, b, c, d] = both.to_ne_bytes();
    u32::from_ne_bytes([a, b, c, d])
}

fn halves(both: &mut u64, first: u32) {
    let [a, b, c, d] = first.to_ne_bytes();
    *both = u64::from_ne_bytes([a, b, c, d, 0, 0, 0, 0]);
}

pub fn volume(path: &Path) -> io::Result<Volume> {
    let id = look(path, true)?.identity.volume;
    let found = rustix::fs::statvfs(path)?;
    let mounts = std::fs::read("/proc/self/mountinfo").unwrap_or_default();
    let place = path.canonicalize().ok().and_then(|path| mounted_at(&mounts, &path));
    Ok(Volume {
        id,
        name: place.map(|place| place.to_string_lossy().into_owned()),
        space: Space {
            // What this user may have: some is kept for root.
            available: found.f_bavail * found.f_frsize,
            total: found.f_blocks * found.f_frsize,
            plain: None,
        },
        patient: None,
    })
}

/// Where the disk that `path` is on is mounted: a disk has no other name here.
fn mounted_at(mounts: &[u8], path: &Path) -> Option<PathBuf> {
    let place = |line: &[u8]| {
        let place = line.split(|byte| *byte == b' ').nth(4)?;
        Some(PathBuf::from(unescaped(place)))
    };
    let mounts = mounts.split(|byte| *byte == b'\n').filter_map(place);
    mounts.filter(|place| path.starts_with(place)).max_by_key(|place| place.as_os_str().len())
}

/// A blank is `\040` there.
fn unescaped(text: &[u8]) -> OsString {
    let mut plain = Vec::with_capacity(text.len());
    let mut rest = text;
    while let Some((first, after)) = rest.split_first() {
        let digits = after.first_chunk::<3>().filter(|_| *first == b'\\');
        let number = digits.and_then(|digits| {
            digits.iter().try_fold(0_u32, |number, digit| {
                matches!(digit, b'0'..=b'7').then(|| number * 8 + u32::from(digit - b'0'))
            })
        });
        match number.and_then(|number| u8::try_from(number).ok()) {
            Some(byte) => {
                plain.push(byte);
                rest = &after[3..];
            }
            None => {
                plain.push(*first);
                rest = after;
            }
        }
    }
    OsString::from_vec(plain)
}

/// Linux gives each thread a priority of its own.
pub fn quiet() {
    let _ = rustix::process::setpriority_process(None, 10);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_disks_name_is_the_folder_nearest_to_it() {
        let mounts = b"22 1 8:1 / / rw - ext4 /dev/a rw\n\
            30 22 8:2 / /home rw - ext4 /dev/b rw\n\
            31 22 8:3 / /mnt/my\\040disk rw - ext4 /dev/c rw\n";
        let at = |path: &str| mounted_at(mounts, Path::new(path)).unwrap();
        assert_eq!(at("/home/me/code"), Path::new("/home"));
        assert_eq!(at("/homes"), Path::new("/"));
        assert_eq!(at("/mnt/my disk/x"), Path::new("/mnt/my disk"));
        assert_eq!(unescaped(br"a\b\9"), r"a\b\9");
    }
}
