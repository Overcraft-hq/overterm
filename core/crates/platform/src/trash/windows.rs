//! `IFileOperation`, which does what the Explorer does: the item goes to its
//! disk's own bin and can be put back from there.

#![allow(unsafe_code, reason = "the shell is spoken to through COM")]

use std::cell::RefCell;
use std::ffi::OsString;
use std::io;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use windows::Win32::Foundation::E_ABORT;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoCreateInstance,
    CoInitializeEx, CoTaskMemFree, CoUninitialize,
};
use windows::Win32::UI::Shell::{
    FOF_NO_UI, FOF_WANTNUKEWARNING, FOFX_ADDUNDORECORD, FOFX_EARLYFAILURE, FOFX_RECYCLEONDELETE,
    FileOperation, IFileOperation, IFileOperationProgressSink, IFileOperationProgressSink_Impl,
    IShellItem, SHCreateItemFromParsingName, SIGDN_FILESYSPATH, TSF_DELETE_RECYCLE_IF_POSSIBLE,
};
use windows::core::{HRESULT, HSTRING, PCWSTR, Ref, Result as Com, implement};

use super::TrashError;
use crate::win32::plain;

pub(super) fn put(path: &Path) -> Result<PathBuf, TrashError> {
    // The shell doesn't know the longer way of writing a path. What only that
    // one can name (`notes.`) would be another file to it: `notes`.
    let known = plain(path);
    let failed = |why: String| TrashError::Failed { path: known.clone(), why };
    if std::path::absolute(&known).ok().as_ref() != Some(&known) {
        return Err(TrashError::Refused {
            path: path.to_owned(),
            why: "Windows' recycle bin can't be told such a name",
        });
    }
    // A thread of its own: what kind of COM the caller's has is the caller's.
    let (done, landed) = std::thread::scope(|scope| {
        let recycling = scope.spawn(|| {
            let landing = Rc::default();
            let done = recycle(&known, &landing).map_err(|error| told(&error));
            (done, landing.take())
        });
        recycling.join().unwrap_or_else(|_| (Err("it broke off".to_owned()), Landing::default()))
    });
    match (done, landed) {
        (_, Landing::None) => Err(TrashError::NoTrash {
            path: path.to_owned(),
            source: io::Error::new(io::ErrorKind::Unsupported, "it would have been deleted"),
        }),
        (Ok(()), Landing::At(landed)) => Ok(landed),
        (Err(why), _) => Err(failed(why)),
        (Ok(()), Landing::Unknown) => {
            Err(failed("the recycle bin didn't say where it went".to_owned()))
        }
    }
}

/// The shell has codes of its own that Windows has no words for: it has them where a program
/// uses something in the folder.
fn told(error: &windows::core::Error) -> String {
    let words = error.message();
    match words.trim() {
        "" => {
            let code = error.code().0;
            format!("Windows refused it ({code:#010x}): a program may be using something in it")
        }
        words => words.trim_end_matches('.').to_owned(),
    }
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
enum Landing {
    #[default]
    Unknown,
    /// There is no bin for it: another computer's disk has none.
    None,
    At(PathBuf),
}

/// COM on this thread, until it is dropped.
struct Apartment;

impl Apartment {
    fn enter() -> Com<Self> {
        // SAFETY: left again by `drop`, on the same thread: it is no value
        // that is sent.
        unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) }.ok()?;
        Ok(Self)
    }
}

impl Drop for Apartment {
    fn drop(&mut self) {
        // SAFETY: entered once, and all that was made in it is gone.
        unsafe { CoUninitialize() };
    }
}

fn recycle(path: &Path, landing: &Rc<RefCell<Landing>>) -> Com<()> {
    // First here, so last to go.
    let _apartment = Apartment::enter()?;
    let watching: IFileOperationProgressSink = Watching(landing.clone()).into();
    // SAFETY: every pointer is one of COM's own, counted by its type, and all
    // of it happens on this thread.
    unsafe {
        let operation: IFileOperation =
            CoCreateInstance(&FileOperation, None, CLSCTX_INPROC_SERVER)?;
        // It asks nothing, but for one thing: before it deletes what the bin
        // is too small for.
        operation.SetOperationFlags(
            FOFX_RECYCLEONDELETE
                | FOFX_ADDUNDORECORD
                | FOFX_EARLYFAILURE
                | FOF_NO_UI
                | FOF_WANTNUKEWARNING,
        )?;
        let item: IShellItem = SHCreateItemFromParsingName(&HSTRING::from(path), None)?;
        operation.DeleteItem(&item, &watching)?;
        operation.PerformOperations()?;
        if operation.GetAnyOperationsAborted()?.as_bool() {
            return Err(E_ABORT.into());
        }
    }
    Ok(())
}

/// Told of each step, and asked before.
#[implement(IFileOperationProgressSink)]
struct Watching(Rc<RefCell<Landing>>);

#[allow(non_snake_case, reason = "COM's names")]
impl IFileOperationProgressSink_Impl for Watching_Impl {
    /// Whether it goes to a bin is known only here.
    fn PreDeleteItem(&self, flags: u32, _: Ref<'_, IShellItem>) -> Com<()> {
        if flags & TSF_DELETE_RECYCLE_IF_POSSIBLE.0.cast_unsigned() == 0 {
            self.0.replace(Landing::None);
            return Err(E_ABORT.into());
        }
        Ok(())
    }

