//! Argo CD's apps put together from marks: which object is in which, how each app
//! is, and which of them have no Application here. The names are made up; the
//! answers are the Mac app's own.

mod common;

use std::collections::{BTreeMap, BTreeSet};

use common::discovered;
use overterm_kube_gitops::app::{App, AppHealth, AppKey, Counted, Member, MemberKey};
use overterm_kube_gitops::apps::{Apps, LeftOut, Place};
use overterm_kube_gitops::beside::{Applications, Beside, Marks, Reason};
use overterm_kube_gitops::health::{Finding, Health, Kind, Since, Told};
use overterm_kube_gitops::ladder::State;
use overterm_kube_gitops::marked::{Installation, Marked};
use overterm_kube_gitops::owner::Mark;
use overterm_kube_gitops::tracking::{Identity, Instance};
use overterm_kube_gitops::workload::Workload;
use overterm_kube_rows::discovery::Discovery;
use overterm_kube_rows::kind::Kind as Listed;
use overterm_kube_rows::row::{Id, RowId};
use overterm_kube_rows::table::Reader;
use proptest::prelude::*;
use serde_json::value::to_raw_value;
use serde_json::{Value, json};

const CHECKOUT: &str = "prod-acme-pay-checkout-service";
const LEDGER: &str = "prod-acme-pay-ledger-service";

fn kind(name: &str) -> Kind {
    let group = match name {
        "Rollout" => "argoproj.io",
        "CronJob" | "Job" => "batch",
        "Ingress" => "networking.k8s.io",
        "HorizontalPodAutoscaler" => "autoscaling",
        "PodDisruptionBudget" => "policy",
        "ClusterRole" => "rbac.authorization.k8s.io",
        "Service" | "PersistentVolumeClaim" | "ServiceAccount" | "Pod" => "",
        _ => "apps",
    };
    Kind::of(group, name)
}

/// An object with these annotations and labels, read as a real one's are.
fn marked(
    kind: Kind,
    place: (Option<&str>, &str),
    annotations: &[(&str, &str)],
    labels: &[(&str, &str)],
) -> Member {
    let (namespace, name) = place;
    let on = Identity { group: kind.group(), kind: kind.name(), namespace, name };
    let map = |of: &[(&str, &str)]| {
        let entries = of.iter().map(|&(key, value)| (key.to_owned(), json!(value)));
        Value::Object(entries.collect())
    };
    let metadata = json!({ "annotations": map(annotations), "labels": map(labels) });
    let marks = Marked::of_metadata(&to_raw_value(&metadata).unwrap(), &on);
    let finding = found(Health::Healthy, "ready");
    let key = MemberKey { kind, namespace: namespace.map(Into::into), name: name.into() };
    Member { key, marks, finding, images: vec![], created: None, stands_for: None }
}

const TRACKING: &str = "argocd.argoproj.io/tracking-id";
const INSTALLATION: &str = "argocd.argoproj.io/installation-id";
const ARGO: &str = "argocd.argoproj.io/instance";
const LABEL: &str = "app.kubernetes.io/instance";

fn tracked_in(namespace: &str, name: &str, of: &str, app: &str) -> Member {
    let kind = kind(of);
    let mark = format!("{app}:{}/{}:{namespace}/{name}", kind.group(), kind.name());
    marked(kind, (Some(namespace), name), &[(TRACKING, &mark)], &[])
}

fn tracked(of: &str, name: &str, app: &str) -> Member {
    tracked_in("acme-pay", name, of, app)
}

fn found(health: Health, why: &str) -> Option<Finding> {
    Some(Finding { health: Some(health), why: why.into(), ..Default::default() })
}

fn with(member: Member, health: Health, why: &str) -> Member {
    Member { finding: found(health, why), ..member }
}

fn unread(member: Member, why: &str) -> Member {
    Member { finding: Some(Finding { why: why.into(), ..Default::default() }), ..member }
}

fn by_row(mut member: Member) -> Member {
    member.finding.as_mut().unwrap().is_from_row = true;
    member
}

fn all(members: impl IntoIterator<Item = Member>) -> Apps {
    let mut apps = Apps::default();
    apps.merge(members.into_iter().collect(), &[]);
    apps
}

fn key(app: &str) -> AppKey {
    AppKey { installation: None, app: Instance::of(app).unwrap() }
}

fn of_hub(app: &str) -> AppKey {
    AppKey { installation: Some("globex-hub-b".into()), ..key(app) }
}

/// The one app that `members` make.
fn app(members: impl IntoIterator<Item = Member>) -> App {
    let apps = all(members);
    let mut apps = apps.iter();
    let app = apps.next().unwrap();
    assert!(apps.next().is_none());
    App::clone(app)
}

fn health(members: impl IntoIterator<Item = Member>) -> AppHealth {
    app(members).health
}

fn names(members: &[Member]) -> Vec<&str> {
    members.iter().map(|member| &*member.key.name).collect()
}

