//! What the panel asks the disk, and does to it. All of it blocks, and none of
//! it is called on the interface's thread.

use std::borrow::Cow;
use std::cmp::{Ordering, Reverse};
use std::ffi::{OsStr, OsString};
use std::fs::{self, DirEntry};
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;

use icu_normalizer::DecomposingNormalizerBorrowed;
use overterm_platform::transfer::{self, TransferError};

/// One thing in a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub file: OsString,
    /// To be read: what isn't text in it is replaced.
    pub name: Arc<str>,
    /// Of a link, what it leads to.
    pub is_folder: bool,
    pub link: Option<Link>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    /// As it was written.
    pub to: Arc<str>,
    pub is_broken: bool,
}

/// What a folder holds, as a tree shows it.
#[derive(Debug, PartialEq, Eq)]
pub struct Listing {
    pub folder: PathBuf,
    /// Or why it can't be read.
    pub entries: Result<Vec<Entry>, String>,
}

/// Never what a person looks for in a tree.
const NOISE: [&str; 4] = [".git", ".DS_Store", "Thumbs.db", "desktop.ini"];

pub fn list(folder: &Path) -> Listing {
    let entries = fs::read_dir(folder).map(|entries| {
        let mut entries: Vec<_> = entries.flatten().filter_map(|it| entry(&it)).collect();
        entries
            .sort_by_cached_key(|it| (Reverse(it.is_folder), Key::of(&it.name), it.name.clone()));
        entries
    });
    Listing { folder: folder.to_owned(), entries: entries.map_err(|error| reason(&error)) }
}

fn entry(found: &DirEntry) -> Option<Entry> {
    let file = found.file_name();
    if NOISE.iter().any(|it| file == *it) || is_the_systems(found) {
        return None;
    }
    let name = file.to_string_lossy().into();
    let kind = found.file_type().ok()?;
    if !kind.is_symlink() {
        return Some(Entry { file, name, is_folder: kind.is_dir(), link: None });
    }
    let path = found.path();
    let to = fs::read_link(&path).map(|it| it.to_string_lossy().into()).unwrap_or_default();
    let target = fs::metadata(&path);
    let link = Link { to, is_broken: target.is_err() };
    Some(Entry { file, name, is_folder: target.is_ok_and(|it| it.is_dir()), link: Some(link) })
}

/// Windows' own files, which its Explorer doesn't show either: in a person's
/// folder a dozen of them, links that nobody may follow among them.
#[cfg(windows)]
fn is_the_systems(found: &DirEntry) -> bool {
    use std::os::windows::fs::MetadataExt as _;
    const HIDDEN_AND_SYSTEM: u32 = 0x2 | 0x4;
    found.metadata().is_ok_and(|it| it.file_attributes() & HIDDEN_AND_SYSTEM == HIDDEN_AND_SYSTEM)
}

#[cfg(not(windows))]
fn is_the_systems(_: &DirEntry) -> bool {
    false
}

/// A name as it is put in order: without its case and its accents, and its
/// numbers by what they are, so that `9.txt` comes before `10.txt`.
#[derive(PartialEq, Eq)]
struct Key(String);

impl Key {
    fn of(name: &str) -> Self {
        let plain = if name.is_ascii() {
            name.to_ascii_lowercase()
        } else {
            let apart = DecomposingNormalizerBorrowed::new_nfd().normalize(name);
            let letters = apart.chars().filter(|it| !matches!(it, '\u{300}'..='\u{36f}'));
            letters
                .map(|it| if it == 'ı' { 'i' } else { it })
                .flat_map(char::to_lowercase)
                .collect()
        };
        Self(plain)
    }
}

impl Ord for Key {
    fn cmp(&self, other: &Self) -> Ordering {
        let (mut one, mut two) = (self.0.as_str(), other.0.as_str());
        loop {
            let ((digits, rest), (others, others_rest)) = (number(one), number(two));
            if digits.is_empty() || others.is_empty() {
                let (mut ones, mut twos) = (one.chars(), two.chars());
                match (ones.next(), twos.next()) {
                    (Some(a), Some(b)) if a == b => (one, two) = (ones.as_str(), twos.as_str()),
                    (a, b) => return a.cmp(&b),
                }
                continue;
            }
            // As numbers of any length: the longer one is the greater.
            let (a, b) = (digits.trim_start_matches('0'), others.trim_start_matches('0'));
            let order = a.len().cmp(&b.len()).then_with(|| a.cmp(b));
            if order.is_ne() {
                return order;
            }
            (one, two) = (rest, others_rest);
        }
    }
}