    fn PostDeleteItem(
        &self,
        _: u32,
        _: Ref<'_, IShellItem>,
        _: HRESULT,
        landed: Ref<'_, IShellItem>,
    ) -> Com<()> {
        let Some(landed) = landed.as_ref() else { return Ok(()) };
        // SAFETY: the text is ours to free, once it was copied.
        let path = unsafe {
            let text = landed.GetDisplayName(SIGDN_FILESYSPATH)?;
            let path = PathBuf::from(OsString::from_wide(text.as_wide()));
            CoTaskMemFree(Some(text.0.cast_const().cast()));
            path
        };
        self.0.replace(Landing::At(path));
        Ok(())
    }

    fn StartOperations(&self) -> Com<()> {
        Ok(())
    }

    fn FinishOperations(&self, _: HRESULT) -> Com<()> {
        Ok(())
    }

    fn PreRenameItem(&self, _: u32, _: Ref<'_, IShellItem>, _: &PCWSTR) -> Com<()> {
        Ok(())
    }

    fn PostRenameItem(
        &self,
        _: u32,
        _: Ref<'_, IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<'_, IShellItem>,
    ) -> Com<()> {
        Ok(())
    }

    fn PreMoveItem(
        &self,
        _: u32,
        _: Ref<'_, IShellItem>,
        _: Ref<'_, IShellItem>,
        _: &PCWSTR,
    ) -> Com<()> {
        Ok(())
    }

    fn PostMoveItem(
        &self,
        _: u32,
        _: Ref<'_, IShellItem>,
        _: Ref<'_, IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<'_, IShellItem>,
    ) -> Com<()> {
        Ok(())
    }

    fn PreCopyItem(
        &self,
        _: u32,
        _: Ref<'_, IShellItem>,
        _: Ref<'_, IShellItem>,
        _: &PCWSTR,
    ) -> Com<()> {
        Ok(())
    }

    fn PostCopyItem(
        &self,
        _: u32,
        _: Ref<'_, IShellItem>,
        _: Ref<'_, IShellItem>,
        _: &PCWSTR,
        _: HRESULT,
        _: Ref<'_, IShellItem>,
    ) -> Com<()> {
        Ok(())
    }

    fn PreNewItem(&self, _: u32, _: Ref<'_, IShellItem>, _: &PCWSTR) -> Com<()> {
        Ok(())
    }

    fn PostNewItem(
        &self,
        _: u32,
        _: Ref<'_, IShellItem>,
        _: &PCWSTR,
        _: &PCWSTR,
        _: u32,
        _: HRESULT,
        _: Ref<'_, IShellItem>,
    ) -> Com<()> {
        Ok(())
    }

    fn UpdateProgress(&self, _: u32, _: u32) -> Com<()> {
        Ok(())
    }

    fn ResetTimer(&self) -> Com<()> {
        Ok(())
    }

    fn PauseTimer(&self) -> Com<()> {
        Ok(())
    }

    fn ResumeTimer(&self) -> Com<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::super::{Trash, TrashError};
    use super::*;

    /// Takes out of the bin what a test put there, and what the bin wrote
    /// down of it: `$Rx.txt` and `$Ix.txt`. Nothing else.
    fn take_out(landed: &Path) {
        let name = landed.file_name().unwrap().to_str().unwrap();
        let written = landed.with_file_name(name.replacen("$R", "$I", 1));
        assert!(name.starts_with("$R") && written.is_file(), "{landed:?}");
        fs::remove_file(written).unwrap();
        if landed.is_dir() {
            fs::remove_dir_all(landed).unwrap();
        } else {
            fs::remove_file(landed).unwrap();
        }
    }

    #[test]
    fn what_is_deleted_lands_in_the_recycle_bin() {
        let desk = tempfile::tempdir().unwrap();
        let (file, folder) = (desk.path().join("çöp 1.txt"), desk.path().join("folder"));
        fs::write(&file, "text").unwrap();
        fs::create_dir(&folder).unwrap();
        fs::write(folder.join("in"), "it").unwrap();
        for (path, inside) in [(&file, ""), (&folder, "in")] {
            let landed = Trash::system().put(path).unwrap();
            assert!(landed.components().any(|part| part.as_os_str() == "$Recycle.Bin"));
            assert!(!path.exists());
            let read = if inside.is_empty() { landed.clone() } else { landed.join(inside) };
            assert_eq!(
                fs::read_to_string(read).unwrap(),
                if inside.is_empty() { "text" } else { "it" }
            );
            take_out(&landed);
        }
    }

    /// `notes.` is `notes` to all but the longest way of writing a path.
    #[test]
    fn a_name_the_bin_would_take_for_another_is_refused() {
        let desk = tempfile::tempdir().unwrap();
        let whole = desk.path().canonicalize().unwrap();
        let (odd, other) = (whole.join("notes."), whole.join("notes"));
        fs::write(&odd, "odd").unwrap();
        fs::write(&other, "other").unwrap();
        let refused = Trash::system().put(&odd);
        assert!(matches!(refused, Err(TrashError::Refused { .. })), "{refused:?}");
        assert_eq!(fs::read_to_string(&odd).unwrap(), "odd");
        assert_eq!(fs::read_to_string(&other).unwrap(), "other");
        fs::remove_file(odd).unwrap();
    }
}
