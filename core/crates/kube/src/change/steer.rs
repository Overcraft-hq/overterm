//! What Argo CD's and Flux's controllers are told by a patch of one of their objects, as
//! their own programs tell them: to look at it now, to stop, to go on.
//!
//! What it comes to is decided by what the object says. So it is read whole for the question
//! and once more just before it is sent, and another answer then is another question.

use overterm_kube_detail::object::Place;
use overterm_kube_gitops::object::{self as gitops, AutoSync, Key, Role, Tool};
use overterm_kube_gitops::revision::Revision;
use overterm_kube_rows::kind::Kind;
use overterm_masking as masking;
use overterm_net::Method;
use serde_json::{Map, Value, json};

use super::{Asked, Change, Hold, MANAGED, Object, Request, spoken, stamp};

/// What `flux reconcile` and `flux resume` set to now.
pub const REQUESTED: &str = "reconcile.fluxcd.io/requestedAt";
/// The same moment in both: helm-controller installs or upgrades once, whatever a release's
/// remediation says.
pub const FORCED: &str = "reconcile.fluxcd.io/forceAt";
/// Argo CD takes it away when it is done.
pub const REFRESH: &str = "argocd.argoproj.io/refresh";

const MERGE: &str = "application/merge-patch+json";
/// The longest that is said of a revision or a name.
const LONG: usize = 80;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Steer {
    /// Flux looks at it now.
    Reconcile,
    /// The same, and it installs or upgrades a HelmRelease once.
    Force,
    /// Argo CD compares an Application with its source now.
    Refresh,
    /// The same, with its manifests made anew.
    HardRefresh,
    /// Argo CD syncs an Application by itself, or doesn't any more.
    AutoSync,
    /// The sync that Argo CD is at is ended.
    Terminate,
}

/// What one of their objects said of itself.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Deploys {
    object: gitops::Object,
    /// What its source has now: only where it would be applied by what is asked.
    pub next: Option<Result<String, String>>,
}

pub(super) fn role(kind: &Kind) -> Option<Role> {
    Role::of_kind(kind)
}

impl Steer {
    pub const ALL: [Self; 6] = [
        Self::Reconcile,
        Self::Force,
        Self::Refresh,
        Self::HardRefresh,
        Self::AutoSync,
        Self::Terminate,
    ];

    /// Whether objects of that kind are told it.
    pub(super) fn is_for(self, kind: &Kind) -> bool {
        let Some(role) = role(kind) else { return false };
        match self {
            Self::Reconcile => role.tool() == Tool::Flux,
            Self::Force => role == Role::HelmRelease,
            _ => role == Role::Application,
        }
    }

    /// `reconcile`, as it stands in front of an object.
    pub(super) fn word(self) -> &'static str {
        match self {
            Self::Reconcile => "reconcile",
            Self::Force => "force",
            Self::Refresh => "refresh",
            Self::HardRefresh => "hard refresh",
            Self::AutoSync => "set the auto-sync of",
            Self::Terminate => "terminate the operation of",
        }
    }

    pub(super) fn past(self) -> &'static str {
        match self {
            Self::Reconcile => "reconciled",
            Self::Force => "forced",
            Self::Refresh => "refreshed",
            Self::HardRefresh => "hard refreshed",
            Self::AutoSync => "changed",
            Self::Terminate => "terminated",
        }
    }

    /// What it is for an object that says this, or why it is nothing.
    pub(super) fn of(self, place: &Place, object: &Object) -> Result<Change, String> {
        let name = spoken(place);
        let Some(deploys) = &object.deploys else {
            return Err(format!("Couldn't read how {name} is."));
        };
        let mut on = true;
        match self {
            Self::Reconcile | Self::Force if object.is_held != Some(false) => {
                return Err(suspended(&name));
            }
            Self::Reconcile | Self::Force | Self::Refresh | Self::HardRefresh => {}
            Self::AutoSync => on = !deploys.auto_sync().is_some_and(|it| it.is_on),
            Self::Terminate => match deploys.phase() {
                Some("Running") => {}
                Some("Terminating") => {
                    return Err(format!("{name}'s operation is being terminated already."));
                }
                _ => {
                    return Err(format!(
                        "No operation is running on {name}: nothing to terminate."
                    ));
                }
            },
        }
        Ok(Change::Steer { steer: self, on })
    }
}

