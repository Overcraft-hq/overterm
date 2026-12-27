//! What Windows writes of a folder's entries, read out of its bytes.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

use crate::system::{Entry, Kind, Look};
use crate::tree::Identity;

/// Which of two shapes a listing has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shape {
    /// `FILE_ID_EXTD_DIR_INFO`: NTFS and ReFS, a file's number in 128 bits.
    Long,
    /// `FILE_ID_BOTH_DIR_INFO`: older disks, in 64.
    Short,
}

/// Attributes and tags, as `winnt.h` numbers them.
pub const FOLDER: u32 = 0x10;
const DEVICE: u32 = 0x40;
pub const REPARSE: u32 = 0x400;
const OFFLINE: u32 = 0x1000;
const FETCHED_ON_OPEN: u32 = 0x4_0000;
const FETCHED_ON_READING: u32 = 0x40_0000;
/// Of a tag: it leads to another place, as a link, a junction and a disk
/// mounted in a folder do. Others are files in a special form, and are here.
const LEADS_AWAY: u32 = 0x2000_0000;

pub fn kind(attributes: u32, tag: u32) -> Kind {
    match () {
        () if attributes & REPARSE != 0 && tag & LEADS_AWAY != 0 => Kind::Link,
        () if attributes & FOLDER != 0 => Kind::Folder,
        () if attributes & DEVICE != 0 => Kind::Other,
        () => Kind::File,
    }
}

pub fn is_in_the_cloud(attributes: u32) -> bool {
    attributes & (OFFLINE | FETCHED_ON_OPEN | FETCHED_ON_READING) != 0
}

/// From tenths of a microsecond since 1601 to seconds since 1970.
pub fn seconds(time: i64) -> i64 {
    time.div_euclid(10_000_000) - 11_644_473_600
}

fn number<const N: usize>(bytes: &[u8], at: usize) -> Option<[u8; N]> {
    bytes.get(at..)?.first_chunk().copied()
}

/// Puts the entries of one answer into `into`. How many names a file has isn't
/// among them.
pub fn entries(
    bytes: &[u8],
    shape: Shape,
    volume: u64,
    name: impl Fn(&[u16]) -> OsString,
    into: &mut Vec<Entry>,
) -> Option<()> {
    let mut at = 0;
    loop {
        let one = bytes.get(at..)?;
        let u32_at = |at| number(one, at).map(u32::from_le_bytes);
        let i64_at = |at| number(one, at).map(i64::from_le_bytes);
        let attributes = u32_at(56)?;
        let length = u32_at(60)? as usize;
        let (tag, number, start) = match shape {
            Shape::Long => (u32_at(68)?, u128::from_le_bytes(number(one, 72)?), 88),
            // The tag is where the length of its other attributes would be.
            Shape::Short => (u32_at(64)?, i64_at(96)?.cast_unsigned().into(), 104),
        };
        let units = one.get(start..start + length)?.as_chunks::<2>().0;
        let units: Vec<u16> = units.iter().map(|unit| u16::from_le_bytes(*unit)).collect();
        // The folder itself, and the one it is in.
        if !matches!(&units[..], [46] | [46, 46]) {
            let kind = kind(attributes, tag);
            let size = if kind == Kind::File { i64_at(48)?.max(0).cast_unsigned() } else { 0 };
            let look = Look {
                kind,
                identity: Identity::new(volume, number),
                size,
                names: if kind == Kind::File { None } else { Some(1) },
                changed: seconds(i64_at(24)?),
                is_in_the_cloud: is_in_the_cloud(attributes),
            };
            into.push(Entry { name: name(&units), look, may_share: false, is_mount: false });
        }
        match u32_at(0)? as usize {
            0 => return Some(()),
            next => at += next,
        }
    }
}

/// Folders where a package manager puts files that have another name in its
/// store. Elsewhere a file is asked for its names only when it is met twice:
/// each has to be opened for that.
pub fn holds_linked_files(folder: &std::path::Path) -> bool {
    const THEIRS: [&str; 6] =
        ["node_modules", ".pnpm", ".pnpm-store", ".venv", "venv", "site-packages"];
    folder.iter().any(|name| THEIRS.iter().any(|one| name.eq_ignore_ascii_case(one)))
}

