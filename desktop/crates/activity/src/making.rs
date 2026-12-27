//! A reading made into the rows of the lists. A thousand processes take a few
//! milliseconds, and letting go of them some more: both are done away from the
//! interface.

use std::collections::HashMap;
use std::sync::Arc;

use jiff::tz::TimeZone;
use overterm_activity::context::Context;
use overterm_activity::list::{Fold, Item, Name};
use overterm_activity::page::{Beside, Census, Page, Section, View};
use overterm_activity::ports::PortFold;
use overterm_activity::snapshot::Snapshot;
use overterm_activity::subject::Known;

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
}

pub(crate) struct Job {
    pub snapshot: Arc<Snapshot>,
    pub context: Arc<Context>,
    pub before: Option<Arc<Census>>,
    pub view: View,
    pub section: Section,
    pub beside: Arc<Beside>,
}

impl Job {
    pub fn make(self) -> Made {
        let Self { snapshot, context, before, view, section, beside } = self;
        // The person sorted, folded or filtered: the rows are the same.
        let is_same =
            |it: &Arc<Census>| Arc::ptr_eq(&it.snapshot, &snapshot) && it.context == context;
        let census = match before {
            Some(it) if is_same(&it) => it,
            before => {
                let zone = TimeZone::system();
                let known = Arc::new(Known {
                    stopped: context.stopped.clone(),
                    backgrounded: context.background.clone(),
                    ..Known::default()
                });
                Arc::new(Census::new(snapshot, context, known, zone, before.as_deref()))
            }
        };
        let page = Page::new(&census, &view, &beside);
        let places = Arc::new(places(&page, section));
        Made { census, page: Arc::new(page), section, places }
    }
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
