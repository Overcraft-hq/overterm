use std::fs;
use std::io;
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::path::Path;

pub(super) fn make(path: &Path) -> io::Result<()> {
    fs::DirBuilder::new().recursive(true).mode(0o700).create(path)
}

pub(super) fn is_ours(path: &Path) -> io::Result<bool> {
    let facts = fs::symlink_metadata(path)?;
    let user = rustix::process::getuid().as_raw();
    Ok(facts.is_dir() && facts.uid() == user && facts.mode() & 0o077 == 0)
}
