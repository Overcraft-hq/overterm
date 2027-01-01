//! What a review reads: its files at once, each file's diff when it is looked
//! at. git's sources with git, a pull request with `gh pr diff` — the whole
//! patch at once, GitHub's own cut, so it needs nothing of the branch here.
//! Every run is the runner's.

use std::collections::BTreeMap;
use std::path::Path;

use overterm_changes::{Comparison, Reader};
use overterm_git::program::{Git, answer};
use overterm_git::review::{self, Source};
use overterm_git::status::{self, ChangedFile, Kind};
use overterm_github::program::{self as gh, Gh};
use overterm_github::pull_request::{Detail, ReviewThread, VIEW_FIELDS};
use overterm_platform::process::{Environment, Exit, Processes, Runner};

/// git's empty tree: what is compared with before a first commit.
const EMPTY_TREE: &str = "4b825dc642cb6eb9a060e54bf8d69288fbee4904";
/// So much of one file's diff is read at most.
const PATCH: usize = 16 << 20;

#[derive(Clone)]
pub struct Loader {
    git: Git,
    gh: Option<Gh>,
    runner: Runner,
    changes: Reader,
}

/// A review's files, read.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Loaded {
    /// In the list's order.
    pub files: Vec<ChangedFile>,
    /// What each file's diff is compared with, where git reads it: a commit,
    /// a range, or a commit and another.
    pub base: Vec<String>,
    /// A pull request's patch, by file: `gh pr diff` gives them all.
    pub patches: BTreeMap<String, String>,
}

impl Loader {
    /// None where there is no git.
    pub fn new(processes: &Processes, environment: &Environment) -> Option<Self> {
        let git = Git::new(processes, environment)?;
        let changes = Reader::new(processes, environment)?;
        let gh = Gh::find(processes, environment);
        Some(Self { git, gh, runner: Runner::new(processes, 4), changes })
    }

    /// With this gh in place of the one found: a test's stand-in.
    pub fn with_gh(mut self, gh: Gh) -> Self {
        self.gh = Some(gh);
        self
    }

    fn gh(&self) -> Result<&Gh, String> {
        self.gh.as_ref().ok_or_else(|| "GitHub's gh isn't installed.".into())
    }

    /// A pull request's review threads, by file then line; none where gh
    /// can't say — not worth failing the review for.
    pub async fn threads(&self, root: &Path, number: i64) -> Vec<ReviewThread> {
        let Ok(gh) = self.gh() else { return Vec::new() };
        let path = format!("repos/{{owner}}/{{repo}}/pulls/{number}/comments");
        let arguments = ["api".into(), path, "--paginate".into()];
        let said = gh::answer(gh.start(&self.runner, root, &arguments).await);
        said.ok().and_then(|it| ReviewThread::parse(it.as_bytes()).ok()).unwrap_or_default()
    }

    /// The pull request's head: its title, author, state and checks; none
    /// where gh can't say — the review goes on without it.
    pub async fn detail(&self, root: &Path, number: i64) -> Option<Detail> {
        let gh = self.gh().ok()?;
        let arguments =
            ["pr".into(), "view".into(), number.to_string(), "--json".into(), VIEW_FIELDS.into()];
        let said = gh::answer(gh.start(&self.runner, root, &arguments).await).ok()?;
        Detail::parse(said.as_bytes()).ok()
    }

    /// A reply in a review thread, to its root comment; as the person, by their gh.
    pub async fn reply(
        &self,
        root: &Path,
        number: i64,
        thread: i64,
        text: &str,
    ) -> Result<(), String> {
        let gh = self.gh()?;
        let path = format!("repos/{{owner}}/{{repo}}/pulls/{number}/comments/{thread}/replies");
        let arguments = ["api".into(), path, "-f".into(), format!("body={text}")];
        let said = gh::answer(gh.start(&self.runner, root, &arguments).await);
        said.map(|_| ()).map_err(|error| error.to_string())
    }

