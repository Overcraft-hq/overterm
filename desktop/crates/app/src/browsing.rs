//! What the browser's new-page view lists: a tab's servers, from the
//! computer's readings, read only while that view shows; and where a port's
//! address opens.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{App, Entity, Window};
use overterm_activity::context;
use overterm_activity::sampler::Want;
use overterm_activity::snapshot::{Demand, Level};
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
