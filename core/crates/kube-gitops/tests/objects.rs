//! How Argo CD's and Flux's objects are read, and which are read again, of a server that is
//! made up.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use common::{NOW, with};
use overterm_kube_gitops::object::{Object, Role};
use overterm_kube_gitops::objects::{Objects, follow, instead};
use overterm_kube_rows::discovery::Discovery;
use overterm_kube_rows::follow::Follow;
use overterm_kube_rows::rows::{Limits, Rows};
use overterm_kube_rows::scope::Scope;
use overterm_kube_rows::table::Reader;
use overterm_kube_rows::wire::{Heard, Now, Occasion, Request, Step};
use proptest::prelude::*;
use serde_json::{Value, json};

const fn seconds(count: u64) -> Duration {
    Duration::from_secs(count)
}

/// An object as its server has it.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Whole {
    is_well: bool,
    revision: String,
    /// In no cell: another branch, somebody suspended it.
    spec: i64,
    version: u64,
    /// Argo CD syncs it, or Flux reconciles it, which no cell says.
    is_busy: bool,
}

const READY: [&str; 2] = ["False", "True"];

/// Applications in `argocd` and Kustomizations in `flux-system`, by their names.
#[derive(Clone, Debug, Default)]
struct Server {
    all: BTreeMap<(Role, String), Whole>,
    version: u64,
    /// Asked for it says no.
    refuses: BTreeSet<String>,
    /// More than so many objects in one answer are too long.
    longest: Option<usize>,
    /// Its column of revisions says them in a way of its own.
    is_odd: bool,
}

const APP: Role = Role::Application;
const KS: Role = Role::Kustomization;

impl Server {
    fn of(role: Role, count: usize) -> Self {
        let mut server = Self::default();
        for at in 0..count {
            server.set(role, &format!("acme-{at:03}"), true, "a77b0d1");
        }
        server
    }

    fn set(&mut self, role: Role, name: &str, is_well: bool, revision: &str) {
        self.version += 1;
        let whole = self.all.entry((role, name.into())).or_insert_with(|| Whole {
            is_well,
            revision: String::new(),
            spec: 9_000,
            version: 0,
            is_busy: false,
        });
        (whole.is_well, whole.revision, whole.version) = (is_well, revision.into(), self.version);
    }

    /// Something about it is another, and nothing that is of interest.
    fn touch(&mut self, role: Role, name: &str) {
        self.version += 1;
        self.all.get_mut(&(role, name.into())).unwrap().version = self.version;
    }

    fn metadata(role: Role, name: &str, whole: &Whole) -> Value {
        json!({
            "name": name, "namespace": home(role), "resourceVersion": whole.version.to_string(),
            "managedFields": [
                { "manager": "kubectl", "time": common::ago(whole.spec), "fieldsV1": { "f:spec": {} } },
                { "manager": "controller", "time": common::ago(0), "fieldsV1": { "f:status": {} } },
            ],
        })
    }

    fn whole(&self, role: Role, name: &str) -> Option<Value> {
        let whole = self.all.get(&(role, name.into()))?;
        let revision = &whole.revision;
        let object = match role {
            APP => {
                let health = if whole.is_well { "Healthy" } else { "Degraded" };
                let phase = if whole.is_busy { "Running" } else { "Succeeded" };
                let status = json!({
                    "sync": { "status": "Synced", "revision": revision },
                    "health": { "status": health },
                    "operationState": { "phase": phase, "startedAt": common::ago(30) },
                });
                common::application(name, json!({}), status)
            }
            _ => {
                let ready = READY[usize::from(whole.is_well)];
                let condition = common::ready(ready, "X", &format!("Applied {revision}"), 60);
                let mut conditions = vec![condition];
                conditions.extend(whole.is_busy.then(
                    || json!({ "type": "Reconciling", "status": "True", "reason": "Progressing" }),
                ));
                common::flux(role, name, json!({}), json!({ "conditions": conditions }))
            }
        };
        Some(with(object, json!({ "metadata": Self::metadata(role, name, whole) })))
    }

    fn of_role(&self, role: Role) -> impl Iterator<Item = (&String, &Whole)> {
        self.all.iter().filter(move |((its, _), _)| *its == role).map(|((_, name), it)| (name, it))
    }

    /// The answer to a GET.
    fn answer(&self, path: &str) -> Reply {
        let (path, query) = path.split_once('?').unwrap_or((path, ""));
        let role = if path.contains("/applications") { APP } else { KS };
        if self.refuses.iter().any(|refused| path.starts_with(&**refused) || path == refused) {
            return Reply::Code(403);
        }
        let last = path.rsplit('/').next().unwrap();
        if query.is_empty() {
            return match self.whole(role, last) {
                Some(whole) => Reply::Body(whole.to_string()),
                None => Reply::Code(404),
            };
        }
        let of = |name: &str| {
            let mut pairs = query.split('&').filter_map(|pair| pair.split_once('='));
            pairs.find(|(key, _)| *key == name).map(|(_, value)| value.to_owned())
        };
        let limit: usize = of("limit").unwrap().parse().unwrap();
        if self.longest.is_some_and(|longest| limit > longest) {
            return Reply::TooLong;
        }
        let names: Vec<_> = self.of_role(role).map(|(name, _)| name.clone()).collect();
        let is_here = !path.contains("/namespaces/")
            || path.contains(&format!("/namespaces/{}/", home(role)));
        let is_here = is_here && !path.contains("/helmrepositories");
        let names = if is_here { names } else { Vec::new() };
        let from = of("continue")
            .map_or(0, |after| names.iter().position(|name| *name >= after).unwrap_or(names.len()));
        let page: Vec<_> = names[from..].iter().take(limit).collect();
        let items: Vec<_> = page
            .iter()
            .map(|name| {
                let mut whole = self.whole(role, name).unwrap();
                // A list needn't say what its objects are.
                whole
                    .as_object_mut()
                    .unwrap()
                    .retain(|key, _| key != "kind" && key != "apiVersion");
                whole
            })
            .collect();
        let next = names.get(from + page.len());
        let left = names.len() - from - page.len();
        Reply::Body(
            json!({
                "metadata": { "continue": next, "remainingItemCount": left }, "items": items,
            })
            .to_string(),
        )
    }

