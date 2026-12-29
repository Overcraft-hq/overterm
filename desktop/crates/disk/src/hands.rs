//! What the page needs of the app to do something.

use std::path::PathBuf;

use gpui::{Context, Task, Window};
use overterm_window::Workspace;

pub trait Hands: 'static {
    /// A line typed into a new tab in the person's own folder, and not run: the
    /// Return is theirs.
    fn type_in_new_tab(
        &self,
        line: String,
        workspace: &mut Workspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    );

    /// Docker's page over the tabs, with what it would clean up listed there first.
    fn clean_docker(
        &self,
        workspace: &mut Workspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    );

    /// Asks about a worktree, what is lost with it first, and takes it away after a yes.
    /// Whether it is gone; why not is said over the window.
    fn remove_worktree(
        &self,
        worktree: PathBuf,
        workspace: &mut Workspace,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    ) -> Task<bool>;
}
