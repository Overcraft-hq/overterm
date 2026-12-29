//! What a person bound to a checkout, as the rows of its workloads say it: how each is, and
//! who deploys it by its marks. Argo CD's are kept as [`Marked`] keeps them; Flux's labels
//! before those.

use overterm_kube_rows::row::Row;
use overterm_kube_rows::table::Columns;
use serde_json::value::RawValue;

use super::Bound;
use crate::app::Member;
use crate::health::Kind;
use crate::marked::{HELMS, Marked};
use crate::owner::{Marks, Owner};
use crate::read::{Read, Verbatim, records};
use crate::tracking::Identity;

records! {
    Metadata {
        labels: Labels = "labels",
    }

    Labels {
        kustomize_name: Verbatim = "kustomize.toolkit.fluxcd.io/name",
        kustomize_namespace: Verbatim = "kustomize.toolkit.fluxcd.io/namespace",
        helm_name: Verbatim = "helm.toolkit.fluxcd.io/name",
        helm_namespace: Verbatim = "helm.toolkit.fluxcd.io/namespace",
    }
}

/// How many of what is kept are Flux's.
const OF_FLUX: usize = 4;
/// Longer than any name.
const LONGEST: usize = 253;

/// A workload that is bound.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Seen {
    pub member: Member,
    pub owners: Vec<Owner>,
}

/// What a row keeps for [`Seen::of_row`]: see
/// [`Follow::keeping`](overterm_kube_rows::follow::Follow::keeping).
pub fn keep(metadata: &RawValue) -> Vec<Option<String>> {
    // It was read once, so it is read again without a fault.
    let read = serde_json::from_str::<Read<Metadata>>(metadata.get());
    let labels = read.ok().and_then(|it| it.0).and_then(|it| it.labels).unwrap_or_default();
    let Labels { kustomize_name, kustomize_namespace, helm_name, helm_namespace } = labels;
    let flux = [kustomize_name, kustomize_namespace, helm_name, helm_namespace];
    let flux = flux.map(|text| text.map(|it| it.0).filter(|it| it.len() <= LONGEST));
    flux.into_iter().chain(Marked::keep(metadata)).collect()
}

impl Seen {
    /// `None` for a row of a list that kept nothing.
    pub fn of_row(kind: &Kind, row: &Row, columns: &Columns) -> Option<Self> {
        let kept: Vec<Option<&str>> = row.kept().collect();
        let (flux, argo) = kept.split_at_checked(OF_FLUX)?;
        let id = row.id();
        let on = Identity {
            group: kind.group(),
            kind: kind.name(),
            namespace: id.namespace,
            name: id.name,
        };
        let at = |at: usize| argo.get(at).copied().flatten();
        let marks = Marks {
            tracking_id: at(0),
            argo_instance: at(2),
            app_instance: at(3),
            helm_release: at(4).filter(|flags| flags.contains(HELMS)),
            kustomize_name: flux[0],
            kustomize_namespace: flux[1],
            helm_name: flux[2],
            helm_namespace: flux[3],
        };
        let owners = marks.owners(&on);
        let marked = Marked::of_kept(argo.iter().copied(), &on);
        Some(Self { member: Member::marked(marked, kind, row, columns), owners })
    }

    pub fn bound(&self) -> Bound {
        Bound {
            key: self.member.key.clone(),
            owners: self.owners.clone(),
            images: self.member.images.clone(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_somebody_went_through_is_read() {
        let read: Vec<(&str, String)> =
            KEYS.iter().map(|(record, keys)| (*record, keys.join(" "))).collect();
        let labels = "kustomize.toolkit.fluxcd.io/name kustomize.toolkit.fluxcd.io/namespace \
                      helm.toolkit.fluxcd.io/name helm.toolkit.fluxcd.io/namespace";
        assert_eq!(read, [("Metadata", "labels".to_owned()), ("Labels", labels.to_owned())]);
    }
}