impl PartialOrd for Key {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// The number a text begins with, and what follows.
fn number(text: &str) -> (&str, &str) {
    text.split_at(text.find(|it: char| !it.is_ascii_digit()).unwrap_or(text.len()))
}

/// Something new in a folder.
#[derive(Debug, PartialEq, Eq)]
pub struct Made {
    pub path: PathBuf,
    pub is_folder: bool,
}

/// A new file, or a folder: a name may have folders in it, which are made. A
/// name that ends in a slash is a folder's.
pub fn create(folder: &Path, name: &str, is_folder: bool) -> Result<Made, String> {
    let is_folder = is_folder || name.ends_with(is_slash);
    let path = folder.join(checked(name, true)?);
    // By what is there and not by the error, which each system has its own of.
    let failed = |error: io::Error| {
        let below = path.ancestors().skip(1).take_while(|it| *it != folder);
        let mut in_the_way = below.filter(|it| it.symlink_metadata().is_ok() && !it.is_dir());
        match in_the_way.next() {
            Some(file) => format!("“{}” isn't a folder.", name_of(file)),
            None if path.symlink_metadata().is_ok() => is_there(&path),
            None => reason(&error),
        }
    };
    if let Some(above) = path.parent() {
        fs::create_dir_all(above).map_err(failed)?;
    }
    if is_folder {
        fs::create_dir(&path).map_err(failed)?;
    } else {
        fs::File::create_new(&path).map_err(failed)?;
    }
    Ok(Made { path, is_folder })
}

/// Another name in the same folder; never that of something else.
pub fn rename(path: &Path, name: &str) -> Result<PathBuf, String> {
    let to = path.with_file_name(checked(name, false)?);
    if to == path {
        return Ok(to);
    }
    // Only its case is another: the disk may say that it is there already.
    if Key::of(&name_of(path)) == Key::of(&name_of(&to)) && are_one(path, &to) {
        fs::rename(path, &to).map_err(|error| reason(&error))?;
    } else {
        transfer::move_to(path, &to).map_err(|error| why(error, &to))?;
    }
    Ok(to)
}

/// Whether two names are of one thing. A link isn't what it leads to.
#[cfg(unix)]
fn are_one(one: &Path, two: &Path) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    let place = |path: &Path| path.symlink_metadata().map(|it| (it.dev(), it.ino())).ok();
    place(one).is_some_and(|it| place(two) == Some(it))
}

#[cfg(not(unix))]
fn are_one(one: &Path, two: &Path) -> bool {
    let real = |path: &Path| path.canonicalize().ok().filter(|_| !path.is_symlink());
    real(one).is_some_and(|it| real(two) == Some(it))
}

/// A copy beside it, under the first name that is free.
pub fn duplicate(path: &Path, stop: &AtomicBool) -> Result<PathBuf, String> {
    let is_folder = path.symlink_metadata().map_err(|error| reason(&error))?.is_dir();
    for name in other_names(path.file_name().unwrap_or_default(), is_folder) {
        let to = path.with_file_name(name);
        match transfer::copy_to(path, &to, stop) {
            Ok(()) => return Ok(to),
            Err(TransferError::Taken) => {}
            Err(error) => return Err(why(error, &to)),
        }
    }
    Err("There are too many copies of it.".into())
}

/// Why something didn't come into another folder.
#[derive(Debug, PartialEq, Eq)]
pub enum NotPut {
    /// Something else is there; it could be here.
    Taken {
        free: PathBuf,
    },
    Said(String),
}

