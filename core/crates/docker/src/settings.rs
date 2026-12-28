//! What the Settings sheet edits — a container's memory limit, CPUs and
//! restart policy — checked as the engine checks them before `docker update`
//! is sent, so a mistake is said first.

use std::collections::BTreeMap;
use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

use crate::bytes;
use crate::commands::quote;
use crate::models::{ContainerState, ContainerSummary, EngineInfo};

/// Sizes as `docker run --memory` reads them: 1024-based, any case.
pub mod size {
    use super::*;

    pub const UNITS: [(&str, i64); 4] =
        [("t", 1 << 40), ("g", 1 << 30), ("m", 1 << 20), ("k", 1 << 10)];

    static PATTERN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"^(\d+(?:\.\d+)?)([kmgt]?)(?:i?b)?$").expect("a pattern of our own")
    });

    /// None when empty, unreadable, or not above zero. A comma reads as a
    /// decimal point (`1,5g`): it is what a Turkish or German Mac types.
    pub fn parse(text: &str) -> Option<i64> {
        let plain: String = text
            .to_lowercase()
            .chars()
            .filter(|it| !it.is_whitespace())
            .collect::<String>()
            .replace(',', ".");
        let found = PATTERN.captures(&plain)?;
        let number: f64 = found.get(1)?.as_str().parse().ok()?;
        let unit = found.get(2).map_or("", |it| it.as_str());
        let scale = UNITS.iter().find(|it| it.0 == unit).map_or(1, |it| it.1);
        let bytes = number * scale as f64;
        if !(bytes >= 1.0 && bytes < (i64::MAX / 2) as f64) {
            return None;
        }
        Some(bytes as i64)
    }

    /// As the field shows it and `docker update` takes it: the largest unit
    /// it is a whole number of, or one decimal of, else bytes.
    pub fn format(bytes: i64) -> String {
        for (suffix, unit) in UNITS {
            if bytes < unit {
                continue;
            }
            if bytes % unit == 0 {
                return format!("{}{suffix}", bytes / unit);
            }
            if let Some(tenfold) = bytes.checked_mul(10)
                && tenfold % unit == 0
            {
                return format!("{:.1}{suffix}", bytes as f64 / unit as f64);
            }
        }
        bytes.to_string()
    }
}

static NAME: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^[a-zA-Z0-9][a-zA-Z0-9_.-]+$").expect("a pattern of our own"));

/// None when Docker takes a container's name, else why not.
pub fn name_problem(name: &str) -> Option<&'static str> {
    (!NAME.is_match(name))
        .then_some("A container's name is two or more letters, digits, “_”, “.” or “-”, the first a letter or digit.")
}

/// A restart policy, as inspect says it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct RestartPolicy {
    #[serde(rename = "Name", default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(rename = "MaximumRetryCount", default, skip_serializing_if = "Option::is_none")]
    pub maximum_retry_count: Option<i64>,
}

/// Inspect's `HostConfig`, as far as the settings — and a database's
/// connection, by its network — read it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct HostConfig {
    #[serde(rename = "Memory", default)]
    pub memory: Option<i64>,
    #[serde(rename = "MemorySwap", default)]
    pub memory_swap: Option<i64>,
    #[serde(rename = "NanoCpus", default)]
    pub nano_cpus: Option<i64>,
    #[serde(rename = "CpuQuota", default)]
    pub cpu_quota: Option<i64>,
    #[serde(rename = "CpuPeriod", default)]
    pub cpu_period: Option<i64>,
    #[serde(rename = "RestartPolicy", default)]
    pub restart_policy: Option<RestartPolicy>,
    #[serde(rename = "AutoRemove", default)]
    pub auto_remove: Option<bool>,
    /// `host`, `none`, `container:<id>`, a network's name.
    #[serde(rename = "NetworkMode", default)]
    pub network_mode: Option<String>,
    /// `3000/tcp` → where it is published when it runs.
    #[serde(rename = "PortBindings", default)]
    pub port_bindings: Option<BTreeMap<String, Option<Vec<PortBinding>>>>,
    #[serde(rename = "PublishAllPorts", default)]
    pub publish_all_ports: Option<bool>,
}

/// One of a port's bindings: the host's address and port, either empty for
/// any.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct PortBinding {
    #[serde(rename = "HostIp", default)]
    pub host_ip: Option<String>,
    #[serde(rename = "HostPort", default)]
    pub host_port: Option<String>,
}

/// What inspect says a container has now.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Current {
    pub memory: i64,
    /// -1 is swap without a limit; 0 none set.
    pub memory_swap: i64,
    pub nano_cpus: i64,
    pub cpu_quota: i64,
    pub cpu_period: i64,
    /// `no` when inspect says nothing.
    pub restart: String,
    pub retries: i64,
    /// `--rm`: no restart policy can be given it.
    pub auto_remove: bool,
}

