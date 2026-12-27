//! What is under an app's workloads: their ReplicaSets and pods, and the Jobs of
//! its CronJobs.
//!
//! Each workload's by its own selector, as its object says it, and in its own
//! namespace: as rows, the first so many of them and no more. Under which they are
//! shown their owners say, never a name that begins alike.
//!
//! Of their metadata is kept what made them, and a mark of Argo CD's that was
//! copied to them.

use std::collections::HashSet;

use overterm_kube_rows::ask::Listing;
use overterm_kube_rows::kind::Kind as Listed;
use overterm_kube_rows::row::Row;
use overterm_kube_rows::selectors::Selectors;
use overterm_kube_rows::table::{Columns, Malformed};
use serde_json::value::RawValue;

use crate::app::MemberKey;
use crate::health::{Finding, Kind};
use crate::read::{Read, Verbatim, records};
use crate::tracking::{Identity, TrackingId};
use crate::workload::Workload;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum What {
    ReplicaSet,
    Pod,
    Job,
}

impl What {
    pub fn kind(self) -> Kind {
        match self {
            Self::ReplicaSet => Kind::of("apps", "ReplicaSet"),
            Self::Pod => Kind::of("", "Pod"),
            Self::Job => Kind::Job,
        }
    }

    /// How many are read of one list.
    pub fn most(self) -> usize {
        match self {
            Self::ReplicaSet => 50,
            Self::Pod => 200,
            // A namespace's, whosever they are.
            Self::Job => 500,
        }
    }

    /// `1 pod`, `2 Jobs`: how so many are called.
    pub(crate) fn called(self, count: usize) -> &'static str {
        match (self, count == 1) {
            (Self::ReplicaSet, true) => "ReplicaSet",
            (Self::ReplicaSet, false) => "ReplicaSets",
            (Self::Pod, true) => "pod",
            (Self::Pod, false) => "pods",
            (Self::Job, true) => "Job",
            (Self::Job, false) => "Jobs",
        }
    }
}

/// One list to be read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct List {
    pub what: What,
    pub namespace: String,
    /// None at all for a CronJob's Jobs, which only their owners tell.
    pub selectors: Selectors,
    /// Whose they are.
    pub of: MemberKey,
}

/// Those to be read for `members`, by what their objects say. None for one that
/// wasn't read, or whose pods can't be asked for: with less than its whole
/// selector they would be others' too. The same one once.
pub fn lists<'a>(
    members: &[MemberKey],
    object: impl Fn(&MemberKey) -> Option<&'a Workload>,
) -> Vec<List> {
    let mut lists: Vec<List> = Vec::new();
    for key in members {
        let Some(namespace) = &key.namespace else { continue };
        let Some(read) = object(key) else { continue };
        let whats: &[What] = match key.kind {
            Kind::Deployment | Kind::Rollout => &[What::ReplicaSet, What::Pod],
            Kind::StatefulSet | Kind::DaemonSet | Kind::Job => &[What::Pod],
            Kind::CronJob => &[What::Job],
            _ => continue,
        };
        let selectors = match key.kind {
            Kind::CronJob => Selectors::default(),
            _ => match &read.pods {
                Some(selectors) => selectors.clone(),
                // Nor for a Rollout that stands for a Deployment: what it made is
                // in that one's lists.
                None => continue,
            },
        };
        for &what in whats {
            let list = List {
                what,
                namespace: namespace.clone(),
                selectors: selectors.clone(),
                of: key.clone(),
            };
            let is_it = |one: &List| {
                (one.what, &one.namespace, &one.selectors)
                    == (list.what, &list.namespace, &list.selectors)
            };
            if !lists.iter().any(is_it) {
                lists.push(list);
            }
        }
    }
    lists
}

/// One of them, as its row says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Child {
    pub what: What,
    pub namespace: String,
    pub name: String,
    pub created: Option<i64>,
    /// The kind and the name of what made it.
    pub owner: Option<(String, String)>,
    /// The mark of another object that it carries: its controller copied it.
    pub copied: Option<TrackingId>,
    pub finding: Option<Finding>,
}

/// What a list left out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Left {
    #[default]
    Nothing,
    Some(usize),
    /// The server says only that there are more.
    More,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Found {
    pub children: Vec<Child>,
    pub left: Left,
}

records! {
    Metadata {
        annotations: Annotations = "annotations",
        owners: Vec<Owner> = "ownerReferences",
    }

    Annotations {
        tracking_id: Verbatim = "argocd.argoproj.io/tracking-id",
    }

    Owner {
        kind: Verbatim = "kind",
        name: Verbatim = "name",
        is_controller: bool = "controller",
    }
}

