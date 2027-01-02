//! Which branch a folder is on, by what git writes down of it: read there, and again when
//! that is written anew. The person's git is asked only where the branch isn't in the file.

use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use futures::StreamExt as _;
use futures::channel::mpsc::{self, UnboundedSender};
use overterm_git::program::{Git, answer};
use overterm_platform::process::{Environment, Processes, Runner};
use overterm_platform::watch::{Change, Concern, Following, Watchers};
use overterm_platform::{Folder, Platform, checkout_of, watched_from};
use overterm_window::{Checkout, TellCheckout};

/// For all the windows of an app.
#[derive(Clone)]
pub struct Checkouts {
    processes: Processes,
    environment: Environment,
    runner: Runner,
    watchers: Watchers,
    home: PathBuf,
}

impl Checkouts {
    /// `environment` is what git is started with, and is found by.
    pub fn new(platform: &Platform, processes: &Processes, environment: Environment) -> Self {
        Self {
            processes: processes.clone(),
            environment,
            // One is asked for a window, and for a moment another.
            runner: Runner::new(processes, 4),
            watchers: platform.watchers().clone(),
            home: platform.folders().path(Folder::Home).to_owned(),
        }
    }

    /// Tells what the checkout of `directory` is on, and again whenever that is
    /// other. It ends where nothing more would be heard: there is no checkout,
    /// or it can't be watched. Not for the interface's thread: it looks at the
    /// disk.
    pub async fn tell(self, directory: PathBuf, tell: TellCheckout) {
        let top = checkout_of(&directory, Some(&self.home));
        // It answers the folder itself when that is in none, or the person's own.
        let own = if top == self.home { None } else { own_folder(&top) };
        let Some(own) = own else {
            let _ = tell.unbounded_send(None);
            return;
        };
        let repository = repository(&own);
        let (hears, mut heard) = mpsc::unbounded();
        // Before the first look: nothing goes unheard in between.
        let mut following = self.follow(&own, hears);
        loop {
            let (top, repository) = (top.clone(), repository.clone());
            let branch = self.branch(&own, &top).await;
            let told = tell.unbounded_send(Some(Checkout { top, branch, repository }));
            if told.is_err() || following.is_none() {
                return;
            }
            let Some(goes_on) = heard.next().await else { return };
            // It is read once for all that was heard meanwhile.
            let mut all = std::iter::from_fn(|| heard.try_recv().ok());
            if !all.all(|it| it) || !goes_on {
                following = None;
            }
        }
    }

    /// None at a commit, and where nobody can tell.
    async fn branch(&self, own: &Path, top: &Path) -> Option<String> {
        const REF: &str = "ref: refs/heads/";
        let said = std::fs::read_to_string(own.join("HEAD")).ok()?;
        let name = said.lines().next()?.trim_end().strip_prefix(REF)?;
        // What a repository with a table of its references has there for older programs.
        if name != ".invalid" {
            return Some(name.to_owned());
        }
        let git = Git::new(&self.processes, &self.environment)?;
        let said = self.ask(&git, top, &["symbolic-ref", "--quiet", "HEAD"]).await?;
        said.strip_prefix("refs/heads/").map(str::to_owned)
    }

    /// Hears whenever git writes down that the checkout is on something else,
    /// and whether it will the next time.
    fn follow(&self, own: &Path, hears: UnboundedSender<bool>) -> Option<Following> {
        let own = own.canonicalize().ok()?;
        let table = own.join("reftable/tables.list");
        let file = if table.is_file() { table } else { own.join("HEAD") };
        let home = self.home.canonicalize().ok();
        let (root, reach) = watched_from(&file, home.as_deref(), cfg!(windows))?;
        self.watchers.follow(&root, reach, listen(file, hears)).ok()
    }

    /// The line git answers with.
    async fn ask(&self, git: &Git, top: &Path, arguments: &[&str]) -> Option<String> {
        let ended = git.start(&self.runner, top, arguments).await;
        let said = answer(arguments, ended).ok()?.text;
        said.lines().next().filter(|it| !it.is_empty()).map(str::to_owned)
    }
}

/// Where git keeps what is this checkout's alone: a worktree's is in the repository that it
/// is of.
pub(crate) fn own_folder(top: &Path) -> Option<PathBuf> {
    let git = top.join(".git");
    if git.is_dir() {
        return Some(git);
    }
    let said = std::fs::read_to_string(&git).ok()?;
    let folder = top.join(said.strip_prefix("gitdir:")?.trim());
    folder.is_dir().then_some(folder)
}

/// What the repository is called: its first checkout's folder, or its own where it has none.
fn repository(own: &Path) -> Option<String> {
    let common = std::fs::read_to_string(own.join("commondir")).ok();
    let common = common.map_or_else(|| own.to_owned(), |it| own.join(it.trim()));
    let common = common.canonicalize().ok()?;
    let folder = if common.ends_with(".git") { common.parent()? } else { &common };
    let name = folder.file_name()?.to_string_lossy();
    Some(name.strip_suffix(".git").unwrap_or(&name).to_owned())
}

/// Looks through a watcher's changes, on its thread, for those of one file, and
/// whether there is something else in it now.
fn listen(file: PathBuf, hears: UnboundedSender<bool>) -> impl Fn(&[Change]) + Send + Sync {
    let seen = Mutex::new(std::fs::read(&file).ok());
    move |changes| {
        let concern = changes.iter().map(|it| it.concerns(&file)).max();
        let goes_on = match concern.unwrap_or(Concern::None) {
            Concern::None => return,
            Concern::Lost => false,
            Concern::Perhaps | Concern::Itself => {
                let now = std::fs::read(&file).ok();
                let mut seen = seen.lock().unwrap_or_else(PoisonError::into_inner);
                if *seen == now {
                    return;
                }
                *seen = now;
                true
            }
        };
        let _ = hears.unbounded_send(goes_on);
    }
}

#[cfg(test)]
mod tests;
