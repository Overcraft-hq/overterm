//! The files a model names beside itself: an OBJ's materials and pictures, a
//! glTF's buffers, a USD's layers.
//!
//! A model comes from anywhere, and what it names is not a reason to read
//! `/etc` or somebody's keys. So a reader never opens a file: it asks for a
//! name, which [`plain_name`] has made a relative one with no `..`, and
//! whoever answers looks again.

use std::path::{Path, PathBuf};

/// Why a named file isn't given.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Refusal {
    /// Not in the model's folder, or a link leading out of it.
    Outside,
    Missing,
    TooLarge,
}

impl Refusal {
    /// For the way to the process that reads; 0 is an answer.
    pub(crate) fn number(self) -> u32 {
        match self {
            Self::Outside => 1,
            Self::Missing => 2,
            Self::TooLarge => 3,
        }
    }

    pub(crate) fn of_number(number: u32) -> Self {
        match number {
            1 => Self::Outside,
            3 => Self::TooLarge,
            _ => Self::Missing,
        }
    }
}

/// Answers for the files beside a model.
pub trait Siblings {
    /// The bytes of `name`, no more than `most` of them.
    fn read(&self, name: &str, most: u64) -> Result<Vec<u8>, Refusal>;
}

/// For a model with no folder: bytes out of a bucket.
#[derive(Debug, Clone, Copy, Default)]
pub struct NoSiblings;

impl Siblings for NoSiblings {
    fn read(&self, _: &str, _: u64) -> Result<Vec<u8>, Refusal> {
        Err(Refusal::Missing)
    }
}

/// `name` as a path under the model's folder: forward slashes, no `.` or
/// `..`. None for one that leads elsewhere: a whole path, a drive's, a
/// home's, an address, one that climbs out.
pub fn plain_name(name: &str) -> Option<String> {
    under("", name)
}

/// `name`, as a file in `folder` (a plain name itself, or empty) says it.
/// `..` climbs, as far as the model's own folder.
pub(crate) fn under(folder: &str, name: &str) -> Option<String> {
    let name = name.replace('\\', "/");
    // A colon is a drive's, a stream's or an address's.
    if name.starts_with(['/', '~']) || name.contains(['\0', ':']) {
        return None;
    }
    let mut parts: Vec<&str> = folder.split('/').filter(|part| !part.is_empty()).collect();
    for part in name.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            part => parts.push(part),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// The folder a plain name is in; empty for the model's own.
pub(crate) fn folder_of(name: &str) -> &str {
    name.rsplit_once('/').map_or("", |(folder, _)| folder)
}

/// The model's own folder on disk.
#[derive(Debug, Clone)]
pub struct Folder {
    /// Its links resolved.
    root: PathBuf,
}

impl Folder {
    /// The folder `file` is in. A model that is itself a link stands where
    /// the link leads.
    pub fn of(file: &Path) -> std::io::Result<Self> {
        let whole = std::fs::canonicalize(file)?;
        let root = whole.parent().map_or_else(|| whole.clone(), Path::to_path_buf);
        Ok(Self { root })
    }
}

impl Siblings for Folder {
    fn read(&self, name: &str, most: u64) -> Result<Vec<u8>, Refusal> {
        use std::io::Read;
        let name = plain_name(name).ok_or(Refusal::Outside)?;
        let mut path = self.root.clone();
        path.extend(name.split('/'));
        let path = std::fs::canonicalize(path).map_err(|_| Refusal::Missing)?;
        if !path.starts_with(&self.root) || path == self.root {
            return Err(Refusal::Outside);
        }
        let file = open(&path).ok_or(Refusal::Missing)?;
        let about = file.metadata().map_err(|_| Refusal::Missing)?;
        if about.len() > most {
            return Err(Refusal::TooLarge);
        }
        let mut bytes = Vec::with_capacity(usize::try_from(about.len()).unwrap_or(0));
        // It may have grown since.
        file.take(most).read_to_end(&mut bytes).map_err(|_| Refusal::Missing)?;
        Ok(bytes)
    }
}

/// The regular file at `path`, whose links are resolved.
pub(crate) fn open(path: &Path) -> Option<std::fs::File> {
    // Looked at before it is opened: a pipe would be waited for.
    let found = std::fs::symlink_metadata(path).ok()?;
    if !found.is_file() {
        return None;
    }
    let mut options = std::fs::File::options();
    options.read(true);
    // FILE_FLAG_OPEN_REPARSE_POINT: a link put there since is opened itself,
    // which is no file.
    #[cfg(windows)]
    std::os::windows::fs::OpenOptionsExt::custom_flags(&mut options, 0x0020_0000);
    let file = options.open(path).ok()?;
    let about = file.metadata().ok()?;
    // The one that was looked at, not what a link put there since leads to.
    #[cfg(unix)]
    let is_same = {
        use std::os::unix::fs::MetadataExt;
        (about.dev(), about.ino()) == (found.dev(), found.ino())
    };
    #[cfg(not(unix))]
    let is_same = true;
    (about.is_file() && is_same).then_some(file)
}

/// What one model has asked for, counted.
pub(crate) struct Counted<'a> {
    job: crate::limits::Job<'a>,
    files: std::cell::Cell<usize>,
    bytes: std::cell::Cell<u64>,
}