fn suspended(name: &str) -> String {
    format!(
        "{name} is suspended: Flux reconciles nothing until it is resumed, which asks for one at \
         once."
    )
}

impl Deploys {
    /// From an object that was read whole.
    pub fn read(body: &[u8], place: &Place) -> Option<Box<Self>> {
        let role = role(&place.kind)?;
        let object = gitops::Object::read(body, 0).ok()??;
        (object.key.role == role).then(|| Box::new(Self { object, next: None }))
    }

    fn auto_sync(&self) -> Option<AutoSync> {
        self.object.application()?.auto_sync
    }

    fn phase(&self) -> Option<&str> {
        Some(&*self.object.application()?.operation.as_ref()?.phase)
    }

    /// Which operation it is at.
    fn operation(&self) -> Option<(&str, Option<i64>)> {
        let operation = self.object.application()?.operation.as_ref()?;
        Some((&operation.phase, operation.started))
    }

    /// Where what it applies next is from, as `flux` finds it. A release's chart that no
    /// object names is made by Flux, beside its source.
    pub fn source(&self) -> Option<Key> {
        let flux = self.object.flux()?;
        let key = &self.object.key;
        match key.role {
            Role::Kustomization => flux.source.clone(),
            Role::HelmRelease => flux.chart.clone().or_else(|| {
                let source = flux.source.as_ref()?;
                let name = format!("{}-{}", key.namespace.as_ref()?, key.name);
                Some(Key::new(Role::HelmChart, source.namespace.as_deref(), &name))
            }),
            _ => None,
        }
    }

    /// Whether it applies anything once it goes on.
    pub fn applies(&self) -> bool {
        matches!(self.object.key.role, Role::Kustomization | Role::HelmRelease)
    }

    /// What a source has, which was read for that alone.
    pub fn found(body: &[u8]) -> Result<String, String> {
        let source = gitops::Object::read(body, 0).ok().flatten();
        let source = source.ok_or("the answer isn't a source")?;
        let artifact = source.flux().and_then(|it| it.artifact.as_ref());
        let revision = artifact.and_then(|it| it.revision.clone()).filter(|it| !it.is_empty());
        revision.ok_or_else(|| "it has no artifact yet".into())
    }

    /// What goes on with it once it is resumed: whatever its source has by now.
    pub fn resumes(&self) -> Option<String> {
        let next = self.next.as_ref()?;
        let revisions = &self.object.revisions;
        let (applied, attempted) = (revisions.applied.first(), revisions.attempted.as_ref());
        let is_release = self.object.key.role == Role::HelmRelease;
        let deployed = revisions.release.as_ref().and_then(|it| it.chart_version.as_ref());
        let now = if is_release { deployed } else { applied };
        let source = self.source().map(|it| said(&named(&it)));
        let source = source.as_deref().unwrap_or("its source");
        let (does, is, same, what) = match is_release {
            true => ("upgrades it to", "deployed", "the version deployed now", "version"),
            false => (
                "applies",
                "applied",
                "the revision applied now — what was changed by hand is put back",
                "revision",
            ),
        };
        let mut text = match next {
            Ok(next) => {
                let chart = if is_release { "chart " } else { "" };
                let mut text =
                    format!("Resuming {does} what {source} has now: {chart}{}", shown(next));
                text += &match now {
                    Some(now) if shown(now) == shown(next) => format!(", {same}."),
                    Some(now) => format!("; {} is {is}.", beside(now, next)),
                    None => format!("; nothing is {is} yet."),
                };
                text
            }
            Err(why) => {
                let why = why.trim_end_matches('.');
                let now = now.map(|it| format!("; {} is {is}", shown(it))).unwrap_or_default();
                format!(
                    "Resuming {does} whatever {source} has now (its {what} couldn't be read: \
                     {why}){now}."
                )
            }
        };
        if let Some(tried) = attempted.filter(|it| Some(*it) != now) {
            text += &format!(" {} was attempted last.", shown(tried));
        }
        if self.object.flux().is_some_and(|it| it.prunes) {
            text += " spec.prune is on: whatever left the source since is deleted from the \
                     cluster.";
        }
        Some(text)
    }
}

