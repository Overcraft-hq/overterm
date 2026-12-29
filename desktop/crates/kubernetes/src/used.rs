//! What the pods or the nodes of the list use, in columns beside the server's.
//!
//! - **From metrics-server**, as the Metrics tab reads it: CPU and memory, a node's with the
//!   part of what its pods may take.
//! - **The parts of what is asked for** are among the wide columns, and only where the person
//!   said that the context has a Prometheus: a row has no containers, so what they ask for is
//!   kube-state-metrics' word, read a namespace at a time.
//! - **What is in a claim's volume** is the kubelet's word, by Prometheus too.
//! - **A node's last quarter of an hour** is a strip of cells beside its number, of what was
//!   sampled while the list showed. Nothing is asked for it.
//! - **Read only while a column of it shows**, or the list is sorted by one.
//! - **What isn't known is a dash that says why**, never a 0; and it is sorted last.

use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use gpui::Context as Cx;
use overterm_kube::settings::{Metrics, Use};
use overterm_kube_charts::overview::node_sampled;
use overterm_kube_charts::strip::Strip;
use overterm_kube_charts::volume::{Volume, volumes};
use overterm_kube_metrics::asked::Shown as Sampled;
use overterm_kube_metrics::cell::{Cell, Measure};
use overterm_kube_metrics::polls::Sample;
use overterm_kube_prometheus::answer::{SERIES, Series};
use overterm_kube_prometheus::query::{Resource, Share};
use overterm_kube_prometheus::reads::{Reading, Shown as Read, What, When};
use overterm_kube_prometheus::shares::{self, Asks};
use overterm_kube_prometheus::span::Range;
use overterm_kube_rows::row::{Id, RowId};
use overterm_kube_rows::scope::Scope;
use overterm_kube_rows::shown::{Beside, ColumnId, Shown, Used};

use crate::numbers::{Numbers, Stands, Wanted};
use crate::page::{Page, Shows};

/// Of so many namespaces the parts are read, each by itself.
const NAMESPACES: usize = 10;

const NO_STATES: &str = "kube-state-metrics isn't scraped: there are no requests or limits to \
    share against.";

/// What is said of one row in one column.
#[derive(Clone, Debug, PartialEq)]
pub struct Said {
    pub words: String,
    /// Why there is no number.
    pub why: Option<String>,
    /// What it is sorted by.
    pub of: Option<f64>,
}

/// What the pods of each namespace ask for, as it was read last.
#[derive(Default)]
pub struct Shares(HashMap<String, (Arc<Vec<Series>>, Option<ByPod>)>);

type ByPod = HashMap<String, Asks>;

/// What is in the volumes of the claims, by namespace and name, as it was read last.
#[derive(Default)]
pub struct Volumes(Option<Arc<Vec<Series>>>, BTreeMap<(String, String), Volume>);

impl Said {
    fn waits() -> Self {
        Self { words: "…".into(), why: None, of: None }
    }

    fn not(why: impl Into<String>) -> Self {
        Self { words: "—".into(), why: Some(why.into()), of: None }
    }
}

impl From<Cell> for Said {
    fn from(cell: Cell) -> Self {
        let words = cell.to_string();
        let (why, of) = match cell {
            Cell::Number { of, .. } => (None, Some(of)),
            Cell::None(why) => (Some(why), None),
            Cell::Waiting => (None, None),
        };
        Self { words, why, of }
    }
}

/// What a column is a part of.
fn part_of(used: Used) -> Option<(Share, Resource)> {
    match used {
        Used::Cpu | Used::Memory | Used::Volume => None,
        Used::CpuOfRequests => Some((Share::Requests, Resource::Cpu)),
        Used::CpuOfLimits => Some((Share::Limits, Resource::Cpu)),
        Used::MemoryOfRequests => Some((Share::Requests, Resource::Memory)),
        Used::MemoryOfLimits => Some((Share::Limits, Resource::Memory)),
    }
}

fn measure(used: Used) -> Measure {
    match used {
        Used::Cpu | Used::CpuOfRequests | Used::CpuOfLimits => Measure::Cpu,
        _ => Measure::Memory,
    }
}