    /// Its rows, as they are followed.
    fn rows(&self, role: Role) -> Follow {
        let (columns, kind) = match role {
            APP => {
                (&["Name", "Sync Status", "Health Status", "Revision", "Age"][..], "applications")
            }
            _ => (&["Name", "Ready", "Status", "Age"][..], "kustomizations"),
        };
        let row = |(name, whole): (&String, &Whole)| {
            let is_well = usize::from(whole.is_well);
            let mut cells = vec![json!(name)];
            match role {
                APP => {
                    let health = ["Degraded", "Healthy"][is_well];
                    let odd = if self.is_odd { "git:" } else { "" };
                    let revision = format!("{odd}{}", whole.revision);
                    cells.extend([json!("Synced"), json!(health), json!(revision)]);
                }
                _ => {
                    let status = format!("Applied {}", whole.revision);
                    cells.extend([json!(READY[is_well]), json!(status)]);
                }
            }
            // Another each time it is said.
            cells.push(json!(format!("{}s", whole.version)));
            json!({
                "cells": cells, "object": { "metadata": Self::metadata(role, name, whole) },
            })
        };
        let columns = columns.iter().map(|name| json!({ "name": name, "type": "string" }));
        let answer = json!({
            "kind": "Table", "metadata": { "resourceVersion": "1" },
            "columnDefinitions": columns.collect::<Vec<_>>(),
            "rows": self.of_role(role).map(row).collect::<Vec<_>>(),
        });
        // As its list is followed, with what is kept of each.
        let mut lists = follow(&discovery(), 1);
        let (_, mut follow) = lists.remove(usize::from(role != APP));
        let now = Now { since: Duration::ZERO, clock: NOW };
        let Some(Step::Ask { request, ask, .. }) = follow.next(now) else { panic!("{kind}") };
        assert!(ask.path.contains(kind), "{}", ask.path);
        let body = answer.to_string();
        let heard = Heard::Answer { code: 200, retry_after: None, body: body.as_bytes() };
        follow.heard(request, heard, now);
        follow
    }
}

enum Reply {
    Body(String),
    Code(u16),
    TooLong,
}

fn home(role: Role) -> &'static str {
    if role == APP { "argocd" } else { "flux-system" }
}

/// A server that has both.
fn discovery() -> Discovery {
    let all = common::lists::ALL;
    let group = |group: &str, version: &str, resource: &str, kind: &str| {
        json!({ "metadata": { "name": group }, "versions": [{
            "version": version, "freshness": "Current", "resources": [{
                "resource": resource, "scope": "Namespaced", "verbs": all,
                "responseKind": { "group": group, "version": version, "kind": kind },
            }],
        }] })
    };
    common::discovered(vec![
        group("argoproj.io", "v1alpha1", "applications", "Application"),
        group("kustomize.toolkit.fluxcd.io", "v1", "kustomizations", "Kustomization"),
        group("source.toolkit.fluxcd.io", "v1", "helmrepositories", "HelmRepository"),
    ])
}

/// Somebody who looks at them.
struct World {
    server: Server,
    objects: Objects,
    at: Duration,
    /// What is asked for and not answered.
    open: Vec<(Request, String)>,
    /// All that was asked for and wasn't given up, and when.
    sent: Vec<(Duration, String)>,
    /// What was last asked for in vain.
    in_vain: BTreeSet<String>,
}

impl World {
    fn of(server: Server) -> Self {
        let objects = Objects::new(&discovery(), &[], &Scope::all());
        let at = seconds(1_000);
        Self { server, objects, at, open: vec![], sent: vec![], in_vain: BTreeSet::new() }
    }

    fn now(&self) -> Now {
        Now { since: self.at, clock: NOW }
    }

    /// Asks for all it wants now, and says what that is.
    fn asks(&mut self) -> Vec<String> {
        let mut asked = Vec::new();
        while let Some(step) = self.objects.next(self.now()) {
            match step {
                Step::Ask { request, ask, streams } => {
                    assert!(!streams && ask.accept == "application/json");
                    self.open.push((request, ask.path.clone()));
                    self.sent.push((self.at, ask.path.clone()));
                    self.in_vain.remove(&ask.path);
                    asked.push(ask.path);
                }
                Step::Close(request) => {
                    let Some(at) = self.open.iter().position(|(open, _)| *open == request) else {
                        continue;
                    };
                    // Nobody heard anything of it.
                    let (_, path) = self.open.remove(at);
                    let last = self.sent.iter().rposition(|(_, sent)| *sent == path);
                    last.map(|last| self.sent.remove(last));
                }
            }
        }
        let wakes = self.objects.wakes();
        assert!(wakes.is_none_or(|at| at > self.at), "it would go round and round: {wakes:?}");
        asked
    }

