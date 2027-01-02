//! What a person may change of an object, in values: whether it may be at all, the one
//! request that it is, and what an answer to it means. Several can be deleted, or restarted,
//! after one yes; each is asked about, sent and answered as one alone is.
//!
//! Each goes one way, and there is no other ([`Ways::asks`](crate::Ways::asks), a person's
//! yes, [`Ways::change`](crate::Ways::change)). What is sent is in [`Asked`] from the
//! question on: which object by its `uid`, in which context. Another object that has its name
//! by then is none of what was asked about, and the server refuses it.

use std::collections::BTreeMap;

use overterm_kube_detail::object::Place;
use overterm_kube_gitops::marked::Marked;
use overterm_kube_gitops::tracking::Identity;
use overterm_kube_rows::discovery::{Served, Verb};
use overterm_kube_rows::json;
use overterm_kube_rows::kind::Kind;
use overterm_kube_rows::status::Status;
use overterm_masking as masking;
use overterm_net::Method;
use serde_json::value::RawValue;
use serde_json::{Value, json};

use crate::Context;

mod apply;
mod hold;
mod job;
mod resize;
mod steer;

pub use apply::{Edited, Tried, Untried};
pub(crate) use apply::{Manifest, cant_be_tried, conflicts, managers, request as apply};

pub use hold::Hold;
pub(crate) use job::made as job;
pub use resize::{Field, NOT_RESIZED, Resized, Size, Sizes, Suggested, Typed};
pub(crate) use resize::{maker, undone};
pub(crate) use steer::Deploys;
pub use steer::{FORCED, REFRESH, REQUESTED, Steer};

/// What can be done.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Act {
    /// A workload's pods are replaced as a rollout does it.
    Restart,
    /// It has so many pods from then on.
    Scale,
    /// A workload's rollouts, a CronJob's schedule or what Flux does by an object stand still,
    /// or go on.
    Pause,
    /// A node takes no new pods, or takes them again.
    Cordon,
    /// A CronJob's Job is made now, besides its schedule.
    Trigger,
    /// It goes, and what it owns after it.
    Delete,
    /// Its fields are what somebody typed.
    Apply,
    /// A pod's containers ask for, or may have, another CPU or memory while they run.
    Resize,
    /// A namespace that isn't there yet, with nothing but its name.
    Create,
    /// Argo CD or Flux is told something by one of its objects.
    Steer(Steer),
}

/// What a person wants, before anybody has looked at the object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wish {
    Restart,
    Scale(Replicas),
    /// It stands still if it goes, and goes on if it stands still.
    Pause,
    /// The same of a node.
    Cordon,
    Trigger,
    Delete,
    Create,
    /// Auto-sync is turned on if it is off, and off if it is on.
    Steer(Steer),
}

/// So many of them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Replicas {
    To(u32),
    /// So many more, or fewer, than there are: never fewer than none.
    By(i32),
}

/// It, with all it takes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Restart,
    Scale {
        from: u32,
        to: u32,
    },
    /// `on`: it is held from then on.
    Hold {
        hold: Hold,
        on: bool,
    },
    Trigger,
    Delete,
    /// `forced`: fields that another manager owns are taken over, which the question said.
    Apply {
        forced: bool,
    },
    /// To what is in [`Asked::resized`].
    Resize,
    Create,
    /// `on`: only of auto-sync, whether it is on from then on.
    Steer {
        steer: Steer,
        on: bool,
    },
}

/// What a person is asked about: they may do it, as far as anybody knows, and the object was
/// read just now.
#[derive(Clone, Debug)]
pub struct Asked {
    pub(crate) context: Context,
    /// Which of its times it was asked in: a question doesn't outlive its context.
    pub(crate) since: Option<u64>,
    pub(crate) place: Place,
    pub(crate) change: Change,
    pub(crate) object: Object,
    pub(crate) note: Option<String>,
    /// Only of what is applied, and of what is made.
    pub(crate) manifest: Manifest,
    /// What is made of the object, by its name.
    pub(crate) makes: Option<String>,
    pub(crate) tells: Vec<String>,
    /// Only of what is applied.
    pub(crate) text: Text,
    /// Only of a pod that is resized.
    pub(crate) resized: Vec<Resized>,
    /// The kinds that Flux deploys from: only of what would go on with what one of them has.
    pub(crate) sources: Vec<Kind>,
}

/// Where the text that is applied is from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Text {
    /// The object itself, as somebody edited it.
    #[default]
    Edited,
    /// A file of a checkout.
    File,
    /// The same, and there is no such object yet.
    New,
}

/// One yes of a person's: one request, for it can't be copied. Whoever answers for them
/// makes it, in one place.
#[derive(Debug)]
#[must_use = "it was said yes to"]
pub struct Confirmed(pub(crate) Asked);

