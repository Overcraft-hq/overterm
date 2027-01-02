//! Which of a cluster's objects deploy a checkout, and why that is said. Two ways lead to
//! one:
//!
//! - **The workloads that somebody bound to the checkout.** The marks on them name what
//!   deploys them. It is asked for once, for the cluster may not have it: Argo CD may run in
//!   another. Where nothing marks them, an Application that deploys the same image there
//!   probably does.
//! - **Where the checkout is from.** An Application names the repository and the path that
//!   its manifests are at, one of Flux's objects a source that does. The repository is held
//!   against the checkout's remotes, and the path looked up in it.
//!
//! Where no Application can be read, and only marks tell of Argo CD's apps:
//! [`marked`]. All of it as lines: [`deploys`].

pub mod bound;
pub mod deploys;
pub mod marked;

use std::collections::HashSet;
use std::fmt;
use std::path::PathBuf;

use crate::app::MemberKey;
use crate::controllers::home;
use crate::ladder::Peers;
use crate::object::{Key, Object, Role};
use crate::owner::Owner;
use crate::path::{Inside, Place};
use crate::repository::Repository;

/// One checkout, as its own git knows it: nothing is fetched for this.
#[derive(Clone, Debug)]
pub struct Checkout {
    /// Its top.
    pub root: PathBuf,
    pub remotes: Vec<Remote>,
    pub branch: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Remote {
    pub name: String,
    pub repository: Repository,
    /// What `refs/remotes/<name>/HEAD` says.
    pub default_branch: Option<String>,
}

/// A workload that somebody bound to the checkout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bound {
    pub key: MemberKey,
    /// Who deploys it by its marks.
    pub owners: Vec<Owner>,
    pub images: Vec<String>,
}

/// What came of asking for an owner.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Asked {
    There,
    /// The cluster has none of the name, or doesn't know the kind.
    NotThere,
    /// Nobody may read it, or it didn't answer: that says nothing of whether it is there.
    Unread,
}

/// Why something is said to deploy the checkout.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
    /// The marks on these name it.
    Owns(Vec<MemberKey>),
    /// These have no mark, and it deploys their image.
    SameImage(Vec<MemberKey>),
    /// Its manifests are here. `source`: which of an Application's sources, where it has
    /// several.
    Here {
        at: Inside,
        source: Option<usize>,
    },
    /// It takes something from this repository, and that isn't here: why.
    Repository {
        why: String,
        source: Option<usize>,
    },
    /// The marks on a workload name it, and it isn't in the cluster that is looked at.
    NotInCluster(String),
    /// An app that only marks tell of: the checkout's manifests name so many of its
    /// objects. That isn't to say that it is deployed from here: a copy of a repository
    /// names the same.
    Describes {
        count: usize,
        of: usize,
    },
    Probably(String),
}

impl Why {
    pub(crate) fn source(&self) -> Option<usize> {
        match self {
            Self::Here { source, .. } | Self::Repository { source, .. } => *source,
            _ => None,
        }
    }

    pub(crate) fn is_from_repository(&self) -> bool {
        matches!(self, Self::Here { .. } | Self::Repository { .. })
    }
}

/// `apps/web`, `owns Deployment checkout-api`.
impl fmt::Display for Why {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let named = |keys: &[MemberKey], said: fn(&MemberKey) -> String| {
            keys.iter().map(said).collect::<Vec<_>>().join(", ")
        };
        match self {
            Self::Owns(keys) => write!(f, "owns {}", named(keys, ToString::to_string)),
            Self::SameImage(keys) => {
                write!(f, "probably deploys {} (same image)", named(keys, |key| key.name.clone()))
            }
            Self::Here { at, .. } => at.fmt(f),
            Self::Repository { why, .. } | Self::NotInCluster(why) => f.write_str(why),
            Self::Describes { count, of } => {
                let what = if *of == 1 { "object" } else { "objects" };
                write!(f, "this checkout's manifests name {count} of its {of} {what} read here")
            }
            Self::Probably(words) => write!(f, "probably: {words}"),
        }
    }
}

/// An object that deploys the checkout, or may.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    pub key: Key,
    pub whys: Vec<Why>,
    /// `tracks main; this branch is fix/orders`.
    pub tracks: Option<String>,
}

/// Whom to ask for: everybody that the marks on `bound` name, and what each owns. Those that
/// are sure come first.
pub fn owners(bound: &[Bound]) -> Vec<(Owner, Vec<MemberKey>)> {
    let mut all: Vec<(Owner, Vec<MemberKey>)> = Vec::new();
    for workload in bound {
        for owner in &workload.owners {
            let at = all.iter().position(|(known, _)| known == owner).unwrap_or_else(|| {
                all.push((owner.clone(), Vec::new()));
                all.len() - 1
            });
            if !all[at].1.contains(&workload.key) {
                all[at].1.push(workload.key.clone());
            }
        }
    }
    all.sort_by_cached_key(|(owner, _)| (!owner.is_certain(), asked_for(owner)));
    all
}