    fn hear(&mut self, at: usize, reply: &Reply) {
        let (request, path) = self.open.remove(at);
        if !matches!(reply, Reply::Body(_)) {
            self.in_vain.insert(path);
        }
        let heard = match reply {
            Reply::Body(body) => {
                Heard::Answer { code: 200, retry_after: None, body: body.as_bytes() }
            }
            Reply::Code(code) => Heard::Answer { code: *code, retry_after: None, body: b"" },
            Reply::TooLong => Heard::TooLong("too long"),
        };
        self.objects.heard(request, heard, self.now());
    }

    /// Everything that is asked for is answered, until nothing is. What was asked.
    fn settle(&mut self) -> Vec<String> {
        let mut asked = self.asks();
        while let Some((_, path)) = self.open.first() {
            let reply = self.server.answer(path);
            self.hear(0, &reply);
            asked.extend(self.asks());
        }
        asked
    }

    fn follow(&mut self, role: Role) {
        let follow = self.server.rows(role);
        self.objects.rows(role, follow.list().rows().unwrap(), self.now());
    }

    /// Somebody presses Refresh, and needn't wait for what failed.
    fn press(&mut self) {
        self.objects.retry(Occasion::Press, self.now());
        self.sent.retain(|(_, path)| !self.in_vain.contains(path));
    }

    /// An object that was asked for twice in fifteen seconds.
    fn too_soon(&self) -> Option<&str> {
        let mut last = BTreeMap::new();
        let objects = self.sent.iter().filter(|(_, path)| !path.contains('?'));
        let mut soon = objects.filter_map(|(at, path)| {
            let before = last.insert(path, *at)?;
            (*at < before + seconds(15)).then_some(&**path)
        });
        soon.next()
    }

    /// With all read, rows and objects.
    fn read(server: Server) -> Self {
        let mut world = Self::of(server);
        for role in [APP, KS] {
            world.follow(role);
        }
        world.settle();
        world.at += seconds(60);
        world.sent.clear();
        assert_eq!(world.asks(), [""; 0]);
        assert!(!world.objects.is_reading());
        world
    }

    fn object(&self, role: Role, name: &str) -> Option<&Object> {
        self.objects.iter().find(|object| object.key.role == role && object.key.name == name)
    }

    fn names(&self) -> Vec<&str> {
        self.objects.iter().map(|object| &*object.key.name).collect()
    }
}

const APPS: &str = "/apis/argoproj.io/v1alpha1/applications";
const FLUX: &str = "/apis/kustomize.toolkit.fluxcd.io/v1/kustomizations";
const HELM: &str = "/apis/source.toolkit.fluxcd.io/v1/helmrepositories";

fn one(name: &str) -> String {
    format!("/apis/argoproj.io/v1alpha1/namespaces/argocd/applications/{name}")
}

fn kustomization(name: &str) -> String {
    let all = "/apis/kustomize.toolkit.fluxcd.io/v1/namespaces/flux-system/kustomizations";
    format!("{all}/{name}")
}

#[test]
fn each_kind_is_listed_once_a_page_at_a_time() {
    let mut world = World::of(Server::of(APP, 45));
    assert!(world.objects.is_reading() && !world.objects.news());
    let asked = world.settle();
    let page = |from: &str| format!("{APPS}?limit=20{from}");
    assert_eq!(asked[..2], [page(""), format!("{FLUX}?limit=20")], "no more than two at once");
    let mut asked = asked;
    asked.sort();
    let expected = [
        page(""),
        page("&continue=acme-020"),
        page("&continue=acme-040"),
        format!("{FLUX}?limit=20"),
        format!("{HELM}?limit=20"),
    ];
    assert_eq!(asked, expected);
    assert_eq!(world.objects.iter().count(), 45);
    assert!(!world.objects.is_reading() && world.objects.news() && !world.objects.news());
    assert_eq!(world.objects.notes(), [""; 0]);
    // The kinds that are followed aren't listed again, the others every five minutes.
    assert_eq!(world.objects.wakes(), Some(world.at + seconds(300)));
    world.at += seconds(300);
    assert_eq!(world.settle(), [format!("{HELM}?limit=20")]);
}