/// What of an object says which one it is, and nothing of what is in it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Object {
    pub uid: String,
    /// Goes up with each change of what it is to be.
    pub generation: Option<i64>,
    pub is_going: bool,
    /// What its replicas were read at, and how many: only of what may be scaled.
    pub scale: Option<(String, u32)>,
    /// Whether it is held: only of what may be, read whole.
    pub is_held: Option<bool>,
    /// The CPU and the memory of a pod's containers: only of one that was read whole.
    pub sizes: Option<Sizes>,
    /// Whether Argo CD deploys it.
    pub marked: Marked,
    /// What it says of what it deploys: only of Argo CD's and Flux's own, read whole.
    pub deploys: Option<Box<Deploys>>,
}

/// What became of a change.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Done(String),
    /// Nothing was changed.
    Not(String),
    /// It was sent, and nobody said whether it was done.
    Unknown(String),
    /// It never had its turn, for this happened before it: nothing was changed.
    Left(String),
}

/// Several that the same is to be done to after one yes, each read just now.
#[derive(Clone, Debug)]
pub struct Several {
    pub asked: Vec<Asked>,
    /// Those that were gone by the time somebody looked.
    pub gone: Vec<Place>,
}

impl Several {
    /// What is typed for them on production, where no name is that of all of them. Of one
    /// alone it is [`Asked::wants_the_name`] that says so.
    pub fn wants_the_number(&self) -> bool {
        self.asked.len() > 1 && self.asked.iter().any(|it| it.context.is_as_production())
    }
}

/// What an access review is asked: `patch deployments.apps`.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Access {
    pub verb: &'static str,
    pub group: String,
    pub resource: String,
    pub subresource: Option<&'static str>,
}

/// What it said.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum May {
    Yes,
    No(Option<String>),
    /// It couldn't be answered, and why.
    Unsaid(String),
}

/// The one request that a [proxy of its own](crate::Only) lets through.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Request {
    pub method: Method,
    /// Without its query, escaped.
    pub path: String,
    pub query: &'static str,
    pub content_type: &'static str,
    pub body: Vec<u8>,
}

pub(crate) const REVIEWS: &str = "/apis/authorization.k8s.io/v1/selfsubjectaccessreviews";
/// An answer's metadata and no more of it; a server that can't do that sends all.
pub(crate) const METADATA: &str =
    "application/json;as=PartialObjectMetadata;g=meta.k8s.io;v=v1, application/json";
/// Nothing but that, where the object isn't to come whole.
pub(crate) const ONLY_METADATA: &str =
    "application/json;as=PartialObjectMetadata;g=meta.k8s.io;v=v1";
/// Behind an object's path: how many replicas it is to have.
pub(crate) const SCALE: &str = "/scale";
/// Who changed what is kept with the object.
const MANAGED: &str = "fieldManager=overterm";
pub const RESTARTED: &str = "kubectl.kubernetes.io/restartedAt";

pub const READ_ONLY: &str =
    "This context is read-only: Overterm changes nothing here (its writable setting).";
pub const CHANGED_CONTEXT: &str = "The context changed while it was asked (another \
                                          cluster, user or class): nothing was changed. Ask again.";
pub(crate) const GONE_CONTEXT: &str = "The context is gone: nothing was changed.";

/// Why what takes others with it isn't deleted.
pub const NOT_COUNTED: &str = "What goes with it isn't counted in this version yet, so it \
                               isn't deleted from here.";

/// The most replicas that are asked for: more is a slip of the finger.
pub const MOST_REPLICAS: u32 = 10_000;
/// The most that one yes is for: a question names each of them, and it is to be read.
pub const MOST_AT_ONCE: usize = 50;
pub const NO_NUMBER: &str = "A whole number of replicas, 0 to 10000.";
pub const NO_NAMESPACE: &str = "A namespace is named with lowercase letters, digits and -, which \
                                it neither begins nor ends with, 63 at most.";

/// What the cluster would take as a namespace's name.
pub fn is_namespace(name: &str) -> bool {
    let is_end = |it: Option<&u8>| it.is_some_and(|it| it != &b'-');
    let bytes = name.as_bytes();
    bytes.len() <= 63
        && bytes.iter().all(|it| it.is_ascii_lowercase() || it.is_ascii_digit() || *it == b'-')
        && is_end(bytes.first())
        && is_end(bytes.last())
}

/// Why these aren't edited as a text.
pub const HOLDS_VALUES: &str = "Its values aren't read here to be edited, so it has no text to \
                                edit in this version.";
/// Why none is made from a text.
pub const NO_NEW_SECRET: &str = "No Secret is made from a text here: its values would be typed.";
pub const DEPLOYS_OTHERS: &str = "What a change of it does to all that it deploys isn't worked \
                                  out in this version yet, so it isn't edited from here.";

/// Why what has a key of its own isn't done by another's.
const NOT_TRIGGERED: &str = "Flux is asked to look at it now by Reconcile  r";
const NOT_PAUSED: &str = "An Application isn't paused: its auto-sync is turned off, from its menu \
                          or its detail.";

/// The longest that is said of a server's own words.
const WORDS: usize = 400;