fn read_of(namespace: &str) -> Read {
    // There is only what stands now of it, whatever is asked for.
    Read { what: What::Shares(namespace.into()), when: When::Last(Range::Hour) }
}

fn volumes_of(scope: &Scope) -> Read {
    let names = scope.names().map(ToOwned::to_owned).collect();
    Read { what: What::Volumes(names), when: When::Last(Range::Hour) }
}

/// Why the parts can't be read of `scope`, where they can't.
fn too_many(scope: &Scope) -> Option<String> {
    let count = scope.names().len();
    (scope.is_all() || count > NAMESPACES).then(|| {
        format!(
            "Shares of request and limit are read a namespace at a time: pick one, or up to \
             {NAMESPACES} (n)."
        )
    })
}

impl Shares {
    /// Takes what is there now. An answer that was read before isn't read again.
    fn learn(&mut self, numbers: &Numbers, scope: &Scope) {
        let Some(reads) = numbers.reads().filter(|_| too_many(scope).is_none()) else {
            return self.0.clear();
        };
        let mut had = std::mem::take(&mut self.0);
        reads.read(|reads| {
            for name in scope.names() {
                let answer = reads.reading(&read_of(name)).and_then(|it| it.answers.get("shares"));
                let Some(answer) = answer else { continue };
                let kept = had.remove(name).filter(|(from, _)| Arc::ptr_eq(from, answer));
                let kept = kept.unwrap_or_else(|| (answer.clone(), shares::read(answer)));
                self.0.insert(name.to_owned(), kept);
            }
        });
    }

    fn said(&self, id: Id, used: Used, of: f64, sampled: usize, reading: Option<&Reading>) -> Said {
        let Some((share, resource)) = part_of(used) else { return Said::waits() };
        let namespace = id.namespace.unwrap_or_default();
        let problem = reading.and_then(|it| it.problem.as_ref());
        match self.0.get(namespace) {
            None => match problem {
                Some(why) => Said::not(format!("Shares couldn't be read: {why}")),
                None => Said::waits(),
            },
            Some((_, None)) => Said::not(format!(
                "{namespace} has more than {} pods: kube-state-metrics' answer for their shares \
                 is cut, so none is shown.",
                SERIES / 5
            )),
            Some((_, Some(pods))) => match pods.get(id.name) {
                None => Said::not(
                    "kube-state-metrics doesn't list this pod yet: its shares come with its next \
                     scrape.",
                ),
                Some(asks) => match asks.percent(share, resource, of, sampled) {
                    Ok(part) => Said { words: format!("{part:.0}%"), why: None, of: Some(part) },
                    Err(why) => Said::not(why),
                },
            },
        }
    }
}

impl Volumes {
    fn learn(&mut self, numbers: &Numbers, scope: &Scope) {
        let answer = numbers.reads().and_then(|reads| {
            reads.read(|reads| {
                let reading = reads.reading(&volumes_of(scope))?;
                let answer = reading.answers.get("volumes")?;
                let is_known = self.0.as_ref().is_some_and(|it| Arc::ptr_eq(it, answer));
                Some((answer.clone(), (!is_known).then(|| volumes(reading))))
            })
        });
        match answer {
            None => *self = Self::default(),
            Some((answer, Some(all))) => *self = Self(Some(answer), all),
            Some((_, None)) => {}
        }
    }

    fn said(&self, id: Id, reading: Option<&Reading>) -> Said {
        let key = (id.namespace.unwrap_or_default().to_owned(), id.name.to_owned());
        if let Some(volume) = self.1.get(&key) {
            // One that has no size is never full.
            let part = volume.size.filter(|size| *size > 0.0).map(|size| volume.used / size);
            return Said { words: volume.said(), why: None, of: Some(part.unwrap_or_default()) };
        }
        let refused = reading.and_then(|it| it.plan.refused.values().next());
        let problem = reading.and_then(|it| it.problem.as_ref());
        match (&self.0, refused, problem) {
            (_, Some(why), _) => Said::not(why.clone()),
            (_, _, Some(why)) => Said::not(format!("Volume usage couldn't be read: {why}")),
            (Some(all), ..) if all.len() >= SERIES => {
                Said::not("There are more volumes than are read at once: pick a namespace (n).")
            }
            (Some(_), ..) => Said::not(
                "Prometheus has no kubelet_volume_stats for this claim (it is unbound, or no \
                 running pod mounts it).",
            ),
            (None, ..) => Said::waits(),
        }
    }
}

