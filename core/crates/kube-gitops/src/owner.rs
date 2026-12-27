//! Who deploys an object, as the marks on it say: Argo CD's tracking id and
//! labels, Flux's labels.

use std::fmt;

use crate::object::{Key, Role};
use crate::tracking::{Identity, Instance, TrackingId, is_label, is_name};

/// The labels and annotations that say it, as an object has them. No other is
/// ever asked for.
#[derive(Clone, Copy, Debug, Default)]
pub struct Marks<'a> {
    pub tracking_id: Option<&'a str>,
    pub argo_instance: Option<&'a str>,
    /// Argo CD 2 tracks by it; charts have it too.
    pub app_instance: Option<&'a str>,
    /// Helm's own install has it, and Argo CD's use of a chart doesn't.
    pub helm_release: Option<&'a str>,
    pub kustomize_name: Option<&'a str>,
    pub kustomize_namespace: Option<&'a str>,
    pub helm_name: Option<&'a str>,
    pub helm_namespace: Option<&'a str>,
}

/// What deploys an object: an Application, a Kustomization or a HelmRelease.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Owner {
    pub role: Role,
    /// `None` where the marks don't say it: Argo CD's own.
    pub namespace: Option<String>,
    pub name: String,
    pub mark: Mark,
}

/// Which mark says so.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Mark {
    TrackingId,
    ArgoInstance,
    AppInstance,
    FluxLabels,
}

impl Marks<'_> {
    /// All who are named: Argo CD's by the surest mark there is, then Flux's.
    ///
    /// `on`: the object they are on. A tracking id that names another was copied,
    /// and then Argo CD goes by no other mark either.
    pub fn owners(&self, on: &Identity) -> Vec<Owner> {
        let mut owners = Vec::new();
        let argo = |app: Instance, mark| {
            let Instance { namespace, name } = app;
            Owner { role: Role::Application, namespace, name, mark }
        };
        let tracked = self.tracking_id.and_then(TrackingId::of);
        let is_copy = tracked.as_ref().is_some_and(|id| !id.is_of(on));
        if let Some(id) = tracked.filter(|_| !is_copy) {
            owners.push(argo(id.app, Mark::TrackingId));
        }
        // A tracking id that is none leaves it to the label.
        if owners.is_empty() && !is_copy {
            let app = self.argo_instance.and_then(Instance::of_label);
            owners.extend(app.map(|app| argo(app, Mark::ArgoInstance)));
        }
        let flux = |role, name: Option<&str>, namespace: Option<&str>| {
            let name = name.filter(|name| is_name(name))?.into();
            let namespace = namespace.filter(|namespace| is_label(namespace)).map(Into::into);
            Some(Owner { role, namespace, name, mark: Mark::FluxLabels })
        };
        owners.extend(flux(Role::Kustomization, self.kustomize_name, self.kustomize_namespace));
        owners.extend(flux(Role::HelmRelease, self.helm_name, self.helm_namespace));
        if owners.is_empty() && !is_copy && self.helm_release.is_none() {
            let app = self.app_instance.and_then(Instance::of_label);
            owners.extend(app.map(|app| argo(app, Mark::AppInstance)));
        }
        owners
    }
}

impl Owner {
    /// Not so where only a label says it that a chart may have too.
    pub fn is_certain(&self) -> bool {
        self.mark != Mark::AppInstance
    }

    pub(crate) fn key(&self) -> Key {
        Key::new(self.role, self.namespace.as_deref(), &self.name)
    }
}

/// `Kustomization flux-system/acme-apps`, `probably Argo CD Application acme-shop`.
impl fmt::Display for Owner {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        if !self.is_certain() {
            f.write_str("probably Argo CD ")?;
        }
        self.key().fmt(f)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const DEPLOYMENT: Identity =
        Identity { group: "apps", kind: "Deployment", namespace: Some("shop"), name: "api" };
    const REPLICA_SET: Identity =
        Identity { kind: "ReplicaSet", name: "api-7d9f8c6b5", ..DEPLOYMENT };
    const NONE: Marks = Marks {
        tracking_id: None,
        argo_instance: None,
        app_instance: None,
        helm_release: None,
        kustomize_name: None,
        kustomize_namespace: None,
        helm_name: None,
        helm_namespace: None,
    };
    const TRACKED: Marks = Marks { tracking_id: Some("shop-api:apps/Deployment:shop/api"), ..NONE };