#[test]
fn an_app_is_its_name_and_whose_it_is() {
    let mut elsewhere = tracked("Deployment", "acme-checkout-b", CHECKOUT);
    elsewhere.marks.installation = Installation::Named("globex-hub-b".into());
    let apps = all([
        tracked("HorizontalPodAutoscaler", "acme-checkout", CHECKOUT),
        tracked("Service", "acme-checkout", CHECKOUT),
        tracked("Deployment", "acme-checkout", CHECKOUT),
        tracked("Deployment", "acme-ledger", LEDGER),
        elsewhere,
    ]);
    let keys: Vec<_> = apps.iter().map(|app| app.key.clone()).collect();
    assert_eq!(keys, [key(CHECKOUT), key(LEDGER), of_hub(CHECKOUT)]);
    let checkout = apps.get(&key(CHECKOUT)).unwrap();
    let counts: Vec<_> =
        checkout.counts().iter().map(|(kind, count)| format!("{count} {}", kind.short())).collect();
    assert_eq!(counts, ["1 Deploy", "1 Svc", "1 HPA"]);
    assert_eq!(checkout.key.to_string(), CHECKOUT);
    assert_eq!(checkout.namespaces(), BTreeSet::from(["acme-pay"]));
    assert_eq!((checkout.mark, checkout.by_label()), (Mark::TrackingId, 0));

    // One in any namespace, and one of the same name in Argo CD's own.
    let apps = all([
        tracked("Deployment", "acme-web", "acme-team_acme-web"),
        tracked("Deployment", "acme-web-2", "acme-web"),
    ]);
    let said: Vec<_> = apps.iter().map(|app| app.key.to_string()).collect();
    assert_eq!(said, ["acme-web", "acme-team/acme-web"]);
}

/// Autoscalers and disruption budgets are made with the annotations of what they
/// are for.
#[test]
fn a_copied_mark_makes_an_object_nobodys() {
    let of = format!("{CHECKOUT}:apps/Deployment:acme-pay/acme-checkout");
    let copy = |of_kind: &str, name: &str| {
        marked(kind(of_kind), (Some("acme-pay"), name), &[(TRACKING, &of)], &[])
    };
    let mut apps = all([
        tracked("Deployment", "acme-checkout", CHECKOUT),
        copy("PodDisruptionBudget", "acme-checkout-pdb"),
        copy("HorizontalPodAutoscaler", "acme-checkout-hpa"),
    ]);
    let checkout = apps.get(&key(CHECKOUT)).unwrap();
    assert_eq!(names(&checkout.members), ["acme-checkout"]);
    assert_eq!(names(&checkout.copies), ["acme-checkout-hpa", "acme-checkout-pdb"]);
    assert_eq!(checkout.health.why, "1 object ready");
    assert_eq!(apps.left_out(), LeftOut { copied: 2, ..Default::default() });

    // They alone make no app, and are there when it comes again.
    let deployment = checkout.members[0].clone();
    let ledger = tracked("Deployment", "acme-ledger", LEDGER);
    apps.merge(vec![ledger.clone()], &[]);
    let gone = [deployment.key.clone()];
    assert_eq!(apps.merge(vec![], &gone), BTreeSet::from([key(CHECKOUT)]));
    assert_eq!((apps.iter().count(), apps.get(&key(CHECKOUT))), (1, None));
    apps.merge(vec![], &[ledger.key]);
    assert!(apps.is_probable(), "nothing carries a mark of its own");
    apps.merge(vec![deployment], &[]);
    assert_eq!(apps.get(&key(CHECKOUT)).unwrap().copies.len(), 2);

    // A pod's too, however it is.
    let pod = with(copy("Pod", "acme-checkout-7f-x"), Health::Degraded, "CrashLoopBackOff");
    let apps = all([pod]);
    assert_eq!((apps.iter().count(), apps.left_out().copied), (0, 1));
}

#[test]
fn a_label_says_it_too_and_what_is_not_readable_is_counted() {
    let at = |name| (Some("acme-pay"), name);
    let checkout = [(ARGO, CHECKOUT)];
    let bad_hub = format!("{LEDGER}:apps/Deployment:acme-pay/acme-bad-hub");
    let deployment = || kind("Deployment");
    let apps = all([
        tracked("Deployment", "acme-checkout", CHECKOUT),
        marked(kind("Service"), at("acme-checkout"), &[], &checkout),
        marked(deployment(), at("acme-broken"), &[(TRACKING, "acme-pay-x:apps/Deployment")], &[]),
        marked(deployment(), at("acme-labelled"), &[(TRACKING, "garbled\nmark")], &checkout),
        marked(
            deployment(),
            at("acme-bad-hub"),
            &[(TRACKING, &bad_hub), (INSTALLATION, "Not Valid")],
            &checkout,
        ),
        marked(deployment(), at("acme-hub-too"), &[(INSTALLATION, "Not Valid")], &checkout),
    ]);
    assert_eq!(apps.iter().count(), 1);
    let app = apps.get(&key(CHECKOUT)).unwrap();
    assert_eq!(names(&app.members), ["acme-checkout", "acme-labelled", "acme-checkout"]);
    assert_eq!((app.by_label(), app.mark), (2, Mark::TrackingId));
    assert_eq!(apps.left_out(), LeftOut { unreadable: 4, ..Default::default() });
    let labelled = &app.members[1].key;
    let is_unreadable = true;
    assert_eq!(apps.place(labelled), &Place::App { app: key(CHECKOUT), is_unreadable });

    let service = marked(kind("Service"), at("acme-checkout"), &[], &checkout);
    let app = app_of(service);
    assert_eq!((app.by_label(), app.mark), (1, Mark::ArgoInstance));
    // Both say it, and the tracking id is the surer one.
    let both = format!("{CHECKOUT}:/Service:acme-pay/acme-checkout");
    let both = marked(kind("Service"), at("acme-checkout"), &[(TRACKING, &both)], &checkout);
    let app = app_of(both);
    assert_eq!((app.by_label(), app.mark), (0, Mark::TrackingId));
}

