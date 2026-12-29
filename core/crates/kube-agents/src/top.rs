//! `k8s_top`: what is used now, as `kubectl top` says it, by metrics-server; and which part
//! that is of what was asked for.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use overterm_bridge::{Call, ToolError};
use overterm_kube::settings::{Metrics, Use};
use overterm_kube_metrics::asked::Measured;
use overterm_kube_metrics::objects::{self, Container};
use overterm_kube_metrics::samples::{self, Node, Pod};
use overterm_kube_metrics::usage::{self, Usage};
use overterm_kube_prometheus::answer::Answer;
use overterm_kube_prometheus::query::{Resource, Share};
use overterm_kube_prometheus::reads::{Reading, Shown, What, When};
use overterm_kube_prometheus::service::Service;
use overterm_kube_prometheus::shares::{self, Asks};
use overterm_kube_prometheus::span::Range;
use overterm_kube_prometheus::turns::Asker;
use overterm_kube_rows::ask::Ask;
use overterm_kube_rows::kind::{Kind, escaped};

use crate::Agents;
use crate::place::{Place, name, number, text};
use crate::reads::{Failed, Read, pods};
use crate::text::{age, cell, finished, table};

const USUAL: usize = 20;
const MOST: usize = 200;
/// So many pods that were named are read for what they ask for.
const READ: usize = 10;
/// So many namespaces are asked for one by one.
const NAMESPACES: usize = 10;
/// Pages of nodes, 500 to a page.
const PAGES: usize = 10;

pub(crate) const METRICS: &str = "/apis/metrics.k8s.io/v1beta1";
const SHARES: [(&str, Share, Resource); 4] = [
    ("%CPU/R", Share::Requests, Resource::Cpu),
    ("%CPU/L", Share::Limits, Resource::Cpu),
    ("%MEM/R", Share::Requests, Resource::Memory),
    ("%MEM/L", Share::Limits, Resource::Memory),
];
pub(crate) const OFF: &str = "Metrics are off for this context (its metrics setting is none).";
const NEED_SPECS: &str = "Shares of request and limit need the pods' specs: name a pod, or turn \
                          Prometheus on for this context (its kube-state-metrics has them).";
const NEED_NAMESPACES: &str = "Shares of request and limit are read a namespace at a time: name \
                               one, or up to 10 (or a pod).";

impl Agents {
    pub(crate) fn top(&self, call: &Call) -> Result<String, ToolError> {
        let place = self.place(call)?;
        let is_nodes = match &*text(call, "kind").unwrap_or("pods").to_lowercase() {
            "pods" | "pod" | "po" => false,
            "nodes" | "node" | "no" => true,
            _ => {
                return Err(ToolError::arguments(
                    "k8s_top reads pods or nodes: “kind” is pods (default) or nodes.",
                ));
            }
        };
        let by = match &*text(call, "sort_by").unwrap_or("cpu").to_lowercase() {
            "cpu" => Resource::Cpu,
            "memory" => Resource::Memory,
            _ => return Err(ToolError::arguments("“sort_by” is cpu or memory.")),
        };
        let most = number(call, "limit", USUAL, (1, MOST));
        let nodes = Kind::new("", "v1", "nodes", false);
        let kind = if is_nodes { nodes } else { Kind::pods() };
        let mut lines = vec![place.header(Some(&kind))];
        // One whose metrics are off is asked for nothing at all.
        let why = match place.settings().metrics {
            Some(Metrics::Nothing) => Some(OFF),
            _ => Measured::of(&*self.discovery(call, &place)?).why(),
        };
        if let Some(why) = why {
            lines.push(why.into());
            return Ok(finished(&lines.join("\n")));
        }
        if is_nodes {
            let answer = place.get(call, ask(format!("{METRICS}/nodes")))?;
            let nodes = samples::nodes(&answer).map_err(|it| ToolError::refused(it.to_string()))?;
            let rooms = place.rooms(call).unwrap_or_default();
            lines.push(top_nodes(nodes, &rooms, by, most, place.now()));
            return Ok(finished(&lines.join("\n")));
        }

        let (mut samples, refused) = place.samples(call, text(call, "label_selector"))?;
        if let Some(refused) = refused {
            lines.push(refused + " Its pods are left out.");
        }
        let named = text(call, "name").map(|it| name(it, "a pod's")).transpose()?;
        if let Some(named) = named {
            samples.retain(|it| it.id.as_ref().name == named);
            if samples.is_empty() {
                lines.push(format!(
                    "metrics-server has no sample of pod {named} (it samples running pods)."
                ));
                return Ok(finished(&lines.join("\n")));
            }
        }
        let (asks, said) = match named {
            _ if samples.is_empty() => (All::new(), None),
            Some(_) => place.asks_of(call, &samples)?,
            None => place.asks(call, &samples)?,
        };
        let shown = Listed {
            is_across: place.namespace().is_none(),
            by_container: named.is_some() || call.flag("containers"),
            by,
            most,
        };
        lines.push(shown.said(samples, &asks, place.now()));
        lines.extend(said);
        Ok(finished(&lines.join("\n")))
    }
}

