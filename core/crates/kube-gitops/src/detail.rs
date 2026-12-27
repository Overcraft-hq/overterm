//! What an Application's own page shows besides: its history, what is not as git
//! has it, what failed to sync.

use overterm_kube_rows::table::Malformed;

use crate::object::read;
use crate::read::{Message, Moment};
use crate::wire;

/// Nothing, for an object of any other kind.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Detail {
    /// The newest first, no more than ten.
    pub history: Vec<Deployed>,
    /// What is out of sync, and what git no longer has.
    pub unsynced: Few<Resource>,
    /// What the last operation couldn't sync.
    pub failed: Few<Failure>,
}

/// The first fifty, and how many there are besides.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Few<T> {
    pub first: Vec<T>,
    pub more: usize,
}

impl<T> Default for Few<T> {
    fn default() -> Self {
        Self { first: Vec::new(), more: 0 }
    }
}

impl<T> Few<T> {
    fn map<U>(self, made: impl FnMut(T) -> Option<U>) -> Few<U> {
        Few { first: self.first.into_iter().filter_map(made).collect(), more: self.more }
    }
}

/// An entry of its history.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Deployed {
    /// What a rollback calls it.
    pub id: Option<i64>,
    pub revisions: Vec<String>,
    pub at: Option<i64>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resource {
    /// Empty for the core group.
    pub group: String,
    pub version: Option<String>,
    pub kind: String,
    pub namespace: Option<String>,
    pub name: String,
    pub status: Option<String>,
    pub health: Option<String>,
    pub needs_pruning: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub kind: String,
    pub namespace: Option<String>,
    pub name: String,
    pub message: Option<String>,
}

impl Detail {
    /// Reads the answer to a GET, the same that [`crate::object::Object::read`]
    /// takes.
    pub fn read(answer: &[u8]) -> Result<Self, Malformed> {
        let status = read::<wire::Whole>(answer)?.and_then(|whole| whole.status);
        let status = status.unwrap_or_default();
        let history = status.history.unwrap_or_default().0.into_iter().rev();
        let result = status.operation.and_then(|operation| operation.result).unwrap_or_default();
        Ok(Self {
            history: history
                .map(|entry| Deployed {
                    id: entry.id,
                    revisions: wire::revisions(entry.revisions, entry.revision),
                    at: entry.deployed.map(|Moment(at)| at),
                })
                .collect(),
            unsynced: status.resources.unwrap_or_default().0.map(|resource| {
                Some(Resource {
                    group: resource.group.unwrap_or_default(),
                    version: resource.version,
                    kind: resource.kind?,
                    namespace: resource.namespace,
                    name: resource.name?,
                    status: resource.status,
                    health: resource.health.and_then(|health| health.status),
                    needs_pruning: resource.needs_pruning == Some(true),
                })
            }),
            failed: result.resources.unwrap_or_default().0.map(|resource| {
                Some(Failure {
                    kind: resource.kind?,
                    namespace: resource.namespace,
                    name: resource.name?,
                    message: resource.message.map(|Message(message)| message),
                })
            }),
        })
    }
}
