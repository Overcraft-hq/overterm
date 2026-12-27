//! What a workload asks, its pods together, the largest of them, and by revision.

use super::owners::{By, pods_named, replica_set};
use super::{Planner, Ranking, Topic, Workload, named};
use crate::query::{all, is, is_one_of, matches, union};
use crate::saved;

impl Planner<'_> {
    pub(super) fn workload(&mut self, of: &Workload, ranking: Option<&Ranking>) {
        let profile = self.profile;
        let by = of.by(profile);
        let scope = of.scope(by);
        let pods = of.pods(by, profile);
        // Only those series of a query that are its pods'.
        let owned = |query: String, keeping: &str| match &pods {
            Some(pods) => format!("({query}) * on(namespace,pod) group_left({keeping}) {pods}"),
            None => query,
        };
        let has_rules = profile.is_read_by_rules(&self.page.span);
        self.plan.by = Some(by);
        self.reads(has_rules);
        let usage = self.usage(&scope, has_rules);
        let revisions = match by {
            _ if of.kind != "Deployment" => None,
            By::Owner => {
                Some(format!("sum by (replicaset)({})", owned(usage.cpu.clone(), "replicaset")))
            }
            _ => Some(format!(
                "sum by (replicaset)(label_replace({},\"replicaset\",\"$1\",\"pod\",\"{}\"))",
                owned(usage.cpu.clone(), ""),
                replica_set()
            )),
        };
        self.add(Topic::Cpu, "cpu", format!("sum({})", owned(usage.cpu, "")));
        self.add(Topic::Memory, "memory", format!("sum({})", owned(usage.memory, "")));
        for topic in [Topic::Cpu, Topic::Memory] {
            // They were found among its pods, so their names are enough.
            let Some(names) = ranking.and_then(|ranking| ranking.names(topic)) else { continue };
            let scope = all(&[is("namespace", of.namespace), is_one_of("pod", names)]);
            let usage = self.usage(&scope, has_rules);
            let (id, query) = match topic {
                Topic::Cpu => ("cpu-largest", usage.cpu),
                _ => ("memory-largest", usage.memory),
            };
            self.add(topic, id, format!("sum by (pod)({query})"));
        }
        if let Some(revisions) = revisions {
            self.add(Topic::Revisions, "revisions", revisions);
        }
        if self.has_states() {
            let restarts = format!("sum({})", owned(self.restarts(&scope), ""));
            self.add(Topic::Restarts, "restarts", restarts);
            let out = self.out_of_memory(&scope, "pod,container", |query| owned(query, ""));
            self.add(Topic::OutOfMemory, "out-of-memory", out);
            if let Some(replicas) = self.replicas(of) {
                self.add(Topic::Replicas, "replicas", replicas);
            }
        }
        if let Some(gpus) = self.gpu_labels(true) {
            // DCGM's pods are in no owner's list.
            let pods = matches(gpus.pod, &pods_named(of.kind, of.name));
            let scope = all(&[is(gpus.namespace, of.namespace), pods]);
            self.add(Topic::Gpus, "gpus", self.gpus(&scope, gpus.pod));
        }
        if self.wants(Topic::Saved) {
            self.saved(of);
        }
    }

    fn saved(&mut self, of: &Workload) {
        let window = crate::query::window(self.step(), self.profile.scrape());
        let of = saved::Of { namespace: of.namespace, kind: of.kind, name: of.name, window };
        for (at, query) in self.page.saved.iter().take(saved::MOST).enumerate() {
            match saved::fill(query, &of) {
                Ok(query) => self.add(Topic::Saved, format!("saved-{at}"), query),
                Err(why) => drop(self.plan.refused_saved.insert(at, why)),
            }
        }
    }

    /// How many it should have and has, in its kind's own names.
    fn replicas(&self, of: &Workload) -> Option<String> {
        let (label, metrics): (_, &[_]) = match of.kind {
            "Deployment" => (
                "deployment",
                &[
                    ("kube_deployment_spec_replicas", "desired"),
                    ("kube_deployment_status_replicas_available", "available"),
                    ("kube_deployment_status_replicas_unavailable", "unavailable"),
                ],
            ),
            "StatefulSet" => (
                "statefulset",
                &[
                    ("kube_statefulset_replicas", "desired"),
                    ("kube_statefulset_status_replicas_ready", "available"),
                ],
            ),
            "DaemonSet" => (
                "daemonset",
                &[
                    ("kube_daemonset_status_desired_number_scheduled", "desired"),
                    ("kube_daemonset_status_number_available", "available"),
                    ("kube_daemonset_status_number_unavailable", "unavailable"),
                ],
            ),
            "ReplicaSet" => (
                "replicaset",
                &[
                    ("kube_replicaset_spec_replicas", "desired"),
                    ("kube_replicaset_status_ready_replicas", "available"),
                ],
            ),
            "Job" => (
                "job_name",
                &[
                    ("kube_job_status_active", "active"),
                    ("kube_job_status_succeeded", "succeeded"),
                    ("kube_job_status_failed", "failed"),
                ],
            ),
            _ => return None,
        };
        let scope = all(&[is("namespace", of.namespace), is(label, of.name)]);
        let of =
            |(metric, name): &(&str, &'static str)| (named(self.profile, metric, &scope), *name);
        Some(union(&metrics.iter().map(of).collect::<Vec<_>>()))
    }

    /// An autoscaler's numbers, and what it looks at.
    pub(super) fn scaler(&mut self, namespace: &str, name: &str) {
        if !self.has_states() {
            return;
        }
        let profile = self.profile;
        let is_old = profile.states_version() == Some(1);
        let (metric, label) = match is_old {
            true => ("kube_hpa", "hpa"),
            false => ("kube_horizontalpodautoscaler", "horizontalpodautoscaler"),
        };
        let scope = all(&[is("namespace", namespace), is(label, name)]);
        let of = |what: &str| named(profile, &format!("{metric}_{what}"), &scope);
        let scaler = union(&[
            (of("status_current_replicas"), "current"),
            (of("status_desired_replicas"), "desired"),
            (of("spec_min_replicas"), "min"),
            (of("spec_max_replicas"), "max"),
        ]);
        self.add(Topic::Scaler, "scaler", scaler);
        if is_old || !profile.may_have("kube_horizontalpodautoscaler_status_target_metric") {
            let why = "kube-state-metrics before 2.10 doesn't report an HPA's metrics against \
                       their targets.";
            return self.refuse(Topic::ScalerMetrics, why);
        }
        let scope = profile.states(&scope);
        let of = |what: &str| {
            format!("max by (metric_name,metric_target_type)({metric}_{what}{{{scope}}})")
        };
        let metrics =
            union(&[(of("status_target_metric"), "current"), (of("spec_target_metric"), "target")]);
        self.add(Topic::ScalerMetrics, "scaler-metrics", metrics);
    }
}