fn app_of(member: Member) -> App {
    app([member])
}

/// Charts have the label too, and Helm says so where it installed one itself.
#[test]
fn a_charts_label_makes_apps_only_where_no_mark_is() {
    let at = |name| (Some("acme-pay"), name);
    let helms = [("meta.helm.sh/release-name", "acme-redis")];
    let helm = marked(kind("Deployment"), at("acme-redis"), &helms, &[(LABEL, "acme-redis")]);
    let web = marked(kind("Deployment"), at("acme-web"), &[], &[(LABEL, CHECKOUT)]);
    let checkout = tracked("Deployment", "acme-checkout", CHECKOUT);
    let of = checkout.key.clone();
    let mut apps = all([helm, web, checkout]);
    assert_eq!(names(&apps.get(&key(CHECKOUT)).unwrap().members), ["acme-checkout"]);
    assert_eq!((apps.iter().count(), apps.is_probable()), (1, false));
    assert_eq!(apps.left_out(), LeftOut { helms: 1, ..Default::default() });
    apps.merge(vec![], &[of]);
    assert!(apps.is_probable());
    let app = apps.get(&key(CHECKOUT)).unwrap();
    assert_eq!((names(&app.members), app.mark), (vec!["acme-web"], Mark::AppInstance));
}

#[test]
fn an_app_in_several_namespaces() {
    let indexer = "prod-acme-search-indexer-service";
    let role = format!(
        "{indexer}:rbac.authorization.k8s.io/ClusterRole:acme-search-dest/acme-indexer-reader"
    );
    let app = app([
        tracked_in("acme-search", "acme-indexer", "StatefulSet", indexer),
        tracked_in("acme-search-jobs", "acme-reindex", "CronJob", indexer),
        marked(kind("ClusterRole"), (None, "acme-indexer-reader"), &[(TRACKING, &role)], &[]),
    ]);
    assert_eq!(app.members.len(), 3);
    assert_eq!(app.destination.as_deref(), Some("acme-search-dest"));
    let namespaces = ["acme-search", "acme-search-dest", "acme-search-jobs"];
    assert_eq!(app.namespaces(), BTreeSet::from(namespaces));
    // Its Application may say none.
    let role = format!("{indexer}:rbac.authorization.k8s.io/ClusterRole:/acme-reader");
    let role = marked(kind("ClusterRole"), (None, "acme-reader"), &[(TRACKING, &role)], &[]);
    assert_eq!(app_of(role).destination, None);
}

fn service(at: usize) -> String {
    format!("prod-acme-team-svc{at}-service")
}

#[test]
fn only_what_changed_is_put_together_again() {
    let members: Vec<_> =
        (0..50).map(|at| tracked("Deployment", &format!("acme-svc{at}"), &service(at))).collect();
    let mut apps = all(members.clone());
    assert_eq!(apps.iter().count(), 50);
    let before: BTreeMap<_, _> = apps.iter().map(|app| (app.key.clone(), app.clone())).collect();

    let moved = with(members[3].clone(), Health::Progressing, "1/2 updated");
    let given = tracked("Deployment", "acme-svc7", &service(9));
    let touched = apps.merge(vec![moved.clone(), given.clone()], &[members[11].key.clone()]);
    assert_eq!(touched, [3, 7, 9, 11].map(|at| key(&service(at))).into());
    assert_eq!(apps.iter().count(), 48);
    let of = |at| apps.get(&key(&service(at)));
    assert_eq!(names(&of(9).unwrap().members), ["acme-svc7", "acme-svc9"]);
    assert_eq!(of(3).unwrap().health.state, State::Progressing);
    assert_eq!((of(7), of(11)), (None, None));
    // The others are the same ones, not others that are equal.
    let same = apps.iter().filter(|app| std::sync::Arc::ptr_eq(app, &before[&app.key])).count();
    assert_eq!(same, 46);

    let rest = members.into_iter().enumerate().filter(|(at, _)| ![3, 7, 11].contains(at));
    let anew = all(rest.map(|(_, member)| member).chain([moved, given]));
    assert!(anew.iter().eq(apps.iter()));
}

/// Of one object the last that is said holds, and one that went and came is there.
#[test]
fn an_object_is_there_once() {
    let one = tracked("Deployment", "acme-checkout", CHECKOUT);
    let then = with(one.clone(), Health::Degraded, "rollout stalled");
    let mut apps = all([one.clone(), then.clone()]);
    assert_eq!(apps.get(&key(CHECKOUT)).unwrap().members, [then]);
    apps.merge(vec![one.clone()], std::slice::from_ref(&one.key));
    assert_eq!(apps.get(&key(CHECKOUT)).unwrap().members, [one]);
}

