use std::io;
use std::path::{Path, PathBuf};

/// Where something really is, no link on the way to it, written as programs know it:
/// on Windows [`Path::canonicalize`]'s begins with `\\?\`, which many don't.
pub fn real_path(path: &Path) -> io::Result<PathBuf> {
    let real = path.canonicalize()?;
    #[cfg(windows)]
    let real = crate::win32::plain(&real);
    Ok(real)
}