/// Whether others go with one that nobody would think it owns: all that is in a namespace,
/// what Argo CD or Flux deployed by it, every object of a kind.
fn takes_others(kind: &Kind) -> bool {
    matches!(
        (&*kind.group, &*kind.resource),
        ("", "namespaces")
            | ("argoproj.io", "applications" | "applicationsets")
            | ("kustomize.toolkit.fluxcd.io", "kustomizations")
            | ("helm.toolkit.fluxcd.io", "helmreleases")
            | ("apiextensions.k8s.io", "customresourcedefinitions")
    )
}

fn is_pods(kind: &Kind) -> bool {
    kind.group.is_empty() && kind.resource == "pods"
}

/// A Secret's and a ConfigMap's object is its values.
fn holds_values(kind: &Kind) -> bool {
    kind.group.is_empty() && matches!(&*kind.resource, "secrets" | "configmaps")
}

fn deploys_others(kind: &Kind) -> bool {
    takes_others(kind) && !matches!(&*kind.group, "" | "apiextensions.k8s.io")
}

impl Act {
    pub const ALL: [Self; 15] = [
        Self::Restart,
        Self::Scale,
        Self::Pause,
        Self::Cordon,
        Self::Trigger,
        Self::Delete,
        Self::Apply,
        Self::Resize,
        Self::Create,
        Self::Steer(Steer::Reconcile),
        Self::Steer(Steer::Force),
        Self::Steer(Steer::Refresh),
        Self::Steer(Steer::HardRefresh),
        Self::Steer(Steer::AutoSync),
        Self::Steer(Steer::Terminate),
    ];

    /// `restart`, as it stands in a sentence.
    pub fn word(self) -> &'static str {
        match self {
            Self::Restart => "restart",
            Self::Scale => "scale",
            Self::Pause => "pause",
            Self::Cordon => "cordon",
            Self::Trigger => "trigger",
            Self::Delete => "delete",
            Self::Apply => "apply",
            Self::Resize => "resize",
            Self::Create => "create",
            Self::Steer(Steer::AutoSync) => "auto-sync",
            Self::Steer(Steer::Terminate) => "operation to terminate",
            Self::Steer(steer) => steer.word(),
        }
    }

    /// `restarted`.
    pub fn past(self) -> &'static str {
        match self {
            Self::Restart => "restarted",
            Self::Scale => "scaled",
            Self::Pause => "paused",
            Self::Cordon => "cordoned",
            Self::Trigger => "triggered",
            Self::Delete => "deleted",
            Self::Apply => "applied",
            Self::Resize => "resized",
            Self::Create => "made",
            Self::Steer(steer) => steer.past(),
        }
    }

    /// Whether objects of this kind have it at all.
    pub fn is_offered(self, served: &Served) -> bool {
        let kind = &served.kind;
        match self {
            Self::Restart => {
                kind.group == "apps"
                    && matches!(&*kind.resource, "deployments" | "statefulsets" | "daemonsets")
                    && served.verbs.has(Verb::Patch)
            }
            Self::Scale => served.subresource("scale").has(Verb::Patch),
            Self::Pause | Self::Cordon => {
                Hold::of(kind).is_some_and(|it| it.act() == self) && served.verbs.has(Verb::Patch)
            }
            // It is read for what its Jobs are made of.
            Self::Trigger => Hold::of(kind) == Some(Hold::Schedule) && served.verbs.has(Verb::Get),
            Self::Delete => served.verbs.has(Verb::Delete),
            Self::Apply => served.verbs.has(Verb::Patch),
            Self::Resize => is_pods(kind) && served.subresource("resize").has(Verb::Patch),
            Self::Create => {
                kind.group.is_empty()
                    && kind.resource == "namespaces"
                    && served.verbs.has(Verb::Create)
            }
            Self::Steer(steer) => {
                steer.is_for(kind) && served.verbs.has(Verb::Patch) && served.verbs.has(Verb::Get)
            }
        }
    }

    /// Why no object of this kind is made there from a text. All that a new ConfigMap's text
    /// says is the person's own, so that nothing of one is read for it.
    pub fn refused_new(served: &Served, context: &Context) -> Option<String> {
        let why = Self::Apply.refused(served, context);
        let holds_values = why.as_deref() == Some(HOLDS_VALUES);
        match &*served.kind.resource {
            "configmaps" if holds_values => None,
            _ if holds_values => Some(NO_NEW_SECRET.into()),
            _ => why,
        }
    }

    /// Why it isn't done to any object of this kind there; what nobody has to be asked for.
    pub fn refused(self, served: &Served, context: &Context) -> Option<String> {
        if !self.is_offered(served) {
            return Some(match self {
                Self::Apply => format!("A {} can't be edited: it is never patched.", served.name),
                Self::Resize if is_pods(&served.kind) => NOT_RESIZED.into(),
                Self::Pause if Self::Steer(Steer::AutoSync).is_offered(served) => NOT_PAUSED.into(),
                Self::Trigger if Self::Steer(Steer::Reconcile).is_offered(served) => {
                    NOT_TRIGGERED.into()
                }
                _ => format!("A {} has no {}.", served.name, self.word()),
            });
        }
        if !context.is_writable() {
            return Some(READ_ONLY.into());
        }
        let why = match self {
            Self::Delete if takes_others(&served.kind) => NOT_COUNTED,
            Self::Apply if holds_values(&served.kind) => HOLDS_VALUES,
            Self::Apply if deploys_others(&served.kind) => DEPLOYS_OTHERS,
            _ => return None,
        };
        Some(why.into())
    }

    /// Why it isn't done to so many objects after one yes.
    pub fn refused_of(self, many: usize) -> Option<String> {
        match self {
            _ if many < 2 => None,
            Self::Delete | Self::Restart if many <= MOST_AT_ONCE => None,
            Self::Delete | Self::Restart => Some(format!(
                "{many} are selected: at most {MOST_AT_ONCE} are {} at once. Select fewer.",
                self.past()
            )),
            _ => Some(format!("Several are selected: {} is for one at a time.", self.word())),
        }
    }

    pub(crate) fn access(self, place: &Place) -> Access {
        if self == Self::Trigger {
            let (group, resource) = ("batch".into(), "jobs".into());
            return Access { verb: "create", group, resource, subresource: None };
        }
        let (group, resource) = (place.kind.group.clone(), place.kind.resource.clone());
        let (verb, subresource) = match self {
            Self::Restart | Self::Pause | Self::Cordon | Self::Steer(_) => ("patch", None),
            Self::Scale => ("patch", Some("scale")),
            Self::Resize => ("patch", Some("resize")),
            Self::Delete => ("delete", None),
            Self::Apply | Self::Trigger => ("patch", None),
            Self::Create => ("create", None),
        };
        Access { verb, group, resource, subresource }
    }
}

