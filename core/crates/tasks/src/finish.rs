//! A task wound down, in the order in which it is done: its changes looked at, its pull
//! request, its containers, the repository's own command, its tabs, its worktree. Each step
//! says whether it is still to do. Nothing here does any of it.

use crate::compare::count;
use crate::{PullRequest, PullRequestState};

/// What is known of the worktree.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Facts {
    pub path: String,
    /// `None`: on no branch.
    pub branch: Option<String>,
    pub is_main: bool,
    /// `origin/main`, and how many commits it hasn't.
    pub ahead: Option<(String, usize)>,
    /// Files that are changed and not committed, and their lines.
    pub files: usize,
    pub added: u64,
    pub removed: u64,
    pub review: Option<Review>,
    /// Why it counts as merged: `merged into main`.
    pub merged: Option<String>,
    /// The titles of the tabs in it.
    pub tabs: Vec<String>,
    pub working: usize,
    /// Its containers in a few words, `stack 3/4 up`, and whether any runs.
    pub stack: Option<(String, bool)>,
    /// The repository's command for before a worktree goes, and how far that got.
    pub archive: Option<(String, Archive)>,
    /// What there is room for then, in a sentence.
    pub frees: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Review {
    pub pull_request: PullRequest,
    pub title: String,
    pub checks: Checks,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Checks {
    None,
    Passing,
    Running,
    Failing(usize),
}

/// The repository's command, typed in a tab of the worktree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Archive {
    NotRun,
    Running,
    /// With this code, if the shell said one.
    Ended(Option<i32>),
    /// Its tab was closed first.
    Stopped,
    Skipped,
    /// It failed, and the person went on.
    WentOn,
}

impl Archive {
    fn has_failed(self) -> bool {
        matches!(self, Self::Stopped) || matches!(self, Self::Ended(Some(code)) if code != 0)
    }

