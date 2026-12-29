//! Which branch a folder is on, asked of git: whose note that is.

use std::path::{Path, PathBuf};

use overterm_git::program::Git;
use overterm_notes::work::branch_path;
use overterm_platform::process::Cancel;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Checkout {
    pub top: PathBuf,
    /// The main checkout's folder's name, also of another worktree of it.
    pub repository: String,
    /// None on a detached HEAD.
    pub branch: Option<String>,
}

impl Checkout {
    /// Runs git, so not on the interface's thread. None outside any checkout.
    pub fn of(git: &Git, folder: &Path, cancel: &Cancel) -> Option<Self> {
        let ask = |asked: &[&str]| {
            let said = git.run(folder, asked, cancel).ok()?;
            Some(said.text.trim_end_matches(['\n', '\r']).to_owned())
        };
        let common = ask(&["rev-parse", "--path-format=absolute", "--git-common-dir"])?;
        let top = ask(&["rev-parse", "--path-format=absolute", "--show-toplevel"])?;
        let repository = Path::new(&common).parent().and_then(Path::file_name);
        let branch = ask(&["symbolic-ref", "--quiet", "--short", "HEAD"]);
        Some(Self {
            top: top.into(),
            repository: repository.unwrap_or_default().to_string_lossy().into_owned(),
            branch: branch.filter(|it| !it.is_empty()),
        })
    }

    /// Where its branch's note is, if it is on one.
    pub fn note(&self) -> Option<String> {
        Some(branch_path(&self.repository, self.branch.as_ref()?))
    }
}