/// What a row keeps for [`Child::of`].
fn keep(metadata: &RawValue) -> Vec<Option<String>> {
    // It was read once, so it is read again without a fault.
    let read = serde_json::from_str::<Read<Metadata>>(metadata.get());
    let metadata = read.ok().and_then(|read| read.0).unwrap_or_default();
    let mut owners = metadata.owners.unwrap_or_default();
    let controller = owners.iter().position(|owner| owner.is_controller == Some(true));
    let owner = match owners.is_empty() {
        true => Owner::default(),
        false => owners.swap_remove(controller.unwrap_or(0)),
    };
    let mark = metadata.annotations.and_then(|annotations| annotations.tracking_id);
    let mark = mark.filter(|mark| TrackingId::of(&mark.0).is_some());
    [owner.kind, owner.name, mark].map(|text| text.map(|text| text.0)).into()
}

impl List {
    /// How it is asked for, of a server that has the kind so.
    pub(crate) fn listing(&self, served: Listed) -> Listing {
        Listing::new(served, Some(&self.namespace)).of(self.selectors.clone()).keeping(keep)
    }

    /// The answer to `listing`.
    pub(crate) fn read(&self, listing: &Listing, answer: &[u8]) -> Result<Found, Malformed> {
        let table = listing.reader().read(answer, None)?;
        let past = table.rows.len().saturating_sub(self.what.most());
        let left = match table.remaining.and_then(|more| usize::try_from(more).ok()) {
            Some(more) if more > 0 => Left::Some(more.saturating_add(past)),
            _ if table.next.is_some() => Left::More,
            _ if past > 0 => Left::Some(past),
            _ => Left::Nothing,
        };
        let rows = table.rows.iter().take(self.what.most());
        let children = rows.filter_map(|row| Child::of(self, row, &table.columns));
        Ok(Found { children: children.collect(), left })
    }
}

impl Child {
    /// `None` for one of another namespace, for which nobody asked.
    fn of(list: &List, row: &Row, columns: &Columns) -> Option<Self> {
        if row.namespace() != Some(&list.namespace) {
            return None;
        }
        let (what, kind) = (list.what, list.what.kind());
        let mut kept = row.kept();
        let mut next = || kept.next().flatten();
        let owner = (next(), next());
        let on = Identity {
            group: kind.group(),
            kind: kind.name(),
            namespace: row.namespace(),
            name: row.name(),
        };
        let mark = next().and_then(TrackingId::of).filter(|mark| !mark.is_of(&on));
        Some(Self {
            what,
            namespace: list.namespace.clone(),
            name: row.name().into(),
            created: row.created(),
            owner: owner.0.zip(owner.1).map(|(kind, name)| (kind.into(), name.into())),
            // A pod has what its template says, which isn't where the mark is.
            copied: mark.filter(|_| what != What::Pod),
            finding: match what {
                What::ReplicaSet => Finding::of_replica_set(row, columns),
                What::Pod => Some(Finding::of_pod(row, columns)),
                What::Job => Finding::of_row(&Kind::Job, row, columns, false),
            },
        })
    }

    pub(crate) fn key(&self) -> MemberKey {
        MemberKey {
            kind: self.what.kind(),
            namespace: Some(self.namespace.clone()),
            name: self.name.clone(),
        }
    }
}

/// Each once, as it was found first: where one workload selects some of
/// another's pods, both lists have them.
pub fn each_once<'a>(children: impl IntoIterator<Item = &'a Child>) -> Vec<&'a Child> {
    let mut seen = HashSet::new();
    let is_new = |child: &&'a Child| seen.insert((child.what, &*child.namespace, &*child.name));
    children.into_iter().filter(is_new).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_somebody_went_through_is_read() {
        let read: Vec<(&str, String)> =
            KEYS.iter().map(|(record, keys)| (*record, keys.join(" "))).collect();
        let reviewed = [
            ("Metadata", "annotations ownerReferences"),
            ("Annotations", "argocd.argoproj.io/tracking-id"),
            ("Owner", "kind name controller"),
        ];
        assert_eq!(read, reviewed.map(|(record, keys)| (record, keys.to_owned())));
    }

    /// Anybody may write the annotation.
    #[test]
    fn what_is_no_mark_is_not_kept() {
        let kept = |mark: &str| {
            let metadata = format!(
                r#"{{"annotations":{{"argocd.argoproj.io/tracking-id":"{mark}"}},"ownerReferences":[{{"kind":"ReplicaSet","name":"web-1"}}]}}"#
            );
            keep(&RawValue::from_string(metadata).expect("JSON"))
        };
        let owner = ["ReplicaSet", "web-1"].map(|text| Some(text.to_owned()));
        let mark = "shop:apps/Deployment:shop/web";
        assert_eq!(kept(mark), [&owner[..], &[Some(mark.into())]].concat());
        assert_eq!(kept("the pin is hunter22"), [&owner[..], &[None]].concat());
    }
}