// How an app is.

#[test]
fn an_app_is_as_its_worst_object() {
    let deployment = |name, health, why| with(tracked("Deployment", name, CHECKOUT), health, why);
    let health = health([
        deployment("a-api", Health::Progressing, "progressing sentence"),
        deployment("b-api", Health::Degraded, "degraded sentence"),
        deployment("c-api", Health::Degraded, "degraded sentence"),
        deployment("d-api", Health::Progressing, "progressing sentence"),
        deployment("e-api", Health::Healthy, "healthy sentence"),
    ]);
    assert_eq!((health.health, health.state), (Health::Degraded, State::Failed));
    assert_eq!(health.word(), "Failed");
    let causes: Vec<_> = health.causes.iter().map(|cause| &*cause.member.name).collect();
    assert_eq!((causes, health.more), (vec!["b-api", "c-api", "a-api"], 1));
    assert_eq!(health.why, "degraded sentence · Deployment b-api · and 3 more");
    assert_eq!(health.notes[0], "Argo CD's rule: Degraded");
}

/// An app of which something is unknown is never among those that are well.
#[test]
fn what_is_unknown_is_said_and_what_failed_comes_first() {
    let claim = || {
        let claim = tracked("PersistentVolumeClaim", "acme-data", CHECKOUT);
        with(claim, Health::Unknown, "volume claim Odd")
    };
    let api = |health, why| with(tracked("Deployment", "acme-api", CHECKOUT), health, why);
    let failed = health([claim(), api(Health::Degraded, "rollout stalled")]);
    assert_eq!((failed.health, failed.state), (Health::Unknown, State::Failed));
    assert_eq!(failed.word(), "Unknown");
    assert_eq!(failed.why, "rollout stalled · Deployment acme-api · and 1 more");
    let well = health([claim(), api(Health::Healthy, "1/1 available")]);
    assert_eq!((well.health, well.state), (Health::Unknown, State::Unknown));
}

#[test]
fn an_app_without_a_workload_is_unknown() {
    let service = with(tracked("Service", "acme-web", CHECKOUT), Health::Healthy, "service");
    let of = health([service.clone()]);
    assert_eq!((of.health, of.state), (Health::Unknown, State::Unknown));
    assert!(of.why.starts_with("no Deployment, StatefulSet, DaemonSet, CronJob or Argo Rollout"));
    assert_eq!(of.since, None);

    // Its cells can't say it, and the Service doesn't.
    let cron = unread(tracked("CronJob", "acme-reindex", CHECKOUT), "its last run isn't read yet");
    let of = health([cron, service]);
    assert_eq!((of.health, &*of.why), (Health::Unknown, "not read yet"));
    assert!(of.is_from_rows);

    // Nobody waits for a workload where only an autoscaler isn't read.
    let scaler = tracked("HorizontalPodAutoscaler", "acme-web", CHECKOUT);
    let of = health([unread(scaler, "a target reads <unknown>")]);
    assert!(of.why.starts_with("no Deployment"), "{}", of.why);

    // A row without the cells that its rule reads is no row that is well.
    let blind = Member { finding: None, ..tracked("StatefulSet", "acme-db", CHECKOUT) };
    let of = health([blind]);
    assert_eq!((of.health, &*of.why), (Health::Unknown, "not read yet"));

    let account = Member { finding: None, ..tracked("ServiceAccount", "acme-sa", CHECKOUT) };
    let of = health([account]);
    assert_eq!((of.health, &*of.why), (Health::Healthy, "no member with a health check"));
    let note = "no member here has a health check; Argo CD shows such an app Healthy";
    assert!(of.notes.iter().any(|said| said == note), "{:?}", of.notes);
}

#[test]
fn hooks_and_what_somebody_left_out_are_not_counted() {
    let mut hook = with(tracked("Job", "acme-migrate", CHECKOUT), Health::Degraded, "job failed");
    hook.marks.hook = Some("PreSync".into());
    let stalled = tracked("Deployment", "acme-canary", CHECKOUT);
    let mut ignored = with(stalled, Health::Degraded, "rollout stalled");
    ignored.marks.is_health_ignored = true;
    let app = app([tracked("Deployment", "acme-api", CHECKOUT), hook.clone(), ignored]);
    assert_eq!(names(&app.hooks), ["acme-migrate"]);
    assert_eq!(names(&app.members), ["acme-api", "acme-canary"]);
    assert_eq!((app.health.health, &*app.health.why), (Health::Healthy, "1 object ready"));
    let notes = [
        "Argo CD's rule: Healthy",
        "1 with ignore-healthcheck: not counted, as in Argo CD",
        "1 hook: not counted, as in Argo CD",
        "Argo CD's last change isn't readable here",
    ];
    assert_eq!(app.health.notes, notes);
    // A hook alone is an app all the same.
    assert_eq!(app_of(hook).members, []);
}

const CELLS: &str = "cells alone can hide a paused Deployment or a stuck rollout whose old pods \
                     still serve";