/// `gitrepository flux-system/fleet`.
fn named(key: &Key) -> String {
    let namespace = key.namespace.as_ref().map(|it| format!("{it}/")).unwrap_or_default();
    format!("{} {namespace}{}", key.role.kind().to_lowercase(), key.name)
}

/// A cluster's own words, which may say anything.
fn said(text: &str) -> String {
    masking::excerpt(text, LONG)
}

fn shown(revision: &str) -> String {
    said(&Revision::of(revision).shown)
}

/// `a77b0d1` where it is of the branch that `next` is of.
fn beside(now: &str, next: &str) -> String {
    let (now, next) = (Revision::of(now), Revision::of(next));
    match now.commit {
        Some(commit) if now.reference.is_some() && now.reference == next.reference => {
            shown(&commit)
        }
        _ => said(&now.shown),
    }
}

impl Asked {
    /// Whether one of Argo CD's or Flux's objects tells its controller something by it.
    pub(crate) fn steers(&self) -> bool {
        matches!(self.change, Change::Steer { .. } | Change::Hold { hold: Hold::Flux, .. })
    }

    /// Whether what its source has is part of the question.
    pub(crate) fn resumes(&self) -> bool {
        self.change == Change::Hold { hold: Hold::Flux, on: false }
            && self.object.deploys.as_ref().is_some_and(|it| it.applies())
    }

    /// How Argo CD syncs the Application by itself, as it was read for the question.
    pub fn auto_sync(&self) -> Option<AutoSync> {
        self.object.deploys.as_ref()?.auto_sync()
    }

    /// The same question of what was read just now: all that it said has to be so still.
    pub(crate) fn still_steers(&mut self, now: Object) -> Result<(), String> {
        let object = spoken(&self.place);
        if now.uid != self.object.uid {
            return Err(self.replaced());
        }
        if now.is_going {
            return Err(format!("{object} is being deleted: nothing was done."));
        }
        let (Some(was), Some(is)) = (&self.object.deploys, &now.deploys) else {
            return Err(format!("{object} couldn't be read again: nothing was done."));
        };
        let is_same = match self.change {
            Change::Steer { steer: Steer::Refresh | Steer::HardRefresh, .. } => true,
            // Its generation goes up with every word Argo CD says of it.
            Change::Steer { steer: Steer::AutoSync, .. } => was.auto_sync() == is.auto_sync(),
            Change::Steer { steer: Steer::Terminate, .. } => was.operation() == is.operation(),
            _ => {
                let of = |it: &Object| (it.generation, it.is_held);
                of(&now) == of(&self.object) && was.next == is.next
            }
        };
        if !is_same {
            return Err(format!(
                "{object} changed meanwhile, or what it deploys from did, which the question \
                 wasn't about: nothing was done — look again."
            ));
        }
        self.object = now;
        Ok(())
    }

