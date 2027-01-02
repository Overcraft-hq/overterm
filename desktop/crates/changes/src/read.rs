//! What a checkout's git says, and what is done to it: each run on the git
//! runner's own threads (`overterm_platform::process::Runner`), awaited and
//! never waited for on a thread of an executor's.

use std::collections::{BTreeMap, HashSet};
use std::fs::File;
use std::io::Read as _;
use std::path::{Path, PathBuf};

use overterm_git::branch_log::{self, BranchCommit};
use overterm_git::conflict::{self, ConflictProgress, MergeConflict};
use overterm_git::order;
use overterm_git::program::{Git, GitError, answer};
use overterm_git::state::{self, InProgress, Tracking};
use overterm_git::status::{self, ChangedFile, Kind};
use overterm_git::worktree;
use overterm_platform::process::{Exit, Processes, Runner};

use crate::card::{Action, Card, Hunk};
use crate::scope::{self, Comparison, EMPTY_TREE, FALLBACK_BASES, Scope};

/// Commits listed at most: a base far behind is no reason to read thousands.
pub const COMMITS: usize = 100;
/// Untracked files whose lines are counted at most; past that they say none.
const COUNTED: usize = 2_000;
/// A file larger than this isn't counted.
const COUNTED_SIZE: u64 = 1 << 20;

/// Every literal: `page[1].txt` is that name, never a pattern that matches
/// `page1.txt` too.
const LITERAL: &str = "--literal-pathspecs";

/// git for the changes, on threads of its own.
#[derive(Clone)]
pub struct Reader {
    git: Git,
    runner: Runner,
}

/// What was read of a checkout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Read {
    /// Uncommitted: staged, unstaged and untracked, counted.
    pub files: Vec<ChangedFile>,
    /// Since the branch left its base, committed or not. Empty unless asked.
    pub branch_files: Vec<ChangedFile>,
    /// The branch's commits since then, newest first.
    pub commits: Vec<BranchCommit>,
    pub more_commits: bool,
    pub comparison: Comparison,
    pub branch: Option<String>,
    pub head: Option<String>,
    /// The branch against its upstream: what Push says.
    pub tracking: Tracking,
    /// An operation that stopped, or files in conflict: the Conflicts group.
    pub conflicts: Option<ConflictProgress>,
    /// What git ignores, where asked: a folder wholly ignored as itself, with
    /// its slash.
    pub ignored: Vec<String>,
}

impl Read {
    pub fn shown(&self, scope: Scope) -> &[ChangedFile] {
        match self.shown_scope(scope) {
            Scope::Branch => &self.branch_files,
            Scope::Uncommitted => &self.files,
        }
    }

    /// Branch only when there is something to compare with.
    pub fn shown_scope(&self, scope: Scope) -> Scope {
        match self.comparison.merge_base() {
            Some(_) => scope,
            None => Scope::Uncommitted,
        }
    }
}

/// Why nothing was read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    NotARepository,
    Other(String),
}

impl Reader {
    /// None where there is no git.
    pub fn new(
        processes: &Processes,
        environment: &overterm_platform::process::Environment,
    ) -> Option<Self> {
        let git = Git::new(processes, environment)?;
        Some(Self { git, runner: Runner::new(processes, 8) })
    }

    async fn run(&self, root: &Path, arguments: &[&str]) -> Result<String, GitError> {
        let ended = self.runner.run(self.git.read(root, arguments)).await;
        answer(arguments, ended).map(|it| it.text)
    }

    async fn trimmed(&self, root: &Path, arguments: &[&str]) -> Option<String> {
        let said = self.run(root, arguments).await.ok()?;
        Some(said.trim().to_owned()).filter(|it| !it.is_empty())
    }

    /// A diff's text; git's 1 (`--no-index`: they differ) is an answer too.
    async fn diff(&self, root: &Path, arguments: &[&str]) -> String {
        let ended = self.runner.run(self.git.read(root, arguments)).await;
        match ended {
            Ok(ended) if ended.succeeded() || ended.exit == Exit::Code(1) => {
                String::from_utf8_lossy(&ended.stdout).into_owned()
            }
            _ => String::new(),
        }
    }

    /// Whether the folder is in a work tree at all.
    pub async fn is_work_tree(&self, root: &Path) -> bool {
        self.run(root, &["rev-parse", "--is-inside-work-tree"]).await.is_ok()
    }

