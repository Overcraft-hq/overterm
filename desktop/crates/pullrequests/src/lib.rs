//! The pull request at the right of the window: the tab's branch's — its
//! state, checks and a failed one's log, description, conversation and review
//! threads — comments and replies posted, Mark Ready, Approve, Merge and
//! Re-run asked first; and, a switch away, every repository's pull requests
//! that ask something of the person (the inbox: one GraphQL call).
//!
//! | Module | What |
//! |---|---|
//! | `load` | `gh` and git, on the runner's threads: what is read and what is posted |
//! | `pane` | the pane while it is on screen: which pull request, read again, posts and writes |
//! | `view` | the pane drawn |
//!
//! What `gh` answers is read by `overterm-github`, held to Swift's answers;
//! credentials stay in `gh`. The pane joins the window's one slot at the
//! right, and reads nothing while it isn't shown.

mod load;
mod pane;
/// The stand-in gh is a shell script: Unix's alone.
#[cfg(all(test, unix))]
mod tests;
mod view;

use std::path::PathBuf;
use std::rc::Rc;

use gpui::{AnyView, App, AppContext as _, Context, Entity, FocusHandle, Window};
use overterm_github::pull_request::Check;
use overterm_platform::Platform;
use overterm_platform::process::Processes;
use overterm_window::{About, ChromeTheme, Front, Icon, Panel, PanelCommand, Stands, Workspace};

pub use load::{Loader, Selector, Target};
pub use pane::{Log, Mode, Phase, TaskAsked};

use crate::pane::PullRequestPane;

const INBOX: &str = "pullRequests.inbox";

pub static PULL_REQUEST: About = About {
    id: "pullrequest",
    name: "Pull Request",
    icon: Icon::PULL_REQUEST,
    key: None,
    stands: Stands::Right,
    commands: &[PanelCommand {
        id: INBOX,
        title: "Pull Requests (Every Repository)",
        key: Some(("ctrl-alt-cmd-i", "ctrl-shift-x shift-i")),
    }],
};

/// The pane as a window has it.
#[derive(Clone)]
pub struct PullRequests(Entity<PullRequestPane>);

impl PullRequests {
    pub fn new(
        platform: &Platform,
        processes: &Processes,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Self {
        let loader = Loader::new(processes, &platform.environment());
        let (platform, workspace) = (platform.clone(), cx.weak_entity());
        Self(cx.new(|cx| PullRequestPane::new(loader, platform, workspace, window, cx)))
    }

    /// Who opens a pull request's review page: its checkout and number.
    pub fn on_review(
        &self,
        opens: impl Fn(PathBuf, i64, &mut Window, &mut App) + 'static,
        cx: &mut App,
    ) {
        self.0.update(cx, |it, _| it.set_opens(Rc::new(opens)));
    }

    /// Who opens New Task for the pull request shown: its branch, filled.
    pub fn on_new_task(
        &self,
        opens: impl Fn(TaskAsked, &mut Window, &mut App) + 'static,
        cx: &mut App,
    ) {
        self.0.update(cx, |it, _| it.set_opens_task(Rc::new(opens)));
    }

    /// Shows a pull request of the checkout's repository by its number, and brings the pane.
    pub fn show(&self, number: i64, window: &mut Window, cx: &mut App) {
        self.0.update(cx, |it, cx| it.pick(number, None, cx));
        self.bring(None, window, cx);
    }

    /// As [`show`](Self::show), for a row of the sidebar's panel `from`: that panel stays
    /// beside the pane, since its row says which pull request it shows.
    pub fn show_from(&self, from: &'static str, number: i64, window: &mut Window, cx: &mut App) {
        self.0.update(cx, |it, cx| it.pick(number, None, cx));
        self.bring(Some(from), window, cx);
    }

    /// A pull request of `checkout`'s repository with these failed checks' logs open, and
    /// the pane brought: an Inbox card's Show Log, for a branch whose CI went red.
    pub fn show_logs(
        &self,
        checkout: PathBuf,
        number: i64,
        checks: &[Check],
        window: &mut Window,
        cx: &mut App,
    ) {
        self.0.update(cx, |it, cx| {
            it.look_at(Some(checkout), cx);
            it.pick(number, None, cx);
            for check in checks {
                it.open_log(check, cx);
            }
        });
        self.bring(None, window, cx);
    }

    /// The one that the pane shows: its checkout and its number, where it is one of the
    /// checkout's own repository.
    pub fn shown(&self, cx: &App) -> Option<(PathBuf, u64)> {
        self.0.read(cx).shown_own()
    }

    /// Something was sent to a pull request from elsewhere in the window.
    pub fn read_again(&self, cx: &mut App) {
        self.0.update(cx, |it, cx| it.refresh(cx));
    }

    fn bring(&self, from: Option<&'static str>, window: &mut Window, cx: &mut App) {
        let workspace = self.0.read(cx).workspace.clone();
        window.defer(cx, move |window, cx| {
            let _ = workspace.update(cx, |it, cx| match from {
                Some(from) => it.show_aside_from(from, PULL_REQUEST.id, window, cx),
                None => it.show_aside(PULL_REQUEST.id, window, cx),
            });
        });
    }
}

impl Panel for PullRequests {
    fn about(&self) -> &'static About {
        &PULL_REQUEST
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

    fn look_at(&self, front: &Front, _: &mut Window, cx: &mut App) {
        self.0.update(cx, |it, cx| it.look_at(front.directory.clone(), cx));
    }

    fn apply(&self, theme: &ChromeTheme, cx: &mut App) {
        self.0.update(cx, |it, cx| it.apply(theme, cx));
    }

    /// The pull request shown, by its number and title, and New Task… where it is offered:
    /// `pullrequest.shown`, `pullrequest.newTask`.
    fn nodes(&self, cx: &App) -> Vec<overterm_window::Node> {
        use overterm_window::Node;
        let pane = self.0.read(cx);
        let Some(detail) = &pane.detail else { return Vec::new() };
        let summary = &detail.summary;
        let words = format!("#{} {}", summary.number, summary.title);
        let mut shown = Node::new("text").id("pullrequest.shown").text(&words);
        if detail.cross_repository {
            shown = shown.state("fork");
        }
        let mut nodes = vec![shown];
        if pane.offers_task() {
            nodes.push(Node::new("button").id("pullrequest.newTask").text("New Task…"));
        }
        if let Some(said) = &pane.post_error {
            nodes.push(Node::new("text").id("pullrequest.said").text(said));
        }
        nodes
    }

    fn press(&self, id: &str, window: &mut Window, cx: &mut App) -> Option<Result<(), String>> {
        if id != "pullrequest.newTask" {
            return None;
        }
        let pane = self.0.clone();
        window.defer(cx, move |window, cx| pane.update(cx, |it, cx| it.new_task(window, cx)));
        Some(Ok(()))
    }

    fn run(&self, command: &'static str, window: &mut Window, cx: &mut App) {
        if command == INBOX {
            self.0.update(cx, |it, cx| it.set_mode(Mode::Inbox, cx));
            self.bring(None, window, cx);
        }
    }
}