pub(crate) fn ask(path: String) -> Ask {
    Ask { path, accept: "application/json" }
}

/// What a pod asks for and may have.
enum Spec {
    /// By its own object, container by container.
    Own(Vec<Container>),
    /// By kube-state-metrics, all of them together.
    Told(Asks),
}

type All = HashMap<(String, String), Spec>;

pub(crate) fn key(pod: &Pod) -> (String, String) {
    let id = pod.id.as_ref();
    (id.namespace.unwrap_or("").to_owned(), id.name.to_owned())
}

impl Place {
    /// The samples of the pods here; and who refused some, in a sentence. A namespace that
    /// does is left out, unless all do.
    pub(crate) fn samples(
        &self,
        call: &Call,
        labels: Option<&str>,
    ) -> Read<(Vec<Pod>, Option<String>)> {
        let names = self.scope.reads(&Kind::pods());
        let labels = labels.map(|it| format!("?labelSelector={}", escaped(it)));
        let labels = labels.unwrap_or_default();
        let (mut samples, mut refused) = (Vec::new(), Vec::new());
        let mut first = None;
        for name in &names {
            let of = name.map(|it| format!("/namespaces/{}", escaped(it))).unwrap_or_default();
            match self.get(call, ask(format!("{METRICS}{of}/pods{labels}"))) {
                Ok(answer) => {
                    let read = samples::pods(&answer);
                    samples.extend(read.map_err(|it| Failed::Said(it.to_string()))?);
                }
                Err(why) if why.is_forbidden() => {
                    refused.push(*name);
                    first.get_or_insert(why);
                }
                Err(why) => return Err(why),
            }
        }
        if let Some(why) = first.filter(|_| refused.len() == names.len()) {
            return Err(why);
        }
        samples.retain(|it: &Pod| self.scope.includes(it.id.as_ref().namespace));
        let refused: Vec<_> = refused.into_iter().flatten().collect();
        let said = (!refused.is_empty()).then(|| {
            let names = refused.join(", ");
            format!("metrics-server answered 403: you can't list pods.metrics.k8s.io in {names}.")
        });
        Ok((samples, said))
    }

    /// What each node has for its pods.
    pub(crate) fn rooms(&self, call: &Call) -> Read<HashMap<String, Usage>> {
        let (mut rooms, mut next) = (HashMap::new(), None::<String>);
        for _ in 0..PAGES {
            let from = next.map(|it| format!("&continue={}", escaped(&it))).unwrap_or_default();
            let answer = self.get(call, ask(format!("/api/v1/nodes?limit=500{from}")))?;
            let page = objects::rooms(&answer).map_err(|it| Failed::Said(it.to_string()))?;
            let has = page.items.into_iter().filter_map(|it| Some((it.0, it.1.allocatable?)));
            rooms.extend(has);
            next = page.next;
            if next.is_none() {
                break;
            }
        }
        Ok(rooms)
    }

