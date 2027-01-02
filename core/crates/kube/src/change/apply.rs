//! An object's edited text as a change of it: server-side apply, tried first by a dry run of
//! the same request, which changes nothing and says what would become of the object.
//!
//! The one that is sent after a yes is the one that was tried: the same body, of the object
//! at the version it was tried at. Whatever changes it between the two ends it. A field that
//! another manager owns is taken over only after a question that names it, and never on
//! production, where the object's name is typed for any of it.

use std::fmt;

use overterm_kube_detail::history::compare::Line;
use overterm_kube_gitops::object::Role;
use overterm_kube_gitops::owner::{Marks, Owner};
use overterm_kube_gitops::tracking::Identity;
use overterm_kube_rows::status::Status;
use overterm_masking as masking;
use overterm_net::Method;
use serde_json::Value;

use super::{Asked, Request, WORDS, spoken};

const APPLY: &str = "application/apply-patch+yaml";
/// How many fields that another owns are named.
const FEW: usize = 6;

/// A text that somebody typed, for the object they took it from.
#[derive(Clone)]
pub struct Edited {
    pub typed: String,
    /// The text as it was served, before anything was typed.
    pub base: String,
    pub uid: String,
}

/// What a dry run said.
#[derive(Clone, Debug)]
pub struct Tried {
    pub asked: Asked,
    /// What changes, line by line, and what is around it.
    pub lines: Vec<Line>,
}

/// Why nothing is asked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Untried {
    /// The object isn't what the text was made of any more.
    Moved,
    Why(String),
    /// Where it would be made isn't there: its namespace.
    NoPlace(String),
}

impl From<String> for Untried {
    fn from(why: String) -> Self {
        Self::Why(why)
    }
}

/// What is applied. It has an environment's values in it, so it is never printed.
#[derive(Clone, Default, PartialEq, Eq)]
pub(crate) struct Manifest(pub Vec<u8>);

impl fmt::Debug for Manifest {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Manifest({} bytes)", self.0.len())
    }
}

impl fmt::Debug for Edited {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Edited({})", self.uid)
    }
}

/// The same request for the trial and for the change, but for what it says of itself.
pub(crate) fn request(path: String, manifest: &Manifest, forced: bool, is_dry: bool) -> Request {
    let query = match (is_dry, forced) {
        (true, false) => "fieldManager=overterm&dryRun=All",
        (true, true) => "fieldManager=overterm&dryRun=All&force=true",
        (false, false) => "fieldManager=overterm",
        (false, true) => "fieldManager=overterm&force=true",
    };
    Request {
        method: Method::PATCH,
        path,
        query,
        content_type: APPLY,
        // JSON is YAML.
        body: manifest.0.clone(),
    }
}

/// Whose fields it would change: `.spec.replicas (helm)`. Empty where the refusal is for
/// something else.
pub(crate) fn conflicts(status: &Status) -> Vec<String> {
    let causes = status.causes.iter().filter(|it| it.reason == "FieldManagerConflict");
    let mut all: Vec<_> = causes
        .map(|it| {
            // `conflict with "helm" using apps/v1`
            let manager = it.message.split('"').nth(1).filter(|it| !it.is_empty());
            let said = format!("{} ({})", it.field, manager.unwrap_or("another manager"));
            masking::excerpt(&said, WORDS)
        })
        .collect();
    let more = all.len().saturating_sub(FEW);
    all.truncate(FEW);
    if more > 0 {
        all.push(format!("{more} more"));
    }
    all
}

/// Whether what checks objects there can't be asked without doing it.
pub(crate) fn cant_be_tried(status: &Status) -> bool {
    status.message.to_lowercase().contains("not support dry run")
}

/// Who else sets this object's fields, and what becomes of a change to it.
pub(crate) fn managers(live: &Value, on: &Identity) -> Vec<String> {
    let metadata = &live["metadata"];
    let mut said = deployers(metadata, on);
    let owners = metadata["ownerReferences"].as_array().into_iter().flatten();
    for owner in owners.filter(|it| it["controller"] == true) {
        let of = |field: &str| masking::excerpt(owner[field].as_str().unwrap_or("?"), 253);
        said.push(format!(
            "{} {} controls it, and may set this back or replace it.",
            of("kind"),
            of("name")
        ));
    }
    said
}

