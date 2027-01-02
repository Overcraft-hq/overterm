//! What the browser's new-page view lists: a tab's servers, from the
//! computer's readings, read only while that view shows; and where a port's
//! address opens.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;
use std::time::Duration;

use gpui::{App, Entity, Window};
use overterm_activity::context;
use overterm_activity::sampler::{Sampler, Want};
use overterm_activity::snapshot::{Demand, Level};
use overterm_activity::sockets::Protocol;
use overterm_activity::tab::TabRuns;
use overterm_browser::links::opens_inside;
use overterm_browser::servers::{Listener, is_agent_listener, name};
use overterm_browser::url::Url;
use overterm_browser_column::{Server, Servers, can_lay_pages};
use overterm_info::Readings;
use overterm_layout::TabId;
use overterm_window::{Workspace, go_to_tab, windows};

use crate::settings::Settings;

/// How often a tab's listeners are read while its new page shows.
const EVERY: Duration = Duration::from_secs(2);

/// Opens an address by the settings of links: in the browser beside `tab`, else in the
/// person's own.
pub fn open(url: String, tab: Option<context::TabId>, settings: &Entity<Settings>, cx: &mut App) {
    let policy = settings.read(cx).links();
    let is_inside = Url::parse(&url).is_some_and(|it| opens_inside(&it, policy));
    if !is_inside || !can_lay_pages() {
        return cx.open_url(&url);
    }
    beside(tab, cx, |window, cx| overterm_browser_column::open(url, window, cx));
}

/// In the window that has `tab`, with that tab in front, else in the one that is.
pub fn beside(
    tab: Option<context::TabId>,
    cx: &mut App,
    does: impl FnOnce(&mut Window, &mut App) + 'static,
) {
    // That window may be at work now, and isn't read then.
    cx.defer(move |cx| {
        let found = tab.and_then(|tab| {
            windows(cx).into_iter().find_map(|window| {
                let tabs = window.read(cx).ok()?.tabs();
                Some((window, tabs.iter().map(|it| it.id).find(|it| it.number() == tab.0)?))
            })
        });
        let window = match found {
            Some((window, tab)) => {
                go_to_tab(tab, cx);
                Some(window)
            }
            None => cx.active_window().and_then(|it| it.downcast::<Workspace>()),
        };
        let window = window.or_else(|| windows(cx).into_iter().next());
        if let Some(window) = window {
            let _ = window.update(cx, |_, window, cx| does(window, cx));
        }
    });
}

/// A tab's servers: its listeners a browser reaches, but the agents' own.
pub fn servers(readings: Entity<Readings>) -> Servers {
    let held: Rc<RefCell<Option<(TabId, Want)>>> = Rc::default();
    Rc::new(move |tab: Option<TabId>, cx: &mut App| {
        let Some(tab) = tab else {
            // Nothing shows them: nothing is read for them.
            held.borrow_mut().take();
            return Vec::new();
        };
        let id = context::TabId(tab.number());
        let sampler = readings.read(cx).sampler().clone();
        if held.borrow().as_ref().map(|it| it.0) != Some(tab) {
            let demand = Demand::of(&[Level::Panes(Some([id].into()))]);
            held.borrow_mut().replace((tab, sampler.want(demand, EVERY)));
        }
        let Some(snapshot) = sampler.latest() else { return Vec::new() };
        let runs = TabRuns::of(id, &snapshot).unwrap_or_default();
        runs.ports
            .iter()
            .filter(|it| !is_agent_listener(&it.process))
            .filter_map(|it| {
                let url = it.url()?;
                let endpoint = it.endpoint();
                let listener = Listener {
                    process: &it.process,
                    endpoint: &endpoint,
                    port: it.port,
                    container: None,
                    is_forward: false,
                };
                let named = name(listener);
                Some(Server { name: named.name, place: named.place, port: it.port, url })
            })
            .collect()
    })
}

/// How old a reading may be for the API client's question.
const FRESH: Duration = Duration::from_secs(5);

/// The ports a checkout's tabs listen on, for the API client to ask for an
/// OpenAPI document (`api.discoverServers`): from Activity's census — a
/// reading of those tabs no older than [`FRESH`], else one made then —, never
/// a reading of its own, and asked off the interface's thread. The agents'
/// own listeners are left out, as the browser's servers leave them.
pub fn checkout_ports(sampler: Sampler) -> overterm_api_page::Ports {
    Arc::new(move |top: &Path| {
        let context = sampler.context();
        let tabs: BTreeSet<context::TabId> = context
            .tabs
            .iter()
            .filter(|it| it.checkout.as_deref().is_some_and(|it| Path::new(it) == top))
            .map(|it| it.id)
            .collect();
        if tabs.is_empty() {
            return Vec::new();
        }
        let demand = Demand::of(&[Level::Panes(Some(tabs.clone()))]);
        let Some(snapshot) = sampler.look_up(&demand, FRESH, |_| true) else { return Vec::new() };
        let mut ports: Vec<u16> = tabs
            .iter()
            .filter_map(|tab| TabRuns::of(*tab, &snapshot))
            .flat_map(|runs| runs.ports)
            .filter(|it| it.protocol == Protocol::Tcp && !is_agent_listener(&it.process))
            .map(|it| it.port)
            .collect();
        ports.sort_unstable();
        ports.dedup();
        ports
    })
}

#[cfg(test)]
mod tests {
    use overterm_activity::context::{Context, Pane, Tab, Title};
    use overterm_activity::made::{Bullets, Computer, Program};
    use overterm_activity::process::Os;

    use super::*;

    /// Two checkouts' tabs on a made-up computer: each is told only its own
    /// tabs' listeners, the agents' left out.
    #[test]
    fn a_checkouts_ports_are_its_tabs_listeners() {
        let computer = Computer::new(Os::Mac);
        computer.add(Program::new(1, 0, "init").root());
        computer.add(Program::new(1_000, 1, "Overterm"));
        let shop = computer.add(Program::new(1_100, 1_000, "zsh").on(3));
        let server = Program::new(1_101, 1_100, "node").on(3).listens("127.0.0.1", 5_173);
        computer.add(server);
        let agent = Program::new(1_102, 1_100, "claude").on(3).listens("127.0.0.1", 45_000);
        computer.add(agent);
        let blog = computer.add(Program::new(1_200, 1_000, "zsh").on(4));
        computer.add(Program::new(1_201, 1_200, "ruby").on(4).listens("0.0.0.0", 4_000));
        let mut context = Context::new(1_000);
        for (id, folder) in [(7, "/work/shop"), (8, "/work/blog")] {
            let mut tab = Tab::new(context::TabId(id), Title::masked("t", &Bullets));
            tab.checkout = Some(folder.into());
            context.tabs.push(tab);
        }
        let pane = |tag: &str, tab: u64, root| Pane {
            tag: tag.into(),
            tab: context::TabId(tab),
            root: Some(root),
            terminal: None,
        };
        context.panes = vec![pane("a", 7, shop), pane("b", 8, blog)];
        let sampler = Sampler::made(&computer, || {});
        sampler.set_context(context);
        let ports = checkout_ports(sampler);
        assert_eq!(ports(Path::new("/work/shop")), [5_173]);
        assert_eq!(ports(Path::new("/work/blog")), [4_000]);
        assert_eq!(ports(Path::new("/work/none")), Vec::<u16>::new());
    }
}