/// Where an owner is asked for: at home, unless its marks say where it is.
pub fn asked_for(owner: &Owner) -> Key {
    let namespace = owner.namespace.as_deref().unwrap_or(home(owner.role.tool()));
    Key::new(owner.role, Some(namespace), &owner.name)
}

/// All that deploy `checkout` of what was read, the owners first.
///
/// `owned`: what [`owners`] says, and what came of asking. A label that charts have too
/// counts as an owner only where the Application [manages](crate::detail::manages) the
/// workload; else it is to be said as not there. `context`: the cluster's name, for a person.
pub fn found(
    checkout: &Checkout,
    bound: &[Bound],
    owned: &[(Owner, Vec<MemberKey>, Asked)],
    objects: &Peers,
    context: &str,
) -> Vec<Found> {
    let mut all: Vec<(Key, Vec<Why>)> = Vec::new();
    let mut add = |key: &Key, why: Why| match all.iter_mut().find(|(known, _)| known == key) {
        Some((_, whys)) if whys.contains(&why) => {}
        Some((_, whys)) => whys.push(why),
        None => all.push((key.clone(), vec![why])),
    };
    for (owner, workloads, asked) in owned {
        let key = asked_for(owner);
        match asked {
            Asked::There if objects.get(&key).is_some() => add(&key, Why::Owns(workloads.clone())),
            Asked::NotThere if owner.is_certain() => {
                let tool = owner.role.tool();
                let said = Key::new(owner.role, owner.namespace.as_deref(), &owner.name);
                let why = format!("managed by {tool} {said} (not in {context})");
                add(&key, Why::NotInCluster(why));
            }
            _ => {}
        }
    }
    let mut deploying: Vec<&Object> = objects
        .iter()
        .filter(|object| {
            matches!(object.key.role, Role::Application | Role::Kustomization | Role::HelmRelease)
        })
        .collect();
    deploying.sort_by(|a, b| a.key.cmp(&b.key));
    for object in &deploying {
        if let Some(why) = from(object, checkout, objects) {
            add(&object.key, why);
        }
    }
    let marked: HashSet<_> = owned.iter().flat_map(|(_, workloads, _)| workloads).collect();
    let unmarked: Vec<_> = bound.iter().filter(|it| !marked.contains(&it.key)).collect();
    for object in &deploying {
        let same = same_image(object, &unmarked);
        if !same.is_empty() {
            add(&object.key, Why::SameImage(same));
        }
    }
    let found = |(key, whys): (Key, Vec<Why>)| {
        let source = whys.iter().find(|why| why.is_from_repository()).and_then(Why::source);
        let object = objects.get(&key);
        let tracks = object.and_then(|object| tracks(object, source, checkout, objects));
        Found { key, whys, tracks }
    };
    all.into_iter().map(found).collect()
}

/// Which of `workloads` an Application has the image of. An image that many use, a
/// database's say, is only its where it deploys to the workload's namespace: where its
/// objects are, or its destination before it has any.
fn same_image(object: &Object, workloads: &[&Bound]) -> Vec<MemberKey> {
    let Some(application) = object.application().filter(|_| object.elsewhere().is_none()) else {
        return Vec::new();
    };
    let to = object.destination.as_ref().and_then(|to| to.namespace.as_deref());
    let managed = object.managed.iter().flat_map(|managed| &managed.namespaces);
    let mut namespaces: HashSet<_> = managed.map(|name| &**name).collect();
    if namespaces.is_empty() {
        namespaces.extend(to);
    }
    let has_more = object.managed.as_ref().is_some_and(|managed| managed.has_more);
    let is_there = |key: &MemberKey| {
        namespaces.is_empty()
            || has_more
            || key.namespace.as_deref().is_some_and(|name| namespaces.contains(name))
    };
    let has = |workload: &&&Bound| {
        is_there(&workload.key)
            && workload.images.iter().any(|image| application.images.contains(image))
    };
    workloads.iter().filter(has).map(|workload| workload.key.clone()).collect()
}

