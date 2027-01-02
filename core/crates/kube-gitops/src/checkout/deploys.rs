//! What deploys a checkout, in a person's words: a line for each, and what couldn't be said.
//! All that was read comes in here; [`found`](super::found) and [`marked`](super::marked) say
//! which it is.

use std::sync::Arc;

use super::bound::Seen;
use super::marked::{self, Answer, Compared, Of};
use super::{Asked, Bound, Checkout, Why, asked_for, found, owners};
use crate::app::{App, AppKey, MemberKey};
use crate::apps::Apps;
use crate::controllers::home;
use crate::ladder::{Peers, State};
use crate::manifests::Manifests;
use crate::object::{Key, Object, Role, Tool};
use crate::reach::Question;
use crate::summary::judged;

/// What came of asking for one that a mark names.
#[derive(Clone, Debug)]
pub struct Answered {
    /// Where it was asked for.
    pub key: Key,
    pub asked: Asked,
    pub object: Option<Object>,
    /// Those of the bound workloads that it says are its.
    pub manages: Vec<MemberKey>,
}

/// What was read of the whole cluster.
#[derive(Clone, Copy, Debug)]
pub struct Across<'a> {
    pub objects: &'a [Object],
    /// By the marks, where they are looked for.
    pub apps: &'a Apps,
    /// What of the workloads wasn't looked at.
    pub unread: &'a [String],
    pub is_reading: bool,
}

#[derive(Clone, Copy, Debug)]
pub struct Read<'a> {
    pub checkout: &'a Checkout,
    pub manifests: &'a Manifests,
    /// The bound ones.
    pub context: &'a str,
    pub namespace: &'a str,
    pub bound: &'a [Seen],
    /// Those that were asked for: [`owners`] says which.
    pub owners: &'a [Answered],
    /// Whether an Application here says what Argo CD deploys. Where none does, its marks do.
    pub has_applications: bool,
    /// `None` where nobody looked: on a context marked as production a person asks for it.
    pub across: Option<Across<'a>>,
    pub now: i64,
}

/// What a line leads to.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Goes {
    Object(Key),
    App(AppKey),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    /// `None` for one that isn't here.
    pub goes: Option<Goes>,
    /// `Application argocd/shop`.
    pub name: String,
    pub state: Option<State>,
    /// The state's word.
    pub word: String,
    /// Why it is said to deploy the checkout.
    pub whys: String,
    /// How it is, in a line; what its health is of.
    pub more: Vec<String>,
    /// Whether what is checked out has got there, to be asked of the checkout's git. Only of
    /// one that takes its manifests from the repository.
    pub reach: Option<Question>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Deploys {
    pub lines: Vec<Line>,
    pub notes: Vec<String>,
}

/// Whom to ask for by the marks on what is bound, the sure ones first. Where Argo CD's
/// Applications are elsewhere none of them is asked for.
pub fn wanted(bound: &[Seen], has_applications: bool) -> Vec<Key> {
    let bound: Vec<Bound> = bound.iter().map(Seen::bound).collect();
    let owners = owners(&bound).into_iter().map(|it| it.0);
    let owners = owners.filter(|it| has_applications || it.role != Role::Application);
    let mut keys = Vec::new();
    for key in owners.map(|it| asked_for(&it)) {
        if !keys.contains(&key) {
            keys.push(key);
        }
    }
    keys
}

pub fn deploys(read: &Read) -> Deploys {
    let mut deploys = by_objects(read);
    if !read.has_applications {
        by_marks(read, &mut deploys);
    }
    let is_all_read = read.across.is_some_and(|it| !it.is_reading);
    if deploys.lines.is_empty() && deploys.notes.is_empty() && is_all_read {
        deploys.notes.push(
            "Nothing in this cluster says that it deploys this checkout: no mark on what is \
             bound, and no object from this repository."
                .into(),
        );
    }
    deploys
}

