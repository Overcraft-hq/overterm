//! The worktree of a container as git says it, and what has to be there before one is
//! made.

use std::fs::{self, File};
use std::io::ErrorKind;
use std::path::Path;

use overterm_git::program::Git;
use overterm_platform::process::Cancel;

use crate::Error;
use crate::spec::{Identity, Spec};

/// What of the repository's git folder a commit writes, as far as it is there. `reftable`
/// stands for the refs in a repository that keeps them so.
const WRITTEN: [&str; 4] = ["objects", "refs", "logs", "reftable"];

/// A linked worktree, by real paths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checkout {
    pub worktree: String,
    /// Its own git folder, below [`Self::shared`].
    pub own: String,
    /// The one that all the repository's worktrees share.
    pub shared: String,
    /// The folders of that one that a commit writes in.
    pub writable: Vec<&'static str>,
}

impl Checkout {
    /// The repository's folder: the main worktree, or the git folder of one that has none.
    pub fn repository(&self) -> &str {
        self.shared.strip_suffix("/.git").unwrap_or(&self.shared)
    }

    /// Asks git, which takes a moment.
    pub fn read(git: &Git, folder: &Path) -> Result<Self, Error> {
        let asked = [
            "rev-parse",
            "--path-format=absolute",
            "--show-toplevel",
            "--git-dir",
            "--git-common-dir",
        ];
        let said = git.run(folder, &asked, &Cancel::new());
        let said = said.map_err(|why| Error(why.to_string()))?.text;
        let mut lines = said.lines().map(real);
        let (Some(worktree), Some(own), Some(shared)) = (lines.next(), lines.next(), lines.next())
        else {
            return Err(Error::new("git doesn’t say where this worktree’s folders are."));
        };
        let (worktree, own, shared) = (worktree?, own?, shared?);
        let is_there = |it: &&str| Path::new(&shared).join(it).is_dir();
        let writable = WRITTEN.into_iter().filter(|it| is_there(it)).collect();
        Ok(Self { worktree, own, shared, writable })
    }
}

/// Where a path is, every link on the way followed.
pub fn real(path: impl AsRef<Path>) -> Result<String, Error> {
    let path = path.as_ref();
    let found =
        fs::canonicalize(path).map_err(|why| Error(format!("{}: {why}", path.display())))?;
    let name = found.to_str().map(str::to_owned);
    name.ok_or_else(|| Error(format!("{} has letters that Docker can’t be told.", path.display())))
}

/// Who the person is to his git. Where it knows no name or no address, the agent's commits
/// ask for one.
pub fn identity(git: &Git, folder: &Path) -> Option<Identity> {
    let said = |name: &str| {
        let said = git.run(folder, &["config", "--get", name], &Cancel::new()).ok()?.text;
        let said = said.trim().to_owned();
        (!said.is_empty()).then_some(said)
    };
    Some(Identity { name: said("user.name")?, email: said("user.email")? })
}

/// Makes what a mount needs there, and looks that each mount leads where it says: a link
/// on its way would be followed by Docker, to somewhere that nobody looked at.
pub fn prepare(spec: &Spec) -> Result<(), Error> {
    let Checkout { worktree, own, .. } = &spec.checkout;
    // One that isn't there would be the agent's to make. Empty it changes nothing for git.
    let config = format!("{own}/config.worktree");
    match File::create_new(&config) {
        Err(why) if why.kind() != ErrorKind::AlreadyExists => return Err(why.into()),
        _ => {}
    }
    overterm_platform::make_private(Path::new(&spec.tools))?;
    let files = [
        &config,
        &format!("{own}/commondir"),
        &format!("{own}/gitdir"),
        &format!("{worktree}/.git"),
    ];
    for file in files {
        if !fs::symlink_metadata(file).is_ok_and(|it| it.is_file()) {
            return Err(Error(format!("{file} is no plain file.")));
        }
    }
    for mount in spec.mounts() {
        if real(&mount.source)? != mount.source {
            return Err(Error(format!("{} is a link, or behind one.", mount.source)));
        }
    }
    Ok(())
}