impl Wish {
    pub fn act(self) -> Act {
        match self {
            Self::Restart => Act::Restart,
            Self::Scale(_) => Act::Scale,
            Self::Pause => Act::Pause,
            Self::Cordon => Act::Cordon,
            Self::Trigger => Act::Trigger,
            Self::Delete => Act::Delete,
            Self::Create => Act::Create,
            Self::Steer(steer) => Act::Steer(steer),
        }
    }

    /// What it is for `object`, or why it is nothing.
    pub(crate) fn of(self, place: &Place, object: &Object) -> Result<Change, String> {
        let replicas = match self {
            Self::Restart => return Ok(Change::Restart),
            Self::Delete => return Ok(Change::Delete),
            Self::Trigger => return Ok(Change::Trigger),
            Self::Create => return Ok(Change::Create),
            Self::Steer(steer) => return steer.of(place, object),
            Self::Pause | Self::Cordon => {
                let held = Hold::of(&place.kind).zip(object.is_held);
                let change = held.map(|(hold, is_held)| Change::Hold { hold, on: !is_held });
                return change.ok_or_else(|| format!("Couldn't read how {} is.", spoken(place)));
            }
            Self::Scale(replicas) => replicas,
        };
        let name = spoken(place);
        let Some((_, from)) = object.scale else {
            return Err(format!("Couldn't read how many replicas {name} has."));
        };
        let to = match replicas {
            Replicas::To(to) => to,
            Replicas::By(by) => from.saturating_add_signed(by),
        };
        match to {
            _ if to == from => Err(format!("{name} has {from} replicas already.")),
            0..=MOST_REPLICAS => Ok(Change::Scale { from, to }),
            _ => Err(NO_NUMBER.into()),
        }
    }
}

impl Change {
    pub fn act(self) -> Act {
        match self {
            Self::Restart => Act::Restart,
            Self::Scale { .. } => Act::Scale,
            Self::Hold { hold, .. } => hold.act(),
            Self::Trigger => Act::Trigger,
            Self::Delete => Act::Delete,
            Self::Apply { .. } => Act::Apply,
            Self::Resize => Act::Resize,
            Self::Create => Act::Create,
            Self::Steer { steer, .. } => Act::Steer(steer),
        }
    }

    /// `restart`, `resume`, as it stands in a sentence.
    pub(crate) fn word(self) -> &'static str {
        match self {
            Self::Hold { hold, on } => hold.word(on),
            Self::Steer { steer, .. } => steer.word(),
            _ => self.act().word(),
        }
    }

    /// `restarted`.
    fn past(self) -> &'static str {
        match self {
            Self::Hold { hold, on } => hold.past(on),
            _ => self.act().past(),
        }
    }

    /// What can't be undone, or stops what others use.
    pub fn is_grave(self) -> bool {
        match self {
            Self::Restart
            | Self::Hold { .. }
            | Self::Trigger
            | Self::Apply { .. }
            | Self::Resize
            | Self::Create => false,
            Self::Scale { to, .. } => to == 0,
            // What was applied of it stays as it is.
            Self::Steer { steer, .. } => steer == Steer::Terminate,
            Self::Delete => true,
        }
    }
}