#[test]
fn what_only_rows_say_is_said_to_be_theirs() {
    let api = || tracked("Deployment", "acme-api", CHECKOUT);
    let of = health([by_row(api())]);
    assert_eq!((of.state, of.is_from_rows), (State::Ready, true));
    let note = format!("Deployment acme-api is from its row: {CELLS}");
    assert!(of.notes.contains(&note), "{:?}", of.notes);
    assert!(!health([api()]).is_from_rows);

    // An autoscaler's row says all there is, and so does a Job's.
    let scaler = || by_row(tracked("HorizontalPodAutoscaler", "acme-api", CHECKOUT));
    let job = by_row(tracked("Job", "acme-export", CHECKOUT));
    assert!(!health([api(), scaler(), job]).is_from_rows);
    let of = health([api(), unread(scaler(), "a target reads <unknown>")]);
    assert_eq!((of.state, of.is_from_rows), (State::Ready, true));
    let note = "an HPA's state wasn't read: HorizontalPodAutoscaler acme-api";
    assert!(of.notes.iter().any(|said| said == note), "{:?}", of.notes);

    let two = [("StatefulSet", "acme-db"), ("DaemonSet", "acme-agent")];
    let two = two.map(|(kind, name)| by_row(tracked(kind, name, CHECKOUT)));
    let of = health(two.into_iter().chain([api()]));
    let note = format!("StatefulSet acme-db and DaemonSet acme-agent are from their rows: {CELLS}");
    assert!(of.notes.contains(&note), "{:?}", of.notes);
    let many = (0..5).map(|at| by_row(tracked("Deployment", &format!("acme-w{at}"), CHECKOUT)));
    let of = health(many);
    let note = "Deployment acme-w0, Deployment acme-w1, Deployment acme-w2 and 2 more are from \
                their rows";
    assert!(of.notes.iter().any(|said| said.starts_with(note)), "{:?}", of.notes);
}

/// The controller scales what a Rollout stands for to nothing, and runs its pods.
#[test]
fn a_rollout_stands_for_its_deployment() {
    let zero = |namespace: &str| {
        let mut zero = tracked_in(namespace, "acme-checkout", "Deployment", CHECKOUT);
        let finding = found(Health::Healthy, "scaled to 0").unwrap();
        zero.finding = Some(Finding { is_scaled_to_zero: true, ..finding });
        zero
    };
    let rollout = |health, why| {
        let rollout = with(tracked("Rollout", "acme-canary", CHECKOUT), health, why);
        Member { stands_for: Some("acme-checkout".into()), ..rollout }
    };
    let degraded = app([zero("acme-pay"), rollout(Health::Degraded, "rollout degraded")]);
    assert_eq!(degraded.health.why, "rollout degraded · Rollout acme-canary");
    let how: Vec<_> = degraded.counted().map(|(_, how)| how).collect();
    assert_eq!(how[0], Counted::ByItsRollout);
    assert!(matches!(how[1], Counted::As(_)));
    let well = app([zero("acme-pay"), rollout(Health::Healthy, "rollout healthy")]);
    assert_eq!(well.health.why, "2 objects ready");
    // Another namespace's is another's, and so is one it doesn't name, one that
    // runs, and what is no Deployment.
    let is_its = |member: Member, rollout: Member| {
        app([member, rollout]).counted().any(|(_, how)| how == Counted::ByItsRollout)
    };
    let rollout = || rollout(Health::Healthy, "rollout healthy");
    assert!(is_its(zero("acme-pay"), rollout()));
    assert!(!is_its(zero("acme-shop"), rollout()));
    let other = Member { stands_for: Some("acme-ledger".into()), ..rollout() };
    assert!(!is_its(zero("acme-pay"), other));
    assert!(!is_its(tracked("Deployment", "acme-checkout", CHECKOUT), rollout()));
    let set = tracked("StatefulSet", "acme-checkout", CHECKOUT);
    assert!(!is_its(Member { finding: zero("acme-pay").finding, ..set }, rollout()));
    // Nor does it say anything of an app that isn't to go by its Rollout.
    let mut ignored = rollout();
    ignored.marks.is_health_ignored = true;
    assert_eq!(health([zero("acme-pay"), ignored]).health, Health::Unknown);

    // Until its phase is read, nothing says how the app is.
    let waiting = Member {
        stands_for: None,
        ..unread(tracked("Rollout", "acme-canary", CHECKOUT), "its phase isn't read yet")
    };
    let of = health([zero("acme-pay"), waiting]);
    assert_eq!((of.health, &*of.why), (Health::Unknown, "not read yet"));
    assert_eq!(health([zero("acme-pay")]).health, Health::Healthy, "nobody wants it to run");
}

#[test]
fn since_when_an_app_is_so() {
    let mut api = tracked("Deployment", "acme-api", CHECKOUT);
    api.created = Some(1_000);
    let mut db = tracked("StatefulSet", "acme-db", CHECKOUT);
    db.created = Some(3_000);
    let of = health([api.clone(), db.clone()]);
    assert_eq!(of.since, Some(Since { at: 3_000, by: Told::Newest }));
    assert!(of.notes.iter().any(|note| note == "Argo CD's last change isn't readable here"));
    api.marks.argo_changed = Some(2_000);
    let of = health([api.clone(), db.clone()]);
    assert_eq!(of.since, Some(Since { at: 2_000, by: Told::ArgoCd }));
    assert_eq!(of.since.unwrap().by.to_string(), "last change applied by Argo CD");
    // Of what isn't well: since the worst is.
    let since = Some(Since { at: 5_000, by: Told::FirstRead });
    let waiting = found(Health::Progressing, "0/3 ready").unwrap().or_since(since);
    db.finding = Some(waiting);
    assert_eq!(health([api, db]).since, since);
}

