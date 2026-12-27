//! Windows' calls, each as a function that can't be used wrongly.

use std::cell::{Cell, RefCell};
use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io;
use std::marker::PhantomData;
use std::ops::ControlFlow;
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};

use windows::Wdk::Storage::FileSystem::RtlSetThreadPlaceholderCompatibilityMode;
use windows::Win32::Foundation::{
    ERROR_DIRECTORY, ERROR_FILE_NOT_FOUND, ERROR_NO_MORE_FILES, ERROR_PATH_NOT_FOUND, HANDLE,
};
use windows::Win32::Storage::FileSystem::{
    BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_NO_RECALL,
    FILE_FLAG_OPEN_REPARSE_POINT, FILE_INFO_BY_HANDLE_CLASS, FILE_LIST_DIRECTORY,
    FILE_READ_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, FileAttributeTagInfo, FileBasicInfo,
    FileIdBothDirectoryInfo, FileIdExtdDirectoryInfo, FileIdInfo, FileStandardInfo,
    GETFINALPATHNAMEBYHANDLE_FLAGS, GetDiskFreeSpaceExW, GetFileInformationByHandle,
    GetFileInformationByHandleEx, GetFinalPathNameByHandleW, GetVolumeInformationByHandleW,
    GetVolumeInformationW, GetVolumePathNameW, MOVE_FILE_FLAGS, MoveFileExW,
};
use windows::Win32::System::Threading::{
    GetCurrentThread, SetThreadPriority, THREAD_PRIORITY_BELOW_NORMAL,
};
use windows::core::PCWSTR;

use super::listing::{self, Shape};
use crate::space::{Space, Volume};
use crate::system::{Entry, Kind, Look, Sharing, Trouble};
use crate::tree::Identity;

/// Room for the entries of one call.
const ROOM: usize = 64 << 10;

/// Opens what is at `path` for its attributes, and for `more`. What is in the
/// cloud stays there.
fn open(path: &Path, more: u32, follow: bool) -> io::Result<File> {
    let mut flags = FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_NO_RECALL;
    if !follow {
        flags |= FILE_FLAG_OPEN_REPARSE_POINT;
    }
    // Others may do with it what they like meanwhile, as is usual here.
    OpenOptions::new().access_mode(FILE_READ_ATTRIBUTES.0 | more).custom_flags(flags.0).open(path)
}

fn handle(file: &File) -> HANDLE {
    HANDLE(file.as_raw_handle())
}

/// Fills `room` with what the system says under `what`.
fn ask(
    file: &File,
    what: FILE_INFO_BY_HANDLE_CLASS,
    room: &mut [u64],
) -> windows::core::Result<()> {
    let length = size_of_val(room) as u32;
    // SAFETY: the file is open, and the room as long as is said.
    unsafe { GetFileInformationByHandleEx(handle(file), what, room.as_mut_ptr().cast(), length) }
}

fn halves(both: u64) -> [u32; 2] {
    [both as u32, (both >> 32) as u32]
}

/// `FILE_ID_INFO`; what older disks have instead isn't as long.
fn identity(file: &File) -> io::Result<Identity> {
    let mut found = [0; 3];
    if ask(file, FileIdInfo, &mut found).is_ok() {
        let number = u128::from(found[2]) << 64 | u128::from(found[1]);
        return Ok(Identity::new(found[0], number));
    }
    let mut found = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the file is open, and a structure is filled.
    unsafe { GetFileInformationByHandle(handle(file), &raw mut found) }?;
    let number = u64::from(found.nFileIndexHigh) << 32 | u64::from(found.nFileIndexLow);
    Ok(Identity::new(found.dwVolumeSerialNumber.into(), number.into()))
}

pub fn look(path: &Path, follow: bool) -> io::Result<Look> {
    look_at(&open(path, 0, follow)?)
}

pub fn look_at(file: &File) -> io::Result<Look> {
    let (mut basic, mut standard, mut tag) = ([0_u64; 5], [0_u64; 3], [0_u64; 1]);
    ask(file, FileBasicInfo, &mut basic)?;
    ask(file, FileStandardInfo, &mut standard)?;
    let attributes = halves(basic[4])[0];
    if attributes & listing::REPARSE != 0 {
        ask(file, FileAttributeTagInfo, &mut tag)?;
    }
    let kind = listing::kind(attributes, halves(tag[0])[1]);
    let is_file = kind == Kind::File;
    Ok(Look {
        kind,
        identity: identity(file)?,
        size: if is_file { standard[0] } else { 0 },
        names: Some(if is_file { halves(standard[2])[0].into() } else { 1 }),
        changed: listing::seconds(basic[2].cast_signed()),
        is_in_the_cloud: listing::is_in_the_cloud(attributes),
    })
}