    fn said(marks: Marks, on: &Identity) -> Vec<String> {
        marks.owners(on).iter().map(ToString::to_string).collect()
    }

    #[test]
    fn marks_name_who_deploys_an_object() {
        assert_eq!(said(TRACKED, &DEPLOYMENT), ["Application shop-api"]);
        let elsewhere = Marks { tracking_id: Some("team-a_api:apps/Deployment:shop/api"), ..NONE };
        assert_eq!(said(elsewhere, &DEPLOYMENT), ["Application team-a/api"]);
        let labelled = Marks { argo_instance: Some("acme-shop"), ..NONE };
        assert_eq!(said(labelled, &DEPLOYMENT), ["Application acme-shop"]);
        let labelled = Marks { argo_instance: Some("team-a_acme-shop"), ..NONE };
        assert_eq!(said(labelled, &DEPLOYMENT), ["Application team-a/acme-shop"]);
        // The surest mark only.
        let both = Marks { argo_instance: Some("x"), app_instance: Some("y"), ..TRACKED };
        assert_eq!(both.owners(&DEPLOYMENT).len(), 1);
        assert_eq!(both.owners(&DEPLOYMENT)[0].mark, Mark::TrackingId);
        // One that is none leaves it to the label.
        let odd =
            Marks { tracking_id: Some("acme-shop:anything"), argo_instance: Some("x"), ..NONE };
        assert_eq!(odd.owners(&DEPLOYMENT)[0].mark, Mark::ArgoInstance);
    }

    #[test]
    fn a_charts_own_label_says_only_probably() {
        let labelled = Marks { app_instance: Some("acme-shop"), ..NONE };
        assert_eq!(said(labelled, &DEPLOYMENT), ["probably Argo CD Application acme-shop"]);
        assert!(!labelled.owners(&DEPLOYMENT)[0].is_certain());
        // Helm installed it, or Flux did.
        assert!(said(Marks { helm_release: Some("web"), ..labelled }, &DEPLOYMENT).is_empty());
        let flux = Marks {
            kustomize_name: Some("acme-apps"),
            kustomize_namespace: Some("flux-system"),
            helm_name: Some("acme-payments"),
            helm_namespace: Some("flux-system"),
            ..labelled
        };
        assert_eq!(
            said(flux, &DEPLOYMENT),
            ["Kustomization flux-system/acme-apps", "HelmRelease flux-system/acme-payments"]
        );
    }

    #[test]
    fn a_copied_mark_names_nobody() {
        assert!(said(TRACKED, &REPLICA_SET).is_empty());
        let beside =
            Marks { argo_instance: Some("shop-api"), app_instance: Some("shop-api"), ..TRACKED };
        assert!(said(beside, &REPLICA_SET).is_empty(), "nor does a label beside it");
        let flux = Marks { kustomize_name: Some("acme-apps"), ..TRACKED };
        assert_eq!(said(flux, &REPLICA_SET), ["Kustomization acme-apps"]);
    }

    #[test]
    fn a_name_that_is_none_is_nobodys() {
        for odd in ["--core", "", "a b", "x;y", "../x"] {
            let marks = Marks {
                argo_instance: Some(odd),
                app_instance: Some(odd),
                kustomize_name: Some(odd),
                helm_name: Some(odd),
                ..NONE
            };
            assert!(said(marks, &DEPLOYMENT).is_empty(), "{odd:?}");
        }
        let odd = Marks { kustomize_name: Some("x"), kustomize_namespace: Some("--y"), ..NONE };
        assert_eq!(said(odd, &DEPLOYMENT), ["Kustomization x"]);
    }
}
