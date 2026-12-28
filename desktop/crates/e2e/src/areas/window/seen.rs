//! What the window's scenarios look for in a view, said once.

use std::time::Duration;

use crate::{Node, Run, View};

/// The window in front: the first the app lists.
pub fn front(view: &View) -> Node {
    view.roots.iter().find(|it| it.is("front")).or(view.roots.first()).cloned().unwrap_or_default()
}

/// Every node of a role in the window in front.
pub fn all(view: &View, role: &str) -> Vec<Node> {
    front(view).walk().into_iter().filter(|it| it.role == role).cloned().collect()
}

pub fn tabs(view: &View) -> Vec<Node> {
    all(view, "tab")
}

pub fn selected(view: &View) -> Option<Node> {
    tabs(view).into_iter().find(|it| it.is("selected"))
}

pub fn panes(view: &View) -> Vec<Node> {
    all(view, "pane")
}

/// The pane with the keyboard.
pub fn keyboard(view: &View) -> Option<Node> {
    front(view).walk().into_iter().find(|it| it.is("focused")).cloned()
}

pub fn islands(view: &View) -> Vec<Node> {
    all(view, "island")
}

/// What the system asks over the window, if anything.
pub fn prompt(view: &View) -> Option<Node> {
    view.nodes().into_iter().find(|it| it.role == "prompt").cloned()
}

/// Whether it comes true within a few seconds.
pub fn soon(run: &mut Run<'_>, holds: impl Fn(&View) -> bool) -> bool {
    run.eventually(Duration::from_secs(10), |drive| holds(&drive.view()))
}

/// Presses, and says so when it can't be.
pub fn press(run: &mut Run<'_>, id: &str) -> bool {
    match run.drive().press(id) {
        Ok(()) => true,
        Err(why) => {
            run.check(&format!("{id} can be pressed"), false, || why);
            false
        }
    }
}

/// The view, for a check that fails.
pub fn said(run: &mut Run<'_>) -> String {
    run.view().to_string()
}
