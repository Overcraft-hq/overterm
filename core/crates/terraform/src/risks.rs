//! What a plan of a root's code runs or reaches besides asking the clouds for what is
//! there. A plan executes the configuration: a `data "external"` starts its program while
//! it is planned, with the credentials of whoever plans, and so does any provider.
//!
//! **What can't be told is said** ([`Risk::Unread`]), and more than there is may be: a
//! block counts though its `count` is 0.

use std::collections::BTreeSet;
use std::fmt;

use crate::config::{Config, Locked};
use crate::said::escaped;
use crate::testing::Code;

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Risk {
    /// `data.external`: a program on this computer, while it is planned.
    Runs(String),
    /// `data.http`: an address, while it is planned.
    Fetches(String),
    /// Another root's state, by where it is.
    State(String),
    /// A program, once it is applied.
    Provisioner,
    /// `action.aws_lambda_invoke`, once it is applied.
    Action(String),
    /// A file or a module that wasn't read, by its path from the folder.
    Unread(String),
    /// A provider is a program too, which has the credentials.
    Provider(String),
}

const RUNS: [&str; 4] =
    ["action.local_command", "data.external", "data.local_command", "ephemeral.local_command"];
const FETCHES: [&str; 2] = ["data.http", "ephemeral.http"];

impl Risk {
    fn of(config: &Config) -> impl Iterator<Item = Self> {
        let of_type = |kind: &String| match &**kind {
            kind if RUNS.contains(&kind) => Some(Self::Runs(kind.to_owned())),
            kind if FETCHES.contains(&kind) => Some(Self::Fetches(kind.to_owned())),
            kind if kind.starts_with("action.") => Some(Self::Action(kind.to_owned())),
            _ => None,
        };
        let states = config.remote_states.iter().map(|state| {
            let place = state.backend.as_ref().map(|backend| {
                let workspace = state.workspace.as_deref().unwrap_or(crate::backend::DEFAULT);
                backend.summary(workspace)
            });
            Self::State(place.unwrap_or_else(|| state.name.clone()))
        });
        let provisioner = config.has_provisioner.then_some(Self::Provisioner);
        config.types.iter().filter_map(of_type).chain(states).chain(provisioner)
    }
}

/// Of the code of a root and of every module it has, and of the providers that are locked.
pub(crate) fn risks<'c>(
    code: impl IntoIterator<Item = &'c Code>,
    locked: &[Locked],
) -> BTreeSet<Risk> {
    let mut risks = BTreeSet::new();
    for code in code {
        risks.extend(code.files.iter().flat_map(Risk::of));
        risks.extend(code.unread.iter().cloned().map(Risk::Unread));
    }
    risks.extend(locked.iter().map(|one| Risk::Provider(one.provider.to_string())));
    risks
}

impl fmt::Display for Risk {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Runs(kind) => {
                write!(out, "{} runs a program on this computer", escaped(kind))
            }
            Self::Fetches(kind) => write!(out, "{} fetches an address", escaped(kind)),
            Self::State(place) => {
                write!(out, "the state of another root is read: {}", escaped(place))
            }
            Self::Provisioner => {
                out.write_str("a provisioner runs a program on this computer when it is applied")
            }
            Self::Action(kind) => write!(out, "{} is invoked when it is applied", escaped(kind)),
            Self::Unread(path) => {
                write!(out, "{} couldn't be read: what it does isn't known", escaped(path))
            }
            Self::Provider(name) => write!(out, "the provider {} runs", escaped(name)),
        }
    }
}
