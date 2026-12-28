//! The containers outside the checkout that went wrong while the panel
//! watched: one seen up that then exited non-zero (or died), kept for
//! [`KEEP`] after it was seen down, and one unhealthy, kept while it is —
//! until dismissed. The panel's "elsewhere" lists only what runs, so a stray
//! container's crash would leave no trace: the attention mark goes only to
//! the tab of the checkout a project's folder is in. Not a test run's: their
//! containers end 137 and 143 by design. Not one someone asked to stop
//! ([`StopsAsked`]): `docker stop`, the page's stop, compose down and a kill
//! end 143 or 137 too. One never seen up (a crash from before Overterm
//! looked) is none of these. Pure.

use std::collections::{BTreeMap, BTreeSet};
use std::time::{Duration, SystemTime};

use crate::attention;
use crate::models::{ContainerSummary, Event};
use crate::testcontainers;

/// How long one that stopped stays listed.
pub const KEEP: Duration = Duration::from_secs(300);

/// How long after a `kill` or `stop` its `die` is the one asked for: `docker
/// stop` waits ten seconds before it kills.
pub const ASKED: Duration = Duration::from_secs(30);

/// Whether `then` is less than `span` before `now` (or after it).
fn within(now: SystemTime, then: SystemTime, span: Duration) -> bool {
    now.duration_since(then).map_or(true, |it| it < span)
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Failures {
    /// Containers seen up at the last read: one of these found down and in
    /// trouble went wrong while watched.
    seen_up: BTreeSet<String>,
    /// Each one listed, and since when.
    since: BTreeMap<String, SystemTime>,
    /// Dismissed by its ×: not listed again until it is up and well.
    dismissed: BTreeSet<String>,
}

impl Failures {
    /// The engine's list read again, at `now`; `asked`, the stops asked for
    /// lately, from the engine's events.
    pub fn note(&mut self, containers: &[ContainerSummary], now: SystemTime, asked: &StopsAsked) {
        let mut seen = BTreeSet::new();
        let mut kept = BTreeMap::new();
        let mut still = BTreeSet::new();
        for container in containers.iter().filter(|it| !testcontainers::is_member(it)) {
            let id = &container.id;
            let is_up = container.container_state().is_up();
            let unhealthy = is_up && container.health_status().as_deref() == Some("unhealthy");
            if is_up {
                seen.insert(id.clone());
            }
            // Up and well: nothing to show, a dismissal forgotten.
            if is_up && !unhealthy {
                continue;
            }
            if self.dismissed.contains(id) {
                still.insert(id.clone());
                continue;
            }
            if unhealthy {
                kept.insert(id.clone(), self.since.get(id).copied().unwrap_or(now));
            } else if let Some(at) = self.since.get(id) {
                if within(now, *at, KEEP) {
                    kept.insert(id.clone(), *at);
                }
            } else if self.seen_up.contains(id)
                && !asked.asked(id, now)
                && attention::trouble(container, None).is_some()
            {
                kept.insert(id.clone(), now);
            }
        }
        self.seen_up = seen;
        self.since = kept;
        self.dismissed = still;
    }

    /// Its ×: gone from the list, until it is up and well again.
    pub fn dismiss(&mut self, id: &str) {
        self.since.remove(id);
        self.dismissed.insert(id.to_owned());
    }

    pub fn shows(&self, id: &str) -> bool {
        self.since.contains_key(id)
    }

    /// The ids listed, in order.
    pub fn listed(&self) -> impl Iterator<Item = &str> {
        self.since.keys().map(String::as_str)
    }

    /// When the oldest of those that stopped goes: when to read again.
    pub fn next_due(&self) -> Option<SystemTime> {
        self.since.values().min().map(|it| *it + KEEP)
    }
}

/// The containers someone asked to stop: a `kill` or `stop` event, and a
/// `die` within [`ASKED`] of it is the one asked for. Pure.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct StopsAsked {
    at: BTreeMap<String, SystemTime>,
}

impl StopsAsked {
    /// One of the engine's events, at `now`.
    pub fn note(&mut self, event: &Event, now: SystemTime) {
        self.at.retain(|_, then| within(now, *then, ASKED));
        if event.kind != "container" || !matches!(event.verb().as_str(), "kill" | "stop") {
            return;
        }
        self.at.insert(event.actor.id.clone(), now);
    }

    /// Whether `id`'s stop was asked for within the while before `now`.
    pub fn asked(&self, id: &str, now: SystemTime) -> bool {
        self.at.get(id).is_some_and(|then| within(now, *then, ASKED))
    }
}

/// What the section of containers outside the checkout is called: what runs
/// there, with what went wrong among it, or — the settings listing nothing
/// else — only what went wrong.
pub fn title(show_all: bool, failing: bool) -> &'static str {
    match (show_all, failing) {
        (false, _) => "Failed elsewhere",
        (true, true) => "Elsewhere",
        (true, false) => "Running elsewhere",
    }
}

/// The containers the panel lists outside the checkout: what runs when
/// `show_all` lists it, and what went wrong whether or not. Not a test
/// run's: a dozen of them would bury the rest.
pub fn elsewhere<'a>(
    containers: &'a [ContainerSummary],
    mine: &BTreeSet<&str>,
    failures: &Failures,
    show_all: bool,
) -> Vec<&'a ContainerSummary> {
    containers
        .iter()
        .filter(|it| !mine.contains(it.id.as_str()) && !testcontainers::is_member(it))
        .filter(|it| failures.shows(&it.id) || (show_all && it.container_state().is_up()))
        .collect()
}