    fn lets_go(self) -> bool {
        matches!(self, Self::Ended(None | Some(0)) | Self::Skipped | Self::WentOn)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Step {
    Review,
    PullRequest,
    Stack,
    Archive,
    Tabs,
    Worktree,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum State {
    ToDo,
    /// Or there is nothing to do.
    Done,
    /// Not yet, or not here.
    Blocked,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Line {
    pub step: Step,
    pub title: String,
    pub detail: String,
    pub state: State,
    pub button: Option<String>,
    /// Its button is asked about first.
    pub destroys: bool,
    /// Skip, or Go On Anyway.
    pub other: Option<&'static str>,
}

impl Line {
    fn new(step: Step, title: impl Into<String>, detail: impl Into<String>, state: State) -> Self {
        let (title, detail) = (title.into(), detail.into());
        Self { step, title, detail, state, button: None, destroys: false, other: None }
    }

    fn button(self, words: impl Into<String>) -> Self {
        Self { button: Some(words.into()), ..self }
    }

    fn destroying(self, words: impl Into<String>) -> Self {
        Self { destroys: true, ..self.button(words) }
    }
}

impl Facts {
    /// Under its name: `feat/a · 2 commits ahead of origin/main · 1 file not committed (+3 −1)`
    pub fn headline(&self) -> String {
        let mut parts = vec![self.branch.clone().unwrap_or_else(|| "detached HEAD".to_owned())];
        parts.extend(self.ahead.as_ref().map(|(base, ahead)| match ahead {
            0 => format!("nothing ahead of {base}"),
            ahead => format!("{} ahead of {base}", count(*ahead, "commit")),
        }));
        if self.files > 0 {
            let files = count(self.files, "file");
            parts.push(format!("{files} not committed (+{} −{})", self.added, self.removed));
        }
        parts.extend(self.merged.clone());
        parts.join(" · ")
    }

    /// The steps, in their order. The command's only where the repository has one.
    pub fn lines(&self) -> Vec<Line> {
        let mut lines = vec![self.changes(), self.pull_request(), self.containers()];
        lines.extend(self.archive.as_ref().map(|(command, state)| archiving(command, *state)));
        lines.extend([self.open_tabs(), self.worktree()]);
        lines
    }

    /// The first one that is still to do.
    pub fn next(&self) -> Option<Step> {
        self.lines().iter().find(|line| line.state == State::ToDo).map(|line| line.step)
    }

    fn commits(&self) -> usize {
        self.ahead.as_ref().map_or(0, |it| it.1)
    }

    fn changes(&self) -> Line {
        let title = "Review its changes";
        let mut said = Vec::new();
        if let Some((base, ahead @ 1..)) = &self.ahead {
            said.push(format!("{} since {base}", count(*ahead, "commit")));
        }
        if self.files > 0 {
            said.push(format!("{} not committed", count(self.files, "file")));
        }
        if said.is_empty() {
            let detail = "Nothing to review: no commits ahead and nothing changed.";
            return Line::new(Step::Review, title, detail, State::Done);
        }
        let detail = format!("{}, in a review tab.", said.join(", "));
        Line::new(Step::Review, title, detail, State::ToDo).button("Review")
    }

    fn pull_request(&self) -> Line {
        let line =
            |detail: String, state| Line::new(Step::PullRequest, "Pull request", detail, state);
        if let Some(Review { pull_request: it, title, checks }) = &self.review {
            let (state, is_over) = match it.state {
                PullRequestState::Open => ("open", false),
                PullRequestState::Draft => ("a draft", false),
                PullRequestState::Merged => ("merged", true),
                PullRequestState::Closed => ("closed", true),
            };
            let checks = match checks {
                Checks::None => String::new(),
                Checks::Passing => ", checks passing".to_owned(),
                Checks::Running => ", checks running".to_owned(),
                Checks::Failing(many) => format!(", {} failing", count(*many, "check")),
            };
            let name = format!("Pull request #{}", it.number);
            let state_now = if is_over { State::Done } else { State::ToDo };
            let detail = format!("{title} — {state}{checks}.");
            return Line::new(Step::PullRequest, name, detail, state_now).button("Show");
        }
        if self.is_main {
            return line("The main checkout opens none.".to_owned(), State::Blocked);
        }
        let Some(branch) = &self.branch else {
            let detail = "Detached HEAD: no branch to open one for.";
            return line(detail.to_owned(), State::Blocked);
        };
        if let Some(merged) = &self.merged {
            return line(format!("None needed: {merged}."), State::Done);
        }
        if self.commits() == 0 {
            let first = if self.files > 0 { " — commit first." } else { "." };
            return line(format!("No commits to open one for{first}"), State::Blocked);
        }
        let detail = format!("None yet for {branch}: pushed if it isn't, then opened.");
        line(detail, State::ToDo).button("Create Pull Request…")
    }

    fn containers(&self) -> Line {
        let line =
            |detail: String, state| Line::new(Step::Stack, "Its compose stack", detail, state);
        match &self.stack {
            None => line("None runs from it.".to_owned(), State::Done),
            Some((stack, false)) => line(format!("Down ({stack})."), State::Done),
            Some((stack, true)) => {
                let mut letters = stack.chars();
                let first = letters.next().map(|it| it.to_uppercase().to_string());
                let stack = first.unwrap_or_default() + letters.as_str();
                let detail = format!("{stack}: docker compose down, in a tab. Its volumes stay.");
                line(detail, State::ToDo).destroying("Take Down…")
            }
        }
    }

    fn open_tabs(&self) -> Line {
        let line = |detail: String, state| Line::new(Step::Tabs, "Its tabs", detail, state);
        let (mut detail, button) = match self.tabs.as_slice() {
            [] => return line("No tab is open in it.".to_owned(), State::Done),
            [one] => (format!("“{one}” is open in it."), "Close Tab…".to_owned()),
            many => {
                let many = many.len();
                (format!("{many} tabs are open in it."), format!("Close {many} Tabs…"))
            }
        };
        match self.working {
            0 => {}
            1 => detail += " Its agent is still working.",
            many => detail += &format!(" {many} agents are still working."),
        }
        line(detail, State::ToDo).destroying(button)
    }

    fn worktree(&self) -> Line {
        let line = |detail: &str, state| Line::new(Step::Worktree, "The worktree", detail, state);
        if self.is_main {
            return line("The main checkout is never removed here.", State::Blocked);
        }
        if !self.tabs.is_empty() {
            let detail = "Close its tabs first: a shell would be left in a deleted folder.";
            return line(detail, State::Blocked);
        }
        if let Some((_, archive)) = self.archive.as_ref().filter(|(_, it)| !it.lets_go()) {
            let detail = if archive.has_failed() {
                "Its archive command failed: run it again, or go on anyway."
            } else {
                "Run its archive command first, or skip it."
            };
            return line(detail, State::Blocked);
        }
        let mut detail = format!("Deletes {}.", self.path);
        if let Some(frees) = &self.frees {
            detail += &format!(" {frees}");
        }
        if self.files > 0 {
            let files = count(self.files, "file");
            detail += &format!(" Its {files} not committed go with it: asked again, with Force.");
        }
        if let Some(branch) = &self.branch {
            detail += &format!(" The branch {branch} is kept.");
        }
        line(&detail, State::ToDo).destroying("Remove Worktree…")
    }
}

fn archiving(command: &str, state: Archive) -> Line {
    let line =
        |detail: String, state| Line::new(Step::Archive, "Its archive command", detail, state);
    let again = |line: Line| Line { other: Some("Go On Anyway"), ..line.button("Run Again") };
    let stays = "The worktree stays until you run it again or go on.";
    match state {
        Archive::NotRun => {
            let detail = format!(
                "“{command}”, typed in a new tab in the worktree before it is removed. Its \
                 output stays in that tab."
            );
            Line { other: Some("Skip"), ..line(detail, State::ToDo).button("Run") }
        }
        Archive::Running => {
            let detail = format!("“{command}” is running in its tab.");
            Line { other: Some("Skip"), ..line(detail, State::ToDo) }
        }
        Archive::Ended(None) => line("Finished: its output is in its tab.".into(), State::Done),
        Archive::Ended(Some(0)) => {
            line("Finished (exit 0): its output is in its tab.".into(), State::Done)
        }
        Archive::Ended(Some(code)) => again(line(
            format!("“{command}” failed (exit {code}): its output is in its tab. {stays}"),
            State::ToDo,
        )),
        Archive::Stopped => {
            again(line(format!("Its tab closed before “{command}” ended. {stays}"), State::ToDo))
        }
        Archive::Skipped => line("Skipped.".into(), State::Done),
        Archive::WentOn => line("It failed; you went on anyway.".into(), State::Done),
    }
}
