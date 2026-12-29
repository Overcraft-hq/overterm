//! What a checkout says of itself: its git, and the manifests that git has. It blocks, so it
//! is for a thread of its own.

use std::path::{Path, PathBuf};

use overterm_git::program::{Git, TIMEOUT};
use overterm_kube_gitops::checkout::Checkout;
use overterm_kube_gitops::git;
use overterm_kube_gitops::manifests::{Guess, Limits, Manifests};
use overterm_kube_gitops::reach::Stands;
use overterm_platform::process::{Cancel, Processes};
use overterm_platform::{Folder, Platform, checkout_of, real_path};

/// The checkout of the tab in front, as it was read.
pub struct Place {
    /// Its top as a binding names it.
    pub name: String,
    pub checkout: Checkout,
    pub manifests: Manifests,
    pub guess: Guess,
    /// What its branches were at when it was read.
    pub stands: Option<Stands>,
    /// Why its files weren't listed.
    pub unlisted: Option<String>,
}

/// The top of the repository that a folder is in, by its real path: a folder that is in none
/// may be a whole disk, and nothing is bound to that.
pub fn top_of(folder: &Path, platform: &Platform) -> Option<PathBuf> {
    let home = platform.folders().path(Folder::Home);
    let top = checkout_of(folder, Some(home));
    top.join(".git").symlink_metadata().ok()?;
    Some(real_path(&top).unwrap_or(top))
}

/// Asks the checkout's git, which fetches nothing for it: what a clone hasn't got is
/// missing, and not asked for.
pub fn ask(git: &Git, top: &Path, words: Vec<String>) -> Result<String, String> {
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let alone = [
        // Its errors are read.
        ("LC_ALL", "C"),
        ("GIT_NO_LAZY_FETCH", "1"),
        // For a git that doesn't know that one: there is no such protocol.
        ("GIT_ALLOW_PROTOCOL", "none"),
    ];
    let done = git.run_with(top, &words, &alone, Some(TIMEOUT), &Cancel::new());
    done.map(|it| it.text).map_err(|error| error.to_string())
}

impl Place {
    pub fn read(top: &Path, platform: &Platform, processes: &Processes) -> Self {
        let name = top.to_string_lossy().into_owned();
        let nothing = |why: &str| Self {
            name: name.clone(),
            checkout: Checkout { root: top.into(), remotes: Vec::new(), branch: None },
            manifests: Manifests::default(),
            guess: Guess::default(),
            stands: None,
            unlisted: Some(why.into()),
        };
        let Some(git) = Git::new(processes, &platform.environment()) else {
            return nothing("git isn't installed.");
        };
        let run = |words| ask(&git, top, words);
        // First, so that what moves while the rest is read is seen the next time.
        let stands = Stands::read(&run);
        let listed = match run(git::manifests()) {
            Ok(listed) => listed,
            Err(why) => return nothing(&format!("Its files couldn't be listed: {why}")),
        };
        let (remotes, heads) = (run(git::remotes()), run(git::heads()));
        let branch = run(git::branch()).ok();
        let checkout = git::checkout(
            top,
            &remotes.unwrap_or_default(),
            &heads.unwrap_or_default(),
            branch.as_deref(),
        );
        let manifests = Manifests::read(top, git::files(&listed), Limits::default());
        Self { name, checkout, guess: manifests.guess(), manifests, stands, unlisted: None }
    }
}
