//! What a node asks: what its pods use, what they ask for, and what node-exporter says.

use super::{NO_NODES, Planner, Topic, requests};
use crate::profile::{CPU, MEMORY};
use crate::query::{Resource, all, is, union};

/// Its own disks: `/local` is where Bottlerocket keeps what isn't the system.
const DISKS: &str = "fstype!~\"tmpfs|overlay|squashfs\",mountpoint=~\"/|/local\"";
/// Its own interfaces: a pod's traffic goes through one of these too.
const DEVICES: &str = "device!~\"lo|veth.*|eni.*|cali.*|docker.*|cni.*\"";

/// Which of node-exporter's instances is `node`. Each once, whoever scrapes it.
fn on_node(node: &str) -> String {
    format!(
        "on(instance) group_left(nodename) \
         max by (instance,nodename)(node_uname_info{{{}}})",
        is("nodename", node)
    )
}

impl Planner<'_> {
    pub(super) fn node(&mut self, node: &str) {
        self.containers_of_node(node);
        self.exporter(node);
        if let Some(gpus) = self.gpu_labels(false) {
            match gpus.node {
                Some(label) => {
                    let by = format!("{},{}", gpus.namespace, gpus.pod);
                    self.add(Topic::Gpus, "gpus", self.gpus(&is(label, node), &by));
                }
                None => {
                    let why = "This DCGM exporter's series name no node (neither Hostname nor \
                               node): a node's GPUs can't be told apart.";
                    self.refuse(Topic::Gpus, why);
                }
            }
        }
        if !self.has_states() {
            return;
        }
        let states = self.profile.states(&is("node", node));
        let active = self.profile.active("");
        let pods = format!(
            "count(max by (namespace,pod)(kube_pod_info{{{states}}}) \
             * on(namespace,pod) group_left() {active})"
        );
        self.add(Topic::Pods, "pods", pods);
        let conditions = all(&[
            &*states,
            "condition=~\"MemoryPressure|DiskPressure|PIDPressure\"",
            "status=\"true\"",
        ]);
        let conditions = format!(
            "max by (condition)(kube_node_status_condition{{{conditions}}}) == 1 or \
             label_replace(max(kube_node_spec_unschedulable{{{states}}}) == 1,\
             \"condition\",\"Unschedulable\",\"\",\"\")"
        );
        self.add(Topic::Conditions, "conditions", conditions);
    }

    fn containers_of_node(&mut self, node: &str) {
        let Some(label) = self.profile.label_of_node() else {
            let why = "cAdvisor's series here name no node (neither node nor instance): a node's \
                       usage can't be told apart.";
            for topic in [Topic::Cpu, Topic::Memory, Topic::CpuOfPods, Topic::MemoryOfPods] {
                self.refuse(topic, why);
            }
            return;
        };
        self.reads(false);
        let containers = self.profile.containers(&is(label, node));
        let window = self.window();
        let cpu = format!("rate({CPU}{{{containers}}}[{window}])");
        self.add(Topic::CpuOfPods, "cpu-of-pods", format!("sum by (namespace,pod)({cpu})"));
        let cpu = format!("sum by (namespace,pod,container)({cpu})");
        let memory = self.highest(&format!("{MEMORY}{{{containers}}}"));
        let memory = format!("max by (namespace,pod,container)({memory})");
        let of_pods = format!("sum by (namespace,pod)({memory})");
        self.add(Topic::MemoryOfPods, "memory-of-pods", of_pods);

        let mut cpu = vec![(format!("sum({cpu})"), "usage")];
        let mut memory = vec![(format!("sum({memory})"), "usage")];
        if self.has_states() {
            let of = |resource| requests(self.profile, resource, &is("node", node), "");
            cpu.push((of(Resource::Cpu), "requests"));
            memory.push((of(Resource::Memory), "requests"));
        }
        if self.profile.knows_nodes() {
            // With what the system and the kubelet use, which no container has.
            let total = "max by (instance)\
                         (node_memory_MemTotal_bytes - node_memory_MemAvailable_bytes)";
            memory.push((format!("sum({total} * {})", on_node(node)), "total"));
        }
        self.add(Topic::Cpu, "cpu", union(&cpu));
        self.add(Topic::Memory, "memory", union(&memory));
    }

    fn exporter(&mut self, node: &str) {
        let profile = self.profile;
        if profile.is_known() && !profile.knows_nodes() {
            if self.wants(Topic::Memory) {
                self.note(NO_NODES);
            }
            self.refuse(Topic::Disks, NO_NODES);
            return self.refuse(Topic::NodeNetwork, NO_NODES);
        }
        let on_node = on_node(node);
        if profile.may_have("node_filesystem_avail_bytes") {
            let of = |metric: &str| format!("max by (instance,mountpoint)({metric}{{{DISKS}}})");
            let (size, free) =
                (of("node_filesystem_size_bytes"), of("node_filesystem_avail_bytes"));
            let disks = union(&[
                (format!("max by (mountpoint)(({size} - {free}) * {on_node})"), "used"),
                (format!("max by (mountpoint)({size} * {on_node})"), "size"),
            ]);
            self.add(Topic::Disks, "disks", disks);
        } else {
            self.refuse(Topic::Disks, "node-exporter reports no filesystems here.");
        }
        if profile.may_have("node_network_receive_bytes_total") {
            let window = self.window();
            let of = |metric: &str| {
                let rate = format!("rate({metric}{{{DEVICES}}}[{window}])");
                format!("sum(max by (instance,device)({rate}) * {on_node})")
            };
            let network = union(&[
                (of("node_network_receive_bytes_total"), "received"),
                (of("node_network_transmit_bytes_total"), "sent"),
            ]);
            self.add(Topic::NodeNetwork, "node-network", network);
        } else {
            self.refuse(Topic::NodeNetwork, "node-exporter reports no network here.");
        }
    }
}