#[test]
fn only_what_says_something_new_is_read_again() {
    let mut server = Server::of(APP, 3);
    server.set(KS, "acme-ks", true, "a77b0d1");
    server.set(APP, "acme-bad", false, "a77b0d1");
    let mut world = World::read(server);
    // One that is well is another every few minutes, and says nothing by it.
    world.server.touch(APP, "acme-000");
    world.server.touch(KS, "acme-ks");
    world.follow(APP);
    world.follow(KS);
    assert_eq!(world.settle(), [""; 0]);
    // One that isn't may say something else now.
    world.server.touch(APP, "acme-bad");
    world.follow(APP);
    assert_eq!(world.settle(), [one("acme-bad")]);
    // Its revision is another; it isn't well any more; it is new.
    world.at += seconds(60);
    world.server.set(APP, "acme-001", true, "c03f9aa");
    world.server.set(APP, "acme-002", false, "a77b0d1");
    world.server.set(APP, "acme-new", true, "a77b0d1");
    world.follow(APP);
    let expected = ["acme-002", "acme-new", "acme-001"];
    assert_eq!(world.settle(), expected.map(one), "those that aren't well first");
    let health = |world: &World, name: &str| {
        let object = world.object(APP, name).unwrap();
        object.application().unwrap().health.clone().unwrap()
    };
    assert_eq!(health(&world, "acme-002"), "Degraded");
    // Somebody suspended it, which no cell says.
    world.server.touch(KS, "acme-ks");
    world.server.all.get_mut(&(KS, "acme-ks".into())).unwrap().spec = 10;
    world.follow(KS);
    let ks = "/apis/kustomize.toolkit.fluxcd.io/v1/namespaces/flux-system/kustomizations/acme-ks";
    assert_eq!(world.settle(), [ks]);
    // And what is gone is gone.
    world.server.all.remove(&(APP, "acme-001".into()));
    world.objects.news();
    world.follow(APP);
    assert!(world.object(APP, "acme-001").is_none() && world.objects.news());
    assert_eq!(world.settle(), [""; 0]);
}

/// Its cells may be the same when that is over, and nothing would tell.
#[test]
fn what_was_read_at_work_is_looked_at_until_that_is_over() {
    for (role, path) in [(APP, one("acme-000")), (KS, kustomization("acme-000"))] {
        let is_busy = |world: &mut World, is_busy: bool| {
            world.server.all.get_mut(&(role, "acme-000".into())).unwrap().is_busy = is_busy;
        };
        let mut world = World::of(Server::of(role, 2));
        is_busy(&mut world, true);
        world.follow(role);
        world.settle();
        world.at += seconds(59);
        assert_eq!(world.settle(), [""; 0]);
        assert_eq!(world.objects.wakes(), Some(world.at + seconds(1)));
        world.at += seconds(1);
        assert_eq!(world.settle(), [&*path]);
        // Nobody looks, and then somebody does.
        world.objects.look(false);
        world.at += seconds(60);
        assert_eq!((world.settle(), world.objects.wakes()), (vec![], None));
        world.objects.look(true);
        assert_eq!(world.settle(), [&*path]);
        // What a row tells comes first, and no sooner than ever.
        world.at += seconds(60);
        world.server.set(role, "acme-001", true, "c03f9aa");
        world.follow(role);
        is_busy(&mut world, false);
        world.server.touch(role, "acme-000");
        let asked = world.settle();
        assert!(asked[0].ends_with("acme-001") && asked[1..] == [&*path], "{asked:?}");
        world.at += seconds(60);
        assert_eq!(world.settle(), [""; 0], "it is over");
    }
    // So many of them are read as their list, once a minute.
    let mut world = World::of(Server::of(APP, 41));
    world.server.all.values_mut().for_each(|it| it.is_busy = true);
    world.follow(APP);
    world.settle();
    world.at += seconds(59);
    assert_eq!(world.settle(), [""; 0]);
    world.at += seconds(1);
    let asked = world.settle();
    assert!(asked.len() == 3 && asked.iter().all(|it| it.contains("?limit=20")), "{asked:?}");
}

#[test]
fn one_object_is_not_asked_for_again_and_again() {
    let mut world = World::read(Server::of(APP, 1));
    for (after, is_asked) in [(0, true), (1, false), (13, false), (1, true), (15, true)] {
        world.at += seconds(after);
        world.server.set(APP, "acme-000", false, "a77b0d1");
        world.follow(APP);
        assert_eq!(!world.settle().is_empty(), is_asked, "{after}");
    }
    // The last change isn't lost for that.
    world.server.set(APP, "acme-000", true, "c03f9aa");
    world.follow(APP);
    assert_eq!(world.asks(), [""; 0]);
    assert_eq!(world.objects.wakes(), Some(world.at + seconds(15)));
    world.at += seconds(15);
    assert_eq!(world.settle(), [one("acme-000")]);
}

#[test]
fn a_row_that_came_after_its_object_is_held_against_it() {
    // It broke between the two.
    let mut world = World::of(Server::of(APP, 2));
    world.settle();
    world.at += seconds(20);
    world.server.set(APP, "acme-001", false, "a77b0d1");
    world.server.touch(APP, "acme-000");
    world.server.set(APP, "acme-new", true, "a77b0d1");
    world.follow(APP);
    assert_eq!(world.settle(), ["acme-001", "acme-new"].map(one));
    // Somebody changed what one is to be, which no cell says. Of the other there is nothing new.
    let mut world = World::of(Server::of(KS, 2));
    world.settle();
    world.at += seconds(20);
    world.server.touch(KS, "acme-000");
    world.server.touch(KS, "acme-001");
    world.server.all.get_mut(&(KS, "acme-001".into())).unwrap().spec = 10;
    world.follow(KS);
    assert_eq!(world.settle(), [kustomization("acme-001")]);
    world.at += seconds(20);
    assert_eq!(world.settle(), [""; 0], "once");
    // The other way round: what changed while the list was read is asked for after it.
    let mut world = World::of(Server::of(APP, 2));
    world.follow(APP);
    let asked = world.asks();
    let stale = world.server.answer(&asked[0]);
    world.server.set(APP, "acme-001", false, "c03f9aa");
    world.at += seconds(1);
    world.follow(APP);
    world.hear(0, &stale);
    world.settle();
    world.at += seconds(15);
    assert_eq!(world.settle(), [one("acme-001")]);
    assert_eq!(world.object(APP, "acme-001").unwrap().revisions.wanted, ["c03f9aa"]);
}

