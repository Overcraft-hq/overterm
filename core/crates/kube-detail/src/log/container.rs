//! A pod's containers, as they are picked for their logs.

use serde_json::Value;

use super::named;
use crate::object::{count, each, text};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Role {
    Container,
    Init,
    Ephemeral,
}

impl Role {
    pub fn title(self) -> &'static str {
        match self {
            Self::Container => "",
            Self::Init => "init",
            Self::Ephemeral => "ephemeral",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Now {
    Running,
    Waiting(String),
    Ended { reason: String, code: i64 },
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Container {
    pub name: String,
    pub role: Role,
    pub restarts: i64,
    pub now: Now,
    /// How the instance before this one ended.
    pub last: Option<String>,
}

impl Container {
    /// Whether there was an instance before, whose log is kept.
    pub fn has_previous(&self) -> bool {
        self.restarts > 0 || self.last.is_some()
    }
}

/// The containers, those that ran before them, and those that were put in later.
pub fn containers(pod: &Value) -> Vec<Container> {
    let mut all = Vec::<Container>::new();
    for (role, key, statuses) in [
        (Role::Container, "containers", "containerStatuses"),
        (Role::Init, "initContainers", "initContainerStatuses"),
        (Role::Ephemeral, "ephemeralContainers", "ephemeralContainerStatuses"),
    ] {
        for name in each(&pod["spec"][key]).filter_map(|it| text(&it["name"])) {
            if all.iter().any(|it| it.name == name) {
                continue;
            }
            let none = Value::Null;
            let status = each(&pod["status"][statuses]).find(|it| it["name"] == name);
            let status = status.unwrap_or(&none);
            let reason = |it: &Value, or: &str| text(&it["reason"]).unwrap_or(or).to_owned();
            let state = &status["state"];
            let now = if !state["running"].is_null() {
                Now::Running
            } else if state["terminated"].is_object() {
                let ended = &state["terminated"];
                Now::Ended { reason: reason(ended, "Terminated"), code: count(&ended["exitCode"]) }
            } else if state["waiting"].is_object() {
                Now::Waiting(reason(&state["waiting"], "Waiting"))
            } else {
                Now::Unknown
            };
            let last = &status["lastState"]["terminated"];
            let last = last.is_object().then(|| {
                format!("{} (exit {})", reason(last, "Terminated"), count(&last["exitCode"]))
            });
            let restarts = count(&status["restartCount"]);
            all.push(Container { name: name.into(), role, restarts, now, last });
        }
    }
    all
}

/// The one that `kubectl logs` takes.
pub fn default_container(pod: &Value) -> Option<String> {
    let all = containers(pod);
    let default = named(pod, "kubectl.kubernetes.io/default-container");
    let is_it = |it: &&Container| it.role == Role::Container && Some(&*it.name) == default;
    all.iter().find(is_it).or(all.first()).map(|it| it.name.clone())
}

/// Whether a log that ended goes on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) enum Resume {
    Follow,
    Wait(String),
    Stop(String),
}

pub(super) const GONE: &str = "The pod is gone: its log ends here.";
pub(super) const STARTING: &str = "Waiting for the container to start…";

impl Resume {
    pub fn of(pod: &Value, container: &str) -> Self {
        let Some(it) = containers(pod).into_iter().find(|it| it.name == container) else {
            return Self::Stop(format!("The pod has no container {container} any more."));
        };
        let is_going = !pod["metadata"]["deletionTimestamp"].is_null();
        match it.now {
            Now::Running => Self::Follow,
            Now::Ended { reason, code } => {
                let is_over =
                    matches!(pod["status"]["phase"].as_str(), Some("Succeeded" | "Failed"));
                let is_again = match text(&pod["spec"]["restartPolicy"]).unwrap_or("Always") {
                    "Always" => true,
                    "OnFailure" => code != 0,
                    _ => false,
                };
                if is_again && !is_going && !is_over && it.role == Role::Container {
                    let ended = format!("The container ended ({reason}, exit {code})");
                    Self::Wait(format!("{ended}: waiting for it to start again…"))
                } else {
                    Self::Stop(format!("The container ended: {reason} (exit {code})."))
                }
            }
            _ if is_going => Self::Stop("The pod is being deleted.".into()),
            Now::Waiting(why) => {
                Self::Wait(format!("Waiting for the container to start again ({why})…"))
            }
            Now::Unknown => Self::Wait(STARTING.into()),
        }
    }
}