    /// What pods that were named ask for, by their own objects.
    fn asks_of(&self, call: &Call, of: &[Pod]) -> Result<(All, Option<String>), ToolError> {
        let (mut all, mut failed) = (All::new(), Vec::new());
        for pod in of.iter().take(READ) {
            let (namespace, name) = key(pod);
            match self.object(call, &pods(), Some(&namespace), &name) {
                Ok(object) => {
                    let object = object.json().to_string();
                    let containers = objects::containers(object.as_bytes()).unwrap_or_default();
                    all.insert((namespace, name), Spec::Own(containers));
                }
                Err(Failed::GivenUp(why)) => return Err(why),
                Err(why) => failed.push(format!("{name} ({why})")),
            }
        }
        let said = (!failed.is_empty()).then(|| {
            format!(
                "Shares of request and limit need the pod's own object, which couldn't be read \
                 for {}.",
                failed.join("; ")
            )
        });
        Ok((all, said))
    }

    /// What the pods of a few namespaces ask for, by the cluster's Prometheus, where the
    /// person turned that on.
    fn asks(&self, call: &Call, of: &[Pod]) -> Result<(All, Option<String>), ToolError> {
        let none = |why: String| Ok((All::new(), Some(why)));
        match Use::of(self.settings()) {
            Use::Off => return none(NEED_SPECS.into()),
            Use::Invalid(why) => return none(unread(&why)),
            Use::At(_) | Use::Detect => {}
        }
        let seen: HashSet<_> = of.iter().filter_map(|it| it.id.as_ref().namespace).collect();
        let names: Vec<_> = self.scope.names().collect();
        if self.scope.is_all() || names.len() > NAMESPACES {
            return none(NEED_NAMESPACES.into());
        }
        let names: Vec<_> = names.into_iter().filter(|it| seen.contains(it)).collect();
        let found = self.prometheus(call);
        let read = match found {
            Ok(Ok(service)) => self.asked_of(call, service, &names),
            Ok(Err(why)) => return none(unread(&why)),
            Err(why) => Err(why),
        };
        let read = match read {
            Ok(Ok(read)) => read,
            Ok(Err(why)) => return none(unread(&why)),
            Err(Failed::GivenUp(why)) => return Err(why),
            Err(why) => return none(unread(&why.to_string())),
        };
        let (mut all, mut notes, mut is_any) = (All::new(), Vec::new(), false);
        for (namespace, reading) in names.iter().zip(read) {
            let why = match (reading.at, reading.problem) {
                (_, Some(why)) => format!("{namespace}'s shares couldn't be read: {why}"),
                (None, None) => format!("{namespace}'s shares couldn't be read."),
                (Some(_), None) => {
                    let series = reading.answers.get("shares").map(|it| it.to_vec());
                    let answer = Answer { series: series.unwrap_or_default(), notes: Vec::new() };
                    if let Some(asks) = shares::read(&answer) {
                        is_any = true;
                        let of = |(pod, asks)| (((*namespace).to_owned(), pod), Spec::Told(asks));
                        all.extend(asks.into_iter().map(of));
                        continue;
                    }
                    format!(
                        "{namespace} has more than {} pods: kube-state-metrics' answer for their \
                         shares is cut, so none is shown.",
                        overterm_kube_prometheus::answer::SERIES
                    )
                }
            };
            notes.push(why);
        }
        if is_any {
            notes.insert(0, "Shares from kube-state-metrics (Prometheus), read now.".into());
        }
        let said = if notes.is_empty() { NEED_SPECS.into() } else { notes.join(" ") };
        Ok((all, Some(said)))
    }

