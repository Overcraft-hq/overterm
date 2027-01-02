use std::fs;
use std::io;
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::Path;

use super::Found;

pub(super) fn make(path: &Path) -> io::Result<()> {
    fs::DirBuilder::new().recursive(true).mode(0o700).create(path)
}

pub(super) fn look(path: &Path) -> io::Result<Found> {
    let facts = fs::symlink_metadata(path)?;
    let user = rustix::process::getuid().as_raw();
    // A link's own rights say nothing: macOS gives it some, Linux all.
    let is_ours_alone = !facts.is_symlink() && facts.uid() == user && facts.mode() & 0o077 == 0;
    Ok(Found { is_folder: facts.is_dir(), is_ours_alone })
}