    /// The comments and the decision posted as one review: `body` is
    /// `overterm_github::review::request`'s. Posted as the person, by their gh.
    pub async fn post(&self, root: &Path, number: i64, body: String) -> Result<(), String> {
        let gh = self.gh()?;
        let path = format!("repos/{{owner}}/{{repo}}/pulls/{number}/reviews");
        let arguments =
            ["api".into(), path, "--method".into(), "POST".into(), "--input".into(), "-".into()];
        let run = gh.read(root, &arguments).input(body.into_bytes());
        gh::answer(self.runner.run(run).await).map(|_| ()).map_err(|error| error.to_string())
    }

    async fn run(&self, root: &Path, arguments: &[&str]) -> Result<String, String> {
        let ended = self.runner.run(self.git.read(root, arguments)).await;
        answer(arguments, ended).map(|it| it.text).map_err(|error| first_line(&error.to_string()))
    }

    /// The branch the checkout is on; none when detached.
    pub async fn branch(&self, root: &Path) -> Option<String> {
        let said = self.run(root, &["branch", "--show-current"]).await.ok()?;
        Some(said.trim().to_owned()).filter(|it| !it.is_empty())
    }

    /// Whether `name` is a commit here — taken only as a ref, never as an option.
    pub async fn is_commit(&self, root: &Path, name: &str) -> bool {
        if !crate::agents::is_ref(name) {
            return false;
        }
        let commit = format!("{name}^{{commit}}");
        let arguments = ["rev-parse", "--verify", "--quiet", "--end-of-options", &commit];
        self.run(root, &arguments).await.is_ok_and(|it| !it.trim().is_empty())
    }

    /// The review of a checkout's branch since it left its base, with what
    /// isn't committed; where there is no base, what isn't committed alone.
    pub async fn branch_source(&self, root: &Path) -> Source {
        match self.changes.branch_comparison(root).await {
            (Comparison::Since { merge_base, base }, branch) => {
                let branch = branch.unwrap_or_else(|| "HEAD".into());
                Source::Branch { merge_base, base, branch }
            }
            (_, branch) => Source::Uncommitted { branch },
        }
    }

    pub async fn files(&self, root: &Path, source: &Source) -> Result<Loaded, String> {
        let mut loaded = Loaded::default();
        let files = match source {
            Source::PullRequest(number) => {
                let gh = self.gh()?;
                let arguments =
                    ["pr".into(), "diff".into(), number.to_string(), "--color=never".into()];
                let said = gh::answer(gh.start(&self.runner, root, &arguments).await);
                let text = said.map_err(|error| error.to_string())?;
                let split = review::split_patch(&text);
                for one in &split {
                    loaded
                        .patches
                        .entry(one.file.path.clone())
                        .or_insert_with(|| one.patch.clone());
                }
                split.into_iter().map(|it| it.file).collect()
            }
            Source::Branch { merge_base, .. } => {
                loaded.base = vec![merge_base.clone()];
                self.with_untracked(root, merge_base).await?
            }
            Source::Uncommitted { .. } => {
                let head = self.run(root, &["rev-parse", "--verify", "--quiet", "HEAD"]).await;
                let base = head.ok().map(|it| it.trim().to_owned()).filter(|it| !it.is_empty());
                let base = base.unwrap_or_else(|| EMPTY_TREE.into());
                loaded.base = vec![base.clone()];
                self.with_untracked(root, &base).await?
            }
            Source::Range { base, head } => {
                let range = format!("{base}...{head}");
                loaded.base = vec![range.clone()];
                self.changed(root, &[&range], &[]).await?
            }
            Source::Paths { base, head, paths } => {
                let range = format!("{base}..{head}");
                loaded.base = vec![range.clone()];
                let paths: Vec<&str> = paths.iter().map(String::as_str).collect();
                self.changed(root, &[&range], &paths).await?
            }
            Source::Commits { from, to } => {
                let parent = format!("{from}^1");
                let parent = self.run(root, &["rev-parse", "--verify", "--quiet", &parent]).await;
                let parent = parent.ok().map(|it| it.trim().to_owned()).filter(|it| !it.is_empty());
                let parent = parent.unwrap_or_else(|| EMPTY_TREE.into());
                loaded.base = vec![parent.clone(), to.clone()];
                self.changed(root, &[&parent, to], &[]).await?
            }
        };
        loaded.files = review::ordered(&files);
        Ok(loaded)
    }