impl<'a> Counted<'a> {
    pub fn new(job: &crate::limits::Job<'a>) -> Self {
        Self { job: *job, files: Default::default(), bytes: Default::default() }
    }

    /// A plain name's bytes, within what is left of the limits.
    pub fn read(&self, name: &str, most: u64) -> Result<Vec<u8>, Refusal> {
        let limits = self.job.limits;
        if self.files.get() >= limits.sibling_files {
            return Err(Refusal::TooLarge);
        }
        self.files.set(self.files.get() + 1);
        let left = limits.sibling_bytes - self.bytes.get();
        let bytes = self.job.siblings.read(name, most.min(left))?;
        self.bytes.set((self.bytes.get() + bytes.len() as u64).min(limits.sibling_bytes));
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_stays_in_the_folder() {
        assert_eq!(plain_name("a.bin").as_deref(), Some("a.bin"));
        assert_eq!(plain_name("./textures//wood.png").as_deref(), Some("textures/wood.png"));
        assert_eq!(plain_name("textures\\wood.png").as_deref(), Some("textures/wood.png"));
        assert_eq!(plain_name("a/../b.bin").as_deref(), Some("b.bin"));
        for outside in [
            "/etc/passwd",
            "~/.ssh/id",
            "../a",
            "a/../../b",
            "C:\\a",
            "c:a",
            "\\\\host\\a",
            "http://a/b",
            "file:///etc/passwd",
            "a\0b",
            "",
            ".",
            "a/..",
        ] {
            assert_eq!(plain_name(outside), None, "{outside:?}");
        }
        assert_eq!(under("scene/parts", "../wood.png").as_deref(), Some("scene/wood.png"));
        assert_eq!(under("scene", "../../wood.png"), None);
    }

    #[test]
    fn the_folder_answers_for_its_own_files_only() {
        let outside = tempfile::tempdir().unwrap();
        std::fs::write(outside.path().join("secret"), "secret").unwrap();
        let folder = outside.path().join("model");
        std::fs::create_dir_all(folder.join("inner")).unwrap();
        std::fs::write(folder.join("model.obj"), "v").unwrap();
        std::fs::write(folder.join("inner/paint.mtl"), "paint").unwrap();
        let siblings = Folder::of(&folder.join("model.obj")).unwrap();
        assert_eq!(siblings.read("inner/paint.mtl", 100), Ok(b"paint".to_vec()));
        assert_eq!(siblings.read("inner/paint.mtl", 4), Err(Refusal::TooLarge));
        assert_eq!(siblings.read("../secret", 100), Err(Refusal::Outside));
        assert_eq!(siblings.read("inner", 100), Err(Refusal::Missing));
        assert_eq!(siblings.read("nothing", 100), Err(Refusal::Missing));
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(outside.path().join("secret"), folder.join("link")).unwrap();
            std::os::unix::fs::symlink(outside.path(), folder.join("up")).unwrap();
            std::os::unix::fs::symlink("inner/paint.mtl", folder.join("near")).unwrap();
            assert_eq!(siblings.read("link", 100), Err(Refusal::Outside));
            assert_eq!(siblings.read("up/secret", 100), Err(Refusal::Outside));
            assert_eq!(siblings.read("near", 100), Ok(b"paint".to_vec()));
            // No file: refused, not waited for.
            let _socket = std::os::unix::net::UnixListener::bind(folder.join("socket")).unwrap();
            assert_eq!(siblings.read("socket", 100), Err(Refusal::Missing));
        }
    }
}
