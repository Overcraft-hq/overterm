//! What an Application's own page shows besides: its history, what is not as git
//! has it, what failed to sync.

use std::fmt;

use overterm_kube_rows::table::Malformed;

use crate::app::MemberKey;
use crate::object::read;
use crate::read::{Message, Moment};
use crate::revision::all_shown;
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

impl Deployed {
    /// `5d0c1e2 · 1.4.2`, one for each source.
    pub(crate) fn shown(&self) -> String {
        all_shown(&self.revisions)
    }
}

/// `Deployment shop/api: OutOfSync, Degraded, needs pruning`.
impl fmt::Display for Resource {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&named(&self.kind, self.namespace.as_deref(), &self.name))?;
        let words = [self.status.as_deref(), self.health.as_deref()].into_iter().flatten();
        let words = words.chain(self.needs_pruning.then_some("needs pruning"));
        let words = words.collect::<Vec<_>>().join(", ");
        if words.is_empty() { Ok(()) } else { write!(f, ": {words}") }
    }
}

/// `Deployment shop/api: denied`.
impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&named(&self.kind, self.namespace.as_deref(), &self.name))?;
        self.message.iter().try_for_each(|message| write!(f, ": {message}"))
    }
}

fn named(kind: &str, namespace: Option<&str>, name: &str) -> String {
    match namespace {
        Some(namespace) => format!("{kind} {namespace}/{name}"),
        None => format!("{kind} {name}"),
    }
}

/// Whether an Application, the `answer` to a GET, manages `object`: what makes it an owner
/// where only a label says so that charts have too.
pub fn manages(answer: &[u8], object: &MemberKey) -> Result<bool, Malformed> {
    let status = read::<wire::Managing>(answer)?.and_then(|managing| managing.status);
    let names = status.and_then(|status| status.resources).unwrap_or_default().0;
    Ok(names.iter().any(|name| {
        name.group.as_deref().unwrap_or_default() == object.kind.group()
            && name.kind.as_deref() == Some(object.kind.name())
            && name.namespace == object.namespace
            && name.name.as_deref() == Some(&object.name)
    }))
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
