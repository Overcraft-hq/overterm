//! Where a plan is while it is Overterm's. It holds every secret in the clear.

use std::io;
use std::path::{Path, PathBuf};
use std::{fmt, fs};

use overterm_platform::process::ProcessId;
use overterm_platform::sealed::Sealed;
use overterm_platform::{Folder, Folders};
use tempfile::TempDir;

use crate::long::Out;

/// The folder of all runs' plans, among what is kept for a while.
const PLANS: &str = "terraform-plans";

/// Where terraform writes one plan: a folder of that run's, this user's alone. It goes
/// with this, plan and all.
pub struct PlanFile {
    folder: TempDir,
    path: PathBuf,
}

/// A plan that terraform has written. Nobody finds it by a name, and it is gone when this
/// is, or the app.
pub struct SealedPlan {
    plan: Sealed,
    // After the plan: on Windows no folder goes while a file in it is open.
    folder: TempDir,
}

impl SealedPlan {
    pub fn plan(&self) -> &Sealed {
        &self.plan
    }

    /// For what a run of this plan has to have in a file ([`Sealed::lend`]).
    pub fn folder(&self) -> &Path {
        self.folder.path()
    }
}

impl Out for PlanFile {
    type Plan = SealedPlan;

    fn path(&self) -> &Path {
        &self.path
    }

    fn take(self) -> io::Result<SealedPlan> {
        Ok(SealedPlan { plan: Sealed::take(&self.path)?, folder: self.folder })
    }
}

/// Makes one, after [`clear`].
pub(crate) fn make(folders: &Folders) -> io::Result<PlanFile> {
    let all = folders.make(Folder::Temporary)?.join(PLANS);
    // What can't be deleted yet is in no new plan's way.
    let _ = clear(folders);
    fs::create_dir_all(&all)?;
    let own = ProcessId::of(std::process::id())
        .ok_or_else(|| io::Error::other("the system doesn't say when Overterm was started"))?;
    let prefix = format!("{own}-");
    let mut builder = tempfile::Builder::new();
    builder.prefix(&prefix);
    // The folder above keeps others out too, on Windows it alone.
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    let folder = builder.tempdir_in(all)?;
    let path = folder.path().join("plan");
    Ok(PlanFile { folder, path })
}

/// Deletes the folders whose app is gone, with whatever is in them. The first that can't
/// be is the error, and the others go all the same.
pub(crate) fn clear(folders: &Folders) -> io::Result<()> {
    let all = folders.path(Folder::Temporary).join(PLANS);
    let entries = match fs::read_dir(&all) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(()),
        entries => entries?,
    };
    let mut result = Ok(());
    for entry in entries {
        let entry = entry?;
        let name = entry.file_name();
        let app = name.to_str().and_then(|name| name.split_once('-')?.0.parse::<ProcessId>().ok());
        if app.is_some_and(|app| !app.is_running()) {
            result = result.and(fs::remove_dir_all(entry.path()));
        }
    }
    result
}

impl fmt::Debug for PlanFile {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        write!(out, "PlanFile({})", self.path.display())
    }
}

impl fmt::Debug for SealedPlan {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        write!(out, "SealedPlan({:?})", self.plan)
    }
}

#[cfg(test)]
mod tests {
    use overterm_platform::{App, Platform};

    use super::*;

    const SECRET: &str = "acme-hunter2";

    fn names(folder: &Path) -> Vec<String> {
        let names = fs::read_dir(folder).unwrap().map(|entry| entry.unwrap().file_name());
        let mut names: Vec<_> = names.map(|name| name.into_string().unwrap()).collect();
        names.sort();
        names
    }

    #[test]
    fn a_plan_is_found_by_nobody_once_it_is_written() {
        let desk = tempfile::tempdir().unwrap();
        let platform = Platform::isolated_in(App::OVERTERM, desk.path()).unwrap();
        let folders = platform.folders();
        let all = folders.path(Folder::Temporary).join(PLANS);
        let unwritten = make(folders).unwrap();
        assert!(unwritten.take().is_err(), "terraform wrote none");
        assert_eq!(names(&all), [""; 0]);

        let file = make(folders).unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = fs::metadata(file.path().parent().unwrap()).unwrap().permissions().mode();
            assert_eq!(mode & 0o777, 0o700);
        }
        let path = file.path().to_owned();
        fs::write(&path, SECRET).unwrap();
        let sealed = file.take().unwrap();
        assert!(fs::read(&path).is_err());
        assert_eq!(sealed.plan().size(), SECRET.len() as u64);
        assert!(sealed.folder().is_dir());
        assert!(!format!("{sealed:?}").contains(SECRET));
        drop(sealed);
        assert_eq!(names(&all), [""; 0]);
    }

    /// One that was let go when the app quit may write its plan after that.
    #[test]
    fn what_an_app_left_that_is_gone_goes_at_the_next_start() {
        let desk = tempfile::tempdir().unwrap();
        let platform = Platform::isolated_in(App::OVERTERM, desk.path()).unwrap();
        let folders = platform.folders();
        let all = folders.path(Folder::Temporary).join(PLANS);
        clear(folders).unwrap();
        let running = make(folders).unwrap();
        fs::write(running.path(), "ours").unwrap();
        // The same number as this app's, of one that had it before.
        let gone = [format!("{}.1.0-abc", std::process::id()), "4711.1.0-abc".to_owned()];
        for name in &gone {
            fs::create_dir(all.join(name)).unwrap();
            fs::write(all.join(name).join("plan"), SECRET).unwrap();
        }
        fs::create_dir(all.join("somebody's")).unwrap();
        clear(folders).unwrap();
        let own = running.path().parent().unwrap().file_name().unwrap().to_str().unwrap();
        let mut left = [own.to_owned(), "somebody's".to_owned()];
        left.sort();
        assert_eq!(names(&all), left);
        assert_eq!(fs::read_to_string(running.path()).unwrap(), "ours");

        fs::create_dir(all.join(&gone[0])).unwrap();
        drop(make(folders).unwrap());
        assert_eq!(names(&all), left, "and when the next plan is made");
    }
}
