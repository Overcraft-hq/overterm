//! What an object says of the Argo CD that deploys it, where no Application can
//! be read: a cluster that is deployed to from another one has none.
//!
//! It is kept of many rows, so what is kept is a list: Argo CD's own marks, what
//! it was told of this object, and when it last changed it. Never another
//! annotation or label, `kubectl`'s copy of the object above all, and never the
//! version, which every change of the object's status moves.

use std::collections::BTreeMap;

use overterm_kube_rows::row::Row;
use overterm_masking::{excerpt, url};
use serde::de::{Deserializer, MapAccess};
use serde_json::value::RawValue;

use crate::health::Kind;
use crate::plain::plain;
use crate::read::{Field, Moment, Read, Record, There, Verbatim, record, records};
use crate::tracking::{Identity, Instance, TrackingId};

/// An object's marks, and what else of its metadata is Argo CD's.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Marked {
    pub tracking: Tracking,
    pub installation: Installation,
    /// `argocd.argoproj.io/instance`.
    pub argo_instance: Option<Instance>,
    /// `app.kubernetes.io/instance`, which a chart may have of itself.
    pub app_instance: Option<Instance>,
    /// Helm's own install made it, so the label above is Helm's.
    pub is_helms: bool,
    /// When it is run, as it is written there: a hook is made for a sync, and is
    /// no part of what its app is.
    pub hook: Option<String>,
    /// Somebody said that its health is not its app's.
    pub is_health_ignored: bool,
    pub sync_wave: Option<String>,
    pub sync_options: Option<String>,
    pub compare_options: Option<String>,
    /// The first few by name. Text to be copied, and never opened.
    pub links: Vec<Link>,
    pub generation: Option<i64>,
    pub is_deleting: bool,
    /// When Argo CD last changed it, which is not when it last synced it.
    pub argo_changed: Option<i64>,
}

/// Argo CD's mark, held against the object it is on.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Tracking {
    #[default]
    None,
    /// Argo CD deploys it.
    Own(TrackingId),
    /// It names another, whose annotations were copied: a ReplicaSet has its
    /// Deployment's.
    Copied(TrackingId),
    /// Nothing that Argo CD writes.
    Unreadable,
}

/// Which Argo CD it is that marks it, where a cluster has several.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Installation {
    #[default]
    Unsaid,
    Named(String),
    /// Then nobody knows whose the mark is.
    Unreadable,
}

/// One `link.argocd.argoproj.io/<name>`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub name: String,
    pub address: String,
}

const LINK: &str = "link.argocd.argoproj.io/";
/// How many links are kept.
const LINKS: usize = 5;
/// The most characters of what somebody told Argo CD, and of an address.
const HINT: usize = 256;
const ADDRESS: usize = 512;

/// Who Argo CD's changes are made by: `argocd-server` makes a person's, from its
/// page, and an autoscaler or `kubectl edit` have names of their own.
const ARGO_CD: &str = "argocd-controller";

records! {
    Metadata {
        labels: Labels = "labels",
        annotations: Annotations = "annotations",
        generation: i64 = "generation",
        deleted: There = "deletionTimestamp",
        fields: Vec<ManagedField> = "managedFields",
    }

    Labels {
        argo_instance: Verbatim = "argocd.argoproj.io/instance",
        app_instance: Verbatim = "app.kubernetes.io/instance",
    }

    /// All but the links, whose names are anybody's.
    Known {
        tracking_id: Verbatim = "argocd.argoproj.io/tracking-id",
        installation: Verbatim = "argocd.argoproj.io/installation-id",
        helm_release: There = "meta.helm.sh/release-name",
        hook: Verbatim = "argocd.argoproj.io/hook",
        helm_hook: Verbatim = "helm.sh/hook",
        ignore_health: Verbatim = "argocd.argoproj.io/ignore-healthcheck",
        sync_wave: Hint = "argocd.argoproj.io/sync-wave",
        sync_options: Hint = "argocd.argoproj.io/sync-options",
        compare_options: Hint = "argocd.argoproj.io/compare-options",
    }

    /// Who changed it and when, and never what.
    ManagedField {
        manager: Verbatim = "manager",
        time: Moment = "time",
    }
}

#[derive(Debug, Default)]
pub(crate) struct Annotations {
    known: Known,
    links: BTreeMap<String, Link>,
}

impl Record for Annotations {
    fn take<'de, A: MapAccess<'de>>(&mut self, key: &str, object: &mut A) -> Result<(), A::Error> {
        let Some(name) = key.strip_prefix(LINK) else { return self.known.take(key, object) };
        let address = object.next_value::<Read<Verbatim>>()?.0;
        if let (Some(name), Some(address)) = (hint(name), address.and_then(|it| link(&it.0))) {
            self.links.insert(name.clone(), Link { name, address });
        }
        if self.links.len() > LINKS {
            self.links.pop_last();
        }
        Ok(())
    }
}