/// What was read of an object is said in place of its cells.
#[test]
fn a_member_is_settled_by_its_object() {
    let object = json!({
        "apiVersion": "apps/v1", "kind": "StatefulSet",
        "metadata": { "name": "acme-db", "namespace": "acme-pay", "generation": 2 },
        "spec": {
            "replicas": 3,
            "template": { "spec": { "containers": [{ "image": "acme/db:16" }] } },
        },
        "status": { "observedGeneration": 2, "readyReplicas": 1 },
    });
    let read = || Workload::read(object.to_string().as_bytes()).unwrap().unwrap();
    let db = Member {
        images: vec!["acme/db".into()],
        ..by_row(tracked("StatefulSet", "acme-db", CHECKOUT))
    };
    let settled = db.clone().settled(read(), Some(7_000));
    let finding = settled.finding.as_ref().unwrap();
    assert_eq!((&*finding.why, finding.is_from_row), ("1/3 ready", false));
    assert_eq!(finding.since, Some(Since { at: 7_000, by: Told::Row }));
    assert_eq!(settled.images, ["acme/db:16"]);
    // When it was first read not ready is longer ago than its last change.
    let first = Some(Since { at: 5_000, by: Told::FirstRead });
    let waiting = found(Health::Progressing, "0/3 ready").unwrap().or_since(first);
    let settled = Member { finding: Some(waiting), ..db.clone() }.settled(read(), Some(7_000));
    assert_eq!(settled.finding.unwrap().since, first);
    // An object without a rule, and without a container, takes nothing away.
    let nothing = Workload { finding: None, images: vec![], ..read() };
    assert_eq!(db.clone().settled(nothing, None), db);
}

#[test]
fn problems_come_first() {
    let deployment =
        |app, health| with(tracked("Deployment", &format!("{app}-api"), app), health, "as it is");
    let apps = all([
        deployment("acme-c", Health::Healthy),
        deployment("acme-b", Health::Progressing),
        deployment("acme-d", Health::Degraded),
        deployment("acme-a", Health::Degraded),
    ]);
    let ranked: Vec<_> = apps.ranked().iter().map(|app| app.key.to_string()).collect();
    assert_eq!(ranked, ["acme-a", "acme-d", "acme-b", "acme-c"]);
}

#[test]
fn an_apps_images_are_each_there_once() {
    let of = |kind, images: &[&str]| Member {
        images: images.iter().map(|&image| image.into()).collect(),
        ..tracked(kind, "acme-api", CHECKOUT)
    };
    let app = app([
        of("CronJob", &["acme/api:4", "acme/export:1"]),
        of("Deployment", &["acme/api:4", "acme/proxy:2"]),
    ]);
    assert_eq!(app.images(), ["acme/api:4", "acme/proxy:2", "acme/export:1"]);
}

// Which apps have no Application here.

/// `failed`: the groups whose server didn't answer.
fn discovery(is_served: bool, failed: &[&str]) -> Discovery {
    let group = |name: &str, freshness: &str, resources: Value| {
        let version = json!({
            "version": "v1alpha1", "freshness": freshness, "resources": resources,
        });
        json!({ "metadata": { "name": name }, "versions": [version] })
    };
    let applications = json!([{
        "resource": "applications", "scope": "Namespaced", "verbs": ["get", "list", "watch"],
        "responseKind": { "group": "argoproj.io", "version": "v1alpha1", "kind": "Application" },
    }]);
    let served = is_served.then(|| group("argoproj.io", "Current", applications));
    let failed = failed.iter().map(|name| group(name, "Stale", json!([])));
    discovered(served.into_iter().chain(failed).collect())
}

fn found_in(apps: &Apps, applications: Applications) -> Marks {
    Marks::of(Some(&discovery(true, &[])), applications, apps)
}

/// Apps of these names, each with an object that carries its mark.
fn marks_of(keys: &[AppKey]) -> Apps {
    let member = |(at, key): (usize, &AppKey)| {
        let mark = match &key.app.namespace {
            Some(namespace) => format!("{namespace}_{}", key.app.name),
            None => key.app.name.clone(),
        };
        let mut member = tracked("Deployment", &format!("acme-{at}"), &mark);
        if let Some(id) = &key.installation {
            member.marks.installation = Installation::Named(id.clone());
        }
        member
    };
    all(keys.iter().enumerate().map(member))
}

fn id<'a>(namespace: &'a str, name: &'a str) -> Id<'a> {
    Id { namespace: Some(namespace), name }
}

