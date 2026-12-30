//! What changed in the checkout of the tab in front: a view at the right of
//! the window (⌥⌘D), its files and their diffs, staged, taken back, thrown
//! away and committed there.
//!
//! | Module | What |
//! |---|---|
//! | `scope` | Uncommitted or Branch, what Branch compares with, the button's counts, without git |
//! | `card` | one file's diff, its hunks' patches and the lines picked in them |
//! | `read` | git, run on the runner's threads: what is read of a checkout and what is done to it |
//! | `marks` | git's marks on the files' rows, from what was read for the changes |
//! | `rows` | the list as rows of one height |
//! | `pane` | the pane while it is on screen: what it reads, follows, and does |
//! | `view` | the pane drawn, the pointer and the keys |
//!
//! Nothing is read while neither the pane nor the files' panel is on screen
//! (the files' marks are made from the same status, and its counts are on the
//! pane's button), and no git runs on the interface's thread or blocks an
//! executor's: each run is the git runner's.

mod card;
mod marks;
mod pane;
mod read;
mod rows;
mod scope;
#[cfg(test)]
mod tests;
mod view;

use gpui::{AnyView, App, AppContext as _, Context, Entity, FocusHandle, SharedString, Window};
use overterm_files::Files;
use overterm_platform::Platform;
use overterm_platform::process::Processes;
use overterm_window::{About, ChromeTheme, Front, Icon, Node, Panel, Stands, Workspace};

pub use card::{Action, Card, Hunk, Picks, Side};
pub use read::{Failure, Read, Reader};
pub use scope::{Badge, Comparison, Scope};

use crate::pane::ChangesPane;

pub static CHANGES: About = About {
    id: "changes",
    name: "Changes",
    icon: Icon::CHANGES,
    key: Some(("alt-cmd-d", "ctrl-shift-x d")),
    stands: Stands::Right,
    commands: &[],
};

/// The pane as a window has it.
#[derive(Clone)]
pub struct Changes(Entity<ChangesPane>);

impl Changes {
    pub fn new(
        platform: &Platform,
        processes: &Processes,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Self {
        let reader = Reader::new(processes, &platform.environment());
        let (platform, workspace) = (platform.clone(), cx.weak_entity());
        Self(cx.new(|cx| ChangesPane::new(reader, platform, workspace, window, cx)))
    }

    /// Git's marks on `files`' rows from now on, while it is on screen.
    pub fn mark(&self, files: &Files, cx: &mut App) {
        self.0.update(cx, |it, _| it.mark_files(files.clone()));
        let pane = self.0.downgrade();
        files.ask_marks_of(
            move |root, cx| {
                let _ = pane.update(cx, |it, cx| it.files_look(root, cx));
            },
            cx,
        );
    }
}

impl Panel for Changes {
    fn about(&self) -> &'static About {
        &CHANGES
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

    fn badge(&self, cx: &App) -> Option<SharedString> {
        self.0.read(cx).badge.and_then(Badge::words).map(Into::into)
    }

    /// The conflicts of an operation that stopped, a row a file still in conflict with its
    /// Open: `changes.conflicts`, `changes.conflict.<path>`, `….open`.
    fn nodes(&self, cx: &App) -> Vec<Node> {
        let pane = self.0.read(cx);
        if pane.shown_scope() != Scope::Uncommitted {
            return Vec::new();
        }
        let progress = pane.read.as_ref().and_then(|it| it.as_ref().ok()?.conflicts.as_ref());
        let Some(progress) = progress else { return Vec::new() };
        let mut node = Node::new("group").id("changes.conflicts").text(&progress.counter());
        for file in &progress.unresolved {
            let id = format!("changes.conflict.{}", file.path);
            let open = Node::new("button").id(&format!("{id}.open")).text("Open");
            node = node.child(Node::new("row").id(&id).text(&file.path).child(open));
        }
        vec![node]
    }

    fn press(&self, id: &str, window: &mut Window, cx: &mut App) -> Option<Result<(), String>> {
        let path = id.strip_prefix("changes.conflict.")?.strip_suffix(".open")?.to_owned();
        let pane = self.0.clone();
        window
            .defer(cx, move |window, cx| pane.update(cx, |it, cx| it.open_file(&path, window, cx)));
        Some(Ok(()))
    }
}
