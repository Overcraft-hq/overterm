//! How long the section of 10,000 objects takes, half of them Applications whose
//! parents are others and half Kustomizations:
//! `cargo run --release -p overterm-kube-gitops --example measure_section`

use std::collections::HashSet;
use std::hint::black_box;
use std::time::{Duration, Instant};

use overterm_kube_gitops::apps::Apps;
use overterm_kube_gitops::beside::Marks;
use overterm_kube_gitops::filter::{Filter, View};
use overterm_kube_gitops::groups::{By, grouped};
use overterm_kube_gitops::object::Object;
use overterm_kube_gitops::section::{Read, Section};
use overterm_kube_gitops::summary::judged;
use overterm_kube_rows::scope::Scope;
use serde_json::json;

/// Any moment will do.
const NOW: i64 = 1_793_700_000_000;
const OBJECTS: usize = 10_000;

fn object(at: usize) -> Object {
    let commit = format!("{at:040x}");
    let repository = format!("https://git.acme.example/acme/repo-{}.git", at % 300);
    let is_well = !at.is_multiple_of(7);
    let whole = if at.is_multiple_of(2) {
        let sync = if is_well { "Synced" } else { "OutOfSync" };
        json!({
            "apiVersion": "argoproj.io/v1alpha1", "kind": "Application",
            "metadata": {
                "name": format!("app-{at}"), "namespace": "argocd",
                "labels": { "argocd.argoproj.io/instance": format!("app-{}", at / 100 * 100) },
            },
            "spec": {
                "source": { "repoURL": repository, "path": format!("apps/{at}") },
                "destination": { "namespace": format!("team-{}", at % 80) },
            },
            "status": {
                "sync": { "status": sync, "revision": commit },
                "health": { "status": "Healthy" },
            },
        })
    } else {
        let ready = if is_well { "True" } else { "False" };
        json!({
            "apiVersion": "kustomize.toolkit.fluxcd.io/v1", "kind": "Kustomization",
            "metadata": { "name": format!("ks-{at}"), "namespace": format!("team-{}", at % 80) },
            "spec": {
                "sourceRef": { "kind": "GitRepository", "name": format!("repo-{}", at % 300) },
                "path": format!("./apps/{at}"),
            },
            "status": {
                "conditions": [{ "type": "Ready", "status": ready, "reason": "BuildFailed" }],
                "lastAppliedRevision": format!("main@sha1:{commit}"),
            },
        })
    };
    let answer = whole.to_string();
    Object::read(answer.as_bytes(), NOW).expect("JSON").expect("a kind that is read")
}

fn main() {
    let objects: Vec<Object> = (0..OBJECTS).map(object).collect();
    let (apps, refused, scope) = (Apps::default(), HashSet::new(), Scope::all());
    let judge = || judged(&objects, NOW, &[]);
    let every = judge();
    let read = Read {
        objects: &every,
        lists: &[],
        refused: &refused,
        apps: &apps,
        marks: &Marks::Nothing,
        scope: &scope,
        now: NOW,
    };
    let section = Section::of(&read);
    let view = |text: &str| View {
        hides_ready: Some(false),
        filter: Filter::new(text),
        ..View::default()
    };
    let rows = view("").of(&section);
    println!("{} rows", rows.len());

    print("judged", || judge().len());
    print("made", || Section::of(&read).rows.len());
    print("typed", || view("repo-29 is:failed").of(&section).len());
    for by in By::offered(false) {
        print(&format!("by {by:?}"), || grouped(&rows, *by, &section).len());
    }
}

fn print(what: &str, once: impl Fn() -> usize) {
    let mut best = Duration::MAX;
    for _ in 0..10 {
        let begun = Instant::now();
        black_box(once());
        best = best.min(begun.elapsed());
    }
    println!("{what:<16}{best:>10.2?}  of {}", once());
}