    /// Where git keeps this checkout's state when that isn't inside it: a
    /// linked worktree's own folder (its index, HEAD) and the repository's
    /// refs. A main checkout's `.git` is inside it: none.
    pub async fn outside(&self, root: &Path) -> Vec<PathBuf> {
        let arguments = ["rev-parse", "--absolute-git-dir", "--git-common-dir"];
        let Ok(said) = self.run(root, &arguments).await else { return Vec::new() };
        let lines: Vec<&str> = said.lines().collect();
        let [own, common] = lines.as_slice() else { return Vec::new() };
        let common = Path::new(common);
        let common = if common.is_absolute() { common.to_owned() } else { root.join(common) };
        let inside = root.canonicalize().unwrap_or_else(|_| root.to_owned());
        let real = |it: PathBuf| it.canonicalize().unwrap_or(it);
        [PathBuf::from(own), common.join("refs")]
            .into_iter()
            .map(real)
            .filter(|it| !it.starts_with(&inside))
            .collect()
    }

    /// The checkout's changes; the branch's too when `branch` is asked, and
    /// what is ignored when `ignored` is: in the same status, which doesn't go
    /// into an ignored folder.
    pub async fn read(&self, root: &Path, branch: bool, ignored: bool) -> Result<Read, Failure> {
        let mut porcelain = vec!["status", "--porcelain=v1", "-z", "--untracked-files=all"];
        if ignored {
            porcelain.push("--ignored=matching");
        }
        let said = self.run(root, &porcelain).await.map_err(|error| {
            if scope::is_not_a_repository(&error) {
                Failure::NotARepository
            } else {
                Failure::Other(error.to_string())
            }
        })?;
        let head = self.trimmed(root, &["rev-parse", "--verify", "--quiet", "HEAD"]).await;
        let against = if head.is_some() { "HEAD" } else { EMPTY_TREE };
        let numstat = self.run(root, &["diff", "--numstat", "-z", against]).await;
        let current = self.trimmed(root, &["branch", "--show-current"]).await;
        let (said, ignored) = split_ignored(&said);
        let files =
            counted(status::porcelain(&said), &status::numstat(&numstat.unwrap_or_default()), root);
        let mut read = Read {
            files,
            ignored,
            branch_files: Vec::new(),
            commits: Vec::new(),
            more_commits: false,
            comparison: Comparison::NoBase,
            branch: current,
            head,
            tracking: Tracking::default(),
            conflicts: None,
        };
        read.conflicts = self.conflicts(root, &read.files).await;
        if read.branch.is_some() {
            let upstream = self.trimmed(root, &state::TRACKING_ARGUMENTS).await;
            let counts = match upstream {
                Some(_) => self.trimmed(root, &state::TRACKING_COUNT_ARGUMENTS).await,
                None => None,
            };
            read.tracking = Tracking::parse(upstream.as_deref(), counts.as_deref());
        }
        if !branch {
            return Ok(read);
        }
        read.comparison = self.comparison(root, read.head.is_some(), read.branch.as_deref()).await;
        if let Some(merge_base) = read.comparison.merge_base().map(str::to_owned) {
            let untracked: Vec<ChangedFile> =
                read.files.iter().filter(|it| it.kind == Kind::Untracked).cloned().collect();
            read.branch_files = self.branch_files(root, &merge_base, untracked).await;
            let arguments = branch_log::arguments(&merge_base, COMMITS + 1);
            let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
            let mut commits =
                branch_log::parse(&self.run(root, &arguments).await.unwrap_or_default());
            read.more_commits = commits.len() > COMMITS;
            commits.truncate(COMMITS);
            read.commits = commits;
        }
        Ok(read)
    }

    /// The Conflicts group: the operation that stopped, what is still in
    /// conflict, every path `MERGE_MSG` lists, and the markers left in each
    /// file both sides have. None when nothing stopped and nothing conflicts.
    async fn conflicts(&self, root: &Path, files: &[ChangedFile]) -> Option<ConflictProgress> {
        let unresolved: Vec<ChangedFile> =
            files.iter().filter(|it| it.kind == Kind::Conflicted).cloned().collect();
        let git_dir = self.trimmed(root, &["rev-parse", "--absolute-git-dir"]).await;
        let git_dir = git_dir.map(PathBuf::from);
        let operation = git_dir.as_deref().and_then(InProgress::read);
        if operation.is_none() && unresolved.is_empty() {
            return None;
        }
        let message = git_dir.map(|it| it.join("MERGE_MSG"));
        let message = message.and_then(|it| std::fs::read_to_string(it).ok()).unwrap_or_default();
        let known: HashSet<String> = conflict::conflict_list(&message).into_iter().collect();
        let mut markers = BTreeMap::new();
        for file in &unresolved {
            if !MergeConflict::of(file).is_some_and(|it| it.has_markers()) {
                continue;
            }
            if let Some(text) = bounded(&root.join(&file.path), conflict::MARKERS_AT_MOST) {
                markers.insert(file.path.clone(), conflict::count_markers(&text));
            }
        }
        Some(ConflictProgress::new(operation, unresolved, &known, markers))
    }