#[test]
fn what_is_known_already_is_not_asked_for() {
    // The same version of it, whatever a column makes of that.
    let mut world = World::of(Server { is_odd: true, ..Server::of(APP, 5) });
    world.settle();
    world.at += seconds(20);
    world.follow(APP);
    assert_eq!(world.settle(), [""; 0]);
    // Then a cell says no more than it did.
    world.server.touch(APP, "acme-001");
    world.follow(APP);
    assert_eq!(world.settle(), [""; 0]);
    // It changed while it was asked for, and the answer has that already.
    let mut world = World::read(Server::of(APP, 1));
    world.server.set(APP, "acme-000", false, "a77b0d1");
    world.follow(APP);
    world.asks();
    world.at += seconds(1);
    world.server.set(APP, "acme-000", false, "c03f9aa");
    world.follow(APP);
    world.settle();
    world.at += seconds(60);
    assert_eq!(world.settle(), [""; 0]);
    // Somebody else asked for it later, and was answered sooner.
    let read = |world: &World| {
        let Some(whole) = world.server.whole(APP, "acme-000") else { panic!() };
        Object::read(whole.to_string().as_bytes(), NOW).unwrap().unwrap()
    };
    let mut other = World::read(Server::of(APP, 1));
    other.server.set(APP, "acme-000", false, "c03f9aa");
    other.objects.read(read(&other), other.now());
    other.follow(APP);
    other.at += seconds(20);
    assert_eq!(other.settle(), [""; 0], "its row says no more than that");
    let old = read(&world);
    let before = world.now();
    world.at += seconds(1);
    world.server.set(APP, "acme-000", true, "77e1a02");
    world.objects.read(read(&world), world.now());
    world.objects.read(old, before);
    assert_eq!(world.object(APP, "acme-000").unwrap().revisions.wanted, ["77e1a02"]);
}

#[test]
fn one_that_came_while_the_list_was_read_is_asked_for_after_it() {
    let mut world = World::of(Server::of(APP, 1));
    let asked = world.asks();
    let page = world.server.answer(&asked[0]);
    world.server.set(APP, "acme-new", true, "a77b0d1");
    world.follow(APP);
    world.hear(0, &page);
    assert!(world.settle().contains(&one("acme-new")));
}

#[test]
fn many_that_changed_at_once_are_read_as_their_list() {
    let mut world = World::read(Server::of(APP, 100));
    let change = |world: &mut World, count: usize, revision: &str| {
        for at in 0..count {
            world.server.set(APP, &format!("acme-{at:03}"), true, revision);
        }
        world.follow(APP);
        world.settle()
    };
    assert_eq!(change(&mut world, 40, "c03f9aa").len(), 40);
    world.at += seconds(20);
    let asked = change(&mut world, 41, "77e1a02");
    assert_eq!(asked.len(), 5, "five pages: {asked:?}");
    assert_eq!(world.object(APP, "acme-040").unwrap().revisions.wanted, ["77e1a02"]);
    // Not twice in a minute.
    world.at += seconds(20);
    assert_eq!(change(&mut world, 60, "5d0c1e2").len(), 60);
    world.at += seconds(40);
    assert_eq!(change(&mut world, 60, "a77b0d1").len(), 5);
}

#[test]
fn a_long_list_ends_and_what_is_not_well_is_read_all_the_same() {
    let mut server = Server::of(APP, 600);
    server.set(APP, "acme-550", false, "a77b0d1");
    let mut world = World::of(server);
    world.follow(APP);
    let asked = world.settle();
    let (pages, singles): (Vec<_>, Vec<_>) = asked.iter().partition(|path| path.contains('?'));
    assert_eq!(pages.iter().filter(|path| path.starts_with(APPS)).count(), 25);
    assert_eq!(singles, [&one("acme-550")]);
    assert_eq!(world.objects.iter().count(), 501);
    let note = "Applications: 500 of 600 read; the others say what their rows do";
    assert_eq!(world.objects.notes(), [note]);
    // Nor is one that came since.
    world.server.set(APP, "acme-599-b", true, "a77b0d1");
    world.follow(APP);
    assert_eq!(world.settle(), [one("acme-599-b")]);
    // Who presses Refresh is told of that one again too.
    world.at += seconds(60);
    world.objects.retry(Occasion::Press, world.now());
    assert!(world.settle().contains(&one("acme-550")));
}

#[test]
fn what_is_past_the_end_of_the_rows_is_not_gone() {
    let mut world = World::read(Server::of(APP, 3));
    let rows = |most: usize| {
        let kind =
            overterm_kube_rows::kind::Kind::new("argoproj.io", "v1alpha1", "applications", true);
        let answer = json!({
            "kind": "Table", "columnDefinitions": [{ "name": "Name" }],
            "rows": [{ "cells": ["acme-000"], "object": { "metadata": {
                "name": "acme-000", "namespace": "argocd",
            } } }, { "cells": ["acme-001"], "object": { "metadata": {
                "name": "acme-001", "namespace": "argocd",
            } } }],
        });
        let table = Reader::new(&kind, None).read(answer.to_string().as_bytes(), None).unwrap();
        let mut rows = Rows::within(kind, Limits { rows: most, ..Limits::default() });
        rows.list(None, table, NOW);
        rows
    };
    assert!(rows(1).is_cut() && !rows(2).is_cut());
    world.objects.rows(APP, &rows(1), world.now());
    assert_eq!(world.names().len(), 3);
    world.objects.rows(APP, &rows(2), world.now());
    assert_eq!(world.names(), ["acme-000", "acme-001"]);
}