impl Field for Annotations {
    fn read<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Self>, D::Error> {
        record(value)
    }
}

/// What somebody told Argo CD of an object, to be shown.
#[derive(Debug)]
pub(crate) struct Hint(String);

impl Field for Hint {
    fn read<'de, D: Deserializer<'de>>(value: D) -> Result<Option<Self>, D::Error> {
        Ok(Verbatim::read(value)?.and_then(|text| hint(&text.0)).map(Self))
    }
}

fn hint(text: &str) -> Option<String> {
    Some(excerpt(&plain(text), HINT)).filter(|text| !text.is_empty())
}

fn link(text: &str) -> Option<String> {
    let address = excerpt(&url::without_userinfo(&plain(text)), ADDRESS);
    (!address.is_empty()).then_some(address)
}

/// When it is run, if it is a hook: by Argo CD's annotation, also an empty one,
/// unless all it says is `Skip`; else by Helm's, whose `crd-install` is none.
fn hook(argo: Option<&str>, helm: Option<&str>) -> Option<String> {
    const TYPES: [&str; 7] =
        ["PreSync", "Sync", "PostSync", "SyncFail", "PostDelete", "PreDelete", "Skip"];
    let said = match argo {
        Some(argo) => {
            let types = argo.split(',').map(str::trim).filter(|word| TYPES.contains(word));
            (!types.eq(["Skip"])).then_some(argo)
        }
        None => helm.filter(|helm| helm.trim() != "crd-install"),
    };
    said.map(|said| hint(said).unwrap_or_default())
}

fn is_installation(text: &str) -> bool {
    let is_one = |byte: u8| {
        byte.is_ascii_lowercase() || byte.is_ascii_digit() || matches!(byte, b'.' | b'-' | b'_')
    };
    text.len() <= 63 && text.bytes().all(is_one)
}

impl Marked {
    /// Whether Argo CD deploys it: by its own id or else by its own label, and not
    /// by the label that charts have too. What was copied is of another.
    pub fn is_argos(&self) -> bool {
        match self.tracking {
            Tracking::Own(_) => true,
            Tracking::Copied(_) => false,
            Tracking::None | Tracking::Unreadable => self.argo_instance.is_some(),
        }
    }

    /// What a row keeps for [`of_row`](Self::of_row): see
    /// [`Listing::keeping`](overterm_kube_rows::ask::Listing::keeping).
    ///
    /// Every text that is there but says nothing is kept as an empty one, for
    /// that it is there counts and what it says may be anything.
    pub fn keep(metadata: &RawValue) -> Vec<Option<String>> {
        // It was read once, so it is read again without a fault.
        let read = serde_json::from_str::<Read<Metadata>>(metadata.get());
        let metadata = read.ok().and_then(|read| read.0).unwrap_or_default();
        let labels = metadata.labels.unwrap_or_default();
        let Annotations { known, links } = metadata.annotations.unwrap_or_default();
        let checked = |text: Option<Verbatim>, is_one: fn(&str) -> bool| {
            text.map(|text| if is_one(&text.0) { text.0 } else { String::new() })
        };
        let is_app = |text: &str| Instance::of_label(text).is_some();
        let is_ignored =
            known.ignore_health.is_some_and(|text| text.0.eq_ignore_ascii_case("true"));
        let flags = [
            (known.helm_release.is_some(), HELMS),
            (is_ignored, IGNORED),
            (metadata.deleted.is_some(), DELETING),
        ];
        let flags: String =
            flags.iter().filter(|(is_so, _)| *is_so).map(|(_, flag)| *flag).collect();
        let fields = metadata.fields.unwrap_or_default().into_iter();
        let by_argo =
            fields.filter(|field| field.manager.as_ref().is_some_and(|by| by.0 == ARGO_CD));
        let argo_changed = by_argo.filter_map(|field| field.time).map(|time| time.0).max();
        let text = |known: &Option<Verbatim>| known.as_ref().map(|text| text.0.clone());
        let mut kept = vec![
            checked(known.tracking_id, |text| TrackingId::of(text).is_some()),
            // An empty one says nothing, and is no fault.
            checked(known.installation.filter(|id| !id.0.is_empty()), is_installation),
            checked(labels.argo_instance, is_app).filter(|app| !app.is_empty()),
            checked(labels.app_instance, is_app).filter(|app| !app.is_empty()),
            Some(flags).filter(|flags| !flags.is_empty()),
            hook(text(&known.hook).as_deref(), text(&known.helm_hook).as_deref()),
            known.sync_wave.map(|hint| hint.0),
            known.sync_options.map(|hint| hint.0),
            known.compare_options.map(|hint| hint.0),
            metadata.generation.map(|generation| generation.to_string()),
            argo_changed.map(|at| at.to_string()),
        ];
        for link in links.into_values() {
            kept.extend([Some(link.name), Some(link.address)]);
        }
        kept
    }

