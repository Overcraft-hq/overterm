//! What Overgit asks of git, and what it has git do: each run on the git
//! runner's own threads (`overterm_platform::process::Runner`), awaited and
//! never waited for on a thread of an executor's.

use std::path::{Path, PathBuf};

use overterm_git::history::{self, ReflogEntry};
use overterm_git::log::{self, Commit};
use overterm_git::program::{Git, GitError, answer};
use overterm_git::push_remote::{self, Choice};
use overterm_git::refs::{self, Branch, Remote, Tag};
use overterm_git::show::{self, CommitDetail};
use overterm_git::stash::{self, Stash};
use overterm_git::state::{InProgress, Tracking};
use overterm_git::worktree::{self, Worktree};
use overterm_github::ci::{self, BriefLog};
use overterm_github::lists::{Listed, PullLists};
use overterm_github::program::Gh;
use overterm_github::pull_request::Check;
use overterm_platform::process::{Processes, Runner};

/// Commits a page lists.
pub const PAGE: usize = 200;
/// Tags listed at most, newest first.
pub const TAGS: usize = 100;
/// Lines of the reflog read.
pub const REFLOG: usize = 100;

/// git for the panel, on threads of its own.
#[derive(Clone)]
pub struct Reader {
    git: Git,
    gh: Option<Gh>,
    runner: Runner,
}

/// What stands above the sections, read every time: the branch, its
/// upstream, and an operation that stopped half way.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Overview {
    /// None when HEAD is detached.
    pub branch: Option<String>,
    pub head: Option<String>,
    pub tracking: Tracking,
    pub in_progress: Option<InProgress>,
    /// Where git keeps this checkout's own state, and the repository's: what
    /// the panel follows.
    pub git_dirs: Vec<PathBuf>,
}

impl Overview {
    /// The repository as the pull request lists know it: where git keeps its objects.
    pub fn repository(&self) -> Option<PathBuf> {
        self.git_dirs.last().map(|it| overterm_github::lists::key(it))
    }
}

/// A command that changes the repository or reaches a server.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Work {
    /// What the panel says while it runs: "Pushing…".
    pub doing: &'static str,
    pub arguments: Vec<String>,
}

impl Reader {
    /// None where there is no git.
    pub fn new(
        processes: &Processes,
        environment: &overterm_platform::process::Environment,
    ) -> Option<Self> {
        let git = Git::new(processes, environment)?;
        let gh = Gh::find(processes, environment);
        Some(Self { git, gh, runner: Runner::new(processes, 4) })
    }

    /// With this gh in place of the one found: a test's stand-in.
    pub fn with_gh(mut self, gh: Gh) -> Self {
        self.gh = Some(gh);
        self
    }

    /// The repository's pull requests: the app's one list (`overterm_github::lists`), kept a
    /// minute unless `force`. `repository`: its key, [`Overview::repository`].
    pub async fn pull_list(
        &self,
        lists: &PullLists,
        root: &Path,
        repository: &Path,
        force: bool,
    ) -> Listed {
        lists.read_on(self.gh.as_ref(), &self.runner, root, repository, force).await
    }

    /// What gh prints for `arguments` in `root`.
    pub async fn gh_says(&self, root: &Path, arguments: &[String]) -> Result<String, String> {
        let gh = self.gh.as_ref().ok_or("GitHub's gh isn't installed.")?;
        overterm_github::program::answer(gh.start(&self.runner, root, arguments).await)
            .map_err(|it| it.to_string())
    }

    /// What Ask an Agent to Fix It hands an agent of a failed check: its workflow's file and
    /// the tail of its failed steps' log, where gh could read them.
    pub async fn ci_brief_log(&self, root: &Path, check: &Check) -> BriefLog {
        let mut read = BriefLog { check: check.clone(), workflow_path: None, log: None };
        let Some((run, job)) = check.actions_job() else { return read };
        if let Ok(said) = self.gh_says(root, &ci::log_arguments(run, job)).await {
            read.log = Some(ci::log_tail(&said, ci::BRIEF_LINES, ci::LOG_BYTES));
        }
        if let Ok(said) = self.gh_says(root, &ci::workflow_path_arguments(run)).await {
            read.workflow_path = Some(said.trim().to_owned()).filter(|it| !it.is_empty());
        }
        read
    }

    /// Where git keeps the objects of `root`'s repository: the pull requests' key.
    pub async fn repository(&self, root: &Path) -> Option<PathBuf> {
        let said = self.trimmed(root, &["rev-parse", "--git-common-dir"]).await?;
        Some(overterm_github::lists::key(&root.join(said)))
    }

    async fn run(&self, root: &Path, arguments: &[&str]) -> Result<String, GitError> {
        let ended = self.runner.run(self.git.read(root, arguments)).await;
        answer(arguments, ended).map(|it| it.text)
    }