#[test]
fn a_page_that_is_too_long_is_asked_for_in_parts() {
    let mut server = Server::of(APP, 12);
    server.longest = Some(5);
    let mut world = World::of(server.clone());
    world.follow(APP);
    let asked = world.settle();
    let of = |limit: usize| {
        let start = format!("{APPS}?limit={limit}");
        asked.iter().filter(|path| path.starts_with(&*start)).count()
    };
    assert_eq!((of(20), of(10), of(5)), (1, 1, 3));
    assert_eq!(asked.iter().filter(|path| path.starts_with(APPS)).count(), 5);
    assert_eq!(world.names().len(), 12);
    // One alone is: that ends it.
    server.longest = Some(0);
    let mut world = World::of(server);
    world.settle();
    let notes = world.objects.notes();
    let first = "Applications: 0 of more read; the others say what their rows do";
    assert_eq!(notes[0], first);
    assert!(!world.objects.is_reading());
}

#[test]
fn what_is_refused_across_the_cluster_is_read_where_it_lives() {
    let mut server = Server::of(APP, 2);
    server.refuses.insert(APPS.into());
    server.refuses.insert("/apis/argoproj.io/v1alpha1/namespaces/shop/".into());
    let scope = Scope::of(["shop", "argocd"]);
    let mut world = World::of(server);
    world.objects = Objects::new(&discovery(), &[], &scope);
    let asked = world.settle();
    let of = |namespace: &str| {
        format!("/apis/argoproj.io/v1alpha1/namespaces/{namespace}/applications?limit=20")
    };
    let apps: Vec<_> = asked.iter().filter(|path| path.contains("applications")).collect();
    assert_eq!(apps, [&format!("{APPS}?limit=20"), &of("argocd"), &of("shop")]);
    assert_eq!(world.objects.places(APP), ["argocd", "shop"]);
    assert_eq!(world.names().len(), 2);
    let note = "Applications refused across the cluster; read in argocd";
    assert_eq!(world.objects.notes(), [note]);
    // Another scope is read in place of that one, and no other kind for it.
    world.objects.look_in(&[], &Scope::of(["web"]), world.now());
    let asked = world.settle();
    assert_eq!(asked, [of("argocd"), of("web")]);
    world.objects.look_in(&[], &Scope::of(["web"]), world.now());
    world.at += seconds(1);
    world.objects.look_in(&["web".into()], &Scope::all(), world.now());
    assert_eq!(world.settle(), [of("web")]);
    assert_eq!(world.names(), [""; 0], "they aren't in what is read now");
    assert_eq!(world.objects.notes(), ["Applications refused across the cluster; read in web"]);
    // Refused there too, and so it is tried again after a while.
    world.server.refuses.insert("/apis/argoproj.io/v1alpha1/namespaces/shop/".into());
    world.objects.look_in(&["shop".into()], &Scope::all(), world.now());
    assert_eq!(world.settle(), [of("shop")]);
    let note = "Applications refused across the cluster; read in nowhere";
    assert_eq!(world.objects.notes(), [note]);
    world.at += seconds(300);
    assert!(world.settle().contains(&of("shop")));
}

#[test]
fn rows_that_are_refused_are_followed_there_too() {
    let mut lists = follow(&discovery(), 1);
    let roles: Vec<_> = lists.iter().map(|(role, _)| *role).collect();
    assert_eq!(roles, [APP, KS], "a HelmRepository isn't followed");
    let (_, apps) = &mut lists[0];
    let places = ["argocd".to_owned(), "shop".to_owned()];
    assert!(instead(apps, &places, 9, 1).is_none(), "nobody refused it");
    common::lists::read(apps, |_| common::lists::refused());
    for (watches, streams) in [(2, true), (1, false)] {
        let mut there = instead(apps, &places, watches, 1).unwrap();
        let asked = common::lists::asks(&mut there, common::lists::at(0));
        assert_eq!(asked.len(), 2);
        assert!(asked[0].1.contains("/namespaces/argocd/applications"));
        common::lists::read(&mut there, |_| common::lists::table(1));
        for (request, _) in asked {
            let body = common::lists::table(1).1.to_string();
            let heard = Heard::Answer { code: 200, retry_after: None, body: body.as_bytes() };
            there.heard(request, heard, common::lists::at(0));
        }
        let watched = common::lists::asks(&mut there, common::lists::at(0));
        assert_eq!(watched.len() == 2, streams, "{watched:?}");
    }
    assert!(instead(apps, &[], 9, 1).is_none());
}

