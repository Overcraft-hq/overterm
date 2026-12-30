//! ⌘F's search over the window (Swift's `SpotlightModel`/`SpotlightView`, issue-tracker#189):
//! one query across the terminal in front, its checkout's file names and the lines of its
//! files, and the other panes of the window that printed it. Which rows each scope shows,
//! a count as its chip says it and the line under the chips are `overterm-search`'s, which the
//! Swift app's answers hold to; what is read, and what a row does, is here.
//!
//! - **Opened by Search Terminal & Files…** (⌥⌘F, `search.files`) from wherever the keyboard
//!   is; ⌘F in a terminal stays its own find bar, which the Terminal row opens with the query.
//! - **Nothing is read that isn't wanted**: the checkout's files once as it opens, a grep a
//!   query of two characters or more after typing settles — the one before stopped —, the other
//!   panes' text once, on the first such query.
//! - **↩ opens** a file or a line in the editor, a pane in its tab with its find bar; ⌥↩ types a
//!   file's path into the terminal and ⌘↩ opens it in the app files are opened with.
//! - **⇧↩ opens the results in a tab** ([`Results`]): the file contents' search kept open
//!   at the right of the window, read while it shows.
//! - **The notes are the app's to look in** ([`InNotes`]): their names at once, what they say
//!   after typing settles. Without a vault there is no such scope.

mod notes;
mod read;
mod results;
mod view;

// The tab's folder is said by an OSC 7 URL of a Unix path.
#[cfg(all(test, unix))]
mod tests;

use std::path::PathBuf;

use gpui::{AppContext as _, Context, Entity, Window};
use overterm_layout::PaneId;
use overterm_terminal::TerminalPane;
use overterm_window::Workspace;

pub use notes::{InNotes, Lines, Names};
pub use overterm_search::spotlight::Scope;
pub use read::{Listing, Reader, count_in};
pub use results::{OPEN_RESULTS, RESULTS, Results, ResultsView};
pub use view::Spotlight;

/// The most lines of a pane that are searched: its newest.
pub(crate) const LINES: usize = 10_000;

/// A pane besides the one in front, as the Tabs scope reads it.
#[derive(Clone)]
pub(crate) struct Other {
    pub pane: PaneId,
    pub tab_number: u64,
    pub tab_title: String,
    pub index: usize,
    pub count: usize,
    pub terminal: Entity<TerminalPane>,
}

/// What the search is about as it opens.
pub(crate) struct Opening {
    /// The checkout of the tab in front, or its folder.
    pub root: Option<PathBuf>,
    /// Where the terminal in front is: what a path typed into it is relative to.
    pub folder: Option<PathBuf>,
    pub terminal: Option<Entity<TerminalPane>>,
    pub others: Vec<Other>,
    pub asked: Asked,
}

/// What a search is laid over the window with.
#[derive(Default)]
pub struct Asked {
    /// None where there is no git.
    pub reader: Option<Reader>,
    pub notes: Option<InNotes>,
    /// What is typed in it as it opens.
    pub needle: Option<String>,
    /// Where it looks first: everywhere where nothing is said.
    pub scope: Option<Scope>,
}

/// Lays the search over the window; again, while it lies there, it goes.
pub fn toggle(
    workspace: &mut Workspace,
    asked: Asked,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let before = workspace.laid_over().and_then(|it| it.clone().downcast::<Spotlight>().ok());
    if before.is_some() {
        return workspace.end_over(window, cx);
    }
    let opening = opening(workspace, asked);
    let theme = *workspace.theme();
    let this = cx.weak_entity();
    let view = cx.new(|cx| Spotlight::new(this, theme, opening, window, cx));
    workspace.lay_over(&view, window, cx);
    let described = view.downgrade();
    workspace.describe_over(move |window, cx| {
        described.upgrade().map_or_else(
            || overterm_e2e::Node::new("spotlight").id("spotlight"),
            |it| it.read(cx).describe(window, cx),
        )
    });
}

fn opening(workspace: &Workspace, asked: Asked) -> Opening {
    let tab = workspace.tabs().selected();
    let folder = tab.and_then(|it| it.directory.clone());
    let root =
        tab.and_then(|it| workspace.checkout(it)).map(|it| it.top.clone()).or(folder.clone());
    let terminal = workspace.front_terminal().cloned();
    let mut others = Vec::new();
    let terminals: Vec<Entity<TerminalPane>> =
        workspace.terminals().map(|it| it.1.clone()).collect();
    for tab in workspace.tabs().iter() {
        let leaves = tab.panes.leaves();
        for (index, pane) in leaves.iter().enumerate() {
            let found = terminals.iter().find(|it| workspace.pane_of(it) == Some(*pane));
            let Some(found) = found else { continue };
            if Some(found) == terminal.as_ref() {
                continue;
            }
            others.push(Other {
                pane: *pane,
                tab_number: tab.id.number(),
                tab_title: tab.title().to_owned(),
                index,
                count: leaves.len(),
                terminal: found.clone(),
            });
        }
    }
    Opening { root, folder, terminal, others, asked }
}