impl std::fmt::Display for Access {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{} {}", self.verb, self.resource)?;
        if !self.group.is_empty() {
            write!(f, ".{}", self.group)?;
        }
        self.subresource.map_or(Ok(()), |it| write!(f, "/{it}"))
    }
}

impl Access {
    /// Asks whether this person may do it to that object. By its name too: a role may be for
    /// some of them.
    pub fn review(&self, place: &Place) -> Request {
        let mut asks = json!({
            "verb": self.verb, "group": self.group, "resource": self.resource,
            "version": place.kind.version,
        });
        // One that isn't there yet has no name that a role could be for.
        if self.verb != "create" || self.subresource.is_some() {
            asks["name"] = place.name.as_str().into();
        }
        if let Some(it) = self.subresource {
            asks["subresource"] = it.into();
        }
        if let Some(it) = &place.namespace {
            asks["namespace"] = it.as_str().into();
        }
        let body = json!({
            "apiVersion": "authorization.k8s.io/v1", "kind": "SelfSubjectAccessReview",
            "spec": { "resourceAttributes": asks },
        });
        Request {
            method: Method::POST,
            path: REVIEWS.into(),
            query: "",
            content_type: "application/json",
            body: body.to_string().into_bytes(),
        }
    }

    /// Why a no is one, for a person.
    pub fn refused(&self, place: &Place, why: Option<&str>) -> String {
        let at = match &place.namespace {
            Some(namespace) => format!("in {namespace}"),
            None => "cluster-wide".into(),
        };
        let why = why.map_or(".".into(), |why| format!(": {why}"));
        format!("The cluster's access review says you may not {self} {at}{why}")
    }
}

impl May {
    /// What a person is told before they decide, where nobody knows whether they may.
    pub fn note(&self, access: &Access) -> Option<String> {
        let Self::Unsaid(why) = self else { return None };
        let why = why.trim_end_matches('.');
        Some(format!("Whether you may {access} couldn't be reviewed: {why}. The cluster decides."))
    }

    /// From the answer to a review, which is a success.
    pub fn read(body: &[u8]) -> Self {
        let read: Option<Value> = serde_json::from_slice(body).ok();
        let status = read.as_ref().map_or(&Value::Null, |it| &it["status"]);
        let words = |name: &str| {
            let text = status[name].as_str().unwrap_or_default();
            Some(masking::excerpt(text, WORDS)).filter(|it| !it.is_empty())
        };
        match (status["allowed"].as_bool(), status["denied"].as_bool()) {
            (Some(true), _) => Self::Yes,
            (_, Some(true)) => Self::No(words("reason")),
            // Who couldn't look at all the roles hasn't said no.
            (Some(false), _) => match words("evaluationError") {
                Some(why) => Self::Unsaid(why),
                None => Self::No(words("reason")),
            },
            (None, _) => Self::Unsaid("the answer is no review".into()),
        }
    }
}

impl Object {
    /// From an answer, of which nothing but this is looked at: its annotations may have a
    /// copy of a Secret's values in them.
    pub fn read(body: &[u8], place: &Place) -> Option<Self> {
        let whole: BTreeMap<String, &RawValue> = serde_json::from_slice(body).ok()?;
        let metadata = *whole.get("metadata")?;
        let fields: BTreeMap<String, &RawValue> = serde_json::from_str(metadata.get()).ok()?;
        let text = |name: &str| fields.get(name).and_then(|it| json::text(it));
        let is_its = text("name").as_deref() == Some(&*place.name)
            && text("namespace").as_deref() == place.namespace.as_deref();
        let on = Identity {
            group: &place.kind.group,
            kind: &place.title,
            namespace: place.namespace.as_deref(),
            name: &place.name,
        };
        let uid = text("uid").filter(|it| is_its && !it.is_empty())?.into_owned();
        let version = text("resourceVersion").filter(|it| !it.is_empty());
        Some(Self {
            sizes: {
                let spec = whole.get("spec").filter(|_| place.is_pod());
                let of = version.as_deref().zip(spec);
                of.and_then(|(version, spec)| Sizes::read(&uid, version, spec))
            },
            deploys: Deploys::read(body, place),
            uid,
            generation: fields.get("generation").and_then(|it| json::whole(it)),
            is_going: text("deletionTimestamp").is_some(),
            marked: Marked::of_metadata(metadata, &on),
            is_held: {
                let spec = whole.get("spec");
                Hold::of(&place.kind).zip(spec).and_then(|(it, spec)| it.is_on(spec))
            },
            scale: {
                let spec = whole.get("spec").and_then(|it| replicas(it));
                version.map(|it| it.into_owned()).zip(spec)
            },
        })
    }
}

/// Those of a `Scale`'s spec; one that says none has none.
fn replicas(spec: &RawValue) -> Option<u32> {
    let spec: BTreeMap<String, &RawValue> = serde_json::from_str(spec.get()).ok()?;
    match spec.get("replicas") {
        Some(many) => u32::try_from(json::whole(many)?).ok(),
        None => Some(0),
    }
}

