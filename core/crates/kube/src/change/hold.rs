//! What of an object keeps it from going on while it is set, and nothing else of it: a
//! Deployment's `paused`, a CronJob's `suspend`, a node's `unschedulable`, and the `suspend` of
//! what Flux deploys by.

use std::collections::BTreeMap;

use overterm_kube_rows::kind::Kind;
use serde_json::Value;
use serde_json::value::RawValue;

use super::{Act, Steer};

/// What is held.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Hold {
    /// A Deployment's rollouts.
    Rollout,
    /// A CronJob's schedule.
    Schedule,
    /// New pods, from a node.
    Node,
    /// What Flux does by one of its objects.
    Flux,
}

impl Hold {
    pub fn of(kind: &Kind) -> Option<Self> {
        match (&*kind.group, &*kind.resource) {
            ("apps", "deployments") => Some(Self::Rollout),
            ("batch", "cronjobs") => Some(Self::Schedule),
            ("", "nodes") => Some(Self::Node),
            _ if Steer::Reconcile.is_for(kind) => Some(Self::Flux),
            _ => None,
        }
    }

    pub(super) fn act(self) -> Act {
        match self {
            Self::Rollout | Self::Schedule | Self::Flux => Act::Pause,
            Self::Node => Act::Cordon,
        }
    }

    pub(super) fn field(self) -> &'static str {
        match self {
            Self::Rollout => "paused",
            Self::Schedule | Self::Flux => "suspend",
            Self::Node => "unschedulable",
        }
    }

    /// Of an object's spec; one that says nothing of it isn't held.
    pub(super) fn is_on(self, spec: &RawValue) -> Option<bool> {
        let spec: BTreeMap<String, &RawValue> = serde_json::from_str(spec.get()).ok()?;
        match spec.get(self.field()).map(|it| it.get()) {
            Some("true") => Some(true),
            None | Some("false" | "null") => Some(false),
            Some(_) => None,
        }
    }

    /// As `kubectl` sends it: `rollout resume` and `uncordon` take the field away.
    pub(super) fn value(self, on: bool) -> Value {
        match self {
            Self::Rollout | Self::Node if !on => Value::Null,
            _ => on.into(),
        }
    }

    pub(super) fn content_type(self) -> &'static str {
        match self {
            Self::Rollout | Self::Node => "application/strategic-merge-patch+json",
            Self::Schedule | Self::Flux => "application/merge-patch+json",
        }
    }

    pub(super) fn word(self, on: bool) -> &'static str {
        match (self, on) {
            (Self::Rollout, true) => "pause",
            (Self::Schedule | Self::Flux, true) => "suspend",
            (Self::Node, true) => "cordon",
            (Self::Node, false) => "uncordon",
            (_, false) => "resume",
        }
    }

    pub(super) fn past(self, on: bool) -> &'static str {
        match (self, on) {
            (Self::Rollout, true) => "paused",
            (Self::Schedule | Self::Flux, true) => "suspended",
            (Self::Node, true) => "cordoned",
            (Self::Node, false) => "uncordoned",
            (_, false) => "resumed",
        }
    }

    pub(super) fn state(self, on: bool) -> &'static str {
        match (self, on) {
            (_, true) => self.past(true),
            (Self::Rollout, false) => "not paused",
            (Self::Schedule | Self::Flux, false) => "not suspended",
            (Self::Node, false) => "not cordoned",
        }
    }

    pub(super) fn done(self, on: bool, object: &str, context: &str) -> String {
        match (self, on) {
            (Self::Rollout, true) => format!("Paused {object}'s rollout in {context}."),
            (Self::Rollout, false) => format!("Resumed {object}'s rollout in {context}."),
            (Self::Schedule, true) => {
                format!("Suspended {object} in {context}: no Job is scheduled until it is resumed.")
            }
            (Self::Schedule, false) => format!("Resumed {object}'s schedule in {context}."),
            (Self::Node, true) => {
                format!("Cordoned {object} in {context}: no new pod is scheduled on it.")
            }
            (Self::Node, false) => format!("Uncordoned {object} in {context}."),
            (Self::Flux, true) => {
                format!("Suspended Flux's reconciliation of {object} in {context}.")
            }
            (Self::Flux, false) => format!(
                "Resumed Flux's reconciliation of {object} in {context}: a reconcile is asked at \
                 once."
            ),
        }
    }
}