/// `path` as programs write it, without the `\\?\` that Windows answers with.
pub fn plain(path: &Path) -> PathBuf {
    let Some(text) = path.to_str() else { return path.to_owned() };
    if let Some(share) = text.strip_prefix(r"\\?\UNC\") {
        return format!(r"\\{share}").into();
    }
    let rest = text.strip_prefix(r"\\?\").filter(|rest| rest.as_bytes().get(1) == Some(&b':'));
    rest.map_or_else(|| path.to_owned(), PathBuf::from)
}

/// The other way round: a full path that Windows takes as it is, however long,
/// and with a point or a space at the end of a name, which it leaves out of
/// others. `name.` would be another file.
pub fn verbatim(path: &Path) -> PathBuf {
    let Some(text) = path.to_str() else { return path.to_owned() };
    let text = text.replace('/', r"\");
    match text.as_bytes() {
        [b'\\', b'\\', b'?' | b'.', ..] => path.to_owned(),
        [b'\\', b'\\', ..] => format!(r"\\?\UNC\{}", &text[2..]).into(),
        [_, b':', b'\\', ..] => format!(r"\\?\{text}").into(),
        _ => path.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::*;

    #[test]
    fn a_path_is_written_as_programs_do() {
        for (given, expected) in [
            (r"\\?\C:\a b\c", r"C:\a b\c"),
            (r"\\?\UNC\server\share\x", r"\\server\share\x"),
            (r"\\?\Volume{1}\x", r"\\?\Volume{1}\x"),
            (r"C:\x", r"C:\x"),
        ] {
            assert_eq!(plain(Path::new(given)), Path::new(expected));
        }
    }

    #[test]
    fn a_path_that_is_taken_as_it_is() {
        for (given, expected) in [
            (r"C:\a b\c.", r"\\?\C:\a b\c."),
            (r"C:\a/b/c", r"\\?\C:\a\b\c"),
            (r"\\server\share\x", r"\\?\UNC\server\share\x"),
            (r"\\?\C:\x", r"\\?\C:\x"),
            (r"\\?\Volume{1}\x", r"\\?\Volume{1}\x"),
            (r"C:x", r"C:x"),
        ] {
            assert_eq!(verbatim(Path::new(given)), Path::new(expected));
            assert_eq!(plain(&verbatim(Path::new(expected))), plain(Path::new(expected)));
        }
    }

    const TIME: i64 = 134_000_000_000_000_000;

    fn bytes(shape: Shape, next: u32, name: &str, attributes: u32, tag: u32) -> Vec<u8> {
        let units: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let mut bytes = vec![0; if shape == Shape::Long { 88 } else { 104 }];
        let mut set = |at: usize, with: &[u8]| bytes[at..at + with.len()].copy_from_slice(with);
        set(0, &next.to_le_bytes());
        set(24, &TIME.to_le_bytes());
        set(48, &4_096_i64.to_le_bytes());
        set(56, &attributes.to_le_bytes());
        set(60, &(units.len() as u32).to_le_bytes());
        match shape {
            Shape::Long => {
                set(68, &tag.to_le_bytes());
                set(72, &(7_u128 << 64 | 9).to_le_bytes());
            }
            Shape::Short => {
                set(64, &tag.to_le_bytes());
                set(96, &9_i64.to_le_bytes());
            }
        }
        bytes.extend(units);
        bytes.resize(next.max(bytes.len() as u32) as usize, 0);
        bytes
    }

    fn read(shape: Shape, bytes: &[u8]) -> Vec<Entry> {
        let mut found = Vec::new();
        let name = |units: &[u16]| String::from_utf16_lossy(units).into();
        entries(bytes, shape, 3, name, &mut found).unwrap();
        found
    }

    #[test]
    fn both_shapes_say_the_same() {
        for (shape, number) in [(Shape::Long, 7_u128 << 64 | 9), (Shape::Short, 9)] {
            let mut all = bytes(shape, 128, "..", FOLDER, 0);
            all.extend(bytes(shape, 128, "ölçü", 0x20, 0));
            all.extend(bytes(shape, 128, "src", FOLDER, 0));
            all.extend(bytes(shape, 0, "junction", FOLDER | REPARSE, 0xa000_0003));
            let found = read(shape, &all);
            let names: Vec<_> = found.iter().map(|entry| entry.name.to_str().unwrap()).collect();
            assert_eq!(names, ["ölçü", "src", "junction"]);
            let kinds: Vec<_> = found.iter().map(|entry| entry.look.kind).collect();
            assert_eq!(kinds, [Kind::File, Kind::Folder, Kind::Link]);
            let sizes: Vec<_> = found.iter().map(|entry| entry.look.size).collect();
            assert_eq!(sizes, [4_096, 0, 0]);
            assert_eq!(found[0].look.identity, Identity::new(3, number));
            assert_eq!(found[0].look.changed, 1_755_526_400);
            assert_eq!((found[0].look.names, found[1].look.names), (None, Some(1)));
        }
    }

    #[test]
    fn a_file_in_a_special_form_is_a_file_and_one_in_the_cloud_is_known() {
        // Compressed by the system, and OneDrive's, here and not.
        assert_eq!(kind(REPARSE, 0x8000_0017), Kind::File);
        assert_eq!(kind(REPARSE | FOLDER, 0x9000_601a), Kind::Folder);
        assert_eq!(kind(REPARSE, 0xa000_000c), Kind::Link);
        assert!(!is_in_the_cloud(REPARSE) && is_in_the_cloud(REPARSE | FETCHED_ON_READING));
        assert!(is_in_the_cloud(OFFLINE) && is_in_the_cloud(FETCHED_ON_OPEN));
    }

    #[test]
    fn an_answer_that_is_cut_short_is_no_answer() {
        let whole = bytes(Shape::Long, 0, "name", 0, 0);
        let mut found = Vec::new();
        let name = |_: &[u16]| OsString::new();
        for length in 0..whole.len() {
            assert!(entries(&whole[..length], Shape::Long, 3, name, &mut found).is_none());
        }
        let past = bytes(Shape::Long, 100_000, "name", 0, 0);
        assert!(entries(&past[..200], Shape::Long, 3, name, &mut found).is_none());
    }

    #[test]
    fn where_files_have_a_name_in_a_store() {
        assert!(holds_linked_files(Path::new("/w/app/node_modules/.pnpm/x")));
        assert!(holds_linked_files(Path::new("/w/.VENV/Lib")));
        assert!(!holds_linked_files(Path::new("/w/target/debug")));
    }
}