impl Page {
    /// Which columns of what is used the list may have.
    pub fn beside(&self) -> Beside {
        let set = self.looks.as_ref().map(|it| &it.context.settings);
        let Some(set) = set.filter(|it| it.metrics != Some(Metrics::Nothing)) else {
            return Beside::default();
        };
        let has_prometheus = Use::of(set) != Use::Off;
        match &*self.kind {
            "pods" => Beside { uses: true, shares: has_prometheus, volumes: false },
            "nodes" => Beside { uses: true, ..Beside::default() },
            "persistentvolumeclaims" => Beside { volumes: has_prometheus, ..Beside::default() },
            _ => Beside::default(),
        }
    }

    /// Those that show, or that the list is sorted by.
    fn used_columns(&self) -> impl Iterator<Item = Used> {
        let beside = self.beside();
        let sorted = self.layout.sort().map(|it| it.column);
        Used::ALL.into_iter().filter(move |it| {
            let id = ColumnId::Used(*it);
            let is_offered = if it.is_share() {
                beside.shares && (self.layout.wide || sorted == Some(id))
            } else {
                beside.has(*it)
            };
            let is_hidden = self.layout.hidden.contains(&id.to_string());
            is_offered && (!is_hidden || sorted == Some(id))
        })
    }

    /// What is sampled for the list.
    fn list_sampled(&self) -> Option<Sampled> {
        if self.kind == "nodes" {
            return Some(Sampled::Nodes);
        }
        let scope = &self.looks.as_ref()?.scope;
        let namespaces = scope.names().map(ToOwned::to_owned).collect();
        Some(Sampled::Pods { namespaces, labels: self.selectors.label.clone() })
    }

    /// All that the list needs of the cluster's numbers now.
    fn wanted_by_list(&self) -> Wanted {
        let mut wanted = Wanted::default();
        if !self.is_shown || self.shows != Shows::List || self.offered().is_none() {
            return wanted;
        }
        let (mut is_used, mut is_shared, mut has_volumes) = (false, false, false);
        for used in self.used_columns() {
            is_used |= used != Used::Volume;
            is_shared |= used.is_share();
            has_volumes |= used == Used::Volume;
        }
        wanted.samples.extend(self.list_sampled().filter(|_| is_used));
        let scope = self.looks.as_ref().map(|it| &it.scope);
        if let Some(scope) = scope.filter(|it| is_shared && too_many(it).is_none()) {
            wanted.reads.extend(scope.names().map(read_of));
        }
        wanted.reads.extend(scope.filter(|_| has_volumes).map(volumes_of));
        wanted
    }

    /// Asks for what the detail wants, and the list beside it.
    pub fn show_numbers(&mut self, detail: Wanted, cx: &mut Cx<Self>) {
        let (own, list) = (cx.entity_id(), self.wanted_by_list());
        let Some(looks) = &self.looks else { return };
        looks.numbers.update(cx, |it, cx| {
            if !list.reads.is_empty() || !detail.reads.is_empty() {
                it.look_for(&looks.context.settings, &looks.client, cx);
            }
            let Wanted { mut samples, mut reads } = detail;
            samples.extend(list.samples);
            reads.extend(list.reads);
            it.show(own, Wanted { samples, reads });
        });
    }

    /// Something came of the numbers, or the list is another: its order goes by what is known
    /// now.
    pub fn use_numbers(&mut self, cx: &mut Cx<Self>) {
        if self.used_columns().next().is_none() {
            return;
        }
        if let Some(looks) = &self.looks {
            self.shares.learn(looks.numbers.read(cx), &looks.scope);
            self.volumes.learn(looks.numbers.read(cx), &looks.scope);
        }
        let sorted = self.layout.sort().map(|it| it.column);
        let numbers = match sorted {
            Some(ColumnId::Used(used)) => self.numbers_by(used, cx),
            _ => HashMap::new(),
        };
        self.view.set_numbers(numbers);
        cx.notify();
    }