#[test]
fn what_cannot_be_read_is_said_and_not_asked_for_for_ever() {
    let mut world = World::read(Server::of(APP, 1));
    world.server.refuses.insert(one("acme-000"));
    world.server.set(APP, "acme-000", false, "a77b0d1");
    world.follow(APP);
    assert_eq!(world.settle().len(), 1);
    let refused = world.objects.refused();
    assert_eq!(refused.iter().map(|key| &*key.name).collect::<Vec<_>>(), ["acme-000"]);
    world.at += seconds(600);
    assert_eq!(world.settle(), [format!("{HELM}?limit=20")]);
    // It changed, or somebody asks.
    world.server.touch(APP, "acme-000");
    world.follow(APP);
    assert_eq!(world.settle().len(), 1);
    world.server.refuses.clear();
    world.objects.retry(Occasion::Press, world.now());
    world.settle();
    assert!(world.objects.refused().is_empty());
    let object = world.object(APP, "acme-000").unwrap();
    assert_eq!(object.application().unwrap().health.as_deref(), Some("Degraded"));
}

#[test]
fn a_press_asks_again_at_once_for_what_was_refused() {
    let mut world = World::of(Server::of(APP, 1));
    world.server.set(APP, "acme-000", false, "a77b0d1");
    world.server.refuses.insert("/apis/argoproj.io/".into());
    world.follow(APP);
    assert!(world.settle().contains(&one("acme-000")));
    // Another of its rows alone has to wait.
    world.server.touch(APP, "acme-000");
    world.follow(APP);
    assert_eq!(world.settle(), [""; 0]);
    world.objects.retry(Occasion::Press, world.now());
    assert!(world.settle().contains(&one("acme-000")));
    world.server.touch(APP, "acme-000");
    world.follow(APP);
    world.at += seconds(15);
    assert_eq!(world.settle(), [one("acme-000")]);
}

#[test]
fn a_server_that_is_busy_is_left_alone_for_a_while() {
    for reply in [Reply::Code(503), Reply::Code(429)] {
        let mut world = World::of(Server::of(APP, 1));
        assert_eq!(world.asks().len(), 2);
        world.hear(0, &reply);
        assert_eq!(world.asks(), [""; 0]);
        world.objects.retry(Occasion::Front, world.now());
        assert_eq!(world.asks(), [""; 0], "it said so itself");
        world.at += seconds(5);
        assert_eq!(world.settle().len(), 2);
        assert_eq!(world.names(), ["acme-000"]);
    }
    // No way to it: another network is reason enough.
    let mut world = World::of(Server::of(APP, 1));
    world.asks();
    let request = world.open.remove(0).0;
    world.objects.heard(request, Heard::Broke("gone"), world.now());
    assert_eq!(world.asks(), [""; 0]);
    world.objects.retry(Occasion::Network, world.now());
    assert_eq!(world.asks().len(), 1);
    // An answer that never comes is given up.
    world.at += seconds(90);
    world.asks();
    assert_eq!(world.open, []);
    world.at += seconds(60);
    assert_eq!(world.settle().len(), 3);
}

#[test]
fn nothing_is_asked_while_nobody_is_signed_in_or_looks() {
    let mut world = World::of(Server::of(APP, 30));
    world.asks();
    let request = world.open.remove(0).0;
    world.objects.heard(request, Heard::Stopped("sign in"), world.now());
    assert!(world.objects.is_stopped());
    world.open.clear();
    assert_eq!(world.asks(), [""; 0]);
    world.objects.retry(Occasion::Press, world.now());
    // Left half way, it goes on from there.
    world.asks();
    let first = world.server.answer(&world.open[0].1);
    world.hear(0, &first);
    world.asks();
    world.objects.look(false);
    assert_eq!((world.asks().len(), world.open.len()), (0, 0));
    world.at += seconds(100);
    assert_eq!(world.objects.wakes(), None);
    world.objects.look(true);
    let asked = world.settle();
    assert!(asked.contains(&format!("{APPS}?limit=20&continue=acme-020")), "{asked:?}");
    assert!(!asked.contains(&format!("{APPS}?limit=20")));
    assert_eq!(world.names().len(), 30);
}

#[test]
fn a_page_whose_place_was_forgotten_is_read_from_the_start() {
    let mut world = World::of(Server::of(APP, 30));
    world.asks();
    for _ in 0..3 {
        let at = world.open.iter().position(|(_, path)| path.starts_with(APPS)).unwrap();
        let first = world.server.answer(&world.open[at].1);
        world.hear(at, &first);
        world.asks();
        let at = world.open.iter().position(|(_, path)| path.contains("continue")).unwrap();
        world.hear(at, &Reply::Code(410));
        world.asks();
    }
    let at = world.open.iter().position(|(_, path)| path.starts_with(APPS)).unwrap();
    let first = world.server.answer(&world.open[at].1);
    world.hear(at, &first);
    world.asks();
    let at = world.open.iter().position(|(_, path)| path.contains("continue")).unwrap();
    world.hear(at, &Reply::Code(410));
    assert!(world.objects.notes()[0].starts_with("Applications not read:"));
}

#[test]
fn a_name_that_is_none_is_asked_for_of_nobody() {
    let mut world = World::read(Server::of(APP, 1));
    world.server.set(APP, "..", false, "a77b0d1");
    world.follow(APP);
    assert_eq!(world.settle(), [""; 0]);
}

#[derive(Clone, Debug)]
enum Happens {
    Set(usize, bool, u8),
    Touch(usize),
    Gone(usize),
    /// Its rows are heard of.
    Rows,
    /// The server has its answer to this request, which is heard later.
    Answers(usize),
    Heard(usize, u8),
    Waits(u16),
    Looks(bool),
    Retry,
}