impl Asked {
    pub fn context(&self) -> &Context {
        &self.context
    }

    pub fn place(&self) -> &Place {
        &self.place
    }

    pub fn change(&self) -> Change {
        self.change
    }

    /// What is made, by its name.
    pub fn makes(&self) -> Option<&str> {
        self.makes.as_deref()
    }

    /// What the object says of the Argo CD that deploys it.
    pub fn marked(&self) -> &Marked {
        &self.object.marked
    }

    /// That nobody knows whether this person may, and why.
    pub fn note(&self) -> Option<&str> {
        self.note.as_deref()
    }

    /// Whether the name is to be typed: on production, and where a context's class can't be
    /// read. A text may set any field, so it is typed for each that is applied; a running pod
    /// that gets less than it needs is stopped; and what Argo CD and Flux are told reaches all
    /// that they deploy by it.
    pub fn wants_the_name(&self) -> bool {
        let is_applied = matches!(self.change.act(), Act::Apply | Act::Resize);
        (is_applied || self.steers() || self.change.is_grave()) && self.context.is_as_production()
    }

    /// Whether it isn't there yet.
    pub fn is_new(&self) -> bool {
        self.text == Text::New
    }

    /// That it is of a file, as others are that were asked about with it.
    pub(crate) fn is_of_a_file(&self) -> bool {
        self.text != Text::Edited
    }

    /// The person said yes to it. **For the answer to the question and for nothing else.**
    pub fn person_said_yes(self) -> Confirmed {
        Confirmed(self)
    }

    /// Whether the replicas are to be read once more before it is sent.
    pub(crate) fn counts(&self) -> bool {
        matches!(self.change, Change::Scale { .. })
    }

    /// Whether its containers are.
    pub(crate) fn resizes(&self) -> bool {
        self.change == Change::Resize
    }

    /// Whether it is to be read whole, for what it says of itself.
    pub(crate) fn holds(&self) -> bool {
        matches!(self.change, Change::Hold { .. })
    }

    /// Whether what is sent was made of what the object said when it was asked about.
    pub(crate) fn is_a_copy(&self) -> bool {
        self.change == Change::Trigger
    }

    /// Whether it says the same still.
    pub(crate) fn is_as_copied(&self, now: Option<&Object>) -> Result<(), String> {
        match now {
            Some(now) if now.uid != self.object.uid => Err(self.replaced()),
            Some(now) if now.generation == self.object.generation => Ok(()),
            Some(_) => Err(format!(
                "{} changed meanwhile, and nothing was done — look again.",
                spoken(&self.place)
            )),
            None => {
                Err(format!("{} isn't there any more: nothing to trigger.", spoken(&self.place)))
            }
        }
    }

    /// What is looked at when nobody said whether it was done.
    pub(crate) fn looked_at(&self) -> Place {
        self.makes.as_ref().map_or_else(|| self.place.clone(), |it| job::place(&self.place, it))
    }

    /// The same question of what was read just now, which has to be what it was about.
    pub(crate) fn still(&mut self, now: Object) -> Result<(), String> {
        if now.uid != self.object.uid {
            return Err(self.replaced());
        }
        let many = |it: &Object| it.scale.as_ref().map(|it| it.1);
        if many(&now) != many(&self.object) {
            let (object, now) = (spoken(&self.place), many(&now).unwrap_or_default());
            return Err(format!(
                "{object} has {now} replicas by now, which the question wasn't about: nothing \
                 was done — look again."
            ));
        }
        if self.resizes() {
            let is_same = now.sizes.as_ref().zip(self.object.sizes.as_ref());
            if !is_same.is_some_and(|(now, was)| now.is_as(was)) {
                return Err(format!(
                    "The containers of {} have other values by now, which the question wasn't \
                     about: nothing was done — look again.",
                    spoken(&self.place)
                ));
            }
        }
        (self.object.scale, self.object.sizes) = (now.scale, now.sizes);
        Ok(())
    }

