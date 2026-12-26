//! Other programs at the same files.
//!
//! A vault is Obsidian's too, and on a Mac often iCloud's, which may be
//! writing a file or may have put it away to make room. There every read and
//! write goes through the system's file coordinator; elsewhere nothing asks
//! for one. What keeps a write from losing another's is the same everywhere:
//! the file is compared with what was read, then replaced in one step
//! ([`Vault::write`](crate::vault::Vault::write)).

use std::fmt;
use std::fs::Metadata;
use std::io;
use std::path::Path;
use std::sync::Arc;

/// Where a file is while the others wait: what the work is given may not be
/// the path that was asked for, if it was moved meanwhile.
pub trait Access: fmt::Debug + Send + Sync {
    /// Runs `work` while nobody writes `path`. Unless `quietly`, a program
    /// that has it open is asked to save it first.
    fn read(&self, path: &Path, quietly: bool, work: &mut dyn FnMut(&Path)) -> io::Result<()>;

    /// Runs `work` while nobody else reads or writes `path`.
    fn write(&self, path: &Path, work: &mut dyn FnMut(&Path)) -> io::Result<()>;

    /// Runs `work`, which moves `from` to `to`.
    fn rename(&self, from: &Path, to: &Path, work: &mut dyn FnMut(&Path, &Path)) -> io::Result<()>;

    /// Asks for a file that is only in the cloud; returns before it is here.
    fn fetch(&self, path: &Path) -> io::Result<()>;
}

/// This system's.
pub fn system() -> Arc<dyn Access> {
    #[cfg(target_os = "macos")]
    return Arc::new(macos::Coordinated);
    #[cfg(not(target_os = "macos"))]
    Arc::new(Plain)
}

/// Nobody is asked to wait.
#[derive(Debug, Clone, Copy)]
pub struct Plain;

impl Access for Plain {
    fn read(&self, path: &Path, _: bool, work: &mut dyn FnMut(&Path)) -> io::Result<()> {
        work(path);
        Ok(())
    }

    fn write(&self, path: &Path, work: &mut dyn FnMut(&Path)) -> io::Result<()> {
        work(path);
        Ok(())
    }

    fn rename(&self, from: &Path, to: &Path, work: &mut dyn FnMut(&Path, &Path)) -> io::Result<()> {
        work(from, to);
        Ok(())
    }

    fn fetch(&self, _path: &Path) -> io::Result<()> {
        Err(io::Error::new(io::ErrorKind::Unsupported, "nothing here fetches files"))
    }
}

/// Whether a file's name is here and its text isn't: reading it would fetch
/// it, and wait. iCloud's on a Mac, OneDrive's and iCloud's on Windows.
pub(crate) fn is_away(about: &Metadata) -> bool {
    #[cfg(target_os = "macos")]
    {
        use std::os::macos::fs::MetadataExt;
        const SF_DATALESS: u32 = 0x4000_0000;
        about.st_flags() & SF_DATALESS != 0
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        const OFFLINE: u32 = 0x1000;
        const RECALL_ON_DATA_ACCESS: u32 = 0x0040_0000;
        about.file_attributes() & (OFFLINE | RECALL_ON_DATA_ACCESS) != 0
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = about;
        false
    }
}

#[cfg(target_os = "macos")]
mod macos {
    use std::cell::RefCell;
    use std::io;
    use std::path::{Path, PathBuf};
    use std::ptr::NonNull;

    use block2::StackBlock;
    use objc2::rc::{Retained, autoreleasepool};
    use objc2_foundation::{
        NSError, NSFileCoordinator, NSFileCoordinatorReadingOptions as Reading,
        NSFileCoordinatorWritingOptions as Writing, NSFileManager, NSURL,
    };

    use super::Access;

    /// Through `NSFileCoordinator`, as iCloud and the Mac's own programs.
    #[derive(Debug, Clone, Copy)]
    pub struct Coordinated;

    fn url(path: &Path) -> io::Result<Retained<NSURL>> {
        NSURL::from_file_path(path).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidInput, "its name isn't one macOS can be told")
        })
    }

    fn told(error: Option<Retained<NSError>>) -> io::Result<()> {
        error
            .map_or(Ok(()), |error| Err(io::Error::other(error.localizedDescription().to_string())))
    }

    #[allow(unsafe_code, reason = "a block is given its URL as a pointer")]
    fn path(url: NonNull<NSURL>, asked: &Path) -> PathBuf {
        // SAFETY: the coordinator hands a URL that lives while the block runs.
        let url = unsafe { url.as_ref() };
        url.to_file_path().unwrap_or_else(|| asked.to_owned())
    }

    impl Access for Coordinated {
        fn read(&self, asked: &Path, quietly: bool, work: &mut dyn FnMut(&Path)) -> io::Result<()> {
            let how = if quietly { Reading::WithoutChanges } else { Reading::empty() };
            autoreleasepool(|_| {
                let mut error = None;
                let work = RefCell::new(work);
                let block = StackBlock::new(|url| (work.borrow_mut())(&path(url, asked)));
                NSFileCoordinator::new().coordinateReadingItemAtURL_options_error_byAccessor(
                    &*url(asked)?,
                    how,
                    Some(&mut error),
                    &block,
                );
                told(error)
            })
        }

        fn write(&self, asked: &Path, work: &mut dyn FnMut(&Path)) -> io::Result<()> {
            autoreleasepool(|_| {
                let mut error = None;
                let work = RefCell::new(work);
                let block = StackBlock::new(|url| (work.borrow_mut())(&path(url, asked)));
                NSFileCoordinator::new().coordinateWritingItemAtURL_options_error_byAccessor(
                    &*url(asked)?,
                    Writing::empty(),
                    Some(&mut error),
                    &block,
                );
                told(error)
            })
        }

        fn rename(
            &self,
            from: &Path,
            to: &Path,
            work: &mut dyn FnMut(&Path, &Path),
        ) -> io::Result<()> {
            autoreleasepool(|_| {
                let mut error = None;
                let work = RefCell::new(work);
                let block = StackBlock::new(|old, new| {
                    (work.borrow_mut())(&path(old, from), &path(new, to));
                });
                NSFileCoordinator::new()
                    .coordinateWritingItemAtURL_options_writingItemAtURL_options_error_byAccessor(
                        &*url(from)?,
                        Writing::ForMoving,
                        &*url(to)?,
                        Writing::ForReplacing,
                        Some(&mut error),
                        &block,
                    );
                told(error)
            })
        }

        fn fetch(&self, path: &Path) -> io::Result<()> {
            autoreleasepool(|_| {
                NSFileManager::defaultManager()
                    .startDownloadingUbiquitousItemAtURL_error(&*url(path)?)
                    .map_err(|error| io::Error::other(error.localizedDescription().to_string()))
            })
        }
    }
}