    /// What Branch compares the checkout with, and the branch it is on: for a
    /// review of the branch.
    pub async fn branch_comparison(&self, root: &Path) -> (Comparison, Option<String>) {
        let head = self.trimmed(root, &["rev-parse", "--verify", "--quiet", "HEAD"]).await;
        let branch = self.trimmed(root, &["branch", "--show-current"]).await;
        (self.comparison(root, head.is_some(), branch.as_deref()).await, branch)
    }

    /// origin/HEAD, else the main worktree's branch.
    async fn preferred_base(&self, root: &Path) -> Option<String> {
        let remote = ["symbolic-ref", "--quiet", "--short", "refs/remotes/origin/HEAD"];
        if let Some(head) = self.trimmed(root, &remote).await {
            return Some(head);
        }
        let listed = self.run(root, &["worktree", "list", "--porcelain"]).await.ok()?;
        worktree::parse(&listed).into_iter().find(|it| it.main).and_then(|it| it.branch)
    }

    async fn comparison(&self, root: &Path, has_head: bool, branch: Option<&str>) -> Comparison {
        if !has_head {
            return Comparison::NoCommits;
        }
        let preferred = self.preferred_base(root).await;
        let is_current = |base: &str| branch.is_some_and(|it| scope::is_branch(base, it));
        // The fallbacks cost a run: only when the default branch won't do.
        let existing = match &preferred {
            Some(it) if !is_current(it) => Vec::new(),
            _ => self.existing(root).await,
        };
        let Some(base) = scope::branch_base(preferred.as_deref(), branch, &existing) else {
            let on_base = preferred.as_deref().is_some_and(is_current)
                || existing.iter().any(|it| is_current(it));
            return match branch {
                Some(branch) if on_base => Comparison::OnBase(branch.to_owned()),
                _ => Comparison::NoBase,
            };
        };
        match self.trimmed(root, &["merge-base", "HEAD", &base]).await {
            Some(merge_base) => Comparison::Since { merge_base, base },
            None => Comparison::Unrelated(base),
        }
    }

    /// Which of [`FALLBACK_BASES`] there are.
    async fn existing(&self, root: &Path) -> Vec<String> {
        let refs: Vec<String> = FALLBACK_BASES
            .iter()
            .map(|it| match it.strip_prefix("origin/") {
                Some(branch) => format!("refs/remotes/origin/{branch}"),
                None => format!("refs/heads/{it}"),
            })
            .collect();
        let mut arguments = vec!["for-each-ref", "--format=%(refname)"];
        arguments.extend(refs.iter().map(String::as_str));
        let listed = self.run(root, &arguments).await.unwrap_or_default();
        let found: Vec<&str> = listed.lines().collect();
        FALLBACK_BASES
            .iter()
            .zip(&refs)
            .filter(|(_, it)| found.contains(&it.as_str()))
            .map(|(name, _)| (*name).to_owned())
            .collect()
    }

    /// Everything that differs from the merge base, renames paired, and the
    /// untracked files already counted.
    async fn branch_files(
        &self,
        root: &Path,
        merge_base: &str,
        untracked: Vec<ChangedFile>,
    ) -> Vec<ChangedFile> {
        let names = self.run(root, &["diff", "--name-status", "-z", "-M", merge_base]).await;
        let numstat = self.run(root, &["diff", "--numstat", "-z", "-M", merge_base]).await;
        let mut files = counted(
            status::name_status(&names.unwrap_or_default()),
            &status::numstat(&numstat.unwrap_or_default()),
            root,
        );
        let tracked: Vec<String> = files.iter().map(|it| it.path.clone()).collect();
        files.extend(untracked.into_iter().filter(|it| !tracked.contains(&it.path)));
        files.sort_by(|a, b| order::standard(&a.path, &b.path));
        files
    }

