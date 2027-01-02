//! Overgit, the git panel in the sidebar (⌥⌘G): the history of the tab's
//! checkout as a graph, its branches, worktrees, stashes, tags, remotes and
//! reflog, the repository's open pull requests; Fetch, Pull and Push; an operation that stopped, continued or
//! aborted; a commit opened below the list, and reviewed side by side.
//!
//! | Module | What |
//! |---|---|
//! | `read` | git, run on the runner's threads: what is read, and what the panel has git do |
//! | `stacks` | Branches ▸ Stacks: Restack, Push Stack, Retarget, each asked |
//! | `section` | the sections, which are open, and the one list of rows they make |
//! | `ci` | CI gone red on a tab's branch: the tab marked, from the app's pull request list, read every minute whether or not the panel shows |
//! | `described` | the panel as text for a scenario, and a node pressed |
//! | `editing` | an earlier commit reworded, squashed, fixed up or dropped: `git rebase -i` over a todo of ours |
//! | `gutter` | the graph's lanes beside a commit's row |
//! | `panel` | the panel while it is on screen: what it reads, follows, and does |
//! | `view` | the panel drawn, the pointer and the keys |
//!
//! Laziness is the design, as Swift's: nothing is read unless the panel is on
//! screen **and** the section is open. Opening a section reads it; closing one
//! keeps what it had. git's own folders are followed only while it shows.
//! Where the commits sit in the graph, the branch tree, the log's and the
//! refs' readers are `overterm-git`'s, held to Swift's answers.

mod ci;
mod described;
mod editing;
mod gutter;
mod panel;
mod read;
mod section;
mod stacks;
#[cfg(test)]
mod tests;
mod view;

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{AnyView, App, AppContext as _, Context, Entity, FocusHandle, Window};
use overterm_github::ci::Failure;
use overterm_github::lists::PullLists;
use overterm_layout::TabId;
use overterm_platform::Platform;
use overterm_platform::process::Processes;
use overterm_window::{About, ChromeTheme, Front, Icon, Panel, Stands, Workspace};

pub use read::{Overview, Reader, Work};
pub use section::{History, Row, Section, Sections};

use crate::ci::CiPoll;
use crate::panel::OvergitPanel;

pub static OVERGIT: About = About {
    id: "overgit",
    name: "Overgit",
    icon: Icon::BRANCH,
    key: Some(("alt-cmd-g", "ctrl-shift-x g")),
    stands: Stands::Beside,
    commands: &[],
};

/// The panel as a window has it, and the window's watch over its tabs' CI.
#[derive(Clone)]
pub struct Overgit(Entity<OvergitPanel>, Entity<CiPoll>);

impl Overgit {
    pub fn new(
        platform: &Platform,
        processes: &Processes,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Self {
        let reader = Reader::new(processes, &platform.environment());
        let (platform, workspace) = (platform.clone(), cx.weak_entity());
        let kept: Option<Vec<String>> = overterm_window::look("overgit", "sections", cx);
        let open: BTreeSet<Section> = match kept {
            Some(ids) => ids.iter().filter_map(|it| Section::of_id(it)).collect(),
            None => Section::OPEN.into_iter().collect(),
        };
        let is_isolated = platform.is_isolated();
        let (poll_reader, poll_workspace) = (reader.clone(), workspace.clone());
        let lists = PullLists::default();
        let poll =
            cx.new(|cx| CiPoll::new(poll_workspace, poll_reader, lists.clone(), is_isolated, cx));
        let panel = cx.new(|cx| OvergitPanel::new(reader, platform, workspace, open, window, cx));
        let watch = poll.downgrade();
        panel.update(cx, |it, _| (it.lists, it.ci) = (lists, Some(watch)));
        Self(panel, poll)
    }

    /// With the app's pull request lists, which the agents' tools read too: gh is asked
    /// once a minute for a repository, whoever wants it.
    pub fn with_lists(self, lists: PullLists, cx: &mut App) -> Self {
        self.1.update(cx, |it, _| it.lists = lists.clone());
        self.0.update(cx, |it, _| it.lists = lists);
        self
    }

    /// Why a tab is marked for its branch's CI, while it is: the Inbox card's Show Log and
    /// Ask an Agent to Fix It.
    pub fn ci_failure(&self, tab: TabId, cx: &App) -> Option<Failure> {
        self.1.read(cx).failure(tab).cloned()
    }

    /// Ask an Agent to Fix It, for a tab whose branch's CI went red: what failed and its
    /// logs, on Ask an Agent's sheet.
    pub fn ask_to_fix(&self, tab: TabId, window: &mut Window, cx: &mut App) {
        self.1.update(cx, |it, cx| it.ask_to_fix(tab, window, cx));
    }

    /// The checkout a tab of this window is in.
    pub fn checkout_of(&self, tab: TabId, cx: &App) -> Option<PathBuf> {
        let workspace = self.0.read(cx).workspace.upgrade()?;
        let workspace = workspace.read(cx);
        workspace.tabs().get(tab).and_then(|it| workspace.checkout(it)).map(|it| it.top.clone())
    }

    /// Who opens a commit for review (the review page): its checkout and sha.
    pub fn on_review(
        &self,
        opens: impl Fn(PathBuf, String, &mut Window, &mut App) + 'static,
        cx: &mut App,
    ) {
        self.0.update(cx, |it, _| it.set_opens(Rc::new(opens)));
    }
}

impl Overgit {
    /// Who shows one of the repository's pull requests: the pull request pane.
    pub fn on_pull_request(
        &self,
        opens: impl Fn(i64, &mut Window, &mut App) + 'static,
        cx: &mut App,
    ) {
        self.0.update(cx, |it, _| it.set_opens_pull(Rc::new(opens)));
    }

    /// One of the repository's pull requests in its pane, as a press on its row.
    pub fn open_pull(&self, number: i64, window: &mut Window, cx: &mut App) {
        self.0.update(cx, |it, cx| it.open_pull(number, window, cx));
    }
}

impl Panel for Overgit {
    fn about(&self) -> &'static About {
        &OVERGIT
    }

    fn view(&self) -> AnyView {
        self.0.clone().into()
    }

    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.0.read(cx).focus.clone()
    }

    fn set_shown(&self, shown: bool, _: &mut Window, cx: &mut App) {
        self.0.update(cx, |it, cx| it.set_shown(shown, cx));
    }

    fn nodes(&self, cx: &App) -> Vec<overterm_window::Node> {
        self.0.read(cx).nodes()
    }

    fn press(&self, id: &str, window: &mut Window, cx: &mut App) -> Option<Result<(), String>> {
        self.0.update(cx, |it, cx| it.press(id, window, cx))
    }

    fn look_at(&self, front: &Front, _: &mut Window, cx: &mut App) {
        self.0.update(cx, |it, cx| it.look_at(front.directory.clone(), cx));
    }

    fn apply(&self, theme: &ChromeTheme, cx: &mut App) {
        self.0.update(cx, |it, cx| it.apply(theme, cx));
    }
}
