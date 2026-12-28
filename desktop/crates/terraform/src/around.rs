//! What the app does for the place that plans have, which knows no editor.

use std::path::Path;

use gpui::{App, Context, Window};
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

    /// Whether there is a place for it: a feature may be turned off.
    fn has(&self, opens: &Opens, cx: &App) -> bool;

    /// To what an output of a state leads.
    fn go_to(
        &self,
        workspace: &mut Workspace,
        opens: &Opens,
        window: &mut Window,
        cx: &mut Context<Workspace>,
    );
}