/// How `object` takes its manifests from the checkout, if it does. Of an Application's
/// sources one whose path is here counts before one that isn't.
fn from(object: &Object, checkout: &Checkout, objects: &Peers) -> Option<Why> {
    if object.key.role == Role::Application {
        let are_several = object.sources.len() > 1;
        let mut other = None;
        for (at, source) in object.sources.iter().enumerate() {
            if !source.repository().is_some_and(|it| checkout.has(&it)) {
                continue;
            }
            let at = are_several.then_some(at);
            let why = match (&source.path, &source.values_for) {
                (None, Some(_)) => {
                    Why::Repository { why: "values from this repository".into(), source: at }
                }
                (path, _) => checkout.place(path.as_deref().unwrap_or_default(), at),
            };
            if matches!(why, Why::Here { .. }) {
                return Some(why);
            }
            other = other.or(Some(why));
        }
        return other;
    }
    let (source, asks) = source_of(object, objects)?;
    match source.key.role {
        Role::GitRepository => {
            let repository = source.sources.first()?.repository()?;
            let own = asks.sources.first();
            let path = own.and_then(|own| own.path.as_deref().or(own.chart.as_deref()));
            checkout.has(&repository).then(|| checkout.place(path.unwrap_or_default(), None))
        }
        Role::OciRepository => {
            let (repository, _) = source.flux()?.artifact.as_ref()?.made_from.as_ref()?;
            let why = || "an OCI artifact built from this repository".into();
            checkout.has(repository).then(|| Why::Repository { why: why(), source: None })
        }
        _ => None,
    }
}

/// The one of Flux's sources that `object` takes its manifests from, and who names it with
/// the path: `object`, or the HelmChart that it names.
pub(crate) fn source_of<'a>(
    object: &'a Object,
    objects: &Peers<'a>,
) -> Option<(&'a Object, &'a Object)> {
    let flux = object.flux()?;
    let source = objects.get(flux.source.as_ref().or(flux.chart.as_ref())?)?;
    match source.key.role {
        Role::HelmChart => Some((objects.get(source.flux()?.source.as_ref()?)?, source)),
        _ => Some((source, object)),
    }
}

/// What `object` follows, and whether that is another branch than is checked out.
fn tracks(
    object: &Object,
    source: Option<usize>,
    checkout: &Checkout,
    objects: &Peers,
) -> Option<String> {
    let Tracked { name, is_gits, .. } = tracked(object, source, checkout, objects)?;
    let name = name.unwrap_or_else(|| "the default branch".into());
    let branch = checkout.branch.as_deref();
    Some(match branch.filter(|branch| is_gits && *branch != name) {
        Some(branch) => format!("tracks {name}; this branch is {branch}"),
        None => format!("tracks {name}"),
    })
}

/// What an object follows.
pub(crate) struct Tracked {
    /// `None` for a default branch that nobody here knows.
    pub name: Option<String>,
    /// An artifact's tag is no branch.
    pub is_gits: bool,
    /// Which of the checkout's remotes it follows it at.
    pub remote: Option<String>,
}

/// `source`: which of an Application's sources, where that is known.
pub(crate) fn tracked(
    object: &Object,
    source: Option<usize>,
    checkout: &Checkout,
    objects: &Peers,
) -> Option<Tracked> {
    if object.key.role != Role::Application {
        let (source, _) = source_of(object, objects)?;
        let is_gits = source.key.role == Role::GitRepository;
        let repository = source.sources.first().filter(|_| is_gits).and_then(|it| it.repository());
        let remote = repository.and_then(|it| checkout.remotes_of(&it).next());
        return Some(Tracked {
            name: Some(source.flux()?.follows.clone()?),
            is_gits,
            remote: remote.map(|it| it.name.clone()),
        });
    }
    let is_ours =
        |source: &crate::source::Source| source.repository().is_some_and(|it| checkout.has(&it));
    let at = source.or_else(|| object.sources.iter().position(is_ours)).unwrap_or(0);
    let source = object.sources.get(at)?;
    let repository = source.repository();
    let remotes = || repository.iter().flat_map(|it| checkout.remotes_of(it));
    let known = remotes().find(|it| it.default_branch.is_some());
    let (name, remote) = match source.target_revision.as_deref() {
        None | Some("HEAD") => (known.and_then(|it| it.default_branch.clone()), known),
        Some(revision) => (Some(revision.to_owned()), known),
    };
    let remote = remote.or_else(|| remotes().next()).map(|it| it.name.clone());
    Some(Tracked { name, is_gits: true, remote })
}

impl Checkout {
    /// Whether one of its remotes is `repository`.
    fn has(&self, repository: &Repository) -> bool {
        self.remotes_of(repository).next().is_some()
    }

    fn remotes_of(&self, repository: &Repository) -> impl Iterator<Item = &Remote> {
        self.remotes.iter().filter(move |remote| remote.repository == *repository)
    }

    fn place(&self, path: &str, source: Option<usize>) -> Why {
        match Place::of(path, &self.root) {
            Place::There(at) => Why::Here { at, source },
            other => Why::Repository { why: other.to_string(), source },
        }
    }
}