/// Opens a folder so that it stays where it is for as long as it is open, and
/// those above it: nobody else may delete or rename it.
pub fn hold(path: &Path) -> io::Result<File> {
    let flags = FILE_FLAG_BACKUP_SEMANTICS | FILE_FLAG_OPEN_REPARSE_POINT;
    OpenOptions::new()
        // Opened for its attributes alone, it would hold nobody off.
        .access_mode(FILE_READ_ATTRIBUTES.0 | FILE_LIST_DIRECTORY.0)
        .share_mode(FILE_SHARE_READ.0 | FILE_SHARE_WRITE.0)
        .custom_flags(flags.0)
        .open(path)
}

/// Where an open file is, with no link on the way.
pub fn path_of(file: &File) -> io::Result<PathBuf> {
    let mut room = vec![0; 1 << 15];
    // SAFETY: the file is open, and the room as long as it is.
    let length = unsafe {
        GetFinalPathNameByHandleW(handle(file), &mut room, GETFINALPATHNAMEBYHANDLE_FLAGS(0))
    };
    match room.get(..length as usize) {
        Some(units) if length > 0 => Ok(listing::plain(Path::new(&OsString::from_wide(units)))),
        _ => Err(io::Error::last_os_error()),
    }
}

/// Whether it is a folder to Windows: a junction is, too.
pub fn is_folder(path: &Path) -> io::Result<bool> {
    let mut basic = [0; 5];
    ask(&open(path, 0, false)?, FileBasicInfo, &mut basic)?;
    Ok(halves(basic[4])[0] & listing::FOLDER != 0)
}

/// Another name for `from`, on the same disk and only where there is nothing.
pub fn rename_new(from: &Path, to: &Path) -> io::Result<()> {
    let (from, to) = (wide(&listing::verbatim(from)), wide(&listing::verbatim(to)));
    let flags = MOVE_FILE_FLAGS(0);
    // SAFETY: two texts with their ends.
    unsafe { MoveFileExW(PCWSTR(from.as_ptr()), PCWSTR(to.as_ptr()), flags) }?;
    Ok(())
}

/// A disk that is mounted in a folder shows as a link there.
pub fn is_mount(_: &Path) -> bool {
    false
}

/// Reads folders without fetching what is in the cloud.
pub struct Reader {
    room: RefCell<Vec<u64>>,
    entries: RefCell<Vec<Entry>>,
    /// The disk that the walk began on.
    volume: Cell<u64>,
    shape: Cell<Shape>,
    /// How this thread saw such files before.
    before: i8,
    /// The thread is the one it was made on.
    _here: PhantomData<*const ()>,
}

impl Reader {
    /// For a folder of this disk that isn't listed from its top.
    pub fn on(volume: u64) -> Self {
        let reader = Self::new();
        reader.volume.set(volume);
        reader
    }

    pub fn new() -> Self {
        /// `PHCM_EXPOSE_PLACEHOLDERS`: as they are, not as if they were here.
        const AS_THEY_ARE: i8 = 2;
        // SAFETY: it sets how this thread sees them, and nothing else.
        let before = unsafe { RtlSetThreadPlaceholderCompatibilityMode(AS_THEY_ARE) };
        Self {
            room: RefCell::new(vec![0; ROOM / 8]),
            entries: RefCell::default(),
            volume: Cell::new(0),
            shape: Cell::new(Shape::Long),
            before,
            _here: PhantomData,
        }
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        // Below 0 it was an error, and nothing was set.
        if self.before >= 0 {
            // SAFETY: as above.
            unsafe { RtlSetThreadPlaceholderCompatibilityMode(self.before) };
        }
    }
}

/// One that is no folder any more was replaced since it was listed.
fn trouble(code: i32, is_top: bool) -> Trouble {
    // Those that have to do with the cloud, as `winerror.h` numbers them.
    const CLOUD: std::ops::RangeInclusive<u32> = 358..=404;
    let code = code.cast_unsigned();
    let gone = [ERROR_FILE_NOT_FOUND.0, ERROR_PATH_NOT_FOUND.0, ERROR_DIRECTORY.0];
    match () {
        () if gone.contains(&code) && !is_top => Trouble::Gone,
        () if CLOUD.contains(&code) => Trouble::InTheCloud,
        () => Trouble::Refused,
    }
}

