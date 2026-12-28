//! What the app does for the place that plans have, which knows no editor and no agent.

use std::path::Path;
use std::rc::Rc;

use gpui::{App, Context, SharedString, Task, Window};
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

    /// The agents that a question about this checkout can go to: those that work in it, in
    /// this window, and then those that can be started there.
    fn whom(
        &self,
        workspace: &Workspace,
        checkout: &Path,
        cx: &mut Context<Workspace>,
    ) -> Task<Vec<Whom>>;
}

/// Hands words to an agent, and says why they weren't sent, if they weren't.
pub type Tells = Rc<dyn Fn(String, &mut Window, &mut App) -> Task<Option<SharedString>>>;

#[derive(Clone)]
pub struct Whom {
    /// `Ask Claude Code in “api”`.
    pub name: SharedString,
    pub tells: Tells,
}
