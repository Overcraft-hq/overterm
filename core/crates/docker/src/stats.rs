//! A container's use from its stats samples, as `docker stats` works it out,
//! and its published ports once each.

use std::collections::{BTreeMap, HashMap, HashSet};

use serde::{Deserialize, Serialize};

use crate::bytes;
use crate::models::Port;

/// `GET /containers/{id}/stats`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct StatsSample {
    #[serde(default)]
    pub read: Option<String>,
    #[serde(default)]
    pub cpu_stats: Option<Cpu>,
    #[serde(default)]
    pub precpu_stats: Option<Cpu>,
    #[serde(default)]
    pub memory_stats: Option<Memory>,
    #[serde(default)]
    pub networks: Option<BTreeMap<String, NetworkIo>>,
    #[serde(default)]
    pub blkio_stats: Option<BlockIo>,
    #[serde(default)]
    pub pids_stats: Option<Pids>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cpu {
    #[serde(default)]
    pub cpu_usage: Option<CpuUsage>,
    #[serde(default)]
    pub system_cpu_usage: Option<i64>,
    #[serde(default)]
    pub online_cpus: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct CpuUsage {
    #[serde(default)]
    pub total_usage: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Memory {
    #[serde(default)]
    pub usage: Option<i64>,
    #[serde(default)]
    pub limit: Option<i64>,
    #[serde(default)]
    pub stats: Option<HashMap<String, i64>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct NetworkIo {
    #[serde(default)]
    pub rx_bytes: Option<i64>,
    #[serde(default)]
    pub tx_bytes: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockIo {
    #[serde(default)]
    pub io_service_bytes_recursive: Option<Vec<BlockIoEntry>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct BlockIoEntry {
    #[serde(default)]
    pub op: Option<String>,
    #[serde(default)]
    pub value: Option<i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pids {
    #[serde(default)]
    pub current: Option<i64>,
}

impl StatsSample {
    /// One sample of the stream, or None for what isn't one: an object, as
    /// Swift's decoder wants (serde would take `[]` for a struct whose every
    /// field may be missing).
    pub fn parse(text: &[u8]) -> Option<StatsSample> {
        let value: serde_json::Value = serde_json::from_slice(text).ok()?;
        if !value.is_object() {
            return None;
        }
        serde_json::from_value(value).ok()
    }
}

/// A container's use, worked out from one stats sample.
#[derive(Clone, Debug, PartialEq)]
pub struct Usage {
    /// Percent of one CPU (200 is two CPUs flat out), as `docker stats`.
    pub cpu_percent: f64,
    pub memory_bytes: i64,
    pub memory_limit: i64,
    pub network_in: i64,
    pub network_out: i64,
    pub disk_read: i64,
    pub disk_write: i64,
    pub processes: i64,
}

fn total(cpu: Option<&Cpu>) -> i64 {
    cpu.and_then(|cpu| cpu.cpu_usage.as_ref()).and_then(|usage| usage.total_usage).unwrap_or(0)
}

fn system(cpu: Option<&Cpu>) -> i64 {
    cpu.and_then(|cpu| cpu.system_cpu_usage).unwrap_or(0)
}

impl Usage {
    /// CPU: the container's share of the change since the sample before
    /// (`precpu_stats`), times the CPUs. Memory: the usage less the page
    /// cache (`inactive_file` on cgroup v2, `cache` on v1).
    pub fn of(sample: &StatsSample) -> Usage {
        let (now, before) = (sample.cpu_stats.as_ref(), sample.precpu_stats.as_ref());
        let cpu = total(now).wrapping_sub(total(before)) as f64;
        let system = system(now).wrapping_sub(system(before)) as f64;
        let cpus = now.and_then(|cpu| cpu.online_cpus).unwrap_or(1) as f64;
        let cpu_percent = if system > 0.0 && cpu > 0.0 { cpu / system * cpus * 100.0 } else { 0.0 };
        let memory = sample.memory_stats.as_ref();
        let stats = memory.and_then(|memory| memory.stats.as_ref());
        let cache = stats
            .and_then(|stats| {
                stats
                    .get("inactive_file")
                    .or(stats.get("total_inactive_file"))
                    .or(stats.get("cache"))
            })
            .copied()
            .unwrap_or(0);
        let networks = sample.networks.iter().flatten().map(|(_, io)| io);
        let io = sample
            .blkio_stats
            .as_ref()
            .and_then(|io| io.io_service_bytes_recursive.as_deref())
            .unwrap_or_default();
        let disk = |op: &str| {
            io.iter()
                .filter(|entry| entry.op.as_ref().is_some_and(|it| it.to_lowercase() == op))
                .map(|entry| entry.value.unwrap_or(0))
                .fold(0_i64, i64::wrapping_add)
        };
        Usage {
            cpu_percent,
            memory_bytes: memory
                .and_then(|memory| memory.usage)
                .unwrap_or(0)
                .wrapping_sub(cache)
                .max(0),
            memory_limit: memory.and_then(|memory| memory.limit).unwrap_or(0),
            network_in: networks
                .clone()
                .map(|io| io.rx_bytes.unwrap_or(0))
                .fold(0, i64::wrapping_add),
            network_out: networks.map(|io| io.tx_bytes.unwrap_or(0)).fold(0, i64::wrapping_add),
            disk_read: disk("read"),
            disk_write: disk("write"),
            processes: sample.pids_stats.as_ref().and_then(|pids| pids.current).unwrap_or(0),
        }
    }

    /// Against an earlier read's CPU rather than the sample's own
    /// `precpu_stats` — what a one-shot read needs.
    pub fn since(sample: &StatsSample, earlier: &Cpu) -> Usage {
        let mut paired = sample.clone();
        paired.precpu_stats = Some(earlier.clone());
        Usage::of(&paired)
    }

    /// A project's, or a block's: its containers' use added up. No limit:
    /// theirs aren't one.
    pub fn sum(usages: &[Usage]) -> Option<Usage> {
        if usages.is_empty() {
            return None;
        }
        let add = |field: fn(&Usage) -> i64| usages.iter().map(field).fold(0, i64::wrapping_add);
        Some(Usage {
            cpu_percent: usages.iter().fold(0.0, |sum, usage| sum + usage.cpu_percent),
            memory_bytes: add(|usage| usage.memory_bytes),
            memory_limit: 0,
            network_in: add(|usage| usage.network_in),
            network_out: add(|usage| usage.network_out),
            disk_read: add(|usage| usage.disk_read),
            disk_write: add(|usage| usage.disk_write),
            processes: add(|usage| usage.processes),
        })
    }

    pub fn memory_percent(&self) -> f64 {
        if self.memory_limit > 0 {
            self.memory_bytes as f64 / self.memory_limit as f64 * 100.0
        } else {
            0.0
        }
    }

    /// The list's cell: `12.5%`, from 100 whole (`250%`).
    pub fn cpu_label(&self) -> String {
        if self.cpu_percent >= 99.95 {
            format!("{:.0}%", self.cpu_percent)
        } else {
            format!("{:.1}%", self.cpu_percent)
        }
    }

    pub fn memory_label(&self) -> String {
        bytes::string(self.memory_bytes, true)
    }

    /// Within a tenth of its limit: the kernel kills it there.
    pub fn near_memory_limit(&self) -> bool {
        self.memory_limit > 0 && self.memory_percent() >= 90.0
    }
}

/// One-shot reads carry no `precpu_stats`: a container's CPU is its read set
/// against the one before it.
#[derive(Clone, Debug, Default)]
pub struct UsageReadings {
    last: HashMap<String, Cpu>,
}

impl UsageReadings {
    pub fn new() -> UsageReadings {
        UsageReadings::default()
    }

    /// Read once, waiting for its second.
    pub fn has(&self, id: &str) -> bool {
        self.last.contains_key(id)
    }

    /// Its use since the read before — None for its first read, after a
    /// restart (its counter went back), or for an empty read (it stopped;
    /// forgotten).
    pub fn add(&mut self, sample: &StatsSample, id: &str) -> Option<Usage> {
        let Some(cpu) =
            sample.cpu_stats.clone().filter(|cpu| cpu.system_cpu_usage.unwrap_or(0) > 0)
        else {
            self.last.remove(id);
            return None;
        };
        let earlier = self.last.insert(id.to_owned(), cpu.clone())?;
        if total(Some(&cpu)) < total(Some(&earlier)) || system(Some(&cpu)) <= system(Some(&earlier))
        {
            return None;
        }
        Some(Usage::since(sample, &earlier))
    }

    /// Only these are kept: the rest stopped or went.
    pub fn keep(&mut self, ids: &HashSet<String>) {
        self.last.retain(|id, _| ids.contains(id));
    }
}

/// A container's published port, once: the engine lists a port twice, for
/// IPv4 and IPv6.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct PublishedPort {
    pub host_port: i64,
    pub container_port: i64,
    pub proto: String,
    /// The host address it is bound to, when it isn't every address.
    pub host_ip: Option<String>,
    /// The engine's host when it isn't this computer.
    pub remote_host: Option<String>,
}

impl PublishedPort {
    /// Where it is reached from here: localhost unless bound elsewhere; a
    /// remote engine's host — None when bound to that host's own loopback.
    pub fn address(&self) -> Option<String> {
        let Some(remote) = &self.remote_host else {
            return Some(self.host_ip.clone().unwrap_or_else(|| "localhost".to_owned()));
        };
        let Some(ip) = &self.host_ip else { return Some(remote.clone()) };
        (!matches!(ip.as_str(), "127.0.0.1" | "::1")).then(|| ip.clone())
    }

    /// Where to open it.
    pub fn url(&self) -> Option<String> {
        let address = self.address()?;
        let host = if address.contains(':') { format!("[{address}]") } else { address };
        Some(format!("http://{host}:{}", self.host_port))
    }

    pub fn label(&self) -> String {
        let proto = if self.proto == "tcp" { String::new() } else { format!("/{}", self.proto) };
        format!("{}→{}{proto}", self.host_port, self.container_port)
    }

    /// As an agent is told it: `localhost:8080→80`.
    pub fn spoken(&self) -> String {
        format!(
            "{}:{}→{}",
            self.address().unwrap_or_else(|| "the host's loopback".to_owned()),
            self.host_port,
            self.container_port
        )
    }

    pub fn of(ports: &[Port], remote_host: Option<&str>) -> Vec<PublishedPort> {
        let mut by_port: HashMap<String, PublishedPort> = HashMap::new();
        for port in ports {
            let Some(host) = port.public_port else { continue };
            let ip = port.ip.clone().filter(|ip| !matches!(ip.as_str(), "0.0.0.0" | "::" | ""));
            let candidate = PublishedPort {
                host_port: host,
                container_port: port.private_port,
                proto: port.kind.clone(),
                host_ip: ip,
                remote_host: remote_host.map(str::to_owned),
            };
            let key = format!("{host}/{}", port.kind);
            // Bound to every address wins; else IPv4's address over IPv6's.
            if let Some(kept) = by_port.get(&key)
                && (kept.host_ip.is_none()
                    || candidate.host_ip.as_ref().is_some_and(|ip| ip.contains(':')))
            {
                continue;
            }
            by_port.insert(key, candidate);
        }
        let mut ports: Vec<PublishedPort> = by_port.into_values().collect();
        ports.sort_by(|a, b| {
            (a.host_port, a.container_port, &a.proto).cmp(&(
                b.host_port,
                b.container_port,
                &b.proto,
            ))
        });
        ports
    }
}