    /// What kube-state-metrics says of the pods of each of `names`, or why it isn't asked.
    fn asked_of(
        &self,
        call: &Call,
        service: Service,
        names: &[&str],
    ) -> Read<Result<Vec<Reading>, String>> {
        let one = |name: &&str| Shown {
            what: What::Shares((*name).to_owned()),
            when: When::Last(Range::Live),
        };
        let shown: Vec<_> = names.iter().map(one).collect();
        let client = self.client();
        let (kept, runs) = client.prometheus(service, || {});
        kept.with(|it, now| it.show(0, Asker::Agent, shown.clone(), now));
        self.runs(call, (kept, runs), |reads| {
            if let Some(why) = reads.why_not() {
                return Some(Err(why.to_owned()));
            }
            let one = |it| {
                reads.reading(it).filter(|it| it.at.is_some() || it.problem.is_some()).cloned()
            };
            shown.iter().map(one).collect::<Option<Vec<_>>>().map(Ok)
        })
    }
}

fn unread(why: &str) -> String {
    format!("Shares couldn't be read from kube-state-metrics: {why}")
}

fn of(usage: Usage, resource: Resource) -> f64 {
    if resource == Resource::Cpu { usage.cpu } else { usage.memory }
}

/// The largest first; of two alike the first by name.
pub(crate) fn larger(a: f64, b: f64) -> Ordering {
    b.partial_cmp(&a).unwrap_or(Ordering::Equal)
}

impl Spec {
    /// Which part `used` is of what `container` asks for, or all of them; nothing where one
    /// doesn't say. `sampled`: how many containers `used` is the sum of.
    fn percent(
        &self,
        container: Option<&str>,
        (share, resource): (Share, Resource),
        used: Usage,
        sampled: usize,
    ) -> Option<i64> {
        let used = of(used, resource);
        let own = |of: &Container| {
            let share = if share == Share::Requests { of.asks } else { of.may };
            if resource == Resource::Cpu { share.cpu } else { share.memory }
        };
        let all = match (self, container) {
            (Self::Told(asks), None) => return percent(asks, share, resource, used, sampled),
            // It says what a pod's ask for, and of one that is alone that is the same.
            (Self::Told(asks), Some(_)) if asks.containers == 1 && sampled == 1 => {
                return percent(asks, share, resource, used, sampled);
            }
            (Self::Told(_), Some(_)) => return None,
            (Self::Own(all), None) if sampled > all.len() => return None,
            (Self::Own(all), None) => objects::together(all, own),
            (Self::Own(all), Some(name)) => own(all.iter().find(|it| it.name == name)?),
        };
        usage::percent(used, all.filter(|it| *it > 0.0))
    }
}

fn percent(
    asks: &Asks,
    share: Share,
    resource: Resource,
    used: f64,
    sampled: usize,
) -> Option<i64> {
    asks.percent(share, resource, used, sampled).ok().map(|it| it.round() as i64)
}

/// How the pods are told.
struct Listed {
    is_across: bool,
    by_container: bool,
    by: Resource,
    most: usize,
}

impl Listed {
    fn said(&self, mut pods: Vec<Pod>, asks: &All, now: i64) -> String {
        if pods.is_empty() {
            return "No pod samples: metrics-server samples running pods only.".into();
        }
        pods.sort_by(|a, b| {
            let by = larger(of(a.usage(), self.by), of(b.usage(), self.by));
            by.then_with(|| key(a).cmp(&key(b)))
        });
        let mut heads = vec!["NAME"];
        if self.is_across {
            heads.insert(0, "NAMESPACE");
        }
        if self.by_container {
            heads.push("CONTAINER");
        }
        heads.extend(["CPU(cores)", "MEMORY(bytes)"]);
        if !asks.is_empty() {
            heads.extend(SHARES.map(|it| it.0));
        }
        let heads: Vec<_> = heads.into_iter().map(ToOwned::to_owned).collect();
        let rows: Vec<_> = pods.iter().take(self.most).flat_map(|it| self.rows(it, asks)).collect();
        let mut said = table(&heads, &rows);
        if pods.len() > self.most {
            let by = self.by.name();
            said = format!(
                "{said}\n… {} more pods, using less (sorted by {by}): raise limit, or name a \
                 namespace.",
                pods.len() - self.most
            );
        }
        let taken = pods.iter().map(|it| it.taken);
        said + &sampled(taken, pods[0].taken.over, now)
    }

