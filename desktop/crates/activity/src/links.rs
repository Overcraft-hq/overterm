//! From another view to what it is about on the page: a tab, a process, a port.
//! The page is on screen then, and what was asked for is chosen there. One that
//! was seen elsewhere a moment ago may be in no whole reading yet: it is waited
//! for, unless the person does something else first.

use gpui::{App, Context, Window};
use overterm_activity::context::TabId;
use overterm_activity::list::{Fold, Scope};
use overterm_activity::page::Section;
use overterm_activity::ports::{PortFold, PortKind, PortRow};
use overterm_activity::process::Id;
use overterm_activity::sockets::Protocol;
use overterm_window::Workspace;

use crate::making::At;
use crate::page::ActivityPage;
use crate::panel::ACTIVITY;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Link {
    /// What runs in it.
    Tab(TabId),
    /// What its agents and its closed panes left.
    LeftBehind(TabId),
    /// With the tab that it was seen in.
    Process(Id, Option<TabId>),
    Port {
        port: u16,
        protocol: Protocol,
        tab: Option<TabId>,
    },
    /// The same, and then it is asked whether to free it.
    Free {
        port: u16,
        protocol: Protocol,
        tab: Option<TabId>,
    },
}

/// Shows it on this window's page, once the window is done with what it is at.
pub fn show(link: Link, window: &mut Window, cx: &mut App) {
    on_page(window, cx, move |page, cx| page.follow(link, cx));
}

/// Opens the page, if it isn't there, and does this on it.
pub(crate) fn on_page(
    window: &mut Window,
    cx: &mut App,
    does: impl FnOnce(&mut ActivityPage, &mut Context<ActivityPage>) + 'static,
) {
    with_page(window, cx, |page, _, cx| does(page, cx));
}

/// The same, for what asks something over the window.
pub(crate) fn with_page(
    window: &mut Window,
    cx: &mut App,
    does: impl FnOnce(&mut ActivityPage, &mut Window, &mut Context<ActivityPage>) + 'static,
) {
    window.defer(cx, move |window, cx| {
        let Some(workspace) = window.root::<Workspace>().flatten() else { return };
        let view = workspace.update(cx, |it, cx| it.show_page(ACTIVITY.id, window, cx));
        if let Some(page) = view.and_then(|it| it.downcast::<ActivityPage>().ok()) {
            page.update(cx, |page, cx| does(page, window, cx));
        }
    });
}

/// The same on this window's page as it is, on screen or not: what it asks is
/// asked over the window.
pub(crate) fn on_own_page(
    window: &mut Window,
    cx: &mut App,
    does: impl FnOnce(&mut ActivityPage, &mut Window, &mut Context<ActivityPage>) + 'static,
) {
    window.defer(cx, move |window, cx| {
        let Some(workspace) = window.root::<Workspace>().flatten() else { return };
        let view = workspace.read(cx).view_of(ACTIVITY.id);
        let Some(page) = view.and_then(|it| it.downcast::<ActivityPage>().ok()) else { return };
        page.update(cx, |page, cx| does(page, window, cx));
    });
}

/// A port that the person is led to.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Wanted {
    port: u16,
    protocol: Protocol,
    tab: Option<TabId>,
    /// It is to be freed then.
    frees: bool,
    /// The reading at hand when it was asked for. One after it that hasn't the
    /// port says that nothing listens there.
    pub after: u64,
}

impl ActivityPage {
    pub fn follow(&mut self, link: Link, cx: &mut Context<Self>) {
        let sampler = self.reads.readings.read(cx).sampler().clone();
        let after = sampler.latest().map_or(0, |it| it.number);
        // It is to be seen now, whatever is paused.
        if self.is_paused {
            self.pause(cx);
        }
        let of_tab = |tab: Option<TabId>| tab.map_or(Scope::Computer, Scope::Tab);
        let (section, scope) = match link {
            Link::Tab(tab) => (Section::Processes, Scope::Tab(tab)),
            Link::LeftBehind(tab) => (Section::LeftBehind, Scope::Tab(tab)),
            Link::Process(_, tab) => (Section::Processes, of_tab(tab)),
            // Beside the others of its checkout.
            Link::Port { tab, .. } | Link::Free { tab, .. } => {
                let context = sampler.context();
                let checkout = tab.and_then(|it| context.tab(it)?.checkout.clone());
                (Section::Listening, checkout.map_or_else(|| of_tab(tab), Scope::Checkout))
            }
        };
        self.go(section, cx);
        self.set_filter("", cx);
        self.set_scope(scope, cx);
        match link {
            Link::Tab(_) | Link::LeftBehind(_) => return,
            Link::Process(id, _) => self.reveal_after(id, after, cx),
            Link::Port { port, protocol, tab } | Link::Free { port, protocol, tab } => {
                let frees = matches!(link, Link::Free { .. });
                self.wanted = Some(Wanted { port, protocol, tab, frees, after });
                self.ask(cx);
            }
        }
        self.follows = true;
    }

    /// The port that was asked for is chosen, if it is there by now, and asked
    /// about where it is to be freed.
    pub(crate) fn lead_to_port(&mut self, cx: &mut Context<Self>) {
        let Some(wanted) = self.wanted.take() else { return };
        let Some(made) = self.made().cloned() else {
            self.wanted = Some(wanted);
            return;
        };
        let is_it = |row: &&PortRow| {
            row.kind == PortKind::Listener
                && row.port == wanted.port
                && row.protocol == Some(wanted.protocol)
        };
        let rows = || made.page.ports.iter().filter(is_it);
        if let Some(row) = rows().find(|it| it.tab == wanted.tab).or_else(|| rows().next()) {
            if wanted.frees {
                let (page, row, own) = (cx.weak_entity(), row.clone(), self.own);
                cx.defer(move |cx| {
                    let _ = own.update(cx, |_, window, cx| {
                        let _ = page.update(cx, |it, cx| it.free(row, window, cx));
                    });
                });
            }
            let name = At::Port(row.id.as_str().into());
            let at = made.places.get(&name).copied();
            let listing = &mut self.part_mut().listing;
            listing.chosen.one(name);
            if let Some(at) = at {
                listing.show(at);
            }
            return;
        }
        let folds = [PortFold::Apps, PortFold::Others].map(Fold::Ports);
        let is_folded = folds.iter().any(|it| self.folds.get(it) != Some(&false));
        if is_folded && made.page.listeners.iter().any(|it| is_it(&it)) {
            self.folds.extend(folds.map(|it| (it, false)));
        } else if self.part().scope != Scope::Computer {
            self.part_mut().scope = Scope::Computer;
        } else {
            if made.census.snapshot.number > wanted.after {
                self.said = Some(format!("Nothing listens on :{} now.", wanted.port));
            } else {
                self.wanted = Some(wanted);
            }
            return;
        }
        self.wanted = Some(wanted);
        self.again();
    }
}