impl crate::system::Reader for Reader {
    fn list(
        &self,
        folder: &Path,
        is_top: bool,
        each: &mut dyn FnMut(&[Entry]) -> ControlFlow<()>,
    ) -> Result<u64, Trouble> {
        let failed = |error: io::Error| trouble(error.raw_os_error().unwrap_or(0), is_top);
        let open = open(folder, FILE_LIST_DIRECTORY.0, is_top).map_err(failed)?;
        if is_top {
            self.volume.set(identity(&open).map_err(failed)?.volume);
            self.shape.set(Shape::Long);
        }
        let mut room = self.room.borrow_mut();
        let mut entries = self.entries.borrow_mut();
        let asks = listing::holds_linked_files(folder);
        let mut is_first = true;
        loop {
            let what = match self.shape.get() {
                Shape::Long => FileIdExtdDirectoryInfo,
                Shape::Short => FileIdBothDirectoryInfo,
            };
            if let Err(error) = ask(&open, what, &mut room) {
                // A folder of a disk has two entries at least, but for its top.
                if error.code() == ERROR_NO_MORE_FILES.to_hresult() {
                    return Ok(0);
                }
                if is_first && self.shape.replace(Shape::Short) == Shape::Long {
                    continue;
                }
                return Err(trouble(error.code().0 & 0xffff, is_top));
            }
            is_first = false;
            // SAFETY: the bytes of the numbers, all of which were set.
            let bytes = unsafe { std::slice::from_raw_parts(room.as_ptr().cast::<u8>(), ROOM) };
            entries.clear();
            let (shape, volume) = (self.shape.get(), self.volume.get());
            listing::entries(bytes, shape, volume, OsString::from_wide, &mut entries)
                .ok_or(Trouble::Refused)?;
            for entry in entries.iter_mut().filter(|_| asks) {
                let look = &mut entry.look;
                if look.kind == Kind::File && !look.is_in_the_cloud {
                    look.names = self.names(&folder.join(&entry.name));
                }
            }
            if each(&entries).is_break() {
                return Ok(0);
            }
        }
    }

    fn sharing(&self, _: &Path, _: &Look) -> Option<Sharing> {
        None
    }

    fn names(&self, file: &Path) -> Option<u64> {
        let file = open(file, 0, false).ok()?;
        let mut standard = [0; 3];
        ask(&file, FileStandardInfo, &mut standard).ok()?;
        Some(halves(standard[2])[0].into())
    }

    /// ReFS, which a Dev Drive has, shares blocks between copies.
    fn tells_sharing(&self, folder: &Path) -> bool {
        /// `FILE_SUPPORTS_BLOCK_REFCOUNTING`.
        const SHARES: u32 = 0x0800_0000;
        let Ok(open) = open(folder, 0, true) else { return true };
        let mut flags = 0;
        // SAFETY: the folder is open, and a number is set.
        let asked = unsafe {
            GetVolumeInformationByHandleW(
                handle(&open),
                None,
                None,
                None,
                Some(&raw mut flags),
                None,
            )
        };
        asked.is_ok() && flags & SHARES == 0
    }
}

fn wide(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain([0]).collect()
}

fn text(units: &[u16]) -> String {
    let end = units.iter().position(|unit| *unit == 0).unwrap_or(units.len());
    String::from_utf16_lossy(&units[..end])
}

pub fn volume(path: &Path) -> io::Result<Volume> {
    let id = look(path, true)?.identity.volume;
    let mut root = [0; 261];
    let path = wide(path);
    // SAFETY: a text with its end, and room as long as it is.
    unsafe { GetVolumePathNameW(PCWSTR(path.as_ptr()), &mut root) }?;
    let place = PCWSTR(root.as_ptr());
    let (mut available, mut total) = (0, 0);
    // SAFETY: a text with its end, and two numbers to be set.
    unsafe { GetDiskFreeSpaceExW(place, Some(&raw mut available), Some(&raw mut total), None) }?;
    let mut label = [0; 261];
    // SAFETY: a text with its end, and room as long as it is.
    let named = unsafe { GetVolumeInformationW(place, Some(&mut label), None, None, None, None) };
    let label = if named.is_ok() { text(&label) } else { String::new() };
    let place = text(&root);
    let place = place.trim_end_matches('\\');
    // As the Explorer calls one without a name.
    let label = if label.is_empty() { "Local Disk" } else { &label };
    Ok(Volume {
        id,
        name: Some(format!("{label} ({place})")),
        space: Space { available, total, plain: None },
        patient: None,
    })
}

/// This thread gives way to the others.
pub fn quiet() {
    // SAFETY: the handle is a constant that means the calling thread.
    let _ = unsafe { SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL) };
}
