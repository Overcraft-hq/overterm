//! In which lists Argo CD's marks are looked for, how they are read, and what is
//! said of what couldn't be. The names are made up.

mod common;

use std::collections::{BTreeMap, BTreeSet};
use std::time::Duration;

use common::NOW;
use overterm_kube_gitops::app::AppKey;
use overterm_kube_gitops::beside::{Beside, Marks, Reason};
use overterm_kube_gitops::health::Kind;
use overterm_kube_gitops::lists::{Looked, Pace, follow, instead, looked_in};
use overterm_kube_gitops::marked::{Marked, Tracking};
use overterm_kube_gitops::reading::Reading;
use overterm_kube_gitops::tracking::Instance;
use overterm_kube_rows::discovery::Discovery;
use overterm_kube_rows::follow::Follow;
use overterm_kube_rows::row::RowId;
use overterm_kube_rows::scope::Scope;
use overterm_kube_rows::wire::{Heard, Now, Step};
use serde_json::{Value, json};

const ALL: &[&str] = &["get", "list", "watch"];

/// A server's group: its version, whether it answered, and its kinds.
type Group<'a> = (&'a str, &'a str, bool, &'a [(&'a str, &'a str)]);

fn discovery(groups: &[Group]) -> Discovery {
    let group = |(name, version, answers, kinds): &Group| {
        let kind = |(resource, kind): &(&str, &str)| {
            let verbs = if *resource == "ingresses" { &["get"] } else { ALL };
            json!({
                "resource": resource, "scope": "Namespaced", "verbs": verbs,
                "responseKind": { "group": name, "version": version, "kind": kind },
            })
        };
        json!({ "metadata": { "name": name }, "versions": [{
            "version": version, "freshness": if *answers { "Current" } else { "Stale" },
            "resources": kinds.iter().map(kind).collect::<Vec<_>>(),
        }] })
    };
    common::discovered(groups.iter().map(group).collect())
}

const APPS: &[(&str, &str)] = &[
    ("daemonsets", "DaemonSet"),
    ("replicasets", "ReplicaSet"),
    ("statefulsets", "StatefulSet"),
    ("deployments", "Deployment"),
];

/// A cluster that has all of them, and more.
fn whole() -> Discovery {
    discovery(&[
        (
            "",
            "v1",
            true,
            &[
                ("secrets", "Secret"),
                ("configmaps", "ConfigMap"),
                ("pods", "Pod"),
                ("services", "Service"),
                ("persistentvolumeclaims", "PersistentVolumeClaim"),
            ],
        ),
        ("apps", "v1", true, APPS),
        ("argoproj.io", "v1alpha1", true, &[("rollouts", "Rollout")]),
        ("autoscaling", "v1", true, &[("horizontalpodautoscalers", "HorizontalPodAutoscaler")]),
        ("batch", "v1", true, &[("jobs", "Job"), ("cronjobs", "CronJob")]),
        ("networking.k8s.io", "v1", true, &[("ingresses", "Ingress")]),
    ])
}

/// One that has only the four of `apps`.
fn plain() -> Discovery {
    discovery(&[("apps", "v1", true, APPS)])
}

const fn at(seconds: u64) -> Now {
    Now { since: Duration::from_secs(seconds), clock: NOW }
}

/// What it asks for now.
fn asks(follow: &mut Follow, now: Now) -> Vec<(overterm_kube_rows::wire::Request, String)> {
    let mut asked = Vec::new();
    while let Some(step) = follow.next(now) {
        if let Step::Ask { request, ask, .. } = step {
            asked.push((request, ask.path));
        }
    }
    asked
}

/// The first list, as `answer` has it for each path.
fn read(follow: &mut Follow, answer: impl Fn(&str) -> (u16, Value)) {
    for (request, path) in asks(follow, at(0)) {
        let (code, body) = answer(&path);
        let body = body.to_string();
        let heard = Heard::Answer { code, retry_after: None, body: body.as_bytes() };
        follow.heard(request, heard, at(0));
    }
}

fn table(rows: usize) -> (u16, Value) {
    let row = |at| {
        json!({ "cells": [format!("acme-{at}")], "object": { "metadata": {
        "name": format!("acme-{at}"), "namespace": "shop",
    } } })
    };
    (
        200,
        json!({
            "kind": "Table", "metadata": { "resourceVersion": "10" },
            "columnDefinitions": [{ "name": "Name" }],
            "rows": (0..rows).map(row).collect::<Vec<_>>(),
        }),
    )
}

fn refused() -> (u16, Value) {
    (403, json!({ "kind": "Status", "reason": "Forbidden", "message": "not allowed" }))
}