    /// What a file's card shows. Uncommitted: what is staged, then what
    /// isn't, each hunk with its patch; an untracked file whole. Branch:
    /// against the merge base.
    pub async fn card(
        &self,
        root: &Path,
        file: &ChangedFile,
        merge_base: Option<&str>,
        limit: usize,
    ) -> Card {
        let paths: Vec<&str> = match (&file.original, file.kind) {
            (Some(original), Kind::Renamed) => vec![original, &file.path],
            _ => vec![&file.path],
        };
        let untracked = file.kind == Kind::Untracked;
        if let Some(merge_base) = merge_base {
            let text = if untracked {
                let arguments = ["diff", "--no-color", "--no-index", "--", "/dev/null", &file.path];
                self.diff(root, &arguments).await
            } else {
                let mut arguments = vec![LITERAL, "diff", "--no-color", "-M", merge_base, "--"];
                arguments.extend(&paths);
                self.diff(root, &arguments).await
            };
            return Card::parsing(&text, limit);
        }
        if untracked {
            let arguments = [
                "diff",
                "--no-color",
                "--default-prefix",
                "--no-index",
                "--",
                "/dev/null",
                &file.path,
            ];
            let text = self.diff(root, &arguments).await;
            return Card::uncommitted("", &text, limit, true);
        }
        let staged = self.diff(root, &uncommitted_arguments(true, &paths)).await;
        let unstaged = self.diff(root, &uncommitted_arguments(false, &[&file.path])).await;
        Card::uncommitted(&staged, &unstaged, limit, false)
    }

    /// Where `branch` is pushed the first time: git's own order, else the person picks.
    pub async fn push_remote(
        &self,
        root: &Path,
        branch: &str,
    ) -> overterm_git::push_remote::Choice {
        use overterm_git::push_remote;
        let remotes = self.run(root, &push_remote::REMOTES_ARGUMENTS).await;
        let remotes = remotes.map(|it| push_remote::parse_remotes(&it)).unwrap_or_default();
        // Exit 1 is git saying no key is set: an answer, as a failure is none.
        let config = self.run(root, &push_remote::CONFIG_ARGUMENTS).await;
        let config = config.map(|it| push_remote::parse_config(&it)).unwrap_or_default();
        push_remote::choose(Some(branch), &remotes, &config)
    }

    /// Runs what changes the repository, for as long as it takes; `input`
    /// on its standard input. What it said when it didn't work.
    pub async fn does(
        &self,
        root: &Path,
        arguments: &[&str],
        input: Option<&str>,
    ) -> Result<(), String> {
        let mut run = self.git.read(root, arguments).timeout(None);
        if let Some(input) = input {
            run = run.input(input.as_bytes().to_vec());
        }
        let ended = self.runner.run(run).await;
        answer(arguments, ended).map(|_| ()).map_err(|error| error.to_string())
    }

    /// A hunk's patch applied, to the index or reversed.
    pub async fn apply(&self, root: &Path, hunk: &Hunk, action: Action) -> Result<(), String> {
        self.does(root, action.arguments(), Some(&hunk.patch)).await
    }

    /// The last commit's message: what Amend starts from.
    pub async fn last_message(&self, root: &Path) -> Option<String> {
        self.trimmed(root, &["log", "-1", "--format=%B"]).await
    }

    /// When the branch's commits since `base` were written and committed: what the agents'
    /// logs are read from ([`crate::why::since`]).
    pub async fn times_since(&self, root: &Path, base: &str) -> Option<String> {
        let range = format!("{base}..HEAD");
        let arguments = ["log", "--boundary", "--no-show-signature", "--format=%at %ct", &range];
        self.run(root, &arguments).await.ok()
    }

    /// Every worktree of the repository, the main one first: an agent started in the main one
    /// may have gone on to this one.
    pub async fn worktrees(&self, root: &Path) -> Vec<String> {
        let Ok(said) = self.run(root, &["worktree", "list", "--porcelain"]).await else {
            return Vec::new();
        };
        worktree::parse(&said).into_iter().filter(|it| !it.bare).map(|it| it.path).collect()
    }