/// Moves something, or copies it until `copies` says to stop.
pub fn put(path: &Path, to: &Path, copies: Option<&AtomicBool>) -> Result<(), NotPut> {
    let put = match copies {
        Some(stop) => transfer::copy_to(path, to, stop),
        None => transfer::move_to(path, to),
    };
    put.map_err(|error| match error {
        TransferError::Taken => {
            let is_folder = path.symlink_metadata().is_ok_and(|it| it.is_dir());
            let names = other_names(path.file_name().unwrap_or_default(), is_folder);
            let free = names.map(|it| to.with_file_name(it)).find(|it| !is_something(it));
            free.map_or_else(|| NotPut::Said(is_there(to)), |free| NotPut::Taken { free })
        }
        error => NotPut::Said(why(error, to)),
    })
}

fn is_something(path: &Path) -> bool {
    path.symlink_metadata().is_ok()
}

/// Why something may not go into a folder of the tree, by where both are.
pub fn refusal(path: &Path, folder: &Path, root: Option<&Path>) -> Option<&'static str> {
    let is_in = |path: &Path| root.is_some_and(|root| path.starts_with(root));
    if root == Some(path) || !is_in(path) || !is_in(folder) {
        return Some("Only a file of this checkout can be moved or copied here, and only into it.");
    }
    folder.starts_with(path).then_some(INTO_ITSELF)
}

const INTO_ITSELF: &str = "A folder can't go into itself.";

/// `a copy.txt`, `a copy 2.txt`… of `a.txt`, and of `a copy.txt` too.
fn other_names(name: &OsStr, is_folder: bool) -> impl Iterator<Item = OsString> {
    let path = Path::new(name);
    let ending = path.extension().filter(|_| !is_folder).map(ToOwned::to_owned);
    let stem = if ending.is_some() { path.file_stem().unwrap_or(name) } else { name };
    let stem = stem.to_str().and_then(before_copy).map_or(stem, OsStr::new).to_owned();
    (1..10_000).map(move |number| {
        let mut name = stem.clone();
        name.push(" copy");
        if number > 1 {
            name.push(format!(" {number}"));
        }
        if let Some(ending) = &ending {
            name.push(".");
            name.push(ending);
        }
        name
    })
}

/// `a` of `a copy` and of `a copy 2`.
fn before_copy(stem: &str) -> Option<&str> {
    let without = stem.trim_end_matches(|it: char| it.is_ascii_digit());
    let numbered = without.strip_suffix(' ').filter(|_| without.len() < stem.len());
    numbered.unwrap_or(stem).strip_suffix(" copy").filter(|it| !it.is_empty())
}

/// Where it is without the links on the way to it.
pub fn real(path: &Path) -> Result<PathBuf, String> {
    overterm_platform::real_path(path).map_err(|error| reason(&error))
}

/// Why something didn't come to `to`.
fn why(error: TransferError, to: &Path) -> String {
    match error {
        TransferError::Taken => is_there(to),
        TransferError::IntoItself => INTO_ITSELF.into(),
        TransferError::Failed(error) if error.kind() == io::ErrorKind::CrossesDevices => {
            "That folder is on another disk: it can be copied there, not moved.".into()
        }
        TransferError::Failed(error) => reason(&error),
        TransferError::Partly(error) => {
            format!("“{}” isn't whole: {}", name_of(to), reason(&error))
        }
        TransferError::Stopped => format!("“{}” isn't whole: it was stopped.", name_of(to)),
    }
}

/// A name that stays in the folder it is given in.
fn checked(name: &str, may_have_folders: bool) -> Result<PathBuf, String> {
    let name = name.trim().trim_end_matches(is_slash);
    if name.is_empty() {
        return Err("A name, please.".into());
    }
    let path = Path::new(name);
    let stays = path.components().all(|it| matches!(it, Component::Normal(_)));
    if !stays || name.contains('\0') || !may_have_folders && path.components().count() > 1 {
        return Err("The name can't leave this folder.".into());
    }
    Ok(path.to_owned())
}

fn is_slash(char: char) -> bool {
    std::path::is_separator(char)
}

pub fn name_of(path: &Path) -> Cow<'_, str> {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy()
}

fn is_there(path: &Path) -> String {
    format!("“{}” is already there.", name_of(path))
}

/// An error in the system's words, without its number.
fn reason(error: &io::Error) -> String {
    let said = error.to_string();
    let said = said.split(" (os error").next().unwrap_or(&said).trim_end_matches('.');
    format!("{said}.")
}
