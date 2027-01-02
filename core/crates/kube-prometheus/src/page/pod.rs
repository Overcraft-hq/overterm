//! What one pod asks, container by container.

use super::{IN_RULES, Planner, Topic};
use crate::profile::{CPU, MEMORY, MEMORY_RULE};
use crate::query::{all, duration, is, union};

impl Planner<'_> {
    pub(super) fn pod(&mut self, scope: &str, has_cpu_limit: bool, is_on_nodes_network: bool) {
        let profile = self.profile;
        let span = self.page.span;
        let containers = profile.containers(scope);
        let has_rules = profile.is_read_by_rules(&span);
        self.reads(has_rules);
        let window = self.window();
        match profile.cpu_rule().filter(|_| has_rules) {
            Some(rule) => {
                let scope = all(&[scope, IN_RULES]);
                let memory = self.highest(&format!("{MEMORY_RULE}{{{scope}}}"));
                self.add(Topic::Cpu, "cpu", format!("max by (container)({rule}{{{scope}}})"));
                self.add(Topic::Memory, "memory", format!("max by (container)({memory})"));
            }
            None => {
                let cpu = format!("sum by (container)(rate({CPU}{{{containers}}}[{window}]))");
                let memory = self.highest(&format!("{MEMORY}{{{containers}}}"));
                self.add(Topic::Cpu, "cpu", cpu);
                self.add(Topic::Memory, "memory", format!("max by (container)({memory})"));
            }
        }
        if span.length() >= 24 * 3_600 {
            // A mean of minutes hides what was short.
            let short = duration(4 * profile.scrape());
            let within = duration(profile.scrape().max(60));
            let rate = format!("sum by (container)(rate({CPU}{{{containers}}}[{short}]))");
            let step = duration(self.step());
            let peaks = format!("max_over_time({rate}[{step}:{within}])");
            self.add(Topic::CpuPeaks, "peaks", peaks);
        }
        if profile.may_have("container_memory_rss") {
            let series = self.highest(&format!("container_memory_rss{{{containers}}}"));
            self.add(Topic::ResidentMemory, "resident", format!("max by (container)({series})"));
        }
        self.throttling(&containers, has_cpu_limit);
        self.network(scope, is_on_nodes_network);
        self.storage(scope, &containers);
        if self.has_states() {
            let restarts = format!("sum({})", self.restarts(scope));
            self.add(Topic::Restarts, "restarts", restarts);
            let out = self.out_of_memory(scope, "container", |query| query);
            self.add(Topic::OutOfMemory, "out-of-memory", out);
        }
    }

    /// How much of the time a container was held back.
    fn throttling(&mut self, containers: &str, has_cpu_limit: bool) {
        if !self.profile.has_throttling() {
            let why = "This cluster's kubelet doesn't report CPU throttling.";
            return self.refuse(Topic::Throttling, why);
        }
        if !has_cpu_limit {
            return;
        }
        // Of a few periods a share says little.
        let window = duration(crate::query::window(self.step(), self.profile.scrape()).max(300));
        let of = |metric: &str| {
            format!("sum by (container)(increase({metric}{{{containers}}}[{window}]))")
        };
        let throttled = of("container_cpu_cfs_throttled_periods_total");
        let periods = of("container_cpu_cfs_periods_total");
        self.add(Topic::Throttling, "throttling", format!("{throttled} / {periods}"));
    }

    fn network(&mut self, scope: &str, is_on_nodes_network: bool) {
        if is_on_nodes_network {
            let why = "This pod uses the node's network; its traffic is the node's.";
            return self.refuse(Topic::Network, why);
        }
        // They are the sandbox's, which has no container's name.
        let series = all(&[&*self.profile.cadvisor_pins(), scope]);
        let window = self.window();
        let of = |metric: &str| format!("sum(rate({metric}{{{series}}}[{window}]))");
        let dropped = format!(
            "sum(rate({{{}}}[{window}]))",
            all(&[
                "__name__=~\"container_network_(receive|transmit)_packets_dropped_total\"",
                &series
            ])
        );
        let network = union(&[
            (of("container_network_receive_bytes_total"), "received"),
            (of("container_network_transmit_bytes_total"), "sent"),
            (dropped, "dropped"),
        ]);
        self.add(Topic::Network, "network", network);
    }

    /// What a container wrote beside its volumes, against what it may.
    fn storage(&mut self, scope: &str, containers: &str) {
        let profile = self.profile;
        if !profile.may_have("container_fs_usage_bytes") {
            let why = "This cluster's kubelet doesn't report what containers write (containerd's \
                       usually doesn't).";
            return self.refuse(Topic::Storage, why);
        }
        let used = self.highest(&format!("container_fs_usage_bytes{{{containers}}}"));
        let used = format!("sum by (container)(max by (container,device)({used}))");
        let mut parts = vec![(used, "used")];
        if self.has_states() && profile.states_version() != Some(1) {
            let scope = profile.states(&all(&[scope, "resource=\"ephemeral_storage\""]));
            let limit =
                format!("max by (container)(kube_pod_container_resource_limits{{{scope}}})");
            parts.push((limit, "limit"));
        }
        self.add(Topic::Storage, "storage", union(&parts));
    }

    pub(super) fn gpus_of_pod(&mut self, namespace: &str, name: &str) {
        if let Some(gpus) = self.gpu_labels(true) {
            let scope = all(&[is(gpus.namespace, namespace), is(gpus.pod, name)]);
            self.add(Topic::Gpus, "gpus", self.gpus(&scope, gpus.container));
        }
    }
}