    /// With the uid always, and the version where the question was about how it was.
    pub(super) fn steered(&self, now: i64) -> Request {
        let mut metadata = Map::from_iter([("uid".to_owned(), json!(self.object.uid))]);
        let version =
            self.object.deploys.as_ref().and_then(|it| it.object.resource_version.as_ref());
        let now = stamp(now);
        let mut annotations = Map::new();
        let mut annotated = |name: &str, value: &str| {
            annotations.insert(name.into(), value.into());
        };
        let (mut spec, mut at_that_version) = (None, false);
        match self.change {
            Change::Steer { steer: Steer::Terminate, .. } => return self.terminated(),
            Change::Steer { steer: Steer::Reconcile, .. } => annotated(REQUESTED, &now),
            Change::Steer { steer: Steer::Force, .. } => {
                annotated(REQUESTED, &now);
                annotated(FORCED, &now);
            }
            Change::Steer { steer: Steer::Refresh, .. } => annotated(REFRESH, "normal"),
            Change::Steer { steer: Steer::HardRefresh, .. } => annotated(REFRESH, "hard"),
            Change::Steer { steer: Steer::AutoSync, .. } => {
                (spec, at_that_version) = (Some(self.synced()), true);
            }
            Change::Hold { on, .. } => {
                if !on {
                    annotated(REQUESTED, &now);
                }
                (spec, at_that_version) = (Some(json!({ "suspend": on })), true);
            }
            _ => {}
        }
        if let Some(version) = version.filter(|_| at_that_version) {
            metadata.insert("resourceVersion".into(), version.as_str().into());
        }
        if !annotations.is_empty() {
            metadata.insert("annotations".into(), annotations.into());
        }
        let mut body = json!({ "metadata": metadata });
        if let Some(spec) = spec {
            body["spec"] = spec;
        }
        self.patch(MERGE, &body)
    }

    /// As `argocd app set --sync-policy` sets it. Where it was only switched off it is
    /// switched on again, and keeps what it says besides.
    fn synced(&self) -> Value {
        let on = matches!(self.change, Change::Steer { on: true, .. });
        let automated = match (on, self.auto_sync()) {
            (false, _) => Value::Null,
            (true, Some(_)) => json!({ "enabled": true }),
            (true, None) => json!({}),
        };
        json!({ "syncPolicy": { "automated": automated } })
    }

    /// Only of this object, and only while its operation runs still.
    fn terminated(&self) -> Request {
        let phase = "/status/operationState/phase";
        let body = json!([
            { "op": "test", "path": "/metadata/uid", "value": self.object.uid },
            { "op": "test", "path": phase, "value": "Running" },
            { "op": "replace", "path": phase, "value": "Terminating" },
        ]);
        self.patch("application/json-patch+json", &body)
    }

    fn patch(&self, content_type: &'static str, body: &Value) -> Request {
        Request {
            method: Method::PATCH,
            path: self.place.path(),
            query: MANAGED,
            content_type,
            body: body.to_string().into_bytes(),
        }
    }

    /// What is set of an object's spec by it, for a line that does the same.
    pub fn sets(&self) -> Option<String> {
        let is_it = matches!(self.change, Change::Steer { steer: Steer::AutoSync, .. });
        is_it.then(|| json!({ "spec": self.synced() }).to_string())
    }

    pub(super) fn steered_done(&self, steer: Steer, on: bool) -> String {
        let (object, context) = (spoken(&self.place), &self.context.name);
        match (steer, on) {
            (Steer::Reconcile, _) => format!(
                "Asked Flux to reconcile {object} in {context}: its \
                 status.lastHandledReconcileAt says when it has."
            ),
            (Steer::Force, _) => format!(
                "Asked Flux to force {object}'s next install or upgrade in {context}: a \
                 reconcile is asked at once."
            ),
            (Steer::Refresh, _) => format!(
                "Asked Argo CD to refresh {object} in {context}: it compares it with its source \
                 again."
            ),
            (Steer::HardRefresh, _) => format!(
                "Asked Argo CD to hard refresh {object} in {context}: it renders its manifests \
                 again and compares them."
            ),
            (Steer::AutoSync, true) => format!(
                "Turned on auto-sync of {object} in {context}: Argo CD syncs it from git when it \
                 is out of sync."
            ),
            (Steer::AutoSync, false) => format!(
                "Turned off auto-sync of {object} in {context}: Argo CD syncs it only when asked."
            ),
            (Steer::Terminate, _) => format!(
                "Asked Argo CD to terminate {object}'s operation in {context}: its phase says \
                 Terminating until it stops."
            ),
        }
    }
}
