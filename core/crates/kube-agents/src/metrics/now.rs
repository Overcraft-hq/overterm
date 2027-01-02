//! What is used now, where nothing says what was used before: metrics-server's last samples.

use overterm_bridge::{Call, ToolError};
use overterm_kube::settings::Metrics;
use overterm_kube_detail::object::selector;
use overterm_kube_metrics::asked::Measured;
use overterm_kube_metrics::objects::{Share, scaler};
use overterm_kube_metrics::samples;
use overterm_kube_metrics::usage::{self, Usage};
use overterm_kube_rows::ask::Ask;
use overterm_kube_rows::kind::escaped;

use super::question::{About, Question};
use super::{Known, containers_of};
use crate::Agents;
use crate::place::Place;
use crate::reads::Failed;
use crate::text::{plural, short};
use crate::top::{METRICS, OFF, ask, key, larger, sampled};

/// So many pods are told each by itself, and so many of an autoscaler's metrics.
const PODS: usize = 5;
const METERS: usize = 6;

impl Agents {
    /// In lines, and whether there is a number among them.
    pub(super) fn used_now(
        &self,
        call: &Call,
        place: &Place,
        question: &Question,
        known: &Known,
        was_prometheus_asked: bool,
    ) -> Result<(Vec<String>, bool), ToolError> {
        let why = match was_prometheus_asked {
            true => "Prometheus gave no history (see the note)",
            false => "no history without Prometheus",
        };
        let mut lines = vec![format!("{question}, now only: {why}.")];
        let nothing = |mut lines: Vec<String>, why: &str| {
            lines.push(why.to_owned());
            Ok((lines, false))
        };
        match question.about {
            About::Claim => {
                let why = "A claim's usage is kubelet's volume stats, which only Prometheus has: \
                           metrics-server has none.";
                return nothing(lines, why);
            }
            About::Scaler => {
                lines.push(place.scaled(call, question)?);
                return Ok((lines, true));
            }
            _ => {}
        }
        let why = match place.settings().metrics {
            Some(Metrics::Nothing) => Some(OFF),
            _ => Measured::of(&*self.discovery(call, place)?).why(),
        };
        if let Some(why) = why {
            return nothing(lines, why);
        }
        let now = place.now();
        let unread = |it: overterm_kube_rows::table::Malformed| ToolError::refused(it.to_string());
        match question.about {
            About::Pod | About::Container => {
                let namespace = question.namespace.as_deref().unwrap_or_default();
                let (namespace, name) = (escaped(namespace), escaped(&question.name));
                let path = format!("{METRICS}/namespaces/{namespace}/pods/{name}");
                let mut pod = samples::pod(&place.get(call, ask(path))?).map_err(unread)?;
                let specs = known.object.as_ref().map(containers_of).unwrap_or_default();
                pod.containers.sort_by(|a, b| a.0.cmp(&b.0));
                let wanted = question.container.as_ref();
                let its =
                    pod.containers.iter().filter(|it| wanted.is_none_or(|name| *name == it.0));
                lines.extend(its.map(|(name, used)| {
                    let spec = specs.iter().find(|it| it.name == *name);
                    let (asks, may) = spec.map(|it| (it.asks, it.may)).unwrap_or_default();
                    format!("{}: {}", short(name, super::NAME), said(*used, asks, may, "limit"))
                }));
                let taken = pod.taken;
                lines.push(sampled([taken].into_iter(), taken.over, now).trim_start().into());
            }
            About::Workload | About::Namespace => {
                let mut labels = None;
                if question.about == About::Workload {
                    let object = known.object.as_ref().map(|it| it.json());
                    labels = object.and_then(|it| selector(&it["spec"]["selector"]));
                    if labels.is_none() {
                        let why = "Its selector can't be read: its pods can't be told.";
                        return nothing(lines, why);
                    }
                }
                let (mut pods, _) = place.samples(call, labels.as_deref())?;
                if pods.is_empty() {
                    let why = "No pod samples: metrics-server samples running pods only.";
                    return nothing(lines, why);
                }
                let none = Share::default();
                let used = |it: Usage| said(it, none, none, "");
                pods.sort_by(|a, b| {
                    larger(a.usage().cpu, b.usage().cpu).then_with(|| key(a).cmp(&key(b)))
                });
                let all = pods.iter().map(|it| it.usage()).sum();
                lines.push(format!("{}: {}", plural(pods.len(), "pod"), used(all)));
                lines.extend(pods.iter().take(PODS).map(|it| {
                    format!("  {}: {}", short(&key(it).1, super::NAME), used(it.usage()))
                }));
                if pods.len() > PODS {
                    let more = pods.len() - PODS;
                    lines.push(format!("  … {more} more pods, using less CPU."));
                }
                let taken = pods.iter().map(|it| it.taken);
                lines.push(sampled(taken, pods[0].taken.over, now).trim_start().into());
            }
            About::Node => {
                let path = format!("{METRICS}/nodes/{}", escaped(&question.name));
                let node = samples::node(&place.get(call, ask(path))?).map_err(unread)?;
                let Some(node) = node else { return nothing(lines, "No node samples.") };
                let object = known.object.as_ref().map(super::bytes).unwrap_or_default();
                let machine = overterm_kube_metrics::objects::machine(&object);
                let has = machine.ok().and_then(|it| it.room.allocatable);
                lines.push(said(node.usage, Share::default(), share(has), "allocatable"));
                let taken = [node.taken].into_iter();
                lines.push(sampled(taken, node.taken.over, now).trim_start().into());
            }
            About::Cluster => {
                let nodes = samples::nodes(&place.get(call, ask(format!("{METRICS}/nodes")))?);
                let nodes = nodes.map_err(unread)?;
                if nodes.is_empty() {
                    return nothing(lines, "No node samples.");
                }
                let rooms = match place.rooms(call) {
                    Ok(rooms) => rooms,
                    Err(why @ Failed::GivenUp(_)) => return Err(why.into()),
                    Err(_) => Default::default(),
                };
                let has = (!rooms.is_empty()).then(|| rooms.values().copied().sum());
                let used = nodes.iter().map(|it| it.usage).sum();
                let used = said(used, Share::default(), share(has), "allocatable");
                lines.push(format!("{}: {used}", plural(nodes.len(), "node")));
                let taken = nodes.iter().map(|it| it.taken);
                lines.push(sampled(taken, nodes[0].taken.over, now).trim_start().into());
            }
            About::Claim | About::Scaler => {}
        }
        Ok((lines, true))
    }
}

