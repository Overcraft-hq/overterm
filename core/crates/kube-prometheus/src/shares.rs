//! How much of what they ask for the pods of a list use.
//!
//! A list's rows have no containers, so what those ask for is kube-state-metrics' word. A
//! share is never a guess: a pod of which one container asks for nothing has none, and it is
//! said why.

use std::collections::HashMap;

use crate::answer::{Answer, SERIES};
use crate::profile::Profile;
use crate::query::{PART, Resource, Share, all, is, union};

/// What the containers of a pod ask for and may have, together: only what every one of them
/// says.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Asks {
    pub containers: usize,
    cpu: [Option<f64>; 2],
    memory: [Option<f64>; 2],
}

impl Profile {
    /// Asks for every pod of `namespace` how many containers it has, and what they ask for
    /// and may have, where every one of them says it. One that starts first and goes on
    /// running is one of them: metrics-server counts it.
    pub fn shares(&self, namespace: &str) -> String {
        const BY: &str = "namespace,pod,container";
        let scope = self.states(&is("namespace", namespace));
        let is_old = self.states_version() == Some(1);
        let regular = format!("max by ({BY})(kube_pod_container_info{{{scope}}})");
        let going_on = all(&[&*scope, "restart_policy=\"Always\""]);
        let beside = format!("max by ({BY})(kube_pod_init_container_info{{{going_on}}})");
        // The old ones couldn't tell these from those that end.
        let containers = match is_old {
            true => format!("count by (namespace,pod)({regular})"),
            false => format!("count by (namespace,pod)({regular} or {beside})"),
        };
        let each = |share: &str| {
            if is_old {
                let of = |resource: Resource| {
                    let metric =
                        format!("kube_pod_container_resource_{share}_{}", resource.old_name());
                    let name = resource.name();
                    format!(
                        "label_replace(max by ({BY})({metric}{{{scope}}}),\"resource\",\
                         \"{name}\",\"\",\"\")"
                    )
                };
                return format!("({} or {})", of(Resource::Cpu), of(Resource::Memory));
            }
            let scope = all(&[&*scope, "resource=~\"cpu|memory\""]);
            let of = |metric: &str| {
                format!("max by ({BY},resource)({metric}_resource_{share}{{{scope}}})")
            };
            format!(
                "({} or ({} and on(namespace,pod,container) {beside}))",
                of("kube_pod_container"),
                of("kube_pod_init_container")
            )
        };
        let whole = |share: &str| {
            let each = each(share);
            format!(
                "sum by (namespace,pod,resource)({each}) and on(namespace,pod,resource) \
                 (count by (namespace,pod,resource)({each}) \
                 == on(namespace,pod) group_left() {containers})"
            )
        };
        union(&[
            (containers.clone(), "containers"),
            (whole("requests"), "requests"),
            (whole("limits"), "limits"),
        ])
    }
}

/// Reads the answer, by pod. `None` for one that was cut: it isn't known of whom it says
/// nothing.
pub fn read(answer: &Answer) -> Option<HashMap<String, Asks>> {
    if answer.series.len() >= SERIES {
        return None;
    }
    let mut pods: HashMap<String, Asks> = HashMap::new();
    for series in &answer.series {
        let (pod, Some(value)) = (series.label("pod"), series.last()) else { continue };
        if pod.is_empty() {
            continue;
        }
        let asks = pods.entry(pod.into()).or_default();
        let at = match series.label(PART) {
            "containers" => {
                asks.containers = value.max(0.0) as usize;
                continue;
            }
            "requests" => 0,
            "limits" => 1,
            _ => continue,
        };
        match series.label("resource") {
            "cpu" => asks.cpu[at] = Some(value),
            "memory" => asks.memory[at] = Some(value),
            _ => {}
        }
    }
    Some(pods)
}

impl Asks {
    pub fn of(&self, share: Share, resource: Resource) -> Option<f64> {
        let of = match resource {
            Resource::Cpu => self.cpu,
            Resource::Memory => self.memory,
        };
        of[usize::from(share == Share::Limits)]
    }

