//! What the pane asks `gh` and git, and what it posts: every run the
//! runner's, never a blocked thread of an executor's. Credentials stay in
//! `gh`; nothing here reads or keeps one.

use std::path::{Path, PathBuf};

use overterm_git::program::{Git, answer as git_answer};
use overterm_github::ci;
use overterm_github::inbox::{self, Answer, Scope};
use overterm_github::program::{self as gh, Gh};
use overterm_github::pull_request::{Check, Detail, ReviewThread, VIEW_FIELDS};
use overterm_github::write::{self, DraftCommit, Write};
use overterm_platform::process::{Environment, Processes, Runner};

/// Which pull request: the checkout's branch's, or one picked by its number —
/// of the checkout's repository, or another's (`owner/name`, the inbox's).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Target {
    pub root: PathBuf,
    pub selector: Selector,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Selector {
    Branch(String),
    Number { number: i64, repository: Option<String> },
}

impl Target {
    fn repository(&self) -> Option<&str> {
        match &self.selector {
            Selector::Number { repository, .. } => repository.as_deref(),
            Selector::Branch(_) => None,
        }
    }

    /// `repos/{owner}/{repo}`, gh's placeholders where it is the checkout's own.
    fn api(&self) -> String {
        match self.repository() {
            Some(repository) => format!("repos/{repository}"),
            None => "repos/{owner}/{repo}".to_owned(),
        }
    }

    /// `-R owner/name` where it isn't the checkout's own.
    fn elsewhere(&self, arguments: &mut Vec<String>) {
        if let Some(repository) = self.repository() {
            arguments.extend(["-R".to_owned(), repository.to_owned()]);
        }
    }
}

/// What Create Pull Request starts from.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Facts {
    /// The branch it goes into: origin's default, else `main`.
    pub base: String,
    /// The branch's commits since the base, newest first.
    pub commits: Vec<DraftCommit>,
    /// The branch is on its remote: gh opens a pull request only of one that is.
    pub pushed: bool,
    /// `owner/name`, as gh names the repository.
    pub repository: Option<String>,
}

#[derive(Clone)]
pub struct Loader {
    git: Option<Git>,
    gh: Option<Gh>,
    runner: Runner,
}

impl Loader {
    pub fn new(processes: &Processes, environment: &Environment) -> Self {
        let git = Git::new(processes, environment);
        let gh = Gh::find(processes, environment);
        Self { git, gh, runner: Runner::new(processes, 4) }
    }

    /// With this gh in place of the one found: a test's stand-in.
    pub fn with_gh(mut self, gh: Gh) -> Self {
        self.gh = Some(gh);
        self
    }

    pub fn has_gh(&self) -> bool {
        self.gh.is_some()
    }

    fn gh(&self) -> Result<&Gh, String> {
        self.gh.as_ref().ok_or_else(|| "GitHub's gh isn't installed.".into())
    }

    async fn ask(&self, root: &Path, arguments: &[String]) -> Result<String, String> {
        let gh = self.gh()?;
        gh::answer(gh.start(&self.runner, root, arguments).await).map_err(|it| it.to_string())
    }

    /// The checkout's branch; none when HEAD is detached or it is in no repository.
    pub async fn branch(&self, root: &Path) -> Option<String> {
        let git = self.git.as_ref()?;
        let arguments = ["symbolic-ref", "--quiet", "--short", "HEAD"];
        let ended = self.runner.run(git.read(root, &arguments)).await;
        let said = git_answer(&arguments, ended).ok()?.text;
        Some(said.trim().to_owned()).filter(|it| !it.is_empty())
    }

    async fn git(&self, root: &Path, arguments: &[&str]) -> Option<String> {
        let git = self.git.as_ref()?;
        let ended = self.runner.run(git.read(root, arguments)).await;
        let said = git_answer(arguments, ended).ok()?.text;
        Some(said.trim().to_owned()).filter(|it| !it.is_empty())
    }

    /// Where New Task begins a pull request's branch: nowhere where the repository has it
    /// (it is checked out as it is), else origin's, fetched first.
    pub async fn task_base(&self, root: &Path, branch: &str) -> Result<Option<String>, String> {
        let git = self.git.as_ref().ok_or("There is no git on this app’s PATH.")?;
        let local = format!("refs/heads/{branch}");
        if self.git(root, &["rev-parse", "--verify", "--quiet", &local]).await.is_some() {
            return Ok(None);
        }
        let arguments = ["fetch", "--quiet", "origin", "--", branch];
        let ended = self.runner.run(git.read(root, &arguments).timeout(None)).await;
        git_answer(&arguments, ended).map_err(|it| match it {
            overterm_git::program::GitError::Failed { stderr, .. } if !stderr.trim().is_empty() => {
                let first = stderr.lines().map(str::trim).find(|it| !it.is_empty());
                format!("{branch} couldn’t be fetched: {}", first.unwrap_or_default())
            }
            other => format!("{branch} couldn’t be fetched: {other}"),
        })?;
        Ok(Some(format!("origin/{branch}")))
    }