#[test]
fn where_no_application_is_the_marks_say_it_all() {
    let apps = marks_of(&[key(CHECKOUT)]);
    let of = |discovery: &Discovery| Marks::of(Some(discovery), Applications::Unlisted, &apps);
    assert_eq!(of(&discovery(false, &[])), Marks::All(Reason::NotServed));
    // That another group is down says nothing of Argo CD.
    assert_eq!(of(&discovery(false, &["metrics.k8s.io"])), Marks::All(Reason::NotServed));
    assert_eq!(of(&discovery(false, &["argoproj.io"])), Marks::All(Reason::Undiscovered));
    // Nobody knows yet.
    assert_eq!(of(&discovery(true, &[])), Marks::Nothing);
    assert_eq!(Marks::of(None, Applications::Unlisted, &apps), Marks::Nothing);

    assert_eq!(found_in(&apps, Applications::All(&[])), Marks::All(Reason::None));
    assert_eq!(found_in(&apps, Applications::Refused), Marks::All(Reason::Refused));
    // Whatever the marks have found so far.
    let none = Apps::default();
    assert_eq!(found_in(&none, Applications::All(&[])), Marks::All(Reason::None));
}

#[test]
fn only_what_was_looked_for_everywhere_is_missing() {
    let names: Vec<_> = (0..1_000).map(|at| format!("acme-app{at}")).collect();
    let mut rows: Vec<_> = names.iter().map(|name| id("argocd", name)).collect();
    rows.push(id("acme-team", "acme-web"));
    let apps = marks_of(&[
        key("acme-app7"),
        key("acme-team_acme-web"),
        key("acme-app2000"),
        key("acme-other_acme-app3"),
        key("acme-web"),
        of_hub("acme-app4"),
        of_hub("acme-app5000"),
    ]);
    let maybe = |namespace, name| Beside::Maybe(RowId::new(Some(namespace), name));
    let beside = BTreeMap::from([
        (key("acme-app2000"), Beside::Missing),
        (key("acme-other_acme-app3"), maybe("argocd", "acme-app3")),
        (key("acme-web"), maybe("acme-team", "acme-web")),
        (of_hub("acme-app5000"), Beside::OtherInstallation),
    ]);
    assert_eq!(found_in(&apps, Applications::All(&rows)), Marks::Beside(beside));
    let apps = marks_of(&[key("acme-app7")]);
    assert_eq!(found_in(&apps, Applications::All(&rows)), Marks::Nothing);
}

#[test]
fn where_only_some_namespaces_were_read_the_others_are_unknown() {
    let rows = [id("argocd", "acme-shop")];
    let read = BTreeSet::from(["argocd".to_owned(), "acme-team".to_owned()]);
    let apps = marks_of(&[
        key("acme-team_acme-web"),
        key("acme-elsewhere_acme-api"),
        key("acme-plain"),
        key("acme-team_acme-shop"),
    ]);
    let beside = BTreeMap::from([
        (key("acme-team_acme-web"), Beside::Missing),
        (key("acme-elsewhere_acme-api"), Beside::Unread),
        (key("acme-plain"), Beside::Unread),
        (key("acme-team_acme-shop"), Beside::Maybe(RowId::new(Some("argocd"), "acme-shop"))),
    ]);
    assert_eq!(found_in(&apps, Applications::In(&read, &rows)), Marks::Beside(beside));
}

/// A chart's own label is likelier a chart's than that of an Application that is
/// gone.
#[test]
fn what_is_only_probably_argo_cds_is_never_missing() {
    let labelled =
        |app: &str| marked(kind("Deployment"), (Some("acme-pay"), app), &[], &[(LABEL, app)]);
    let apps = all([labelled("acme-shop"), labelled("acme-kafka")]);
    let rows = [id("argocd", "acme-shop")];
    let read = BTreeSet::from(["argocd".to_owned()]);
    assert_eq!(found_in(&apps, Applications::All(&rows)), Marks::Nothing);
    assert_eq!(found_in(&apps, Applications::In(&read, &rows)), Marks::Nothing);
    assert_eq!(found_in(&apps, Applications::All(&[])), Marks::All(Reason::None));
}

/// Argo CD's own namespace is the one most are in, and `argocd` where two are even.
#[test]
fn a_name_alone_is_of_argo_cds_own_namespace() {
    let rows = [id("acme-team", "acme-a"), id("argocd", "acme-b")];
    let apps = marks_of(&[key("acme-b"), key("acme-team_acme-a")]);
    assert_eq!(found_in(&apps, Applications::All(&rows)), Marks::Nothing);
    let rows = [id("gitops", "acme-a"), id("gitops", "acme-c"), id("argocd", "acme-b")];
    let apps = marks_of(&[key("acme-a"), key("argocd_acme-b"), key("acme-c")]);
    assert_eq!(found_in(&apps, Applications::All(&rows)), Marks::Nothing);
}

/// A Deployment's row in a list with images, and what is made of it.
fn listed(images: &str, keeps: bool) -> Option<Member> {
    let mark = format!("{CHECKOUT}:apps/Deployment:acme-pay/acme-checkout");
    let columns = ["Name", "Ready", "Up-to-date", "Available", "Images"];
    let answer = json!({
        "kind": "Table", "apiVersion": "meta.k8s.io/v1",
        "columnDefinitions": columns.map(|name| json!({ "name": name, "type": "string" })),
        "rows": [{
            "cells": ["acme-checkout", "1/2", "2", "1", images],
            "object": { "metadata": {
                "name": "acme-checkout", "namespace": "acme-pay", "annotations": { TRACKING: mark },
                "creationTimestamp": "2027-01-15T08:00:00Z",
            } },
        }],
    });
    let deployments = Listed::new("apps", "v1", "deployments", true);
    let reader = Reader::new(&deployments, None).keeping(keeps.then_some(Marked::keep));
    let table = reader.read(answer.to_string().as_bytes(), None).unwrap();
    Member::of_row(&kind("Deployment"), &table.rows[0], &table.columns)
}