    async fn run_owned(&self, root: &Path, arguments: &[String]) -> Result<String, GitError> {
        let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
        self.run(root, &words).await
    }

    async fn trimmed(&self, root: &Path, arguments: &[&str]) -> Option<String> {
        let said = self.run(root, arguments).await.ok()?;
        Some(said.trim().to_owned()).filter(|it| !it.is_empty())
    }

    /// The overview; none when the folder is in no work tree.
    pub async fn overview(&self, root: &Path) -> Option<Overview> {
        let dirs = ["rev-parse", "--is-inside-work-tree", "--absolute-git-dir", "--git-common-dir"];
        let said = self.run(root, &dirs).await.ok()?;
        let lines: Vec<&str> = said.lines().collect();
        let [inside, own, common] = lines.as_slice() else { return None };
        if *inside != "true" {
            return None;
        }
        let own = PathBuf::from(own);
        let common = Path::new(common);
        let common = if common.is_absolute() { common.to_owned() } else { root.join(common) };
        let common = common.canonicalize().unwrap_or(common);
        let mut git_dirs = vec![own.clone()];
        if common != own {
            git_dirs.push(common);
        }
        let branch = self.trimmed(root, &["symbolic-ref", "--quiet", "--short", "HEAD"]).await;
        let head = self.trimmed(root, &history::HEAD_ARGUMENTS).await;
        let upstream = self.trimmed(root, &overterm_git::state::TRACKING_ARGUMENTS).await;
        let counts = match upstream {
            Some(_) => self.trimmed(root, &overterm_git::state::TRACKING_COUNT_ARGUMENTS).await,
            None => None,
        };
        let tracking = Tracking::parse(upstream.as_deref(), counts.as_deref());
        Some(Overview { branch, head, tracking, in_progress: InProgress::read(&own), git_dirs })
    }

    /// The newest `limit` commits of every branch and tag, and whether there are more.
    pub async fn commits(&self, root: &Path, limit: usize) -> Result<(Vec<Commit>, bool), String> {
        // One past the page says whether there is more.
        let arguments = log::arguments(limit + 1, true, 0);
        match self.run_owned(root, &arguments).await {
            Ok(said) => {
                let mut commits = log::parse(&said);
                let more = commits.len() > limit;
                commits.truncate(limit);
                Ok((commits, more))
            }
            // A repository without a commit yet has no history: not a failure.
            Err(GitError::Failed { stderr, .. })
                if stderr.contains("does not have any commits") =>
            {
                Ok((Vec::new(), false))
            }
            Err(error) => Err(error.to_string()),
        }
    }

    pub async fn branches(&self, root: &Path) -> Result<Vec<Branch>, String> {
        let said = self.run_owned(root, &refs::branch_arguments(true)).await;
        said.map(|it| refs::branches(&it)).map_err(|it| it.to_string())
    }

    pub async fn tags(&self, root: &Path) -> Result<Vec<Tag>, String> {
        let said = self.run_owned(root, &refs::tag_arguments(TAGS)).await;
        said.map(|it| refs::tags(&it)).map_err(|it| it.to_string())
    }

    pub async fn remotes(&self, root: &Path) -> Result<Vec<Remote>, String> {
        let said = self.run(root, &refs::REMOTE_ARGUMENTS).await;
        said.map(|it| refs::remotes(&it)).map_err(|it| it.to_string())
    }

    pub async fn stashes(&self, root: &Path) -> Result<Vec<Stash>, String> {
        let said = self.run(root, &stash::ARGUMENTS).await;
        said.map(|it| stash::parse(&it)).map_err(|it| it.to_string())
    }

    pub async fn worktrees(&self, root: &Path) -> Result<Vec<Worktree>, String> {
        let said = self.run(root, &["worktree", "list", "--porcelain"]).await;
        said.map(|it| worktree::parse(&it)).map_err(|it| it.to_string())
    }

    pub async fn reflog(&self, root: &Path) -> Result<Vec<ReflogEntry>, String> {
        match self.run_owned(root, &history::reflog_arguments(REFLOG)).await {
            Ok(said) => Ok(history::reflog(&said)),
            // No commit yet: no reflog either.
            Err(GitError::Failed { .. })
                if self.trimmed(root, &history::HEAD_ARGUMENTS).await.is_none() =>
            {
                Ok(Vec::new())
            }
            Err(error) => Err(error.to_string()),
        }
    }

    /// One commit: its header, its files and their counts.
    pub async fn detail(&self, root: &Path, sha: &str) -> Option<CommitDetail> {
        let header = self.run_owned(root, &show::header_arguments(sha)).await.ok()?;
        let files = self.run_owned(root, &show::files_arguments(sha)).await.unwrap_or_default();
        let counts = self.run_owned(root, &show::numstat_arguments(sha)).await.unwrap_or_default();
        CommitDetail::read(&header, &files, &counts)
    }