    /// Where New Task begins a fork's pull request: its head, fetched from origin's own ref of
    /// it (`pull/<number>/head`, which GitHub keeps for every pull request), as a commit.
    pub async fn fork_base(&self, root: &Path, number: i64) -> Result<String, String> {
        let git = self.git.as_ref().ok_or("There is no git on this app’s PATH.")?;
        let head = format!("pull/{number}/head");
        let arguments = ["fetch", "--quiet", "origin", "--", &head];
        let ended = self.runner.run(git.read(root, &arguments).timeout(None)).await;
        git_answer(&arguments, ended).map_err(|it| match it {
            overterm_git::program::GitError::Failed { stderr, .. } if !stderr.trim().is_empty() => {
                let first = stderr.lines().map(str::trim).find(|it| !it.is_empty());
                format!("#{number}’s head couldn’t be fetched: {}", first.unwrap_or_default())
            }
            other => format!("#{number}’s head couldn’t be fetched: {other}"),
        })?;
        let fetched = self.git(root, &["rev-parse", "--verify", "--quiet", "FETCH_HEAD^{commit}"]);
        fetched.await.ok_or_else(|| format!("#{number}’s head couldn’t be fetched."))
    }

    /// The base, the commits, whether the branch is pushed, the repository's name.
    pub async fn facts(&self, root: &Path) -> Facts {
        let head =
            self.git(root, &["symbolic-ref", "--quiet", "--short", "refs/remotes/origin/HEAD"]);
        let base = head.await.and_then(|it| it.strip_prefix("origin/").map(str::to_owned));
        let base = base.unwrap_or_else(|| "main".to_owned());
        // origin's base where there is one, else the local one.
        let mut log = None;
        for range in [format!("origin/{base}..HEAD"), format!("{base}..HEAD")] {
            log = self.git(root, &["log", "--max-count=50", "--format=%s%x1f%b%x1e", &range]).await;
            if log.is_some() {
                break;
            }
        }
        let pushed = self.git(root, &["rev-parse", "--abbrev-ref", "--symbolic-full-name", "@{u}"]);
        let pushed = pushed.await.is_some();
        let name = ["repo", "view", "--json", "nameWithOwner", "--jq", ".nameWithOwner"];
        let name: Vec<String> = name.map(str::to_owned).to_vec();
        let repository = self.ask(root, &name).await.ok().map(|it| it.trim().to_owned());
        Facts {
            base,
            commits: write::commits(&log.unwrap_or_default()),
            pushed,
            repository: repository.filter(|it| !it.is_empty()),
        }
    }

    /// The pull request and its review threads; `Ok(None)` when the branch has none.
    pub async fn detail(
        &self,
        target: &Target,
    ) -> Result<Option<(Detail, Vec<ReviewThread>)>, String> {
        let selector = match &target.selector {
            Selector::Branch(branch) => branch.clone(),
            Selector::Number { number, .. } => number.to_string(),
        };
        let mut arguments =
            vec!["pr".into(), "view".into(), selector, "--json".into(), VIEW_FIELDS.into()];
        target.elsewhere(&mut arguments);
        let said = match self.ask(&target.root, &arguments).await {
            Ok(said) => said,
            Err(said) if said == gh::message("no pull requests found") => return Ok(None),
            Err(said) => return Err(said),
        };
        let detail = Detail::parse(said.as_bytes()).map_err(|it| it.to_string())?;
        let path = format!("{}/pulls/{}/comments", target.api(), detail.summary.number);
        let comments = self.ask(&target.root, &["api".into(), path, "--paginate".into()]).await;
        // Threads that can't be read aren't worth losing the rest for.
        let threads = comments
            .ok()
            .and_then(|it| ReviewThread::parse(it.as_bytes()).ok())
            .unwrap_or_default();
        Ok(Some((detail, threads)))
    }

    /// A failed check's log: the failed steps' tail, masked.
    pub async fn log(&self, root: &Path, check: &Check) -> Result<String, String> {
        let Some((run, job)) = check.actions_job() else {
            return Err("Not a GitHub Actions job: its log is on its own page.".into());
        };
        let said = self.ask(root, &ci::log_arguments(run, job)).await?;
        let tail = ci::log_tail(&said, ci::LOG_LINES, ci::LOG_BYTES);
        Ok(if tail.is_empty() { "(no output from the failed steps)".into() } else { tail })
    }

    /// A comment on the pull request, as the person, by their gh.
    pub async fn comment(&self, target: &Target, number: i64, text: &str) -> Result<(), String> {
        let mut arguments =
            vec!["pr".into(), "comment".into(), number.to_string(), "--body".into(), text.into()];
        target.elsewhere(&mut arguments);
        self.ask(&target.root, &arguments).await.map(|_| ())
    }

    /// A reply in a review thread: to its root comment.
    pub async fn reply(
        &self,
        target: &Target,
        number: i64,
        thread: i64,
        text: &str,
    ) -> Result<(), String> {
        let path = format!("{}/pulls/{number}/comments/{thread}/replies", target.api());
        let arguments = ["api".into(), path, "-f".into(), format!("body={text}")];
        self.ask(&target.root, &arguments).await.map(|_| ())
    }

    /// Ready, Approve, Merge, Re-run: asked before, sent as the person.
    pub async fn write(&self, target: &Target, write: &Write) -> Result<(), String> {
        let mut arguments = write.arguments();
        target.elsewhere(&mut arguments);
        self.ask(&target.root, &arguments).await.map(|_| ())
    }

    /// Every repository's pull requests that ask something of the person: one call.
    pub async fn inbox(&self, root: &Path, scope: &Scope) -> Result<Answer, String> {
        let Some(arguments) = inbox::arguments(scope) else {
            return Err(scope.nothing_to_ask().unwrap_or("Nothing to ask.").to_owned());
        };
        let said = self.ask(root, &arguments).await?;
        inbox::parse(said.as_bytes()).map_err(|it| match it {
            inbox::InboxError::GraphQl(said) => said,
            inbox::InboxError::Decode(error) => error.to_string(),
        })
    }
}