/// Every list of `looked`, read of a server that answers so.
fn all(
    looked: &[Looked],
    scope: &Scope,
    answer: impl Fn(&str) -> (u16, Value),
) -> Vec<(Kind, Follow)> {
    let mut lists = follow(looked, scope, Pace::Seldom, 8, 1);
    for (_, follow) in &mut lists {
        read(follow, &answer);
    }
    lists
}

#[test]
fn the_kinds_that_have_a_rule_are_looked_in_and_no_other() {
    let looked = looked_in(&whole());
    let paths: Vec<_> =
        looked.iter().map(|looked| looked.list.as_ref().unwrap().path(None)).collect();
    let expected = [
        "/apis/apps/v1/deployments",
        "/apis/apps/v1/statefulsets",
        "/apis/apps/v1/daemonsets",
        "/apis/argoproj.io/v1alpha1/rollouts",
        "/api/v1/services",
        "/api/v1/persistentvolumeclaims",
        "/apis/batch/v1/jobs",
        "/apis/batch/v1/cronjobs",
        "/apis/autoscaling/v2/horizontalpodautoscalers",
    ];
    assert_eq!(paths, expected, "no Secret, ConfigMap, pod or ReplicaSet; an Ingress has no list");

    // Its server didn't answer: nobody knows whether there are any.
    let stale = discovery(&[("apps", "v1", true, APPS), ("argoproj.io", "v1alpha1", false, &[])]);
    let looked = looked_in(&stale);
    assert_eq!(looked.last(), Some(&Looked { kind: Kind::Rollout, list: None }));
    assert_eq!((looked.len(), looked_in(&plain()).len()), (4, 3));
}

/// No request of any of them brings a whole object, or anything of its metadata
/// that isn't on the list of what is kept.
#[test]
fn only_rows_are_asked_for() {
    for pace in [Pace::Seldom, Pace::Followed] {
        for (kind, mut follow) in follow(&looked_in(&whole()), &Scope::all(), pace, 40, 7) {
            let (_, path) = asks(&mut follow, at(0)).remove(0);
            assert!(path.contains("includeObject=Metadata"), "{path}");
            for never in ["secrets", "configmaps", "replicasets", "pods"] {
                assert!(!path.contains(never), "{kind:?}: {path}");
            }
        }
    }
}

#[test]
fn workloads_are_followed_and_the_rest_listed_every_five_minutes() {
    /// Whether it is watched once it is listed, and when it asks next.
    fn then(follow: &mut Follow) -> (bool, Option<Duration>) {
        read(follow, |_| table(1));
        let more = asks(follow, at(0));
        (more.iter().any(|(_, path)| path.contains("watch=")), follow.wakes())
    }
    let looked = looked_in(&whole());
    let watched = |pace, watches| {
        let mut lists = follow(&looked, &Scope::all(), pace, watches, 1);
        let watched = lists.iter_mut().filter_map(|(kind, follow)| {
            let (is_watched, wakes) = then(follow);
            assert!(is_watched || wakes >= Some(Duration::from_secs(240)), "{kind:?} {wakes:?}");
            is_watched.then(|| kind.clone())
        });
        watched.collect::<Vec<_>>()
    };
    let four = [Kind::Deployment, Kind::StatefulSet, Kind::DaemonSet, Kind::Rollout];
    assert_eq!(watched(Pace::Followed, 8), four);
    assert_eq!(watched(Pace::Followed, 2), four[..2], "the first of them where there are few");
    assert_eq!(watched(Pace::Followed, 0), []);
    assert_eq!(watched(Pace::Seldom, 8), []);
    assert!(follow(&looked, &Scope::all(), Pace::Not, 8, 1).is_empty());

    // Of more namespaces than a kind has watches, the cluster's list is one.
    let scope = Scope::of(["acme-api", "acme-pay", "shop"]);
    let asked = |watches| {
        let lists = follow(&looked_in(&plain()), &scope, Pace::Followed, watches, 1);
        lists.into_iter().map(|(_, mut follow)| asks(&mut follow, at(0)).len()).collect::<Vec<_>>()
    };
    assert_eq!((asked(9), asked(8)), (vec![3, 3, 3], vec![1, 1, 1]));
}

