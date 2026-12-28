//! What the browser's new-page view lists: a tab's servers, from the
//! computer's readings, read only while that view shows.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use gpui::{App, Entity};
use overterm_activity::context;
use overterm_activity::sampler::Want;
use overterm_activity::snapshot::{Demand, Level};
use overterm_activity::tab::TabRuns;
use overterm_browser::servers::{Listener, is_agent_listener, name};
use overterm_browser_column::{Server, Servers};
use overterm_info::Readings;
use overterm_layout::TabId;

/// How often a tab's listeners are read while its new page shows.
const EVERY: Duration = Duration::from_secs(2);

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