    /// What `row` says, one of a list of `kind`; `None` where its list wasn't
    /// asked to [`keep`](Self::keep) it.
    ///
    /// A mark is held against the kind that was listed and the row's own name,
    /// never against what the object says that it is.
    pub fn of_row(row: &Row, kind: &Kind) -> Option<Self> {
        let id = row.id();
        let on = Identity {
            group: kind.group(),
            kind: kind.name(),
            namespace: id.namespace,
            name: id.name,
        };
        (row.kept().len() > 0).then(|| Self::of_kept(row.kept(), &on))
    }

    /// What `metadata` says, that of the object `on`.
    pub fn of_metadata(metadata: &RawValue, on: &Identity) -> Self {
        Self::of_kept(Self::keep(metadata).iter().map(Option::as_deref), on)
    }

    pub(crate) fn of_kept<'a>(
        mut kept: impl Iterator<Item = Option<&'a str>>,
        on: &Identity,
    ) -> Self {
        let mut next = || kept.next().flatten();
        let tracking = match next().map(TrackingId::of) {
            None => Tracking::None,
            Some(None) => Tracking::Unreadable,
            Some(Some(id)) if id.is_of(on) => Tracking::Own(id),
            Some(Some(id)) => Tracking::Copied(id),
        };
        let installation = match next() {
            None => Installation::Unsaid,
            Some("") => Installation::Unreadable,
            Some(id) => Installation::Named(id.into()),
        };
        let (argo_instance, app_instance) =
            (next().and_then(Instance::of_label), next().and_then(Instance::of_label));
        let flags = next().unwrap_or_default();
        Self {
            tracking,
            installation,
            argo_instance,
            app_instance,
            is_helms: flags.contains(HELMS),
            is_health_ignored: flags.contains(IGNORED),
            is_deleting: flags.contains(DELETING),
            hook: next().map(Into::into),
            sync_wave: next().map(Into::into),
            sync_options: next().map(Into::into),
            compare_options: next().map(Into::into),
            generation: next().and_then(|text| text.parse().ok()),
            argo_changed: next().and_then(|text| text.parse().ok()),
            links: std::iter::from_fn(|| {
                Some(Link { name: next()?.into(), address: next()?.into() })
            })
            .collect(),
        }
    }

    /// Whether it has a mark that only Argo CD makes, of whatever object.
    pub fn is_argo_marked(&self) -> bool {
        self.tracking != Tracking::None || self.argo_instance.is_some()
    }
}

pub(crate) const HELMS: char = 'h';
const IGNORED: char = 'i';
const DELETING: char = 'd';

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_what_somebody_went_through_is_read() {
        let read: Vec<(&str, String)> =
            KEYS.iter().map(|(record, keys)| (*record, keys.join(" "))).collect();
        let reviewed = [
            ("Metadata", "labels annotations generation deletionTimestamp managedFields"),
            ("Labels", "argocd.argoproj.io/instance app.kubernetes.io/instance"),
            (
                "Known",
                "argocd.argoproj.io/tracking-id argocd.argoproj.io/installation-id \
                 meta.helm.sh/release-name argocd.argoproj.io/hook helm.sh/hook \
                 argocd.argoproj.io/ignore-healthcheck argocd.argoproj.io/sync-wave \
                 argocd.argoproj.io/sync-options argocd.argoproj.io/compare-options",
            ),
            ("ManagedField", "manager time"),
        ];
        assert_eq!(read, reviewed.map(|(record, keys)| (record, keys.to_owned())));
    }

    /// By Argo CD's annotation, even an empty one, and only then by Helm's.
    #[test]
    fn a_hook_is_what_argo_cd_takes_for_one() {
        for (argo, helm, kept) in [
            (Some("PreSync"), None, Some("PreSync")),
            (Some("Skip"), None, None),
            (Some(" Skip "), Some("pre-install"), None),
            (Some("Skip,Other"), None, None),
            (Some("Skip,PreSync"), None, Some("Skip,PreSync")),
            (Some("Other"), None, Some("Other")),
            (Some(""), Some("pre-install"), Some("")),
            (None, Some("post-install"), Some("post-install")),
            (None, Some(" crd-install"), None),
            (Some("Pre\u{200b}Sync\n"), None, Some("PreSync")),
            (None, None, None),
        ] {
            assert_eq!(hook(argo, helm).as_deref(), kept, "{argo:?} {helm:?}");
        }
    }
}