/// Beside Applications the workloads are only for the apps that have none.
#[test]
fn workloads_are_followed_where_marks_say_most() {
    let app = |at| AppKey { installation: None, app: Instance::of(&format!("acme-{at}")).unwrap() };
    let beside = |count: usize, unread: usize| {
        let missing = (0..count).map(|at| (app(at), Beside::Missing));
        Marks::Beside(
            missing.chain((count..count + unread).map(|at| (app(at), Beside::Unread))).collect(),
        )
    };
    let is =
        |marks: &Marks, are_listed, marked, before| Pace::of(marks, are_listed, marked, before);
    let (not, seldom, followed) = (Pace::Not, Pace::Seldom, Pace::Followed);
    assert_eq!(is(&Marks::All(Reason::NotServed), true, 0, not), followed);
    assert_eq!(is(&Marks::Nothing, false, 0, not), not, "the Applications come first");
    assert_eq!(is(&Marks::Nothing, true, 40, not), seldom);
    assert_eq!(is(&Marks::Nothing, true, 0, not), seldom);
    assert_eq!(is(&beside(20, 0), true, 40, seldom), seldom);
    assert_eq!(is(&beside(21, 0), true, 40, seldom), followed);
    assert_eq!(is(&beside(20, 5), true, 40, seldom), seldom, "those aren't shown");
    assert_eq!(is(&beside(100, 0), true, 900, seldom), seldom);
    assert_eq!(is(&beside(101, 0), true, 900, seldom), followed);
    // Its Applications come, and it isn't read from nothing again.
    assert_eq!(is(&beside(2, 0), true, 900, followed), followed);

    let maybe = Beside::Maybe(RowId::new(Some("acme-cd"), "acme-1"));
    let marks = BTreeMap::from([
        (app(0), Beside::Missing),
        (app(1), maybe),
        (app(2), Beside::OtherInstallation),
        (app(3), Beside::Unread),
    ]);
    assert_eq!(Marks::Beside(marks).unsaid(), Some(BTreeSet::from([app(0), app(1), app(2)])));
    assert_eq!(Marks::Nothing.unsaid(), Some(BTreeSet::new()));
    assert_eq!(Marks::All(Reason::Refused).unsaid(), None);
}

#[test]
fn a_list_refused_across_the_cluster_is_read_where_it_may_be() {
    let looked = looked_in(&plain());
    let names = |follow: Follow| {
        follow.list().parts().map(|part| part.unwrap().to_owned()).collect::<Vec<_>>()
    };
    let of = |scope: &Scope| all(&looked[..1], scope, |_| refused()).remove(0).1;
    let may = ["shop".to_owned(), "acme-api".to_owned()];
    assert_eq!(names(instead(&of(&Scope::all()), &may, 1).unwrap()), ["acme-api", "shop"]);
    assert!(instead(&of(&Scope::all()), &[], 1).is_none(), "nobody knows where");
    // Twelve that were picked, which are listed as one: the first ten of them.
    let picked = Scope::of((0..12).map(|at| format!("acme-{at:02}")));
    let first = names(instead(&of(&picked), &[], 1).unwrap());
    assert_eq!((first.len(), &*first[9]), (10, "acme-09"));
    assert_eq!(names(instead(&of(&picked), &may, 1).unwrap()), ["acme-api", "shop"]);
    // Read one by one it was refused in some, and there is no other way.
    assert!(instead(&of(&Scope::of(["shop", "acme-api"])), &may, 1).is_none());
    let well = all(&looked[..1], &Scope::all(), |_| table(1)).remove(0).1;
    assert!(instead(&well, &may, 1).is_none());
}

/// Rows without their marks look like those of a cluster without Argo CD.
#[test]
fn what_a_row_keeps_are_its_marks() {
    let marked = |_: &str| {
        let row = json!({ "cells": ["acme-pay"], "object": { "metadata": {
            "name": "acme-pay", "namespace": "shop",
            "annotations": { "argocd.argoproj.io/tracking-id": "acme-pay:apps/Deployment:shop/acme-pay" },
        } } });
        let columns = json!([{ "name": "Name" }]);
        (200, json!({ "kind": "Table", "columnDefinitions": columns, "rows": [row] }))
    };
    let is_own = |follow: &Follow| {
        let rows = follow.list().rows().unwrap();
        let marks = Marked::of_row(rows.iter().next().unwrap().row(), &Kind::Deployment);
        matches!(marks.unwrap().tracking, Tracking::Own(_))
    };
    let looked = &looked_in(&plain())[..1];
    let shop = Scope::of(["shop"]);
    for pace in [Pace::Seldom, Pace::Followed] {
        let (_, mut follow) = follow(looked, &shop, pace, 4, 1).remove(0);
        read(&mut follow, marked);
        assert!(is_own(&follow), "{pace:?}");
    }
    let refused = all(looked, &Scope::all(), |_| refused()).remove(0).1;
    let mut there = instead(&refused, &["shop".into()], 1).unwrap();
    read(&mut there, marked);
    assert!(is_own(&there));
    // Nor is it watched there.
    assert_eq!(asks(&mut there, at(200)).len(), 0);
    assert!(there.wakes() >= Some(Duration::from_secs(240)));
}

