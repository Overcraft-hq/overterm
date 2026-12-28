//! What the app does for the place that plans have, which knows no editor.

use std::path::Path;

use gpui::{Context, Window};
use overterm_terraform::opens::Opens;
use overterm_window::Workspace;

pub trait Around {
    /// Opens a file of the checkout at that line, counted from 1.
    fn open_at(
        &self,
        workspace: &mut Workspace,
        file: &Path,
        line: usize,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    );

    /// To what an output of a state leads. A database's host has no page here yet, and an
    /// address no browser of the app's own: that is said here once there is.
    fn go_to(
        &self,
        workspace: &mut Workspace,
        opens: &Opens,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    );
}
