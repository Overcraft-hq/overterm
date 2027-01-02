//! A container's inspect, typed as far as Overterm reads it: what a commit
//! leaves out (`commit::plan`), and later what an agent is told of it.
//! Swift's `ContainerDetail`; every field but the id may be missing.

use std::collections::BTreeMap;

use serde::Deserialize;

use crate::models::MountPoint;
use crate::settings::HostConfig;

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct ContainerDetail {
    #[serde(rename = "Id")]
    pub id: String,
    #[serde(rename = "Name", default)]
    pub name: String,
    #[serde(rename = "Created", default)]
    pub created: Option<String>,
    #[serde(rename = "Image", default)]
    pub image: Option<String>,
    #[serde(rename = "RestartCount", default)]
    pub restart_count: Option<i64>,
    #[serde(rename = "Platform", default)]
    pub platform: Option<String>,
    #[serde(rename = "State", default)]
    pub state: StateDetail,
    #[serde(rename = "Config", default)]
    pub config: Config,
    #[serde(rename = "HostConfig", default)]
    pub host_config: Option<HostConfig>,
    #[serde(rename = "Mounts", default)]
    pub mounts: Option<Vec<MountPoint>>,
    #[serde(rename = "NetworkSettings", default)]
    pub network_settings: Option<NetworkSettings>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct NetworkSettings {
    #[serde(rename = "Networks", default)]
    pub networks: Option<BTreeMap<String, NetworkEndpoint>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct NetworkEndpoint {
    #[serde(rename = "IPAddress", default)]
    pub ip_address: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct StateDetail {
    #[serde(rename = "Status", default)]
    pub status: String,
    #[serde(rename = "Running", default)]
    pub running: Option<bool>,
    #[serde(rename = "Paused", default)]
    pub paused: Option<bool>,
    #[serde(rename = "Restarting", default)]
    pub restarting: Option<bool>,
    #[serde(rename = "OOMKilled", default)]
    pub oom_killed: Option<bool>,
    #[serde(rename = "Dead", default)]
    pub dead: Option<bool>,
    #[serde(rename = "Pid", default)]
    pub pid: Option<i64>,
    #[serde(rename = "ExitCode", default)]
    pub exit_code: Option<i64>,
    #[serde(rename = "Error", default)]
    pub error: Option<String>,
    #[serde(rename = "StartedAt", default)]
    pub started_at: Option<String>,
    #[serde(rename = "FinishedAt", default)]
    pub finished_at: Option<String>,
    #[serde(rename = "Health", default)]
    pub health: Option<Health>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Health {
    #[serde(rename = "Status", default)]
    pub status: Option<String>,
    #[serde(rename = "FailingStreak", default)]
    pub failing_streak: Option<i64>,
    #[serde(rename = "Log", default)]
    pub log: Option<Vec<Probe>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Probe {
    #[serde(rename = "Start", default)]
    pub start: Option<String>,
    #[serde(rename = "End", default)]
    pub end: Option<String>,
    #[serde(rename = "ExitCode", default)]
    pub exit_code: Option<i64>,
    #[serde(rename = "Output", default)]
    pub output: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct Config {
    #[serde(rename = "Image", default)]
    pub image: Option<String>,
    #[serde(rename = "Env", default)]
    pub env: Option<Vec<String>>,
    #[serde(rename = "Cmd", default)]
    pub cmd: Option<Vec<String>>,
    #[serde(rename = "Entrypoint", default)]
    pub entrypoint: Option<Vec<String>>,
    #[serde(rename = "WorkingDir", default)]
    pub working_dir: Option<String>,
    #[serde(rename = "User", default)]
    pub user: Option<String>,
    #[serde(rename = "Labels", default)]
    pub labels: Option<BTreeMap<String, String>>,
    #[serde(rename = "Tty", default)]
    pub tty: Option<bool>,
    #[serde(rename = "Hostname", default)]
    pub hostname: Option<String>,
    #[serde(rename = "Healthcheck", default)]
    pub healthcheck: Option<HealthConfig>,
    /// `3000/tcp` → `{}`.
    #[serde(rename = "ExposedPorts", default)]
    pub exposed_ports: Option<BTreeMap<String, serde_json::Value>>,
}

/// The image's or the run's health check; durations in nanoseconds.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct HealthConfig {
    #[serde(rename = "Test", default)]
    pub test: Option<Vec<String>>,
    #[serde(rename = "Interval", default)]
    pub interval: Option<i64>,
    #[serde(rename = "Timeout", default)]
    pub timeout: Option<i64>,
    #[serde(rename = "Retries", default)]
    pub retries: Option<i64>,
    #[serde(rename = "StartPeriod", default)]
    pub start_period: Option<i64>,
}

impl ContainerDetail {
    /// Its env as pairs: `KEY=value`, a key alone with an empty value.
    pub fn env(&self) -> Vec<(String, String)> {
        let env = self.config.env.as_deref().unwrap_or_default();
        env.iter()
            .map(|entry| match entry.split_once('=') {
                Some((key, value)) => (key.to_owned(), value.to_owned()),
                None => (entry.clone(), String::new()),
            })
            .collect()
    }
}