impl Current {
    pub fn of(host: Option<&HostConfig>) -> Current {
        let name = host
            .and_then(|it| it.restart_policy.as_ref())
            .and_then(|it| it.name.clone())
            .unwrap_or_default();
        Current {
            memory: host.and_then(|it| it.memory).unwrap_or(0),
            memory_swap: host.and_then(|it| it.memory_swap).unwrap_or(0),
            nano_cpus: host.and_then(|it| it.nano_cpus).unwrap_or(0),
            cpu_quota: host.and_then(|it| it.cpu_quota).unwrap_or(0),
            cpu_period: host.and_then(|it| it.cpu_period).unwrap_or(0),
            restart: if name.is_empty() { "no".to_owned() } else { name },
            retries: host
                .and_then(|it| it.restart_policy.as_ref())
                .and_then(|it| it.maximum_retry_count)
                .unwrap_or(0),
            auto_remove: host.and_then(|it| it.auto_remove).unwrap_or(false),
        }
    }

    /// Made with `--cpu-quota`: changed by its quota.
    pub fn by_quota(&self) -> bool {
        self.nano_cpus == 0 && (self.cpu_quota > 0 || self.cpu_period > 0)
    }

    /// The kernel's when none was given.
    pub fn period(&self) -> i64 {
        if self.cpu_period > 0 { self.cpu_period } else { 100_000 }
    }

    /// Its CPU limit in CPUs, either way it was given.
    pub fn cpus(&self) -> Option<f64> {
        if self.nano_cpus > 0 {
            return Some(self.nano_cpus as f64 / 1e9);
        }
        (self.cpu_quota > 0).then(|| self.cpu_quota as f64 / self.period() as f64)
    }
}

/// What `docker update` changes: only the fields given.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct ContainerUpdate {
    #[serde(rename = "Memory", skip_serializing_if = "Option::is_none")]
    pub memory: Option<i64>,
    #[serde(rename = "MemorySwap", skip_serializing_if = "Option::is_none")]
    pub memory_swap: Option<i64>,
    #[serde(rename = "NanoCpus", skip_serializing_if = "Option::is_none")]
    pub nano_cpus: Option<i64>,
    #[serde(rename = "CpuQuota", skip_serializing_if = "Option::is_none")]
    pub cpu_quota: Option<i64>,
    #[serde(rename = "RestartPolicy", skip_serializing_if = "Option::is_none")]
    pub restart_policy: Option<RestartPolicy>,
}

pub const RESTARTS: [&str; 4] = ["no", "always", "unless-stopped", "on-failure"];
/// moby's `linuxMinMemory`.
pub const LEAST_MEMORY: i64 = 6 << 20;
/// The most CPUs asked for when the engine hasn't said what it has.
pub const MOST_CPUS: i64 = 1024;

/// C's `%g`: six significant digits, never the locale's.
pub fn number(value: f64) -> String {
    if value == 0.0 {
        return if value.is_sign_negative() { "-0".to_owned() } else { "0".to_owned() };
    }
    if !value.is_finite() {
        return if value.is_nan() {
            "nan".to_owned()
        } else if value > 0.0 {
            "inf".to_owned()
        } else {
            "-inf".to_owned()
        };
    }
    let scientific = format!("{value:.5e}");
    let (mantissa, exponent) = scientific.split_once('e').unwrap_or((&scientific, "0"));
    let exponent: i32 = exponent.parse().unwrap_or(0);
    let trim = |text: String| -> String {
        if text.contains('.') {
            text.trim_end_matches('0').trim_end_matches('.').to_owned()
        } else {
            text
        }
    };
    if (-4..6).contains(&exponent) {
        let decimals = usize::try_from(5 - exponent).unwrap_or(0);
        trim(format!("{value:.decimals$}"))
    } else {
        format!(
            "{}e{}{:02}",
            trim(mantissa.to_owned()),
            if exponent < 0 { '-' } else { '+' },
            exponent.unsigned_abs()
        )
    }
}

/// Rounded half away from zero, held inside what an integer holds.
pub fn whole(value: f64) -> i64 {
    let bound = (i64::MAX / 2) as f64;
    if value.is_finite() { value.round().clamp(-bound, bound) as i64 } else { 0 }
}

pub fn nanos(cpus: f64) -> i64 {
    whole(cpus * 1e9)
}

pub fn quota(cpus: f64, period: i64) -> i64 {
    whole(cpus * period as f64)
}

