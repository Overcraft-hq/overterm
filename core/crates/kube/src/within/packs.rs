//! A folder of this computer as a tar, for a container.
//!
//! Folders and files only: a link would lead elsewhere there, or nowhere, so it is left out
//! and named. Everything is owned by who unpacks it, and a file keeps whether it can be run.

use std::fs::{self, File, Metadata};
use std::io::{self, Read as _};
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use overterm_docker::tar::{BLOCK, Item, ItemKind, headers, padding};

use super::writes::{DEEPEST, NAMED};
use super::{MOST_COPIED, MOST_IN, fits_here, shown};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Packed {
    pub tar: Vec<u8>,
    pub files: usize,
    pub bytes: u64,
    /// Links, devices, and names that can't be had there.
    pub left_out: usize,
    /// Some of them, as they are shown.
    pub named: Vec<String>,
}

#[cfg(unix)]
fn mode(of: &Metadata) -> i64 {
    use std::os::unix::fs::PermissionsExt as _;
    if of.permissions().mode() & 0o111 == 0 { 0o644 } else { 0o755 }
}

#[cfg(not(unix))]
fn mode(_: &Metadata) -> i64 {
    0o644
}

fn modified(of: &Metadata) -> i64 {
    let since = of.modified().ok().and_then(|it| it.duration_since(UNIX_EPOCH).ok());
    since.and_then(|it| i64::try_from(it.as_secs()).ok()).unwrap_or(0)
}

fn couldnt(what: &Path, why: &io::Error) -> String {
    format!("{} couldn't be read: {why}.", what.display())
}

fn too_long() -> String {
    format!(
        "It is more than {} MB, so it wasn't copied. kubectl cp in a terminal has no such bound.",
        MOST_IN >> 20
    )
}

impl Packed {
    pub fn of(folder: &Path) -> Result<Self, String> {
        let mut all = Self::default();
        let mut entries = 0;
        // Of each its place here, and its names there.
        let mut open: Vec<(PathBuf, Vec<String>)> = vec![(folder.to_owned(), Vec::new())];
        while let Some((at, names)) = open.pop() {
            let mut held = Vec::new();
            for one in fs::read_dir(&at).map_err(|it| couldnt(&at, &it))? {
                held.push(one.map_err(|it| couldnt(&at, &it))?);
                entries += 1;
                if entries > MOST_COPIED {
                    return Err(format!(
                        "It holds more than {MOST_COPIED} files and folders, so it wasn't \
                         copied. kubectl cp in a terminal has no such bound."
                    ));
                }
            }
            held.sort_by_key(fs::DirEntry::file_name);
            for one in held {
                let (path, name) = (one.path(), one.file_name());
                let is = one.file_type().map_err(|it| couldnt(&path, &it))?;
                let name = name.to_str().filter(|it| fits_here(it));
                let is_kept = (is.is_dir() || is.is_file()) && names.len() < DEEPEST;
                let Some(name) = name.filter(|_| is_kept) else {
                    all.leaves_out(&names, &one.file_name().to_string_lossy());
                    continue;
                };
                let names: Vec<_> = names.iter().cloned().chain([name.to_owned()]).collect();
                if is.is_dir() {
                    let of = one.metadata().map_err(|it| couldnt(&path, &it))?;
                    all.begins(&names, ItemKind::Directory, 0, 0o755, modified(&of))?;
                    open.push((path, names));
                } else {
                    all.takes(&path, &names)?;
                }
            }
        }
        all.tar.resize(all.tar.len() + 2 * BLOCK, 0);
        Ok(all)
    }

    fn leaves_out(&mut self, folders: &[String], name: &str) {
        self.left_out += 1;
        if self.named.len() < NAMED {
            let whole: Vec<_> = folders.iter().map(String::as_str).chain([name]).collect();
            self.named.push(shown(&whole.join("/")));
        }
    }

    fn begins(
        &mut self,
        names: &[String],
        kind: ItemKind,
        size: i64,
        mode: i64,
        modified: i64,
    ) -> Result<(), String> {
        let end = if kind == ItemKind::Directory { "/" } else { "" };
        let name = format!("./{}{end}", names.join("/"));
        let head = headers(&Item { name, kind, size, mode, modified }).ok_or_else(too_long)?;
        self.tar.extend(head);
        // What thousands of empty files come to, too.
        if self.tar.len() as u64 > 2 * MOST_IN { Err(too_long()) } else { Ok(()) }
    }

    fn takes(&mut self, path: &Path, names: &[String]) -> Result<(), String> {
        let file = File::open(path).map_err(|it| couldnt(path, &it))?;
        let of = file.metadata().map_err(|it| couldnt(path, &it))?;
        if !of.is_file() {
            return Err(format!("{} is no file any more.", path.display()));
        }
        let mut data = Vec::new();
        file.take(MOST_IN - self.bytes + 1)
            .read_to_end(&mut data)
            .map_err(|it| couldnt(path, &it))?;
        self.bytes += data.len() as u64;
        if self.bytes > MOST_IN {
            return Err(too_long());
        }
        self.files += 1;
        let size = i64::try_from(data.len()).unwrap_or(i64::MAX);
        self.begins(names, ItemKind::File, size, mode(&of), modified(&of))?;
        self.tar.extend_from_slice(&data);
        self.tar.resize(self.tar.len() + padding(data.len()), 0);
        Ok(())
    }
}