fn happens() -> impl Strategy<Value = Happens> {
    let at = || prop_oneof![0..70_usize, 0..3_usize];
    prop_oneof![
        4 => (at(), any::<bool>(), 0..3_u8).prop_map(|(at, is_well, revision)| Happens::Set(at, is_well, revision)),
        2 => at().prop_map(Happens::Touch),
        1 => at().prop_map(Happens::Gone),
        3 => Just(Happens::Rows),
        2 => (0..6_usize).prop_map(Happens::Answers),
        8 => (0..6_usize, 0..12_u8).prop_map(|(at, how)| Happens::Heard(at, how)),
        2 => (0..40_u16).prop_map(Happens::Waits),
        1 => prop::bool::weighted(0.8).prop_map(Happens::Looks),
        1 => Just(Happens::Retry),
    ]
}

/// Whatever happens: never more than six at once, no object twice in fifteen seconds,
/// it never goes round with nothing to do, and in the end what is known of each is what
/// its server has.
fn is_known_in_the_end(what: Vec<Happens>, is_pressed: bool) -> Result<(), TestCaseError> {
    let mut world = World::of(Server::of(APP, 60));
    let mut answers = Vec::new();
    let name = |at: usize| format!("acme-{at:03}");
    for what in what {
        // What was asked for before a change can be told from what was after.
        world.at += Duration::from_millis(1);
        match what {
            Happens::Set(at, is_well, revision) => {
                world.server.set(APP, &name(at), is_well, &format!("a77b0d{revision}"));
            }
            Happens::Touch(at) => {
                if world.server.all.contains_key(&(APP, name(at))) {
                    world.server.touch(APP, &name(at));
                }
            }
            Happens::Gone(at) => {
                world.server.all.remove(&(APP, name(at)));
            }
            Happens::Rows => {
                world.follow(APP);
                // One that comes again is another of the same name.
                let is_there = |path: &str| match path.rsplit_once('/') {
                    Some((_, name)) => world.server.all.contains_key(&(APP, name.into())),
                    None => false,
                };
                world.sent.retain(|(_, path)| path.contains('?') || is_there(path));
            }
            Happens::Answers(at) => {
                let open = world.open.get(at);
                answers.extend(open.map(|(open, path)| (*open, world.server.answer(path))));
            }
            Happens::Heard(at, how) => {
                let Some((open, _)) = world.open.get(at) else { continue };
                let answer = answers.iter().position(|(request, _)| request == open);
                let answer = answer.map(|at| answers.swap_remove(at).1);
                let reply = match how {
                    _ if answer.is_some() => answer.unwrap(),
                    0 => Reply::Code(503),
                    1 => Reply::Code(403),
                    2 => Reply::Code(410),
                    3 => Reply::TooLong,
                    _ => world.server.answer(&world.open[at].1),
                };
                world.hear(at, &reply);
            }
            Happens::Waits(count) => world.at += seconds(count.into()),
            Happens::Looks(is_looked_at) => world.objects.look(is_looked_at),
            Happens::Retry => world.press(),
        }
        world.asks();
        prop_assert!(world.open.len() <= 6);
        prop_assert_eq!(world.too_soon(), None);
    }
    // From here on it answers all, and somebody may press Refresh.
    world.objects.look(true);
    if is_pressed {
        world.press();
    }
    world.follow(APP);
    for _ in 0..20 {
        world.settle();
        match world.objects.wakes() {
            Some(at) if at <= world.at + seconds(300) => world.at = at,
            _ => break,
        }
    }
    prop_assert_eq!(world.too_soon(), None);
    let refused = world.objects.refused();
    prop_assert!(refused.is_empty() || !is_pressed);
    let known: BTreeMap<_, _> =
        world.objects.iter().map(|object| (object.key.name.clone(), object)).collect();
    for (name, whole) in world.server.of_role(APP) {
        if refused.iter().any(|key| key.name == *name) {
            continue;
        }
        let object = known[name];
        let app = object.application().unwrap();
        prop_assert_eq!(app.health.as_deref() == Some("Healthy"), whole.is_well, "{}", name);
        prop_assert_eq!(
            &object.revisions.wanted,
            std::slice::from_ref(&whole.revision),
            "{}",
            name
        );
    }
    prop_assert!(known.keys().all(|name| world.server.all.contains_key(&(APP, name.clone()))));
    Ok(())
}

/// What was found by chance once.
#[test]
fn what_is_seldom_drawn_is_known_in_the_end() {
    use Happens::{Answers, Heard, Rows, Set, Touch};
    // Refused, and its row is another at once.
    let refused = vec![
        Set(0, false, 0),
        Set(36, false, 0),
        Rows,
        Touch(36),
        Heard(0, 2),
        Heard(3, 1),
        Set(0, false, 2),
    ];
    // Its row is as it was, and the object was read between.
    let between = vec![Rows, Set(1, false, 0), Heard(0, 4), Set(1, true, 1), Rows];
    let on_its_way = vec![Rows, Set(1, false, 0), Answers(0), Set(1, true, 1), Rows, Heard(0, 4)];
    for what in [refused, between, on_its_way] {
        is_known_in_the_end(what, false).unwrap();
    }
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(32))]

    #[test]
    fn in_the_end_what_is_known_is_what_there_is(
        what in prop::collection::vec(happens(), 1..80),
        is_pressed in any::<bool>(),
    ) {
        is_known_in_the_end(what, is_pressed)?;
    }
}