fn by_objects(read: &Read) -> Deploys {
    let mut deploys = Deploys::default();
    let across = read.across.map(|it| it.objects).unwrap_or_default();
    let mut objects = across.to_vec();
    for object in read.owners.iter().filter_map(|it| it.object.as_ref()) {
        if !objects.iter().any(|it| it.key == object.key) {
            objects.push(object.clone());
        }
    }
    let judged = judged(&objects, read.now, &[]);
    let bound: Vec<Bound> = read.bound.iter().map(Seen::bound).collect();
    let mut owned = Vec::new();
    for (mut owner, mut workloads) in owners(&bound) {
        let is_app = owner.role == Role::Application;
        if is_app && !read.has_applications {
            continue;
        }
        let key = asked_for(&owner);
        let Some(answer) = read.owners.iter().find(|it| it.key == key) else { continue };
        let mut asked = answer.asked;
        if is_app && !owner.is_certain() {
            workloads.retain(|it| answer.manages.contains(it));
            if workloads.is_empty() {
                asked = Asked::NotThere;
            }
        } else if is_app && asked == Asked::NotThere && owner.namespace.is_none() {
            // No mark says where Argo CD is, and it isn't at home everywhere.
            let apps = || across.iter().filter(|it| it.key.role == Role::Application);
            let named: Vec<_> = apps().filter(|it| it.key.name == owner.name).collect();
            let at_home = home(Tool::ArgoCd);
            if let [one] = &named[..] {
                (owner.namespace, asked) = (one.key.namespace.clone(), Asked::There);
            } else if !apps().any(|it| it.key.namespace.as_deref() == Some(at_home)) {
                asked = Asked::Unread;
                deploys.notes.push(format!(
                    "{} wasn't found in {at_home}; where Argo CD is here isn't known",
                    owner.name
                ));
            }
        }
        if answer.asked == Asked::Unread {
            deploys.notes.push(format!("{key} couldn't be read"));
        }
        owned.push((owner, workloads, asked));
    }
    let peers = Peers::of(&objects);
    for one in found(read.checkout, &bound, &owned, &peers, read.context) {
        let is_here = !one.whys.iter().any(|it| matches!(it, Why::NotInCluster(_)));
        let verdict = judged.iter().find(|it| it.object.key == one.key).map(|it| &it.verdict);
        let verdict = verdict.filter(|_| is_here);
        let why = verdict.map(|it| it.why.clone()).filter(|it| !it.is_empty());
        let from = one.whys.iter().find(|it| it.is_from_repository()).filter(|_| is_here);
        let reach = from.zip(peers.get(&one.key)).and_then(|(from, object)| {
            let word = verdict.map(|it| it.state.to_string());
            Question::of(object, from, read.checkout, &peers, word.as_deref())
        });
        deploys.lines.push(Line {
            name: one.key.to_string(),
            goes: is_here.then_some(Goes::Object(one.key)),
            state: verdict.map(|it| it.state),
            word: verdict.map(|it| it.state.to_string()).unwrap_or_default(),
            whys: said(&one.whys),
            more: why.into_iter().chain(one.tracks).collect(),
            reach,
        });
    }
    deploys
}

/// Argo CD's apps where only marks tell of them.
fn by_marks(read: &Read, deploys: &mut Deploys) {
    let mut own = Apps::default();
    own.merge(read.bound.iter().map(|it| it.member.clone()).collect(), &[]);
    let across = read.across.filter(|it| !it.is_reading);
    // A label that charts have too makes no owner.
    let own: Vec<(Arc<App>, Vec<MemberKey>)> = match own.is_probable() {
        true => Vec::new(),
        false => own
            .iter()
            .map(|app| (app.clone(), app.members.iter().map(|it| it.key.clone()).collect()))
            .collect(),
    };
    let compared = across.map(|it| Compared {
        checkout: read.checkout,
        namespace: read.namespace,
        manifests: read.manifests,
        apps: it.apps,
        unread: it.unread,
    });
    let answer = marked::found(&own, compared.as_ref());
    for one in answer.found.iter().chain(&answer.probably) {
        let whole = across.and_then(|it| it.apps.get(&one.app.key));
        let (app, of) = match whole {
            Some(app) => {
                let workloads = app.members.iter().filter(|it| it.key.kind.is_workload());
                (app.clone(), Of::Rows(workloads.count()))
            }
            None => (
                marked::without_rollouts(&one.app, "its Rollouts weren't read"),
                Of::Bound {
                    count: one.app.members.len(),
                    rollouts: 0,
                    elsewhere: None,
                    is_whole: false,
                },
            ),
        };
        deploys.lines.push(Line {
            goes: Some(Goes::App(app.key.clone())),
            name: format!("Argo CD app {}", app.key),
            state: Some(app.health.state),
            word: app.health.word(),
            whys: said(&one.whys),
            more: vec![of.to_string()],
            reach: None,
        });
    }
    deploys.notes.extend(answer.more());
    let Answer { too_many, besides, nothing, .. } = answer;
    // That no app matched is no news where something else deploys it.
    let nothing = nothing.filter(|_| deploys.lines.is_empty());
    deploys.notes.extend(too_many.into_iter().chain(nothing).chain(besides));
}

fn said(whys: &[Why]) -> String {
    whys.iter().map(ToString::to_string).collect::<Vec<_>>().join("; ")
}