/// By whom an object of that `metadata` is deployed, and the Helm release that it is of.
fn owners(metadata: &Value, on: &Identity) -> (Vec<Owner>, Option<String>) {
    let label = |key: &str| metadata["labels"][key].as_str();
    let annotation = |key: &str| metadata["annotations"][key].as_str();
    let release = annotation("meta.helm.sh/release-name");
    let marks = Marks {
        tracking_id: annotation("argocd.argoproj.io/tracking-id"),
        argo_instance: label("argocd.argoproj.io/instance"),
        app_instance: label("app.kubernetes.io/instance"),
        helm_release: release,
        kustomize_name: label("kustomize.toolkit.fluxcd.io/name"),
        kustomize_namespace: label("kustomize.toolkit.fluxcd.io/namespace"),
        helm_name: label("helm.toolkit.fluxcd.io/name"),
        helm_namespace: label("helm.toolkit.fluxcd.io/namespace"),
    };
    let owners = marks.owners(on);
    let is_flux_helm = owners.iter().any(|it| it.role == Role::HelmRelease);
    let release = release.filter(|_| !is_flux_helm).map(|it| masking::excerpt(it, 100));
    (owners, release)
}

/// The one that deploys it, for sure: `Argo CD (application argocd/cart)`.
pub(super) fn deployed_by(metadata: &Value, on: &Identity) -> Option<String> {
    let (owners, release) = owners(metadata, on);
    let owner = owners.iter().find(|it| it.is_certain()).map(|owner| match owner.role {
        Role::Application => format!("Argo CD ({owner})"),
        _ => format!("Flux ({owner})"),
    });
    owner.or_else(|| release.map(|it| format!("Helm (release {it})")))
}

/// Who else deploys it, and what becomes of a change to it.
pub(super) fn deployers(metadata: &Value, on: &Identity) -> Vec<String> {
    let (owners, release) = owners(metadata, on);
    let mut said: Vec<_> = owners
        .iter()
        .map(|owner| match owner.role {
            Role::Application if !owner.is_certain() => format!(
                "Argo CD probably deploys it (its app.kubernetes.io/instance label says {}, and \
                 Helm's charts set that too): it may set this back.",
                owner.name
            ),
            Role::Application => format!(
                "Argo CD deploys it ({owner}). With selfHeal on it sets this back at once; \
                 without, the app is out of sync until its next sync sets it back. To keep the \
                 change, make it in Git."
            ),
            _ => format!(
                "Flux deploys it ({owner}) and sets this back at its next reconcile. To keep the \
                 change, make it in Git."
            ),
        })
        .collect();
    said.extend(release.map(|release| {
        format!("Helm installed it (release {release}): its next upgrade may set this back.")
    }));
    said
}

impl Asked {
    /// What a person is told of it before they answer.
    pub fn tells(&self) -> &[String] {
        &self.tells
    }

    /// That it takes these over, where it does.
    pub(crate) fn takes(&self, taken: &[String]) -> Option<String> {
        (!taken.is_empty()).then(|| {
            format!(
                "Other managers own what this changes: {}. It takes these over from them, and \
                 they may set them back or refuse to go on.",
                taken.join(", ")
            )
        })
    }

    /// Why it isn't applied, where the fields are another's.
    pub(crate) fn conflicted(&self, conflicts: &[String]) -> String {
        let (object, all) = (spoken(&self.place), conflicts.join(", "));
        let then = match self.context.is_as_production() {
            true => {
                "A field is never taken over on production: change it where its manager has it."
            }
            false => "Apply it again to be asked whether to take them over.",
        };
        format!(
            "Nothing was applied: other managers own what this changes of {object}: {all}. {then}"
        )
    }
}