    /// Against `base`, the working tree with it, and what git doesn't know yet.
    async fn with_untracked(&self, root: &Path, base: &str) -> Result<Vec<ChangedFile>, String> {
        let mut files = self.changed(root, &[base], &[]).await?;
        let untracked =
            self.run(root, &["ls-files", "--others", "--exclude-standard", "-z"]).await?;
        for path in untracked.split('\0').filter(|it| !it.is_empty()) {
            if files.iter().all(|it| it.path != path) {
                files.push(ChangedFile {
                    path: path.to_owned(),
                    original: None,
                    kind: Kind::Untracked,
                    staged: false,
                    unstaged: true,
                    added: None,
                    removed: None,
                    unmerged: None,
                });
            }
        }
        Ok(files)
    }

    /// `git diff --name-status` with `--numstat`'s counts; under `paths`
    /// only when given, each a literal path.
    async fn changed(
        &self,
        root: &Path,
        revisions: &[&str],
        paths: &[&str],
    ) -> Result<Vec<ChangedFile>, String> {
        let words = |what: &'static str| {
            let mut words = if paths.is_empty() { vec![] } else { vec!["--literal-pathspecs"] };
            words.extend(["diff", what, "-z", "-M"]);
            words.extend(revisions);
            words.push("--");
            words.extend(paths);
            words
        };
        let mut files = status::name_status(&self.run(root, &words("--name-status")).await?);
        let counts = status::numstat(&self.run(root, &words("--numstat")).await?);
        for file in &mut files {
            (file.added, file.removed) = counts.get(&file.path).copied().unwrap_or((None, None));
        }
        Ok(files)
    }

    /// One file's diff.
    pub async fn patch(
        &self,
        root: &Path,
        source: &Source,
        loaded: &Loaded,
        file: &ChangedFile,
    ) -> Result<String, String> {
        if let Source::PullRequest(_) = source {
            return Ok(loaded.patches.get(&file.path).cloned().unwrap_or_default());
        }
        let mut paths: Vec<&str> = Vec::new();
        if let (Kind::Renamed, Some(original)) = (file.kind, &file.original) {
            paths.push(original);
        }
        paths.push(&file.path);
        let mut arguments = vec!["--literal-pathspecs", "diff", "--no-color", "-M"];
        if file.kind == Kind::Untracked {
            arguments = vec!["diff", "--no-color", "--no-index", "--", "/dev/null", &file.path];
        } else {
            arguments.extend(loaded.base.iter().map(String::as_str));
            arguments.push("--");
            arguments.extend(paths);
        }
        let run = self
            .git
            .read(root, &arguments)
            .keep_stdout(overterm_platform::process::Keep::First(PATCH));
        let ended = self.runner.run(run).await.map_err(|error| error.to_string())?;
        // `--no-index` says 1 where the files differ.
        if ended.succeeded() || (file.kind == Kind::Untracked && ended.exit == Exit::Code(1)) {
            return Ok(String::from_utf8_lossy(&ended.stdout).into_owned());
        }
        Err(first_line(&String::from_utf8_lossy(&ended.stderr)))
    }
}

fn first_line(said: &str) -> String {
    let line = said.lines().map(str::trim).find(|it| !it.is_empty());
    line.map_or_else(|| "git couldn’t read it.".into(), ToOwned::to_owned)
}
