//! Whether an object has got to a commit: what somebody waits for who has pushed it.
//!
//! It is there once what the object has applied is the commit, or was made from it. What it
//! tried and couldn't do ends the wait too, where the commit was in that. The checkout's git
//! says which was made from which, by [`git`]'s commands alone: nothing is fetched, so of one
//! that isn't in the checkout only its name is held against the commit's.

use crate::git::{self, Commit, Found};
use crate::ladder::Peers;
use crate::object::{Object, Operation};
use crate::reach::{Applied, Question, Run, applied, attempt, commit_of, found, of_source, said};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lands {
    pub commit: Commit,
    /// Which of the object's sources has it.
    at: usize,
}

/// How far it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Far {
    There,
    /// It tried and failed, and why.
    Failed(String),
    /// What it has in its place, where it has anything.
    NotYet(Option<String>),
}

impl Question {
    /// To wait for `commit`. `None` where what the object says of itself doesn't tell which
    /// commit it has: a chart, or an artifact that another object knows the origin of.
    pub fn lands(&self, commit: &Commit) -> Option<Lands> {
        Some(Lands { commit: commit.clone(), at: self.at? })
    }
}

impl Lands {
    /// How `object` stands to it now. It blocks, for git is asked.
    pub fn far(&self, object: &Object, run: &Run) -> Far {
        let has = match applied(object, self.at, &Peers::of([object])) {
            Applied::Commit(it) if self.is_in(&it, run) => return Far::There,
            Applied::Commit(it) => Some(it.short().to_owned()),
            Applied::Other(it) => Some(it),
            Applied::Nothing => None,
        };
        let short = self.commit.short();
        if let Some(it) = attempt(object)
            && it.commit.is_some_and(|it| self.is_in(&it, run))
        {
            let why = it.why.map(|it| format!(": {it}")).unwrap_or_default();
            return Far::Failed(format!("tried {short} and failed{why}; {}", it.after));
        }
        let failed = object.application().and_then(|it| it.operation.as_ref());
        if let Some(it) = failed.filter(|it| it.has_failed())
            && let Some(tried) = of_source(&it.revisions, self.at).and_then(|it| commit_of(it))
            && self.is_in(&tried, run)
        {
            let why = why(it).map(|it| format!(": {it}")).unwrap_or_default();
            let after = has.map(|it| format!("; {} is still synced", said(&it)));
            let after = after.unwrap_or_default();
            return Far::Failed(format!("tried {short} and failed{why}{after}"));
        }
        Far::NotYet(has)
    }

    /// Whether the commit is `other`, or `other` was made from it.
    fn is_in(&self, other: &Commit, run: &Run) -> bool {
        if *other == self.commit {
            return true;
        }
        match found(run(other.verify())) {
            Found::One(it) => it == self.commit || run(git::is_ancestor(&self.commit, &it)).is_ok(),
            _ => false,
        }
    }
}

fn why(operation: &Operation) -> Option<&String> {
    operation.failed.as_ref().or(operation.message.as_ref())
}