    fn rows(&self, pod: &Pod, asks: &All) -> Vec<Vec<String>> {
        let (id, spec) = (key(pod), asks.get(&key(pod)));
        let count = pod.containers.len();
        let mut lines: Vec<(Option<&str>, &str, Usage)> = Vec::new();
        if !self.by_container {
            lines.push((None, "", pod.usage()));
        } else {
            // Where it is known what the pod may have, it has a line of its own.
            if spec.is_some() && count > 1 {
                lines.push((None, "(pod)", pod.usage()));
            }
            let mut containers: Vec<_> = pod.containers.iter().collect();
            containers.sort_by(|a, b| a.0.cmp(&b.0));
            lines.extend(containers.iter().map(|(name, used)| (Some(&**name), &**name, *used)));
        }
        let row = |(container, title, used): (Option<&str>, &str, Usage)| {
            let mut row = Vec::new();
            if self.is_across {
                row.push(cell(&id.0));
            }
            row.push(cell(&id.1));
            if self.by_container {
                row.push(cell(title));
            }
            row.extend([usage::cpu(used.cpu), usage::memory(used.memory)]);
            if !asks.is_empty() {
                let share = |(_, share, resource)| {
                    let percent = spec?.percent(container, (share, resource), used, count)?;
                    Some(format!("{percent}%"))
                };
                row.extend(SHARES.map(|it| share(it).unwrap_or_else(|| "-".into())));
            }
            row
        };
        lines.into_iter().map(row).collect()
    }
}

fn top_nodes(
    mut nodes: Vec<Node>,
    rooms: &HashMap<String, Usage>,
    by: Resource,
    most: usize,
    now: i64,
) -> String {
    if nodes.is_empty() {
        return "No node samples.".into();
    }
    nodes
        .sort_by(|a, b| larger(of(a.usage, by), of(b.usage, by)).then_with(|| a.name.cmp(&b.name)));
    let heads = ["NAME", "CPU(cores)", "CPU(%)", "MEMORY(bytes)", "MEMORY(%)"];
    let heads = heads.map(ToOwned::to_owned);
    let row = |node: &Node| {
        let room = rooms.get(&node.name);
        let part = |used: f64, all: Option<f64>| {
            usage::percent(used, all).map_or("?".into(), |it| format!("{it}%"))
        };
        vec![
            cell(&node.name),
            usage::cpu(node.usage.cpu),
            part(node.usage.cpu, room.map(|it| it.cpu)),
            usage::memory(node.usage.memory),
            part(node.usage.memory, room.map(|it| it.memory)),
        ]
    };
    let rows: Vec<_> = nodes.iter().take(most).map(row).collect();
    let mut said = table(&heads, &rows);
    if nodes.len() > most {
        said = format!("{said}\n… {} more nodes: raise limit.", nodes.len() - most);
    }
    said + &sampled(nodes.iter().map(|it| it.taken), nodes[0].taken.over, now)
}

/// When metrics-server took them, once for all.
pub(crate) fn sampled(
    taken: impl Iterator<Item = samples::Taken>,
    over: Option<std::time::Duration>,
    now: i64,
) -> String {
    let Some(oldest) = taken.filter_map(|it| it.at).min() else { return String::new() };
    let over = over.map(|it| format!(" over {}", duration(it))).unwrap_or_default();
    format!("\nSampled by metrics-server {} ago{over}.", age(oldest, now))
}

/// As Go writes it, to the millisecond: `15.032s`.
fn duration(it: std::time::Duration) -> String {
    format!("{}s", it.as_millis() as f64 / 1_000.0)
}