#[test]
fn that_there_is_none_is_said_only_where_all_was_read() {
    let scope = Scope::all();
    let looked = looked_in(&whole());
    let lists = all(&looked, &scope, |_| table(0));
    let reading = Reading::of(&scope, &looked, &lists);
    assert!(reading.is_whole() && !reading.is_reading());
    assert_eq!((reading.unread(), reading.unread_besides()), (vec![], vec![]));
    assert_eq!(
        reading.nothing(),
        "No Deployment, StatefulSet, DaemonSet or Rollout in all namespaces carries Argo CD's marks."
    );
    assert_eq!(reading.count(1).as_deref(), Some("1 app"));
    assert_eq!(reading.count(1_234).as_deref(), Some("1234 apps"));

    let scope = Scope::of(["shop", "acme-api"]);
    let looked = looked_in(&plain());
    let reading = Reading::of(&scope, &looked, &all(&looked, &scope, |_| table(0)));
    assert_eq!(
        reading.nothing(),
        "No Deployment, StatefulSet or DaemonSet in namespaces acme-api, shop carries Argo CD's marks."
    );
}

#[test]
fn what_was_not_read_is_said() {
    let scope = Scope::all();
    let looked = looked_in(&whole());
    // Nothing is there yet, not even the lists.
    let none = Reading::of(&scope, &looked, &[]);
    assert!(none.is_reading() && !none.is_whole());
    assert_eq!((none.count(0), none.unread()), (None, vec![]));
    assert_eq!(
        none.nothing(),
        "Reading the marks on Deployments, StatefulSets, DaemonSets and Rollouts…"
    );
    // A cluster that nobody knows anything of has no whole either.
    let unknown = Reading::default();
    assert!(!unknown.is_whole());

    let lists = all(&looked, &scope, |path| match path {
        path if path.contains("/statefulsets") => refused(),
        path if path.contains("/daemonsets") => (404, json!({ "message": "no such kind" })),
        path if path.contains("/cronjobs") => refused(),
        _ => table(3),
    });
    let reading = Reading::of(&scope, &looked, &lists);
    assert!(!reading.is_reading() && !reading.is_whole());
    let unread = ["StatefulSets refused across the cluster", "DaemonSets not read: no such kind"];
    assert_eq!(reading.unread(), unread);
    assert_eq!(reading.unread_besides(), ["CronJobs refused across the cluster"]);
    assert_eq!(
        reading.count(2).unwrap(),
        format!("At least 2 apps, from what could be read: {}", unread.join("; "))
    );
    assert_eq!(
        reading.nothing(),
        format!("No Argo CD marks found in what could be read: {}", unread.join("; "))
    );
}

#[test]
fn where_a_list_was_read_is_said() {
    let scope = Scope::all();
    let looked = looked_in(&plain());
    let mut lists =
        all(
            &looked,
            &scope,
            |path| {
                if path.contains("/deployments") { refused() } else { table(0) }
            },
        );
    let mut other = instead(&lists[0].1, &["shop".into(), "acme-api".into()], 1).unwrap();
    read(&mut other, |path| if path.contains("/shop/") { refused() } else { table(1) });
    lists[0].1 = other;
    let reading = Reading::of(&scope, &looked, &lists);
    let unread = [
        "Deployments refused across the cluster; read in acme-api, shop",
        "Deployments refused in 1 namespace (shop)",
    ];
    assert_eq!(reading.unread(), unread);

    // Three picked, one of which nobody may look into.
    let scope = Scope::of(["acme-api", "acme-pay", "shop"]);
    let lists =
        all(&looked, &scope, |path| if path.contains("/acme-api/") { table(1) } else { refused() });
    let reading = Reading::of(&scope, &looked, &lists);
    assert_eq!(reading.unread()[1], "StatefulSets refused in 2 namespaces (acme-pay, shop)");
    assert!(!reading.is_whole());
}

#[test]
fn a_list_that_was_cut_is_not_whole() {
    let scope = Scope::all();
    let looked = looked_in(&plain());
    let reading = Reading::of(&scope, &looked, &all(&looked, &scope, |_| table(5_001)));
    assert_eq!(reading.unread()[0], "Deployments: the list stopped at 5000; the rest not read");

    // Its server is gone for a moment: it is still to come.
    let lists = all(&looked, &scope, |_| (503, json!({})));
    assert!(Reading::of(&scope, &looked, &lists).is_reading());
    // One whose group didn't answer isn't waited for.
    let stale = discovery(&[("apps", "v1", true, APPS), ("argoproj.io", "v1alpha1", false, &[])]);
    let looked = looked_in(&stale);
    let reading = Reading::of(&scope, &looked, &all(&looked, &scope, |_| table(0)));
    assert!(!reading.is_reading());
    assert_eq!(reading.unread(), ["Rollouts not read: the server didn't say whether it has them"]);
}
