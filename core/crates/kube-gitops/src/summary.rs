//! Many objects together: which kinds a cluster has of them, how all of them
//! are, what is in a scope.

use std::cmp::Ordering;
use std::collections::{BTreeMap, HashMap, HashSet};

use overterm_kube_rows::discovery::{Discovery, Served, Verb};
use overterm_kube_rows::scope::Scope;

use crate::ladder::{Peers, State, Tag, Verdict, upstream};
use crate::object::{Key, Object, Role, Tool};

/// The kinds a server has of them that can be listed.
pub fn served(discovery: &Discovery) -> impl Iterator<Item = (Role, &Served)> {
    discovery
        .kinds()
        .iter()
        .filter(|served| served.verbs.has(Verb::List))
        .filter_map(|served| Some((Role::of_kind(&served.kind)?, served)))
}

/// Whether there is anything to show: Argo CD's Applications, or a kind of
/// Flux's. A cluster Argo CD deploys to from another has neither.
pub fn is_any_served(discovery: &Discovery) -> bool {
    discovery.kinds().iter().any(|served| {
        Role::of_kind(&served.kind) == Some(Role::Application)
            || served.kind.group.ends_with(".toolkit.fluxcd.io")
    })
}

/// An object and how it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Judged<'a> {
    pub object: &'a Object,
    pub verdict: Verdict,
}

/// How each of `objects` is at `now`, what needs a person first and of those what
/// needs one longest. Called again as time goes by; nothing is read for it.
///
/// `unwell`: the tools whose controller isn't ready, so what they say may be old.
pub fn judged<'a>(objects: &'a [Object], now: i64, unwell: &[Tool]) -> Vec<Judged<'a>> {
    let peers = Peers::of(objects);
    let judged = objects.iter().map(|object| {
        let mut verdict = Verdict::of(object, now, &peers);
        if unwell.contains(&object.key.role.tool()) {
            verdict.tags.push(Tag::MayBeStale);
        }
        Judged { object, verdict }
    });
    let mut judged: Vec<_> = judged.collect();
    judged.sort_by(order);
    judged
}

fn order(a: &Judged, b: &Judged) -> Ordering {
    fn by<'a>(of: &Judged<'a>) -> (State, i64, &'a Option<String>, &'a str, Role) {
        let since = of.verdict.since.or(of.object.created).unwrap_or(i64::MAX);
        let key = &of.object.key;
        (of.verdict.state, since, &key.namespace, &key.name, key.role)
    }
    by(a).cmp(&by(b))
}

/// How many are in each state.
pub fn counts(judged: &[Judged]) -> BTreeMap<State, usize> {
    let mut counts = BTreeMap::new();
    for one in judged {
        *counts.entry(one.verdict.state).or_default() += 1;
    }
    counts
}

/// Whether an object lives in `scope` or deploys into it. Before it deployed
/// anything, its destination says where; one that deploys to another cluster
/// deploys nowhere here.
pub fn is_in(object: &Object, scope: &Scope) -> bool {
    if scope.includes(object.key.namespace.as_deref()) {
        return true;
    }
    if object.elsewhere().is_some() {
        return false;
    }
    match object.managed.as_ref().filter(|managed| !managed.namespaces.is_empty()) {
        // One it has more of than are kept is better shown than left out.
        Some(managed) => {
            let mut namespaces = managed.namespaces.iter();
            managed.has_more || namespaces.any(|namespace| scope.includes(Some(namespace)))
        }
        None => {
            let to = object.destination.as_ref().and_then(|to| to.namespace.as_deref());
            to.is_some_and(|namespace| scope.includes(Some(namespace)))
        }
    }
}

/// What there is to show in `scope`: what [`is_in`] it, the ApplicationSets that
/// made any of those, and what those take from.
pub fn kept<'a>(objects: impl IntoIterator<Item = &'a Object>, scope: &Scope) -> Vec<&'a Object> {
    let mut objects: Vec<&Object> = objects.into_iter().collect();
    if scope.is_all() {
        return objects;
    }
    let by_key: HashMap<&Key, &Object> = objects.iter().map(|&of| (&of.key, of)).collect();
    let mut kept: HashSet<&Key> = HashSet::new();
    let mut found = objects.clone();
    found.retain(|object| is_in(object, scope));
    // Each once, so a circle ends.
    while let Some(object) = found.pop() {
        if kept.insert(&object.key) {
            let from = upstream(object).into_iter().chain(object.made_by.clone());
            found.extend(from.filter_map(|key| by_key.get(&key).copied()));
        }
    }
    objects.retain(|object| kept.contains(&object.key));
    objects
}