    /// `now`: milliseconds since 1970.
    pub(crate) fn request(&self, now: i64) -> Request {
        let path = self.place.path();
        match self.change {
            Change::Steer { .. } | Change::Hold { hold: Hold::Flux, .. } => self.steered(now),
            // With the uid: of an object that has another one it can't be changed.
            Change::Restart => Request {
                method: Method::PATCH,
                path,
                query: MANAGED,
                content_type: "application/strategic-merge-patch+json",
                body: json!({
                    "metadata": { "uid": self.object.uid },
                    "spec": { "template": { "metadata": { "annotations": {
                        RESTARTED: stamp(now),
                    } } } },
                })
                .to_string()
                .into_bytes(),
            },
            // Of an object that has another uid it is refused. How long a pod may take to
            // stop is said by the pod.
            Change::Delete => Request {
                method: Method::DELETE,
                path,
                query: "",
                content_type: "application/json",
                body: json!({
                    "apiVersion": "v1", "kind": "DeleteOptions",
                    "propagationPolicy": "Background",
                    "preconditions": { "uid": self.object.uid },
                })
                .to_string()
                .into_bytes(),
            },
            Change::Hold { hold, on } => Request {
                method: Method::PATCH,
                path,
                query: MANAGED,
                content_type: hold.content_type(),
                body: json!({
                    "metadata": { "uid": self.object.uid },
                    "spec": { hold.field(): hold.value(on) },
                })
                .to_string()
                .into_bytes(),
            },
            Change::Trigger => Request {
                method: Method::POST,
                path: job::path(&self.place),
                query: MANAGED,
                content_type: "application/json",
                body: self.manifest.0.clone(),
            },
            Change::Create => Request {
                method: Method::POST,
                path: "/api/v1/namespaces".into(),
                query: MANAGED,
                content_type: "application/json",
                body: json!({
                    "apiVersion": "v1", "kind": "Namespace",
                    "metadata": { "name": self.place.name },
                })
                .to_string()
                .into_bytes(),
            },
            // By its uid and its version, which are in the text of it.
            Change::Apply { forced } => apply(path, &self.manifest, forced, false),
            Change::Resize => self.resize(path),
            // Read at that version: nobody has changed it since, or it is refused.
            Change::Scale { to, .. } => Request {
                method: Method::PATCH,
                path: path + SCALE,
                query: MANAGED,
                content_type: "application/merge-patch+json",
                body: json!({
                    "metadata": { "resourceVersion": self.object.scale.as_ref().map(|it| &*it.0) },
                    "spec": { "replicas": to },
                })
                .to_string()
                .into_bytes(),
            },
        }
    }

    /// `Restarted deployment shop/cart's rollout in fake-dev.`
    pub(crate) fn done(&self) -> String {
        let (object, context) = (spoken(&self.place), &self.context.name);
        match self.change {
            Change::Restart => format!("Restarted {object}'s rollout in {context}."),
            Change::Hold { hold, on } => hold.done(on, &object, context),
            Change::Trigger => {
                let made = self.looked_at();
                format!("Triggered {object} in {context}: {} is made.", spoken(&made))
            }
            Change::Delete => format!("Deleted {object} in {context}."),
            Change::Create => format!("Made {object} in {context}."),
            Change::Steer { steer, on } => self.steered_done(steer, on),
            Change::Apply { .. } => match self.text {
                Text::Edited => format!("Applied the edits to {object} in {context}."),
                Text::File => format!("Applied {object} to {context}."),
                Text::New => format!("Made {object} in {context}."),
            },
            Change::Resize => format!(
                "Resized {object} in place in {context}: the kubelet does it now, or its \
                 PodResizePending condition says why not."
            ),
            Change::Scale { from, to } => {
                format!("Scaled {object} from {from} to {to} in {context}.")
            }
        }
    }

    /// What the server's refusal means.
    pub(crate) fn refused(&self, status: &Status) -> String {
        let (object, context) = (spoken(&self.place), &self.context.name);
        let (word, why) = (self.change.word(), said(status));
        let names_the_uid = || {
            let causes = status.causes.iter();
            causes.into_iter().any(|it| it.field == "metadata.uid")
                || status.message.contains("metadata.uid")
        };
        let is_applied = matches!(self.change, Change::Apply { .. });
        match status.code {
            409 if self.change == Change::Create => {
                format!("{object} is there already in {context}: nothing was made.")
            }
            409 if is_applied && !conflicts(status).is_empty() => {
                self.conflicted(&conflicts(status))
            }
            // "uid mismatch: the provided object specified uid …, and no existing object was found"
            409 if is_applied && status.message.contains("uid mismatch") => self.replaced(),
            403 => format!("{context} refused it — you may not {word} {object}: {why}"),
            // Where it would go isn't there, a namespace most likely.
            404 if self.is_new() => format!("{object} can't be made in {context}: {why}"),
            404 => format!("{object} isn't there any more: nothing to {word}."),
            422 if names_the_uid() => self.replaced(),
            // One of the patch's own tests, most likely, and the server doesn't say which.
            422 if self.change.act() == Act::Steer(Steer::Terminate) => format!(
                "{object}'s operation isn't running any more, and nothing was done: {why} — look \
                 again."
            ),
            // "Precondition failed: UID in precondition: …, UID in object meta: …"
            409 if self.change == Change::Delete && status.message.contains("UID in ") => {
                self.replaced()
            }
            409 if self.is_a_copy() => {
                format!("That Job's name is taken already: {why} — trigger it again.")
            }
            409 => {
                format!("{object} changed meanwhile, and nothing was done: {why} — look again.")
            }
            422 => format!("The cluster wouldn't take it: {why}"),
            429 => format!("The cluster is busy (429), and nothing was done: {why} — try again."),
            code => format!("Couldn't {word} {object} (HTTP {code}): {why}"),
        }
    }

    pub(crate) fn replaced(&self) -> String {
        let (object, was) = (spoken(&self.place), self.change.past());
        format!(
            "{object} was replaced meanwhile by another of its name: nothing was {was} — look \
             again."
        )
    }