impl Place {
    fn scaled(&self, call: &Call, question: &Question) -> Result<String, ToolError> {
        let namespace = escaped(question.namespace.as_deref().unwrap_or_default());
        let path = format!(
            "/apis/autoscaling/v2/namespaces/{namespace}/horizontalpodautoscalers/{}",
            escaped(&question.name)
        );
        let answer = self.get(call, Ask { path, accept: overterm_kube_detail::JSON })?;
        let it = scaler(&answer).map_err(|it| ToolError::refused(it.to_string()))?;
        let (current, desired, least, most) = (it.current, it.desired, it.least, it.most);
        let mut said = format!("replicas {current} (desired {desired}, {least}–{most})");
        if it.is_limited {
            said += ", scaling limited";
        }
        for metric in it.metrics.iter().take(METERS) {
            let or = |it: &Option<String>| it.clone().unwrap_or_else(|| "?".into());
            let (is, goal) = (or(&metric.current), or(&metric.target));
            said += &format!("; {} {is} of target {goal}", short(&metric.name, super::NAME));
        }
        Ok(said + ".")
    }
}

fn share(usage: Option<Usage>) -> Share {
    Share { cpu: usage.map(|it| it.cpu), memory: usage.map(|it| it.memory) }
}

/// `CPU 120m (48% of request 250m), memory 180Mi`. `of`: what the most is called.
fn said(used: Usage, asks: Share, may: Share, of: &str) -> String {
    let one = |used: f64, asks: Option<f64>, may: Option<f64>, say: fn(f64) -> String| {
        let part = |all: Option<f64>, what: &str| {
            let percent = usage::percent(used, all)?;
            Some(format!("{percent}% of {what} {}", say(all?)))
        };
        let parts: Vec<_> = [part(asks, "request"), part(may, of)].into_iter().flatten().collect();
        let parts = parts.join(", ");
        let used = say(used);
        if parts.is_empty() { used } else { format!("{used} ({parts})") }
    };
    let cpu = one(used.cpu, asks.cpu, may.cpu, usage::cpu);
    let memory = one(used.memory, asks.memory, may.memory, usage::memory);
    format!("CPU {cpu}, memory {memory}")
}
