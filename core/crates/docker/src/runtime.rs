//! Which engine is answering: what its socket and its `/info` say. The engine
//! bar names it, says whether it is up while the socket is silent, and knows
//! how to start and stop it.

use serde_json::Value;

use crate::endpoint::{Address, Endpoint};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Runtime {
    DockerDesktop,
    OrbStack,
    Colima,
    RancherDesktop,
    Podman,
    Engine,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    Start,
    Stop,
    Restart,
}

impl Action {
    pub fn word(self) -> &'static str {
        match self {
            Action::Start => "start",
            Action::Stop => "stop",
            Action::Restart => "restart",
        }
    }
}

/// What the runtime says of itself, asked only while its socket is silent.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Status {
    Running,
    Starting,
    Stopped,
    /// Docker Desktop's Resource Saver: the engine wakes on the first call.
    Paused,
    Unknown,
}

fn status_word(word: &str) -> Status {
    match word.to_lowercase().as_str() {
        "running" | "started" => Status::Running,
        "starting" | "start" | "initializing" | "booting" => Status::Starting,
        "stopped" | "stopping" | "exited" | "stop" => Status::Stopped,
        "paused" => Status::Paused,
        _ => Status::Unknown,
    }
}

impl Runtime {
    pub fn key(self) -> &'static str {
        match self {
            Runtime::DockerDesktop => "dockerDesktop",
            Runtime::OrbStack => "orbStack",
            Runtime::Colima => "colima",
            Runtime::RancherDesktop => "rancherDesktop",
            Runtime::Podman => "podman",
            Runtime::Engine => "engine",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Runtime::DockerDesktop => "Docker Desktop",
            Runtime::OrbStack => "OrbStack",
            Runtime::Colima => "Colima",
            Runtime::RancherDesktop => "Rancher Desktop",
            Runtime::Podman => "Podman",
            Runtime::Engine => "Docker Engine",
        }
    }

    /// From the socket's path, the context's name and `/info`'s
    /// OperatingSystem. A remote engine is an engine.
    pub fn of(endpoint: &Endpoint, operating_system: Option<&str>) -> Runtime {
        if endpoint.remote_host().is_some() {
            return Runtime::Engine;
        }
        let os = operating_system.unwrap_or("").to_lowercase();
        let path = match &endpoint.address {
            Address::Unix(path) => path.to_lowercase(),
            _ => String::new(),
        };
        let context = endpoint.context.as_deref().unwrap_or("").to_lowercase();
        if os.contains("docker desktop")
            || path.contains("/.docker/run/")
            || context == "desktop-linux"
        {
            Runtime::DockerDesktop
        } else if os.contains("orbstack") || path.contains("/.orbstack/") || context == "orbstack" {
            Runtime::OrbStack
        } else if path.contains("/.colima/") || context.starts_with("colima") {
            Runtime::Colima
        } else if path.contains("/.rd/") || context == "rancher-desktop" {
            Runtime::RancherDesktop
        } else if path.contains("podman") || context.contains("podman") {
            Runtime::Podman
        } else {
            Runtime::Engine
        }
    }

    /// `colima-work` → work; Colima's default profile's context is `colima`.
    pub fn colima_profile(context: Option<&str>) -> Option<&str> {
        context?.strip_prefix("colima-")
    }

    /// What starts it, stops it and restarts it, as commands run in a
    /// terminal tab. None where there is no command.
    pub fn command(self, action: Action, context: Option<&str>) -> Option<String> {
        let profile =
            Self::colima_profile(context).map(|it| format!(" --profile {it}")).unwrap_or_default();
        let word = action.word();
        Some(match (self, action) {
            (Runtime::DockerDesktop, _) => format!("docker desktop {word}"),
            (Runtime::OrbStack, _) => format!("orb {word}"),
            (Runtime::Colima, _) => format!("colima {word}{profile}"),
            (Runtime::Podman, Action::Start) => "podman machine start".to_owned(),
            (Runtime::Podman, Action::Stop) => "podman machine stop".to_owned(),
            (Runtime::Podman, Action::Restart) => {
                "podman machine stop && podman machine start".to_owned()
            }
            (Runtime::RancherDesktop, Action::Start) => "rdctl start".to_owned(),
            (Runtime::RancherDesktop, Action::Stop) => "rdctl shutdown".to_owned(),
            (Runtime::RancherDesktop, Action::Restart) => {
                "rdctl shutdown && rdctl start".to_owned()
            }
            (Runtime::Engine, _) => return None,
        })
    }

    /// The rest of what the runtime's own CLI does for it.
    pub fn extras(self, context: Option<&str>) -> Vec<(String, String)> {
        let profile =
            Self::colima_profile(context).map(|it| format!(" --profile {it}")).unwrap_or_default();
        let pairs: Vec<(&str, String)> = match self {
            Runtime::DockerDesktop => vec![
                ("Check for Updates", "docker desktop update --check-only".to_owned()),
                ("Update Docker Desktop", "docker desktop update".to_owned()),
                ("Kubernetes Status", "docker desktop kubernetes status".to_owned()),
                ("Diagnose", "docker desktop diagnose".to_owned()),
                ("Docker Desktop's Logs", "docker desktop logs".to_owned()),
            ],
            Runtime::OrbStack => {
                vec![
                    ("OrbStack's Status", "orb status".to_owned()),
                    ("OrbStack's Logs", "orb logs".to_owned()),
                ]
            }
            Runtime::Colima => vec![
                ("Colima's Status", format!("colima status{profile}")),
                ("Colima's Profiles", "colima list".to_owned()),
            ],
            Runtime::Podman => vec![("Podman Machines", "podman machine list".to_owned())],
            Runtime::RancherDesktop => vec![
                ("Rancher Desktop's Settings", "rdctl list-settings".to_owned()),
                ("Rancher Desktop's Version", "rdctl version".to_owned()),
            ],
            Runtime::Engine => Vec::new(),
        };
        pairs.into_iter().map(|(title, command)| (title.to_owned(), command)).collect()
    }

    /// Where the engine's own settings live as its runtime keeps them,
    /// relative to the home folder.
    pub fn config_file(self, context: Option<&str>) -> Option<String> {
        match self {
            Runtime::DockerDesktop => Some(".docker/daemon.json".to_owned()),
            Runtime::OrbStack => Some(".orbstack/config/docker.json".to_owned()),
            Runtime::Colima => Some(format!(
                ".colima/{}/colima.yaml",
                Self::colima_profile(context).unwrap_or("default")
            )),
            Runtime::RancherDesktop | Runtime::Podman | Runtime::Engine => None,
        }
    }

    /// The tool and its arguments that ask whether it is up.
    pub fn status_command(self, context: Option<&str>) -> Option<(&'static str, Vec<String>)> {
        let words = |words: &[&str]| words.iter().map(|it| (*it).to_owned()).collect::<Vec<_>>();
        Some(match self {
            Runtime::DockerDesktop => ("docker", words(&["desktop", "status", "--format", "json"])),
            Runtime::OrbStack => ("orb", words(&["status"])),
            Runtime::Colima => {
                let mut arguments = words(&["status", "--json"]);
                if let Some(profile) = Self::colima_profile(context) {
                    arguments.extend(["--profile".to_owned(), profile.to_owned()]);
                }
                ("colima", arguments)
            }
            Runtime::Podman => ("podman", words(&["machine", "inspect", "--format", "{{.State}}"])),
            Runtime::RancherDesktop => ("rdctl", words(&["api", "/v1/backend_state"])),
            Runtime::Engine => return None,
        })
    }

    /// What that command printed. Colima prints JSON only while running.
    pub fn status(self, output: &str) -> Status {
        let text = output.trim();
        let object = || serde_json::from_str::<Value>(text).ok().filter(Value::is_object);
        match self {
            Runtime::DockerDesktop => {
                let Some(json) = object() else { return Status::Unknown };
                if json.get("PauseType").and_then(Value::as_str).is_some_and(|it| !it.is_empty()) {
                    return Status::Paused;
                }
                status_word(json.get("Status").and_then(Value::as_str).unwrap_or(""))
            }
            Runtime::Colima => {
                if object().is_some() {
                    Status::Running
                } else {
                    Status::Stopped
                }
            }
            Runtime::OrbStack | Runtime::Podman => {
                status_word(text.split('\n').find(|it| !it.is_empty()).unwrap_or(""))
            }
            Runtime::RancherDesktop => {
                let Some(state) = object()
                    .and_then(|it| it.get("vmState").and_then(Value::as_str).map(str::to_owned))
                else {
                    return Status::Unknown;
                };
                match state.as_str() {
                    "DISABLED" => Status::Running,
                    "ERROR" => Status::Unknown,
                    _ => status_word(&state),
                }
            }
            Runtime::Engine => Status::Unknown,
        }
    }
}
