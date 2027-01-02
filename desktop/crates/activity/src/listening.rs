//! What listens, for a list of everything: read once, when somebody asks.

use std::time::Duration;

use gpui::{App, Task};
use overterm_activity::page::{Section, View};
use overterm_activity::snapshot::Demand;
use overterm_activity::sockets::Protocol;
use overterm_activity::switcher::{Entry, Target};
use overterm_window::{Row, RowKind};

use crate::links::{Link, show};
use crate::making::Job;
use crate::reads::Reads;

/// A reading that is no older will do.
const FRESH: Duration = Duration::from_secs(2);

/// Each leads to its row on the page. What others listen on is there where the system
/// says it: no other program is asked for this.
pub(crate) fn ports(reads: &Reads, others: bool, cx: &mut App) -> Task<Vec<Row>> {
    let sampler = reads.readings.read(cx).sampler().clone();
    let (known, sources) = (reads.known(cx), reads.sources.clone());
    let containers = reads.hands.containers(cx);
    let read = cx.background_executor().spawn(async move {
        let Some(snapshot) = sampler.look_up(&Demand::everything(), FRESH, |_| true) else {
            return Vec::new();
        };
        let job = Job {
            snapshot,
            context: sampler.context(),
            known,
            before: None,
            ended: Default::default(),
            endings: Default::default(),
            view: View::default(),
            section: Section::Listening,
            sources,
            others,
            containers,
            chosen: None,
        };
        Entry::all(&job.make().made.page)
    });
    // A row holds what only the interface's thread may have.
    cx.spawn(async move |_| read.await.into_iter().filter_map(row).collect())
}

fn row(entry: Entry) -> Option<Row> {
    let Target::Port(port) = entry.target else { return None };
    let (number, protocol, tab) = (port.port, port.protocol.unwrap_or(Protocol::Tcp), entry.tab);
    let shows = move |window: &mut gpui::Window, cx: &mut App| {
        show(Link::Port { port: number, protocol, tab }, window, cx);
    };
    // Two programs can listen on one port, each at an address of its own.
    let id = format!("port:{}", port.id);
    Some(Row::new(RowKind::Port, id, entry.title, shows).detail(entry.subtitle))
}
