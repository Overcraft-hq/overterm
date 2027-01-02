//! The app's one pull request list a repository (`overterm_github::lists`): Overgit's
//! section, the CI mark on a tab and the agents' git tools ask the same, so gh is asked
//! once a minute for a repository, whoever wants it. And what an Inbox card of a branch whose
//! CI went red does: its log shown, an agent asked to fix it.

use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

use gpui::{App, EntityId, Global, WindowHandle};
use overterm_github::lists::PullLists;
use overterm_layout::TabId;
use overterm_overgit::Overgit;
use overterm_pullrequests::PullRequests;
use overterm_window::{Workspace, windows};

static LISTS: LazyLock<PullLists> = LazyLock::new(PullLists::default);

/// The lists: every clone is the same.
pub fn lists() -> PullLists {
    LISTS.clone()
}

/// Each window's Overgit and pull request pane, by its workspace: an Inbox card is of any
/// window's tab, and its Show Log and Ask Agent to Fix It are that window's.
#[derive(Default)]
struct Mending(HashMap<EntityId, (Overgit, PullRequests)>);

impl Global for Mending {}

/// A window's, kept while it is open.
pub fn keep(workspace: EntityId, overgit: Overgit, pulls: PullRequests, cx: &mut App) {
    let open: HashSet<EntityId> = windows(cx)
        .into_iter()
        .filter_map(|it| it.entity(cx).ok().map(|it| it.entity_id()))
        .collect();
    let kept = cx.default_global::<Mending>();
    kept.0.retain(|it, _| open.contains(it));
    kept.0.insert(workspace, (overgit, pulls));
}

/// A window's Overgit, by its workspace.
#[cfg(test)]
pub fn overgit_of(workspace: EntityId, cx: &App) -> Option<Overgit> {
    Some(cx.try_global::<Mending>()?.0.get(&workspace)?.0.clone())
}

/// The window `tab` is in, and its Overgit and pane.
fn of_tab(tab: TabId, cx: &App) -> Option<(WindowHandle<Workspace>, Overgit, PullRequests)> {
    let kept = cx.try_global::<Mending>()?;
    windows(cx).into_iter().find_map(|handle| {
        let workspace = handle.entity(cx).ok()?;
        workspace.read(cx).tabs().get(tab)?;
        let (overgit, pulls) = kept.0.get(&workspace.entity_id())?.clone();
        Some((handle, overgit, pulls))
    })
}

/// An Inbox card's Show Log: the tab in front, its pull request in the pane with the failed
/// checks' logs open. After the press that asked, which is still being handled.
pub fn show_log(tab: TabId, cx: &mut App) {
    cx.defer(move |cx| {
        let Some((handle, overgit, pulls)) = of_tab(tab, cx) else { return };
        let Some(failure) = overgit.ci_failure(tab, cx) else { return };
        let Some(top) = overgit.checkout_of(tab, cx) else { return };
        overterm_window::go_to_tab(tab, cx);
        let _ = handle.update(cx, |_, window, cx| {
            pulls.show_logs(top, failure.number, &failure.failing, window, cx);
        });
    });
}

/// An Inbox card's Ask Agent to Fix It: Ask an Agent's sheet, over the tab's window.
pub fn fix(tab: TabId, cx: &mut App) {
    cx.defer(move |cx| {
        let Some((handle, overgit, _)) = of_tab(tab, cx) else { return };
        let _ = handle.update(cx, |_, window, cx| overgit.ask_to_fix(tab, window, cx));
    });
}
