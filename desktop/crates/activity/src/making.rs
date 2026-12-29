//! A reading made into the rows of the lists. A thousand processes take a few
//! milliseconds, and letting go of them some more: both are done away from the
//! interface.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use jiff::tz::TimeZone;
use overterm_activity::beside::Sources;
use overterm_activity::context::Context;
use overterm_activity::ended::Ended;
use overterm_activity::list::{Fold, Item, Name, respell};
use overterm_activity::page::{Beside, Census, Page, Section, View};
use overterm_activity::ports::{Container, Others, PortFold, expected};
use overterm_activity::snapshot::Snapshot;
use overterm_activity::subject::Known;

use crate::closer::{Closer, Named, of_the_computer};
use crate::holding::{Commands, Sent};

/// What a row is told by.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum At {
    Item(Name),
    Port(Arc<str>),
}

impl At {
    pub fn fold(fold: Fold) -> Self {
        Self::Item(Name::Fold(fold))
    }

    pub fn of_ports(fold: PortFold) -> Self {
        Self::fold(Fold::Ports(fold))
    }
}

/// What is made of a reading and of how the person looks at it.
#[derive(Clone)]
pub(crate) struct Made {
    pub census: Arc<Census>,
    pub page: Arc<Page>,
    /// Which list `places` is of, and where each of its rows is.
    pub section: Section,
    pub places: Arc<HashMap<At, usize>>,
    /// What is known of others' listeners.
    pub others: Others,
}

/// All that a reading brings.
pub(crate) struct Fresh {
    pub made: Made,
    /// The chosen row, as it was when the work began.
    pub closer: Option<Closer>,
    pub computer: Vec<Named>,
}

#[derive(Clone)]
pub(crate) struct Job {
    pub snapshot: Arc<Snapshot>,
    pub context: Arc<Context>,
    /// Who stopped what, and what runs in the background.
    pub known: Known,
    pub before: Option<Arc<Census>>,
    /// What had ended when the page was looked at last, for a first census.
    pub ended: Arc<[Ended]>,
    /// What tells how one ended.
    pub endings: (Commands, Sent),
    pub view: View,
    pub section: Section,
    pub sources: Arc<Sources>,
    /// The person wants to see what others listen on.
    pub others: bool,
    /// What runs on this computer's own engine.
    pub containers: Vec<Container>,
    pub chosen: Option<At>,
}

impl Job {
    pub fn make(self) -> Fresh {
        let Self { snapshot, context, known, before, ended, endings, .. } = self;
        let Self { view, section, sources, others, mut containers, chosen, .. } = self;
        // The person sorted, folded or filtered: the rows are the same.
        let is_same = |it: &Arc<Census>| {
            Arc::ptr_eq(&it.snapshot, &snapshot)
                && it.context == context
                && it.known.stopped == known.stopped
                && it.known.suspended == known.suspended
                && it.known.backgrounded == known.backgrounded
        };
        let census = match before {
            Some(it) if is_same(&it) => it,
            before => {
                let zone = TimeZone::system();
                let known = Arc::new(known);
                let mut census = Census::new(snapshot, context, known, zone, before.as_deref());
                if before.is_none() {
                    census.ended = still_listed(&ended, &census);
                }
                let (finished, sent) = endings;
                census.settle(|tag| finished.get(tag).cloned(), &sent);
                Arc::new(census)
            }
        };
        let snapshot = &census.snapshot;
        let real = |folder: &str| {
            let real = std::fs::canonicalize(folder).ok();
            real.map_or_else(|| folder.to_owned(), |it| it.to_string_lossy().into_owned())
        };
        respell(&mut containers, &census.context.checkouts, real);
        let beside = Beside {
            containers,
            launchd: sources.launchd(),
            others: sources.others(others, &expected(snapshot, None)),
        };
        let computer = of_the_computer(snapshot);
        let page = Page::new(&census, &view, &beside);
        let closer = chosen.and_then(|it| Closer::of(&it, &census, &page));
        let places = Arc::new(places(&page, section));
        let others = beside.others;
        let made = Made { census, page: Arc::new(page), section, places, others };
        Fresh { made, closer, computer }
    }
}

fn still_listed(ended: &[Ended], census: &Census) -> Vec<Ended> {
    let now = census.snapshot.now.wall;
    let is_listed = |it: &&Ended| {
        let age = Duration::try_from(now.duration_since(it.at));
        age.is_ok_and(|it| it < Ended::KEPT_FOR)
    };
    ended.iter().filter(is_listed).cloned().collect()
}

pub(crate) fn items(page: &Page, section: Section) -> &[Item] {
    match section {
        Section::Processes => &page.items,
        Section::LeftBehind => &page.left_behind,
        Section::Listening => &[],
    }
}

fn places(page: &Page, section: Section) -> HashMap<At, usize> {
    let items = items(page, section).iter().map(|it| At::Item(it.name()));
    let ports = page.ports.iter().map(|it| At::Port(it.id.as_str().into()));
    let folds = page.port_folds.iter().map(|it| At::of_ports(it.0));
    match section {
        Section::Listening => ports.chain(folds).enumerate().map(|(at, it)| (it, at)).collect(),
        _ => items.enumerate().map(|(at, it)| (it, at)).collect(),
    }
}