    fn numbers_by(&self, used: Used, cx: &gpui::App) -> HashMap<RowId, f64> {
        let ids: Option<Vec<RowId>> = self.follow().and_then(|it| {
            it.read(|follow| {
                Some(follow.list().rows()?.iter().map(|it| it.id().to_owned()).collect())
            })
        });
        let ids = ids.unwrap_or_default();
        let numbers = ids.into_iter().filter_map(|id| {
            let of = self.said_of(id.as_ref(), used, cx).of?;
            Some((id, of))
        });
        numbers.collect()
    }

    /// The words of `shown`'s columns of what is used, of every row that shows.
    pub fn used_words(
        &self,
        shown: &[Shown],
        cx: &gpui::App,
    ) -> impl Fn(Id, Used) -> String + use<> {
        let mut words = HashMap::new();
        for used in shown.iter().filter_map(|it| match it.id {
            ColumnId::Used(used) => Some(used),
            _ => None,
        }) {
            for at in 0..self.view.len() {
                let Some(id) = self.row(at, |row, _| row.id().to_owned()) else { continue };
                let said = self.said_of(id.as_ref(), used, cx).words;
                words.insert((id, used), said);
            }
        }
        move |id, used| words.get(&(id.to_owned(), used)).cloned().unwrap_or_default()
    }

    /// What a node used over the last quarter of an hour, beside its number: nothing where
    /// there is no number.
    pub fn strip_of(&self, id: Id, used: Used, cx: &gpui::App) -> Option<Strip> {
        if self.kind != "nodes" || !matches!(used, Used::Cpu | Used::Memory) {
            return None;
        }
        let numbers = self.looks.as_ref()?.numbers.read(cx);
        numbers.polls().read(|polls| {
            let room = polls.readings(&Sampled::Nodes).into_iter().find_map(|it| {
                let Some(Sample::Rooms(rooms)) = &it.sample else { return None };
                rooms.get(id.name).copied()
            })?;
            let node = node_sampled(polls.ring(), id.name, &room);
            if used == Used::Cpu { node.cpu } else { node.memory }
        })
    }

    fn said_of_volume(&self, id: Id, cx: &gpui::App) -> Said {
        let Some(looks) = &self.looks else { return Said::waits() };
        let numbers = looks.numbers.read(cx);
        match (numbers.stands(), numbers.reads()) {
            (Stands::Not(why), _) => Said::not(why),
            (_, Some(reads)) => reads.read(|reads| match reads.why_not() {
                Some(why) => Said::not(why),
                None => self.volumes.said(id, reads.reading(&volumes_of(&looks.scope))),
            }),
            _ => Said::waits(),
        }
    }

    /// What the list says of a row's use.
    pub fn said_of(&self, id: Id, used: Used, cx: &gpui::App) -> Said {
        if used == Used::Volume {
            return self.said_of_volume(id, cx);
        }
        let (Some(looks), Some(sampled)) = (&self.looks, self.list_sampled()) else {
            return Said::waits();
        };
        let numbers = looks.numbers.read(cx);
        let now = numbers.polls().now();
        let (said, containers) = numbers.polls().read(|polls| {
            let said = Said::from(polls.cell(&sampled, id, measure(used), now));
            let containers = || {
                let key = id.to_owned();
                polls.readings(&sampled).into_iter().find_map(|it| match &it.sample {
                    Some(Sample::Pods(pods)) => Some(pods.get(&key)?.containers.len()),
                    _ => None,
                })
            };
            let containers = used.is_share().then(containers).flatten();
            (said, containers.unwrap_or_default())
        });
        if !used.is_share() {
            return said;
        }
        if let Some(why) = too_many(&looks.scope) {
            return Said::not(why);
        }
        let Some(of) = said.of else { return said };
        let reads = match (numbers.stands(), numbers.reads()) {
            (Stands::Not(why), _) => return Said::not(why),
            (_, Some(reads)) => reads,
            _ => return Said::waits(),
        };
        reads.read(|reads| {
            if let Some(why) = reads.why_not() {
                return Said::not(why);
            }
            if reads.profile().is_some_and(|it| it.has_no_states()) {
                return Said::not(NO_STATES);
            }
            let reading = reads.reading(&read_of(id.namespace.unwrap_or_default()));
            self.shares.said(id, used, of, containers, reading)
        })
    }
}