    /// Where `branch` is pushed: git's own order, else the person picks.
    pub async fn push_remote(&self, root: &Path, branch: &str) -> Choice {
        let remotes = self.run(root, &push_remote::REMOTES_ARGUMENTS).await;
        let remotes = remotes.map(|it| push_remote::parse_remotes(&it)).unwrap_or_default();
        // Exit 1 is git saying no key is set: an answer, as a failure is none.
        let config = self.run(root, &push_remote::CONFIG_ARGUMENTS).await;
        let config = config.map(|it| push_remote::parse_config(&it)).unwrap_or_default();
        push_remote::choose(Some(branch), &remotes, &config)
    }

    pub(crate) fn git(&self) -> Git {
        self.git.clone()
    }

    pub(crate) fn gh(&self) -> Option<Gh> {
        self.gh.clone()
    }

    /// What git printed for `arguments`.
    pub(crate) async fn read_words(
        &self,
        root: &Path,
        arguments: &[String],
    ) -> Result<String, GitError> {
        self.run_owned(root, arguments).await
    }

    /// Runs `arguments` with `extra` in git's environment, for as long as it
    /// takes: a rebase given its todo. git's own words when it refuses.
    pub(crate) async fn work_with(
        &self,
        root: &Path,
        arguments: &[String],
        extra: &[(String, String)],
    ) -> Result<(), String> {
        let words: Vec<&str> = arguments.iter().map(String::as_str).collect();
        let extra: Vec<(&str, &str)> =
            extra.iter().map(|(a, b)| (a.as_str(), b.as_str())).collect();
        let run = self.git.read_with(root, &words, &extra).timeout(None);
        let ended = self.runner.run(run).await;
        answer(&words, ended).map(|_| ()).map_err(|it| failure(&it))
    }

    /// Does `work`, for as long as it takes; git's own words when it refuses.
    pub async fn work(&self, root: &Path, work: &Work) -> Result<String, String> {
        let words: Vec<&str> = work.arguments.iter().map(String::as_str).collect();
        let run = self.git.read(root, &words).timeout(None);
        let ended = self.runner.run(run).await;
        answer(&words, ended).map(|it| it.text).map_err(|it| failure(&it))
    }
}

/// What git said when it refused, in its own words; else what went wrong.
pub fn failure(error: &GitError) -> String {
    match error {
        GitError::Failed { stderr, .. } if !stderr.trim().is_empty() => {
            let said = overterm_git::remote::strip_userinfo(stderr.trim());
            said.lines().filter(|it| !it.trim().is_empty()).take(6).collect::<Vec<_>>().join("\n")
        }
        other => other.to_string(),
    }
}

fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|it| (*it).to_owned()).collect()
}

impl Work {
    pub fn fetch() -> Work {
        Work { doing: "Fetching…", arguments: words(&["fetch", "--all", "--prune"]) }
    }

    /// Only a fast-forward: a pull that would merge or rebase is the person's
    /// to do in a terminal.
    pub fn pull() -> Work {
        Work { doing: "Pulling…", arguments: words(&["pull", "--ff-only"]) }
    }

    /// To its upstream; the first time to `remote`, and it becomes the upstream.
    pub fn push(tracking: &Tracking, remote: Option<&str>, branch: &str) -> Work {
        let arguments = match (&tracking.upstream, remote) {
            (Some(_), _) => words(&["push"]),
            (None, Some(remote)) => push_remote::push_arguments(remote, branch, true),
            (None, None) => words(&["push"]),
        };
        Work { doing: "Pushing…", arguments }
    }

    /// A local branch checked out; a remote's as a new local one following it.
    pub fn check_out(branch: &Branch) -> Work {
        let arguments = match branch.remote {
            false => words(&["checkout", "--quiet", &branch.name, "--"]),
            true => words(&["checkout", "--quiet", "--track", &branch.name]),
        };
        Work { doing: "Checking out…", arguments }
    }

    /// `-d`: git refuses one that isn't merged, and says so.
    pub fn delete_branch(name: &str) -> Work {
        Work { doing: "Deleting…", arguments: words(&["branch", "-d", "--", name]) }
    }

    pub fn stash_apply(stash: &Stash) -> Work {
        Work { doing: "Applying…", arguments: words(&["stash", "apply", &stash.reference]) }
    }

    pub fn stash_pop(stash: &Stash) -> Work {
        Work { doing: "Popping…", arguments: words(&["stash", "pop", &stash.reference]) }
    }

    pub fn stash_drop(stash: &Stash) -> Work {
        Work { doing: "Dropping…", arguments: words(&["stash", "drop", &stash.reference]) }
    }

    pub fn continue_(operation: InProgress) -> Work {
        Work { doing: "Continuing…", arguments: operation.continue_arguments() }
    }

    pub fn abort(operation: InProgress) -> Work {
        Work { doing: "Aborting…", arguments: operation.abort_arguments() }
    }
}