    /// Which part of it `used` is, in percent; or why there is none. `sampled`: of how many
    /// containers `used` is the sum.
    pub fn percent(
        &self,
        share: Share,
        resource: Resource,
        used: f64,
        sampled: usize,
    ) -> Result<f64, String> {
        let what = if resource == Resource::Cpu { "CPU" } else { "memory" };
        if sampled > self.containers {
            return Err(format!(
                "metrics-server samples {sampled} containers of this pod, kube-state-metrics \
                 lists {} (a native sidecar, before kube-state-metrics 2.10): the usage and the \
                 requests don't cover the same containers.",
                self.containers
            ));
        }
        match (self.of(share, resource), share) {
            (Some(asks), _) if asks > 0.0 => Ok(used / asks * 100.0),
            (Some(_), Share::Limits) => Err(format!("Its containers' {what} limits add up to 0.")),
            (Some(_), _) => Err(format!("Its containers' {what} requests add up to 0.")),
            (None, Share::Limits) => Err(format!(
                "Not every container of this pod has a {what} limit: the pod has none as a whole."
            )),
            (None, _) => Err(format!(
                "Not every container of this pod requests {what}: there is no request to share \
                 against."
            )),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::answer::Series;

    fn answer(rows: &[(&str, &str, &str, f64)]) -> Answer {
        let series = |(pod, part, resource, value): &(&str, &str, &str, f64)| Series {
            labels: [("pod", *pod), (PART, *part), ("resource", *resource)]
                .map(|(name, it)| (name.to_owned(), it.to_owned()))
                .into(),
            points: vec![(0, *value)],
        };
        Answer { series: rows.iter().map(series).collect(), notes: Vec::new() }
    }

    #[test]
    fn a_share_is_of_what_every_container_says() {
        let pods = read(&answer(&[
            ("api", "containers", "", 2.0),
            ("api", "requests", "cpu", 0.5),
            ("api", "limits", "memory", 0.0),
            ("", "requests", "cpu", 1.0),
            ("api", "odd", "cpu", 9.0),
            ("api", "requests", "odd", 9.0),
        ]))
        .unwrap();
        assert_eq!(pods.len(), 1);
        let api = pods["api"];
        let of = |share, resource, sampled| api.percent(share, resource, 0.25, sampled);
        assert_eq!(of(Share::Requests, Resource::Cpu, 2), Ok(50.0));
        let why = |share, resource, sampled| of(share, resource, sampled).unwrap_err();
        assert!(why(Share::Requests, Resource::Cpu, 3).starts_with("metrics-server samples 3"));
        assert!(why(Share::Limits, Resource::Cpu, 2).contains("has a CPU limit"));
        assert!(why(Share::Requests, Resource::Memory, 2).contains("requests memory"));
        assert_eq!(
            why(Share::Limits, Resource::Memory, 2),
            "Its containers' memory limits add up to 0."
        );
        let many = vec![("api", "containers", "", 1.0); SERIES];
        assert_eq!(read(&answer(&many)), None);
    }

    #[test]
    fn a_container_that_goes_on_beside_is_counted() {
        let query = Profile::default().shares("shop");
        let beside = "kube_pod_init_container_info{namespace=\"shop\",restart_policy=\"Always\"}";
        assert!(query.contains(beside), "{query}");
        let count = "count by (namespace,pod)(max by (namespace,pod,container)\
                     (kube_pod_container_info{namespace=\"shop\"}) or max by ";
        assert_eq!(query.matches(count).count(), 3, "{query}");
        let metrics = [("kube_pod_container_resource_requests_cpu_cores".to_owned(), 1)].into();
        let old = Profile { metrics: Some(metrics), ..Profile::default() }.shares("shop");
        assert!(!old.contains("init_container"), "{old}");
        assert!(
            old.contains("kube_pod_container_resource_limits_memory_bytes{namespace=\"shop\"}")
        );
        assert_eq!(old.matches("\"overterm_s\"").count(), 3);
    }
}