    /// It was sent, and `why` there is no answer; how the object is `now`, or why nobody
    /// knows that either.
    pub(crate) fn unknown(&self, why: &str, now: Result<Option<&Object>, &str>) -> String {
        let (object, was) = (spoken(&self.place), self.change.past());
        let now = match now {
            Err(why) => format!("It couldn't be read again: {why}"),
            Ok(now) if self.change == Change::Create || self.is_new() => {
                if now.is_some() { "It is there now." } else { "It isn't there." }.into()
            }
            Ok(now) if self.is_a_copy() => {
                let there = if now.is_some() { "is there now" } else { "isn't there" };
                format!("{} {there}.", spoken(&self.looked_at()))
            }
            Ok(None) => "It isn't there any more.".into(),
            Ok(Some(now)) if now.uid != self.object.uid => {
                "Another object has its name by now.".into()
            }
            Ok(Some(now)) if now.is_going => "It is being deleted.".into(),
            Ok(Some(Object { scale: Some((_, many)), .. })) => {
                format!("It is to have {many} replicas now.")
            }
            Ok(Some(Object { sizes: Some(now), .. })) if self.resizes() => {
                self.sized_now(now).into()
            }
            Ok(Some(Object { is_held: Some(on), .. })) if self.holds() => {
                let hold = Hold::of(&self.place.kind);
                hold.map(|it| format!("It is {} now.", it.state(*on))).unwrap_or_default()
            }
            Ok(Some(now)) => match (self.object.generation, now.generation) {
                (Some(before), Some(now)) if now > before => {
                    "It was changed since the question, by this or by another.".into()
                }
                (Some(_), Some(_)) => "So far it is as it was.".into(),
                _ => "It is still there.".to_owned(),
            },
        };
        let why = why.trim_end_matches('.');
        format!("It isn't known whether {object} was {was} ({why}). {now} It isn't sent again.")
    }
}

/// What became of all that one yes to `act` was for: in a line, and one for each that wasn't
/// done or that nobody knows of, with why.
pub fn summed(act: Act, became: &[(Place, Outcome)], context: &str) -> (String, Vec<String>) {
    if let [(_, Outcome::Done(it) | Outcome::Not(it) | Outcome::Unknown(it) | Outcome::Left(it))] =
        became
    {
        return (it.clone(), Vec::new());
    }
    let is_done = |it: &&(Place, Outcome)| matches!(it.1, Outcome::Done(_));
    let (many, done) = (became.len(), became.iter().filter(is_done).count());
    let what = became.first().map_or("objects", |it| &*it.0.kind.resource);
    let is_one_kind = became.iter().all(|it| it.0.kind.resource == what);
    let what = if is_one_kind { what } else { "objects" };
    let not = act.past();
    let past = not[..1].to_uppercase() + &not[1..];
    let line = match done == many {
        true => format!("{past} {many} {what} in {context}."),
        false => format!("{past} {done} of {many} {what} in {context}."),
    };
    let mut others = Vec::new();
    // They all have the same reason, and are the last ones.
    let mut left: Option<(&str, Vec<String>)> = None;
    for (place, outcome) in became {
        match outcome {
            Outcome::Done(_) => {}
            Outcome::Not(why) | Outcome::Unknown(why) => others.push(why.clone()),
            Outcome::Left(why) => left.get_or_insert((why, Vec::new())).1.push(named(place)),
        }
    }
    others.extend(left.map(|(why, names)| format!("Not {not}: {}. {why}", names.join(", "))));
    (line, others)
}

/// A server's words, with nothing in them that looks secret.
pub(crate) fn said(status: &Status) -> String {
    masking::excerpt(&status.message, WORDS).trim_end_matches('.').to_owned()
}

/// `shop/cart`, `one`.
pub fn named(place: &Place) -> String {
    let namespace = place.namespace.as_ref().map(|it| format!("{it}/")).unwrap_or_default();
    namespace + &place.name
}

/// `deployment shop/cart`, `node one`.
pub fn spoken(place: &Place) -> String {
    format!("{} {}", place.title.to_lowercase(), named(place))
}

/// `2026-12-28T10:00:00Z`, from milliseconds since 1970.
fn stamp(now: i64) -> String {
    let seconds = now.div_euclid(1_000);
    let (days, of_day) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    // The days of the Gregorian calendar, in eras of 400 years that begin in March.
    let day = days + 719_468;
    let (era, of_era) = (day.div_euclid(146_097), day.rem_euclid(146_097));
    let year = (of_era - of_era / 1_460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year + year / 4 - year / 100);
    let month = (5 * of_year + 2) / 153;
    let day = of_year - (153 * month + 2) / 5 + 1;
    let month = if month < 10 { month + 3 } else { month - 9 };
    let year = year + era * 400 + i64::from(month <= 2);
    let (hour, minute, second) = (of_day / 3_600, of_day / 60 % 60, of_day % 60);
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

#[cfg(test)]
mod tests;