/// The swap a new limit goes with: what it was, else twice the limit.
pub fn swap(memory: i64, current: &Current) -> i64 {
    let swap = current.memory_swap;
    if swap == -1 {
        return -1;
    }
    if current.memory > 0 {
        if swap == current.memory {
            return memory;
        }
        if swap == 2 * current.memory {
            return 2 * memory;
        }
        if swap > current.memory {
            return memory + (swap - current.memory);
        }
    }
    2 * memory
}

/// Swift's `Double(text)`.
fn swift_double(text: &str) -> Option<f64> {
    let lower = text.to_lowercase();
    let digits = lower.strip_prefix(['+', '-']).unwrap_or(&lower);
    if matches!(digits, "inf" | "infinity" | "nan") {
        return lower.parse().ok();
    }
    if digits.is_empty()
        || !digits.bytes().all(|it| it.is_ascii_digit() || matches!(it, b'.' | b'e' | b'+' | b'-'))
    {
        return None;
    }
    text.parse().ok()
}

fn blank(it: char) -> bool {
    it.is_whitespace()
        && !matches!(it, '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// The sheet: what the container has, and what is typed.
#[derive(Clone, Debug, PartialEq)]
pub struct ContainerSettings {
    pub id: String,
    pub name: String,
    pub project: Option<String>,
    pub service: Option<String>,
    pub running: bool,
    pub current: Current,
    pub engine_cpus: Option<i64>,
    pub engine_memory: Option<i64>,
    /// What a running one uses now.
    pub in_use: Option<i64>,
    /// As typed: `512m`, `1.5`; empty for no limit.
    pub memory: String,
    pub cpus: String,
    pub restart: String,
    pub retries: i64,
}

impl ContainerSettings {
    pub fn new(
        container: &ContainerSummary,
        host: Option<&HostConfig>,
        engine: Option<&EngineInfo>,
    ) -> ContainerSettings {
        let current = Current::of(host);
        ContainerSettings {
            id: container.id.clone(),
            name: container.name(),
            project: container.compose_project().map(str::to_owned),
            service: container.compose_service().map(str::to_owned),
            running: container.container_state() == ContainerState::Running,
            engine_cpus: engine.and_then(|it| it.ncpu),
            engine_memory: engine.and_then(|it| it.mem_total),
            in_use: None,
            memory: if current.memory > 0 { size::format(current.memory) } else { String::new() },
            cpus: current.cpus().map(number).unwrap_or_default(),
            restart: current.restart.clone(),
            retries: current.retries,
            current,
        }
    }

    fn memory_text(&self) -> &str {
        self.memory.trim_matches(blank)
    }

    fn cpu_text(&self) -> &str {
        self.cpus.trim_matches(blank)
    }

    pub fn memory_bytes(&self) -> Option<i64> {
        size::parse(self.memory_text())
    }

    pub fn cpu_count(&self) -> Option<f64> {
        swift_double(&self.cpu_text().replace(',', ".")).filter(|it| it.is_finite())
    }

    pub fn memory_changed(&self) -> bool {
        self.memory_bytes().is_some_and(|it| it != self.current.memory)
    }

    pub fn cpus_changed(&self) -> bool {
        let Some(count) = self.cpu_count() else { return false };
        if self.current.by_quota() {
            quota(count, self.current.period()) != self.current.cpu_quota
        } else {
            nanos(count) != self.current.nano_cpus
        }
    }

    pub fn restart_changed(&self) -> bool {
        self.restart != self.current.restart
            || (self.restart == "on-failure" && self.retries != self.current.retries)
    }

    pub fn changed(&self) -> bool {
        self.memory_changed() || self.cpus_changed() || self.restart_changed()
    }

    /// What the engine would refuse, said first.
    pub fn problem(&self) -> Option<String> {
        let memory = self.memory_text();
        if !memory.is_empty() {
            let Some(bytes) = self.memory_bytes() else {
                return Some(format!("“{memory}” isn't a size Docker reads: 512m, 2g."));
            };
            if bytes < LEAST_MEMORY {
                return Some("Docker's least is 6m.".to_owned());
            }
        } else if self.current.memory > 0 {
            return Some(format!(
                "Docker can change a memory limit but not take one away{}",
                self.engine_memory.map_or(".".to_owned(), |it| format!(
                    " — the most it can be is the engine's {}.",
                    bytes::string(it, true)
                ))
            ));
        }
        let cpus = self.cpu_text();
        if !cpus.is_empty() {
            let Some(count) = self.cpu_count() else {
                return Some(format!("“{cpus}” isn't a number of CPUs: 0.5, 2."));
            };
            if count < 0.01 {
                return Some("The least is 0.01 of a CPU.".to_owned());
            }
            if let Some(all) = self.engine_cpus
                && count > all as f64
            {
                return Some(format!(
                    "The engine has {all} CPU{}: {all} at most.",
                    if all == 1 { "" } else { "s" }
                ));
            }
            if count > MOST_CPUS as f64 {
                return Some(format!(
                    "“{cpus}” is more CPUs than a machine has: {MOST_CPUS} at most."
                ));
            }
        } else if self.current.cpus().is_some() {
            return Some(format!(
                "Docker can change a CPU limit but not take one away{}",
                self.engine_cpus.map_or(".".to_owned(), |it| format!(
                    " — the most is {it}, all the engine has."
                ))
            ));
        }
        if !RESTARTS.contains(&self.restart.as_str()) {
            return Some(format!(
                "“{}” isn't a restart policy: no, always, unless-stopped or on-failure.",
                self.restart
            ));
        }
        if self.retries < 0 {
            return Some("On failure, it tries again 0 or more times.".to_owned());
        }
        if self.restart_changed() && self.current.auto_remove {
            return Some(
                "It was run with --rm: Docker gives such a container no restart policy.".to_owned(),
            );
        }
        None
    }

    /// A limit under what it uses now.
    pub fn caution(&self) -> Option<String> {
        let (in_use, bytes) = (self.in_use?, self.memory_bytes()?);
        (bytes < in_use).then(|| {
            format!(
                "It uses {} now: under that, its processes are killed for memory.",
                bytes::string(in_use, true)
            )
        })
    }

    /// What goes to the engine: only what changed; None when there is a
    /// problem or nothing changed.
    pub fn update(&self) -> Option<ContainerUpdate> {
        if self.problem().is_some() {
            return None;
        }
        let mut change = ContainerUpdate::default();
        if self.memory_changed()
            && let Some(bytes) = self.memory_bytes()
        {
            change.memory = Some(bytes);
            change.memory_swap = Some(swap(bytes, &self.current));
        }
        if self.cpus_changed()
            && let Some(count) = self.cpu_count()
        {
            if self.current.by_quota() {
                change.cpu_quota = Some(quota(count, self.current.period()));
            } else {
                change.nano_cpus = Some(nanos(count));
            }
        }
        if self.restart_changed() {
            change.restart_policy = Some(RestartPolicy {
                name: Some(self.restart.clone()),
                maximum_retry_count: Some(if self.restart == "on-failure" {
                    self.retries
                } else {
                    0
                }),
            });
        }
        (change != ContainerUpdate::default()).then_some(change)
    }

    /// The same change as `docker update` would make it.
    pub fn line(&self, prefix: &str) -> String {
        let mut words: Vec<String> = vec!["docker".to_owned(), "update".to_owned()];
        if self.memory_changed()
            && let Some(bytes) = self.memory_bytes()
        {
            let swap = swap(bytes, &self.current);
            words.extend([
                "--memory".to_owned(),
                size::format(bytes),
                "--memory-swap".to_owned(),
                if swap == -1 { "-1".to_owned() } else { size::format(swap) },
            ]);
        }
        if self.cpus_changed()
            && let Some(count) = self.cpu_count()
        {
            if self.current.by_quota() {
                words.extend([
                    "--cpu-quota".to_owned(),
                    quota(count, self.current.period()).to_string(),
                ]);
            } else {
                words.extend(["--cpus".to_owned(), number(count)]);
            }
        }
        if self.restart_changed() {
            let policy = if self.restart == "on-failure" && self.retries > 0 {
                format!("on-failure:{}", self.retries)
            } else {
                self.restart.clone()
            };
            words.extend(["--restart".to_owned(), policy]);
        }
        words.push(quote(&self.name));
        format!("{prefix}{}", words.join(" "))
    }

    /// What changed, as the page says it.
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        if self.memory_changed()
            && let Some(bytes) = self.memory_bytes()
        {
            parts.push(format!("memory {}", bytes::string(bytes, true)));
        }
        if self.cpus_changed()
            && let Some(count) = self.cpu_count()
        {
            parts.push(if count == 1.0 {
                "1 CPU".to_owned()
            } else {
                format!("{} CPUs", number(count))
            });
        }
        if self.restart_changed() {
            parts.push(restart_words(&self.restart, self.retries));
        }
        parts.join(", ")
    }
}

pub fn restart_words(policy: &str, retries: i64) -> String {
    match policy {
        "always" => "always restarts".to_owned(),
        "unless-stopped" => "restarts unless stopped".to_owned(),
        "on-failure" => format!(
            "restarts on failure{}",
            match retries {
                1 => ", once at most".to_owned(),
                2.. => format!(", {retries} times at most"),
                _ => String::new(),
            }
        ),
        _ => "doesn't restart".to_owned(),
    }
}
