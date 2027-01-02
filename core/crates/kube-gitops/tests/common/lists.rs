//! Clusters by what they serve, and the lists that are followed there.

use std::time::Duration;

use overterm_kube_gitops::health::Kind;
use overterm_kube_gitops::lists::{Looked, Pace, follow};
use overterm_kube_rows::discovery::Discovery;
use overterm_kube_rows::follow::Follow;
use overterm_kube_rows::scope::Scope;
use overterm_kube_rows::wire::{Heard, Now, Request, Step};
use serde_json::{Value, json};

use super::NOW;

pub const ALL: &[&str] = &["get", "list", "watch"];

/// A server's group: its version, whether it answered, and its kinds.
pub type Group<'a> = (&'a str, &'a str, bool, &'a [(&'a str, &'a str)]);

pub fn discovery(groups: &[Group]) -> Discovery {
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
    super::discovered(groups.iter().map(group).collect())
}

pub const APPS: &[(&str, &str)] = &[
    ("daemonsets", "DaemonSet"),
    ("replicasets", "ReplicaSet"),
    ("statefulsets", "StatefulSet"),
    ("deployments", "Deployment"),
];

/// A cluster that has all of them, and more.
pub fn whole() -> Discovery {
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
pub fn plain() -> Discovery {
    discovery(&[("apps", "v1", true, APPS)])
}

pub const fn at(seconds: u64) -> Now {
    Now { since: Duration::from_secs(seconds), clock: NOW }
}

/// What it asks for now.
pub fn asks(follow: &mut Follow, now: Now) -> Vec<(Request, String)> {
    let mut asked = Vec::new();
    while let Some(step) = follow.next(now) {
        if let Step::Ask { request, ask, .. } = step {
            asked.push((request, ask.path));
        }
    }
    asked
}

/// The first list, as `answer` has it for each path.
pub fn read(follow: &mut Follow, answer: impl Fn(&str) -> (u16, Value)) {
    for (request, path) in asks(follow, at(0)) {
        let (code, body) = answer(&path);
        let body = body.to_string();
        let heard = Heard::Answer { code, retry_after: None, body: body.as_bytes() };
        follow.heard(request, heard, at(0));
    }
}

pub fn table(rows: usize) -> (u16, Value) {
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

pub fn refused() -> (u16, Value) {
    (403, json!({ "kind": "Status", "reason": "Forbidden", "message": "not allowed" }))
}

/// Every list of `looked`, read of a server that answers so.
pub fn all(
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

/// As whoever holds the lists gives them to a reading.
pub fn each(lists: &[(Kind, Follow)]) -> impl Iterator<Item = (&Kind, &Follow)> {
    lists.iter().map(|(kind, follow)| (kind, follow))
}
