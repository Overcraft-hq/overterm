//! What of all windows is told where none of them is looked at. It reads every
//! window, so it is for the app and never for a window that is being drawn
//! (`overterm_field::here`).

use gpui::{App, WindowHandle};
use overterm_layout::{Mark, TabId, Wanted, wanted_first};

use crate::closing::windows;
use crate::pane::Pane;
use crate::workspace::Workspace;

/// How the agents are, a tab each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Agents {
    pub working: usize,
    /// They want the person.
    pub waiting: usize,
}

/// The tabs that want the person, the first to go to first, and the agents. A
/// muted tab isn't told of.
pub fn wanted(cx: &App) -> (Vec<Wanted>, Agents) {
    let windows = windows(cx);
    let (mut all, mut agents) = (Vec::new(), Agents::default());
    for (at, window) in windows.iter().enumerate() {
        let Ok(it) = window.read(cx) else { continue };
        for tab in it.tabs.iter() {
            let mut panes = tab.panes.leaves().into_iter().filter_map(|id| it.panes.get(&id));
            let agent = panes.find_map(Pane::agent);
            let mark = tab.activity.mark();
            if agent.is_some() {
                agents.working += usize::from(tab.activity.is_working());
                agents.waiting += usize::from(mark == Mark::Waiting);
            }
            if mark == Mark::None || tab.muted {
                continue;
            }
            all.push(Wanted {
                tab: tab.id,
                title: tab.title().to_owned(),
                mark,
                note: tab.activity.note().map(str::to_owned),
                since: tab.activity.waiting_since(),
                agent: agent.map(|it| it.name()),
                window: (windows.len() > 1).then_some(at + 1),
            });
        }
    }
    wanted_first(&mut all);
    (all, agents)
}

/// To a tab in whichever window it is, with the app in front.
pub fn go_to_tab(tab: TabId, cx: &mut App) {
    cx.activate(true);
    let has = |it: &WindowHandle<Workspace>| it.read(cx).is_ok_and(|it| it.tabs.get(tab).is_some());
    let Some(window) = windows(cx).into_iter().find(has) else { return };
    let _ = window.update(cx, |workspace, window, cx| {
        window.activate_window();
        workspace.go_to(tab, window, cx);
    });
}
