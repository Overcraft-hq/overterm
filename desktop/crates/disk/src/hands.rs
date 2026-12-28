//! What the page needs of the app to do something.

use gpui::{Context, Window};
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
}
