//! Terminals that a line can be put into for the person to run: whatever else runs in one
//! would be given it, an agent, or a program that waits for a "yes".

use std::path::PathBuf;

use gpui::{App, Context, Entity, Window};
use overterm_terminal::TerminalPane;

use crate::pane::Pane;
use crate::suspending::Suspension;
use crate::workspace::Workspace;

impl Pane {
    /// Where its shell says it is, while that waits with nothing typed, nothing is asked
    /// about the pane and it isn't stopped.
    fn free_in(&self, cx: &App) -> Option<PathBuf> {
        let is_quiet = self.running.is_none()
            && self.over.is_none()
            && self.suspension == Suspension::None
            && self.says_where;
        let terminal = self.terminal().filter(|_| is_quiet)?;
        self.directory.clone().filter(|_| terminal.read(cx).is_free())
    }
}

impl Workspace {
    /// Those that the person sees, the one with the keyboard first, and the folder that
    /// each says it is in. What isn't known of one counts as a no. That is by what the
    /// shells have said: whether one has the terminal itself is asked of the system
    /// (`TerminalPane::is_shells`), not where the window is drawn.
    pub fn free_terminals(&self, cx: &App) -> Vec<(Entity<TerminalPane>, PathBuf)> {
        let Some(tab) = self.tabs.selected() else { return Vec::new() };
        let mut panes = tab.shown();
        panes.sort_by_key(|it| *it != tab.focused);
        let panes = panes.into_iter().filter_map(|id| self.panes.get(&id));
        panes.filter_map(|it| Some((it.terminal()?.clone(), it.free_in(cx)?))).collect()
    }

    /// To a terminal of this window, with the keyboard.
    pub fn go_to_terminal(
        &mut self,
        terminal: &Entity<TerminalPane>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(pane) = self.pane_of(terminal) {
            self.go_to_pane(pane, window, cx);
        }
    }
}