    /// What isn't staged of these tracked files, index to files, paths as they are (a quoted
    /// one would match none): By Reason's hunks.
    pub async fn unstaged(&self, root: &Path) -> String {
        let mut arguments = vec!["-c", "core.quotePath=false"];
        arguments.extend(uncommitted_arguments(false, &[]));
        self.diff(root, &arguments).await
    }

    /// The last commits' subjects and files: how Draft writes.
    pub async fn recent(&self, root: &Path) -> String {
        let arguments = overterm_git::reasons::log_arguments();
        let arguments: Vec<&str> = arguments.iter().map(String::as_str).collect();
        self.run(root, &arguments).await.unwrap_or_default()
    }
}

/// Status's `!!` records taken out of the rest. A rename's or a copy's
/// source, after its record, is never taken for one.
pub fn split_ignored(said: &str) -> (String, Vec<String>) {
    let (mut rest, mut ignored) = (String::new(), Vec::new());
    let mut fields = said.split('\0').filter(|it| !it.is_empty());
    while let Some(record) = fields.next() {
        if let Some(path) = record.strip_prefix("!! ") {
            ignored.push(path.to_owned());
            continue;
        }
        rest.push_str(record);
        rest.push('\0');
        if record.starts_with(['R', 'C'])
            && let Some(source) = fields.next()
        {
            rest.push_str(source);
            rest.push('\0');
        }
    }
    (rest, ignored)
}

/// An uncommitted card's two diffs, whose hunks `git apply` takes back:
/// each name a literal one, and `a/` and `b/` whatever `diff.noprefix` or
/// `diff.mnemonicPrefix` say.
pub fn uncommitted_arguments<'a>(staged: bool, paths: &[&'a str]) -> Vec<&'a str> {
    let mut arguments = vec![LITERAL, "diff", "--no-color", "--default-prefix"];
    if staged {
        arguments.extend(["--cached", "-M"]);
    }
    arguments.push("--");
    arguments.extend(paths);
    arguments
}

/// What a file's button does to it in the index.
pub fn stage_arguments(file: &ChangedFile) -> Vec<&str> {
    vec!["add", "--", &file.path]
}

/// A file newly added isn't in HEAD, and before the first commit there is
/// none: out of the index then, the file left as it is.
pub fn unstage_arguments(file: &ChangedFile) -> Vec<&str> {
    match file.kind {
        Kind::Added => vec!["rm", "--cached", "--force", "--quiet", "--", &file.path],
        _ => vec!["restore", "--staged", "--", &file.path],
    }
}

/// Back to HEAD, staged and unstaged, for a file HEAD has.
pub fn discard_arguments(file: &ChangedFile) -> Vec<&str> {
    let mut arguments = vec!["restore", "--source=HEAD", "--staged", "--worktree", "--"];
    arguments.extend(file.original.as_deref());
    arguments.push(&file.path);
    arguments
}

/// Each file's counts; an untracked one's lines (numstat doesn't see them)
/// are all additions.
/// A file's text, unless it is larger than `most` or isn't text.
fn bounded(path: &Path, most: usize) -> Option<String> {
    let file = File::open(path).ok()?;
    if file.metadata().ok()?.len() > most as u64 {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(most as u64).read_to_end(&mut bytes).ok()?;
    String::from_utf8(bytes).ok()
}

fn counted(
    mut files: Vec<ChangedFile>,
    counts: &BTreeMap<String, status::Counts>,
    root: &Path,
) -> Vec<ChangedFile> {
    let mut untracked = 0;
    for file in &mut files {
        if file.kind == Kind::Untracked {
            untracked += 1;
            file.added =
                (untracked <= COUNTED).then(|| line_count(&root.join(&file.path))).flatten();
            file.removed = file.added.map(|_| 0);
        } else {
            (file.added, file.removed) = counts.get(&file.path).copied().unwrap_or((None, None));
        }
    }
    files
}

/// Lines in a small text file; none for a binary, unreadable or large one.
pub fn line_count(path: &Path) -> Option<i64> {
    let file = File::open(path).ok()?;
    if !file.metadata().ok()?.is_file() || file.metadata().ok()?.len() > COUNTED_SIZE {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(COUNTED_SIZE + 1).read_to_end(&mut bytes).ok()?;
    if bytes[..bytes.len().min(8192)].contains(&0) {
        return None;
    }
    let Some(last) = bytes.last() else { return Some(0) };
    let newlines = bytes.iter().filter(|it| **it == b'\n').count() as i64;
    Some(if *last == b'\n' { newlines } else { newlines + 1 })
}