#[test]
fn a_member_is_made_of_its_row() {
    let member = listed("acme/checkout:4.12.0, acme/pro\u{202e}xy:2,<none>,,", true).unwrap();
    assert_eq!(member.key.to_string(), "Deployment acme-checkout");
    assert_eq!(member.images, ["acme/checkout:4.12.0", "acme/proxy:2"]);
    assert_eq!(member.created, Some(common::NOW));
    let app = app_of(member);
    assert_eq!((&app.key, app.health.state), (&key(CHECKOUT), State::Progressing));
    assert_eq!(app.health.why, "1/2 available · Deployment acme-checkout");
    let hint = app.health.causes[0].detail.as_ref().unwrap();
    assert!(hint.contains("its pods may be failing"), "{hint}");
    assert_eq!(listed("", false), None, "a list that wasn't asked for marks");

    let images = |cell: &str| listed(cell, true).unwrap().images;
    let many: Vec<_> = (0..50).map(|at| format!("acme/a{at}")).collect();
    assert_eq!(images(&many.join(",")), many[..20]);
    let long = "x".repeat(513);
    assert_eq!(images(&format!("{long},acme/api:1")), ["acme/api:1"]);
}

/// One of a few objects, with marks of any kind there is.
fn any_member() -> impl Strategy<Value = Member> {
    let kinds = vec!["Deployment", "Rollout", "Service", "CronJob", "HorizontalPodAutoscaler"];
    let mark = prop_oneof![
        Just(None),
        Just(Some("garbled")),
        Just(Some("acme-a:apps/Deployment:shop/n0")),
        Just(Some("acme-b:apps/Deployment:shop/n1")),
        Just(Some("acme-a:/Service:shop/n0")),
        Just(Some("acme-b:argoproj.io/Rollout:shop/n1")),
    ];
    let label = || prop_oneof![Just(None), Just(Some("acme-a")), Just(Some("acme-b"))];
    let hub = prop_oneof![Just(None), Just(Some("hub")), Just(Some("Not Valid"))];
    let health = (0..Health::ALL.len()).prop_map(|at| Health::ALL[at]);
    let flags = (any::<bool>(), any::<bool>(), any::<bool>(), any::<bool>());
    let what = (prop::sample::select(kinds), 0..3, prop::option::of(health));
    (what, mark, label(), label(), hub, flags).prop_map(
        |((of, at, health), mark, argo, chart, hub, (is_hook, is_helms, is_ignored, is_zero))| {
            let mut annotations: Vec<_> = mark.map(|mark| (TRACKING, mark)).into_iter().collect();
            annotations.extend(hub.map(|hub| (INSTALLATION, hub)));
            annotations.extend(is_hook.then_some(("argocd.argoproj.io/hook", "PreSync")));
            annotations.extend(is_helms.then_some(("meta.helm.sh/release-name", "x")));
            let labels: Vec<_> = argo
                .map(|argo| (ARGO, argo))
                .into_iter()
                .chain(chart.map(|chart| (LABEL, chart)))
                .collect();
            let name = format!("n{at}");
            let mut member = marked(kind(of), (Some("shop"), &name), &annotations, &labels);
            member.marks.is_health_ignored = is_ignored;
            member.finding = Some(Finding {
                health,
                why: "as it is".into(),
                is_scaled_to_zero: is_zero,
                ..Default::default()
            });
            member
        },
    )
}

proptest! {
    /// However they came, changed and went, the apps are those of the objects that
    /// are there.
    #[test]
    fn what_was_there_before_leaves_no_trace(
        merges in prop::collection::vec(
            (prop::collection::vec(any_member(), 0..6), prop::collection::vec(any_member(), 0..4)),
            0..8,
        ),
    ) {
        let mut apps = Apps::default();
        let mut there = BTreeMap::new();
        for (changed, gone) in merges {
            let gone: Vec<_> = gone.into_iter().map(|member| member.key).collect();
            there.retain(|key, _| !gone.contains(key));
            there.extend(changed.iter().map(|member| (member.key.clone(), member.clone())));
            let before: Vec<_> = apps.iter().cloned().collect();
            let was_probable = apps.is_probable();
            let touched = apps.merge(changed, &gone);
            let anew = all(there.values().cloned());
            prop_assert_eq!(&anew, &apps);
            for (key, member) in &there {
                prop_assert_eq!(apps.place(key), &Place::of(&member.marks));
            }
            // What isn't said to be touched is as it was.
            for app in before.iter().filter(|app| !touched.contains(&app.key)) {
                prop_assert!(was_probable != apps.is_probable() || apps.get(&app.key) == Some(app));
            }
        }
    }
}
