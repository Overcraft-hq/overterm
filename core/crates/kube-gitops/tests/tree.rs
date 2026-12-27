//! An app's page: its objects with what is under them, and what is said of it.
//! The names are made up.

mod common;

use std::collections::{BTreeMap, HashSet};

use common::NOW;
use common::apps::{
    ARGO, INSTALLATION, LABEL, TRACKING, all, by_row, found, key, kind, marked, tracked,
    tracked_in, unread, with,
};
use overterm_kube_gitops::about::{About, UNKNOWN, may_undo};
use overterm_kube_gitops::app::{App, Member, MemberKey};
use overterm_kube_gitops::beside::{Marks, Reason};
use overterm_kube_gitops::children::{Child, What, each_once};
use overterm_kube_gitops::health::{Finding, Health, Kind};
use overterm_kube_gitops::marked::Link;
use overterm_kube_gitops::tracking::TrackingId;
use overterm_kube_gitops::tree::{Id, Node, Role, Tree};
use proptest::prelude::*;

const CART: &str = "prod-acme-pay-acme-cart";

/// `members` as they make one app, those of its hooks and copies too.
fn app(members: impl IntoIterator<Item = Member>) -> App {
    let apps = all(members);
    let mut apps = apps.iter();
    let app = App::clone(apps.next().expect("an app"));
    assert!(apps.next().is_none(), "of one app");
    app
}

/// What `name` of `kind` is, made by `owner`, so many seconds ago.
fn child(what: What, name: &str, owner: (&str, &str), health: Health, ago: i64) -> Child {
    let why = if health == Health::Healthy { "1/1 ready" } else { "CrashLoopBackOff" };
    Child {
        what,
        namespace: "acme-pay".into(),
        name: name.into(),
        created: Some(NOW - ago * 1_000),
        owner: Some((owner.0.into(), owner.1.into())),
        copied: None,
        finding: found(health, why).map(|it| Finding { is_from_row: true, ..it }),
    }
}

fn set(name: &str, owner: (&str, &str), ago: i64) -> Child {
    child(What::ReplicaSet, name, owner, Health::Healthy, ago)
}

fn pod(name: &str, set: &str) -> Child {
    child(What::Pod, name, ("ReplicaSet", set), Health::Healthy, 60)
}

fn at_nothing(set: Child) -> Child {
    let why = "scaled to 0".into();
    let finding = Finding { why, is_scaled_to_zero: true, ..set.finding.clone().unwrap() };
    Child { finding: Some(finding), ..set }
}

fn hook(member: Member, when: &str) -> Member {
    let mut hook = member;
    hook.marks.hook = Some(when.into());
    hook
}

fn ignored(member: Member) -> Member {
    let mut ignored = member;
    ignored.marks.is_health_ignored = true;
    ignored
}

/// `name` of `kind`, with the mark of the Deployment `of`.
fn copied(name: &str, of_kind: &str, of: &str, app: &str) -> Member {
    let mark = format!("{app}:apps/Deployment:acme-pay/{of}");
    marked(kind(of_kind), (Some("acme-pay"), name), &[(TRACKING, &mark)], &[])
}

/// One whose rollout is stuck: the new pod crashes, the old one serves.
fn stalled() -> (App, Vec<Child>) {
    let cart = with(tracked("Deployment", "acme-cart", CART), Health::Degraded, "rollout stalled");
    let app = app([cart, with(tracked("Service", "acme-cart", CART), Health::Healthy, "service")]);
    let mark = TrackingId::of(&format!("{CART}:apps/Deployment:acme-pay/acme-cart"));
    let of_cart = |name: &str, ago| Child {
        copied: mark.clone(),
        ..set(name, ("Deployment", "acme-cart"), ago)
    };
    let elsewhere = pod("acme-cart-5f8d7c-zzzzz", "acme-cart-5f8d7c");
    let children = vec![
        pod("acme-cart-7d4b9c-m4n8q", "acme-cart-7d4b9c"),
        at_nothing(of_cart("acme-cart-6a5b4c", 172_800)),
        of_cart("acme-cart-7d4b9c", 86_400),
        of_cart("acme-cart-5f8d7c", 900),
        child(
            What::Pod,
            "acme-cart-5f8d7c-x2k9p",
            ("ReplicaSet", "acme-cart-5f8d7c"),
            Health::Degraded,
            60,
        ),
        // Of a workload whose name begins alike, and of another namespace.
        pod("acme-cartographer-9-a1b2c", "acme-cartographer-9"),
        Child { namespace: "acme-web".into(), ..elsewhere },
        // Of a Rollout that has the Deployment's name.
        set("acme-cart-84c6d9", ("Rollout", "acme-cart"), 60),
        Child { owner: None, ..pod("acme-cart-debug", "") },
    ];
    (app, children)
}

/// Each node as it is drawn, its depth in dots.
fn drawn(tree: &Tree) -> Vec<String> {
    let line =
        |(depth, node): &(usize, &Node)| format!("{}{}", ".".repeat(*depth), node.said(false));
    tree.walk().iter().map(line).collect()
}

fn names(tree: &Tree) -> Vec<&str> {
    tree.walk().iter().map(|(_, node)| &*node.id.object.name).collect()
}

// The tree.

#[test]
fn what_is_under_a_workload_its_owners_say() {
    let (app, children) = stalled();
    let tree = Tree::of(&app, &children);
    let copy = "a copy of Deployment acme-cart's mark: not a member";
    assert_eq!(
        drawn(&tree),
        [
            "Deployment acme-cart — Degraded: rollout stalled".into(),
            format!(".ReplicaSet acme-cart-5f8d7c — Healthy: 1/1 ready — {copy}"),
            "..Pod acme-cart-5f8d7c-x2k9p — Degraded: CrashLoopBackOff".into(),
            format!(".ReplicaSet acme-cart-7d4b9c — Healthy: 1/1 ready — {copy}"),
            "..Pod acme-cart-7d4b9c-m4n8q — Healthy: 1/1 ready".into(),
            "Service acme-cart — Healthy: service".into(),
        ]
    );
    // The newest, and an old one that still serves; the one that has nothing is
    // counted.
    let cart = &tree.members[0];
    assert_eq!(cart.more.as_deref(), Some("1 older ReplicaSet, scaled to 0"));
    let mut more = children.clone();
    more.push(at_nothing(set("acme-cart-0", ("Deployment", "acme-cart"), 200_000)));
    let tree = Tree::of(&app, &more);
    assert_eq!(tree.members[0].more.as_deref(), Some("2 older ReplicaSets, scaled to 0"));
    // Of one whose cells don't say it nobody knows that it has nothing.
    let unsaid =
        Child { finding: None, ..set("acme-cart-1", ("Deployment", "acme-cart"), 200_000) };
    more.push(unsaid);
    let tree = Tree::of(&app, &more);
    assert_eq!(tree.members[0].below[2].said(false), "ReplicaSet acme-cart-1 — not read yet");
    // How the app is no pod says.
    assert_eq!(app.health.health, Health::Degraded);
}

#[test]
fn the_newest_is_there_even_with_nothing() {
    let app = app([with(tracked("Deployment", "x", "x"), Health::Healthy, "scaled to 0")]);
    let of = ("Deployment", "x");
    let sets = [at_nothing(set("x-old", of, 900)), at_nothing(set("x-new", of, 60))];
    let tree = Tree::of(&app, &sets);
    assert_eq!(names(&tree), ["x", "x-new"]);
    assert_eq!(tree.members[0].more.as_deref(), Some("1 older ReplicaSet, scaled to 0"));
    // Made at the same moment, or none says when: by name, and the unsaid last.
    let unsaid = |name| Child { created: None, ..set(name, of, 0) };
    let sets = [unsaid("x-b"), unsaid("x-a"), set("x-d", of, 60), set("x-c", of, 60)];
    assert_eq!(names(&Tree::of(&app, &sets)), ["x", "x-c", "x-d", "x-a", "x-b"]);
}

#[test]
fn where_selectors_overlap_each_object_is_there_once() {
    let app = app([tracked("Deployment", "web", "x"), tracked("Deployment", "web-canary", "x")]);
    let canary = [
        set("web-canary-5f", ("Deployment", "web-canary"), 60),
        pod("web-canary-5f-g5h6i", "web-canary-5f"),
    ];
    let mut both = vec![set("web-7d", ("Deployment", "web"), 60)];
    both.extend((0..52).map(|at| pod(&format!("web-7d-{at:02}"), "web-7d")));
    both.extend(canary.clone());
    let once = both.len();
    both.extend(canary);
    assert_eq!(each_once(&both).len(), once);
    let tree = Tree::of(&app, &both);
    let [web, canary] = &tree.members[..] else { panic!("{tree:?}") };
    assert_eq!((web.below.len(), web.below[0].below.len()), (1, 50));
    assert_eq!(web.below[0].more.as_deref(), Some("2 more pods"));
    assert_eq!((canary.below.len(), canary.below[0].below.len()), (1, 1));
    assert_eq!(canary.below[0].more, None);
    let ids: HashSet<&Id> = tree.walk().iter().map(|(_, node)| &node.id).collect();
    assert_eq!(ids.len(), tree.walk().len());
}

#[test]
fn only_so_many_are_shown_under_one() {
    let members = ["StatefulSet", "DaemonSet", "Job", "CronJob"].map(|of| tracked(of, "x", "x"));
    let app = app(members);
    let many = |of: &'static str, what, count: i64| {
        let name = move |at| format!("{of}-{at:02}").to_lowercase();
        (0..count).map(move |at| child(what, &name(at), (of, "x"), Health::Healthy, at))
    };
    let children: Vec<Child> = many("StatefulSet", What::Pod, 50)
        .chain(many("DaemonSet", What::Pod, 51))
        .chain(many("Job", What::Pod, 61))
        .chain(many("CronJob", What::Job, 7))
        // A CronJob has no pods, and nobody else has Jobs.
        .chain(many("CronJob", What::Pod, 1))
        .chain(many("DaemonSet", What::Job, 1))
        .collect();
    let tree = Tree::of(&app, &children);
    let shown = |node: &Node| {
        let first = node.below[0].id.object.name.clone();
        (node.id.object.kind.name().to_owned(), node.below.len(), first, node.more.clone())
    };
    let said = |of: &str, count, first: &str, more: Option<&str>| {
        (of.to_owned(), count, first.to_owned(), more.map(str::to_owned))
    };
    assert_eq!(
        tree.members.iter().map(shown).collect::<Vec<_>>(),
        [
            said("StatefulSet", 50, "statefulset-00", None),
            said("DaemonSet", 50, "daemonset-00", Some("1 more pod")),
            said("CronJob", 5, "cronjob-00", Some("2 older Jobs")),
            said("Job", 50, "job-00", Some("11 more pods")),
        ]
    );
    let six: Vec<Child> = many("CronJob", What::Job, 6).collect();
    assert_eq!(Tree::of(&app, &six).members[2].more.as_deref(), Some("1 older Job"));
}

#[test]
fn hooks_are_apart_and_a_copy_is_under_what_it_names() {
    let of = "prod-acme-pay-acme-orders";
    let failed = with(tracked("Job", "acme-migrate", of), Health::Degraded, "job failed");
    let app = app([
        with(tracked("Deployment", "acme-orders", of), Health::Healthy, "2/2 available"),
        ignored(with(tracked("Service", "acme-orders", of), Health::Healthy, "service")),
        hook(failed.clone(), "PreSync"),
        copied("acme-orders-extra", "HorizontalPodAutoscaler", "acme-orders", of),
        copied("acme-orders-other", "HorizontalPodAutoscaler", "acme-gone", of),
    ]);
    assert_eq!(app.health.health, Health::Healthy, "none of them counts");
    let tree = Tree::of(&app, []);
    assert_eq!(
        drawn(&tree),
        [
            "Deployment acme-orders — Healthy: 2/2 available",
            ".HorizontalPodAutoscaler acme-orders-extra — carries Deployment acme-orders's mark — a \
             copy, not a member",
            "Service acme-orders — Healthy: service — ignore-healthcheck: not counted, as in Argo CD",
            "HorizontalPodAutoscaler acme-orders-other — carries Deployment acme-gone's mark — a \
             copy, not a member",
            "Job acme-migrate — Degraded: job failed — a hook (PreSync): not counted, as in Argo CD",
        ]
    );
    // A write on any but its own says nothing of Argo CD.
    let undone = tree.walk().into_iter().map(|(_, node)| (node.id.role, node.may_be_undone()));
    assert_eq!(
        undone.collect::<Vec<_>>(),
        [
            (Role::Member, true),
            (Role::Copy, false),
            (Role::Ignored, true),
            (Role::Copy, false),
            (Role::Hook, false),
        ]
    );
    let (cart, children) = stalled();
    let tree = Tree::of(&cart, &children);
    let may = tree.walk().into_iter().filter(|(_, node)| node.may_be_undone());
    assert_eq!(
        may.map(|(_, node)| node.id.object.kind.name()).collect::<Vec<_>>(),
        ["Deployment", "Service"]
    );
    // Without a type, as Helm's own may be.
    let warm = hook(tracked("Job", "acme-warm", of), "PostSync");
    let unsaid = self::app([warm, tracked("Service", "x", of), hook(failed, "")]);
    let tree = Tree::of(&unsaid, []);
    assert!(tree.hooks[0].said(false).ends_with(" — a hook (Argo CD): not counted, as in Argo CD"));
    assert_eq!(names(&tree), ["x", "acme-migrate", "acme-warm"], "by their names");
}

#[test]
fn a_copy_that_is_under_its_maker_is_not_there_twice() {
    let of = |name: &str| copied(name, "Job", "web", "x");
    let mut cron = tracked("CronJob", "acme-reindex", "x");
    cron.finding = found(Health::Healthy, "last run succeeded");
    // More of them than are shown: those that are counted are there too.
    let names: Vec<String> = (0..7).map(|at| format!("acme-reindex-{at}")).collect();
    let mut members: Vec<Member> = names.iter().map(|name| of(name)).collect();
    members.extend([tracked("Deployment", "web", "x"), cron, of("stray")]);
    let app = app(members);
    let jobs: Vec<Child> = names
        .iter()
        .map(|name| child(What::Job, name, ("CronJob", "acme-reindex"), Health::Healthy, 60))
        .collect();
    let tree = Tree::of(&app, &jobs);
    let under = |at: usize| tree.members[at].below.iter().map(|node| &*node.id.object.name);
    assert_eq!(under(0).collect::<Vec<_>>(), ["stray"]);
    assert_eq!(under(1).count(), 5);
    assert_eq!(tree.members.len(), 2);
}

#[test]
fn an_object_of_no_namespace_has_its_copies_too() {
    let id = "x:rbac.authorization.k8s.io/ClusterRole:acme-pay/acme-role";
    let role = marked(kind("ClusterRole"), (None, "acme-role"), &[(TRACKING, id)], &[]);
    let copy = marked(kind("ClusterRole"), (None, "acme-role-view"), &[(TRACKING, id)], &[]);
    let tree = Tree::of(&app([role, copy]), []);
    assert_eq!(names(&tree), ["acme-role", "acme-role-view"]);
    assert_eq!(tree.members.len(), 1);
}

#[test]
fn a_rollouts_pods_are_its_own() {
    let mut rollout =
        with(tracked("Rollout", "acme-blue", "x"), Health::Degraded, "rollout degraded");
    rollout.stands_for = Some("acme-blue".into());
    let mut deployment =
        with(tracked("Deployment", "acme-blue", "x"), Health::Healthy, "scaled to 0");
    deployment.finding.as_mut().unwrap().is_scaled_to_zero = true;
    let app = app([rollout, deployment]);
    let children = [
        set("acme-blue-84c6d9", ("Rollout", "acme-blue"), 60),
        at_nothing(set("acme-blue-7d4b9c", ("Deployment", "acme-blue"), 900)),
        pod("acme-blue-84c6d9-d3e4f", "acme-blue-84c6d9"),
    ];
    assert_eq!(
        drawn(&Tree::of(&app, &children)),
        [
            "Deployment acme-blue — Healthy: scaled by its Rollout",
            ".ReplicaSet acme-blue-7d4b9c — Healthy: scaled to 0",
            "Rollout acme-blue — Degraded: rollout degraded — promote and abort are Argo Rollouts' \
             — not here",
            ".ReplicaSet acme-blue-84c6d9 — Healthy: 1/1 ready",
            "..Pod acme-blue-84c6d9-d3e4f — Healthy: 1/1 ready",
        ]
    );
    assert_eq!(
        about(&app, &Marks::Nothing).rollouts().unwrap(),
        "Its Argo Rollout is read for its health only: promote and abort are Argo Rollouts' — not \
         here."
    );
    assert_eq!(about(&stalled().0, &Marks::Nothing).rollouts(), None);
}

#[test]
fn what_is_not_known_of_an_object_is_said() {
    let id = |kind: &str| format!("x:/{kind}:acme-pay/a");
    let label = marked(kind("Deployment"), (Some("acme-pay"), "a"), &[], &[(ARGO, "x")]);
    let account = marked(
        kind("ServiceAccount"),
        (Some("acme-pay"), "a"),
        &[(TRACKING, &id("ServiceAccount"))],
        &[],
    );
    let app = app([
        by_row(label),
        Member { finding: None, ..account },
        unread(tracked("CronJob", "a", "x"), ""),
        unread(tracked("Rollout", "a", "x"), "2/2 available"),
        Member { finding: None, ..tracked("StatefulSet", "a", "x") },
        by_row(unread(tracked("DaemonSet", "a", "x"), "a cell is empty")),
        ignored(unread(tracked("Service", "a", "x"), "")),
    ]);
    assert_eq!(
        drawn(&Tree::of(&app, [])),
        [
            "Deployment a — Healthy: ready (from its row) — label only",
            "Rollout a — not read yet: 2/2 available — promote and abort are Argo Rollouts' — not \
             here",
            "StatefulSet a — not read yet",
            "DaemonSet a — not read yet: a cell is empty",
            "CronJob a — not read yet",
            "Service a — not read yet — ignore-healthcheck: not counted, as in Argo CD",
            "ServiceAccount a — no health rule here",
        ]
    );
}

#[test]
fn only_argo_cds_own_label_without_its_mark_is_noted() {
    let of = |annotations: &[(&str, &str)], labels: &[(&str, &str)]| {
        let member = marked(kind("Service"), (Some("acme-pay"), "a"), annotations, labels);
        let tree = Tree::of(&App { members: vec![member], ..stalled().0 }, []);
        tree.members[0].note.clone()
    };
    let mark = (TRACKING, "x:/Service:acme-pay/a");
    assert_eq!(of(&[], &[(ARGO, "x")]).as_deref(), Some("label only"));
    assert_eq!(of(&[mark], &[(ARGO, "x")]), None);
    assert_eq!(of(&[], &[(LABEL, "x")]), None, "a chart's label, of which more is said above");
}

#[test]
fn keys_go_through_all_of_it_as_it_is_drawn() {
    let (app, children) = stalled();
    let tree = Tree::of(&app, &children);
    let ids: Vec<Id> = tree.walk().iter().map(|(_, node)| node.id.clone()).collect();
    let step = |from: Option<usize>, by| tree.step(from.map(|at| &ids[at]), by).unwrap().clone();
    assert_eq!(step(None, 1), ids[0]);
    assert_eq!(step(None, -1), ids[0]);
    assert_eq!(step(Some(0), -1), ids[0], "no further than there are");
    assert_eq!(step(Some(2), 1), ids[3]);
    assert_eq!(step(Some(3), -2), ids[1]);
    assert_eq!(step(Some(5), 1), ids[5]);
    assert_eq!(step(Some(1), isize::MAX), ids[5]);
    assert_eq!(step(Some(1), isize::MIN), ids[0]);
    let gone = Id { role: Role::Hook, ..ids[4].clone() };
    assert_eq!(tree.step(Some(&gone), 1), Some(&ids[0]));
    assert_eq!(Tree::default().step(None, 1), None);
}

// What is said of it.

fn about<'a>(app: &'a App, marks: &'a Marks) -> About<'a> {
    About { app, marks, context: "fake-prod" }
}

#[test]
fn what_only_an_application_knows_is_said_to_be_there() {
    let (app, _) = stalled();
    let beside = Marks::Beside(BTreeMap::new());
    for (marks, place) in [
        (Marks::All(Reason::NotServed), "in the Application, in Argo CD's cluster"),
        (Marks::All(Reason::None), "in the Application, which isn't in this cluster"),
        (Marks::All(Reason::Refused), "in the Application, which can't be read here"),
        (Marks::All(Reason::Undiscovered), "in the Application, which couldn't be looked for here"),
        (beside.clone(), "in the Application, which isn't among those read here"),
    ] {
        let about = about(&app, &marks);
        assert_eq!(about.place(), place);
        assert_eq!(about.manifests(), format!("The manifests' revision Argo CD synced: {place}"));
        assert_eq!(about.unknown(), "What Argo CD knows and this cluster doesn't");
        assert_eq!(about.label(), "Argo CD app");
        let lead = match &marks {
            Marks::All(reason) => Some(reason.said("fake-prod")),
            _ => None,
        };
        assert_eq!(about.lead(), lead);
        // Only of a cluster that has no such kind is it known that Argo CD is in
        // another.
        let is_elsewhere = marks == Marks::All(Reason::NotServed);
        assert_eq!(about.undone().contains("another cluster"), is_elsewhere);
    }
    assert_eq!(UNKNOWN[1], "Repository and path");
    let not_served = Marks::All(Reason::NotServed);
    assert_eq!(
        about(&app, &not_served).undone(),
        "Argo CD may undo this: whether selfHeal is on is in the Application, in another cluster."
    );
    assert_eq!(
        about(&app, &beside).undone(),
        "Argo CD may undo this: whether selfHeal is on is in the Application, which isn't among \
         those read here."
    );
}

#[test]
fn an_app_that_is_only_probably_argo_cds_is_said_to_be() {
    let app = app([marked(kind("Service"), (None, "x"), &[], &[(LABEL, "shop")])]);
    let not_served = Marks::All(Reason::NotServed);
    let about = about(&app, &not_served);
    assert_eq!(about.label(), "Probably an Argo CD app");
    assert_eq!(
        about.lead().unwrap(),
        "No Argo CD tracking id is here: this app is only probably Argo CD's, grouped by \
         app.kubernetes.io/instance — a label Helm and kustomize set too."
    );
    assert_eq!(about.facts(), ["Namespaces: none read"], "nothing of its Application");
    assert_eq!(about.unknown(), "What only its Application would say");
    assert_eq!(about.place(), "in its Application, if Argo CD deploys it — none is read here");
    assert_eq!(
        about.undone(),
        "Argo CD may undo this if it deploys it: whether selfHeal is on is in its Application, \
         which isn't read here."
    );
}

#[test]
fn whose_it_is_and_where_is_said() {
    let (cart, _) = stalled();
    assert_eq!(
        about(&cart, &Marks::Nothing).facts(),
        [&*format!("Its Application: {CART}, in Argo CD's own namespace"), "Namespaces: acme-pay",]
    );
    let id = "team-a_x:rbac.authorization.k8s.io/ClusterRole:payments/acme-role";
    let marks = [(TRACKING, id), (INSTALLATION, "globex-hub-b")];
    let role = marked(kind("ClusterRole"), (None, "acme-role"), &marks, &[]);
    let of_team = app([role]);
    assert_eq!(
        about(&of_team, &Marks::Nothing).facts(),
        [
            "Installation: globex-hub-b",
            "Its Application: x, in namespace team-a",
            "Namespaces: payments",
            "Destination, from a cluster-scoped object's mark: payments",
        ]
    );
    let many = app((0..900).map(|at| tracked_in(&format!("team-{at}"), "web", "Service", "x")));
    let facts = about(&many, &Marks::Nothing).facts();
    assert!(facts[1].len() <= 4_096 && facts[1].ends_with('…'), "{}", facts[1].len());
}

#[test]
fn hints_images_and_commits_are_text() {
    let mut cart = tracked("Deployment", "acme-cart", CART);
    let images =
        ["registry.acme.example/acme/cart:main-7F3C2E1", "registry.acme.example/acme/sidecar:1.2"];
    cart.images = images.map(Into::into).into();
    cart.marks.sync_wave = Some("2".into());
    cart.marks.sync_options = Some("Prune=false".into());
    let mut service = tracked("Service", "acme-cart", CART);
    service.marks.compare_options = Some("IgnoreExtraneous".into());
    let address = "https://grafana.acme.example/d/cart?orgId=1";
    let link = Link { name: "grafana".into(), address: address.into() };
    service.marks.links = vec![link];
    let mut job = hook(tracked("Job", "acme-migrate", CART), "PreSync");
    job.marks.sync_wave = Some("-1".into());
    let mut cron = tracked("CronJob", "acme-reindex", CART);
    cron.images = vec![images[0].into()];
    let app = app([cart, service, job, cron]);
    let about = about(&app, &Marks::Nothing);
    assert_eq!(
        about.hints(),
        [
            "sync-wave 2 — Deployment acme-cart".into(),
            "sync-options Prune=false — Deployment acme-cart".into(),
            "compare-options IgnoreExtraneous — Service acme-cart".into(),
            format!("link grafana: {address} — Service acme-cart"),
            "sync-wave -1 — Job acme-migrate (a hook)".into(),
        ]
    );
    let [cart, sidecar] = images;
    assert_eq!(
        about.images(),
        [
            format!("{cart} — Deployment acme-cart, CronJob acme-reindex"),
            format!("{sidecar} — Deployment acme-cart"),
        ]
    );
    assert_eq!(about.commits(), ["commit 7f3c2e1 — the image's tag (…/cart:main-7F3C2E1)"]);
    assert_eq!(
        about.names(),
        "Deployment acme-pay/acme-cart\nCronJob acme-pay/acme-reindex\nService acme-pay/acme-cart\n\
         Job acme-pay/acme-migrate"
    );
}

#[test]
fn an_app_of_several_namespaces_says_which() {
    let api = |namespace| {
        let mut api = tracked_in(namespace, "acme-api", "Deployment", "x");
        api.marks.sync_wave = Some("1".into());
        api.images = vec!["registry.acme.example/api:4.12.0".into()];
        api
    };
    let both = app([api("team-1"), api("team-2")]);
    let about = |app: &App| {
        let about = self::about(app, &Marks::Nothing);
        (about.hints(), about.images())
    };
    let (hints, images) = about(&both);
    assert_eq!(
        hints,
        ["sync-wave 1 — Deployment team-1/acme-api", "sync-wave 1 — Deployment team-2/acme-api"]
    );
    let image = "registry.acme.example/api:4.12.0";
    assert_eq!(
        images,
        [format!("{image} — Deployment team-1/acme-api, Deployment team-2/acme-api")]
    );
    let tree = Tree::of(&both, []);
    assert_eq!(
        tree.members[1].said(both.is_spread()),
        "Deployment team-2/acme-api — Healthy: ready"
    );
    let one = app([api("team-1")]);
    assert_eq!(about(&one).0, ["sync-wave 1 — Deployment acme-api"]);
    assert_eq!(about(&one).1, [format!("{image} — Deployment acme-api")]);
}

#[test]
fn there_is_an_end_to_each_list() {
    let member = |at: usize| {
        let mut member = tracked("Deployment", &format!("web-{at:03}"), "x");
        member.marks.sync_wave = Some("1".into());
        member.images = vec![
            format!("registry.acme.example/web-{at}:main-{:012x}", 0xabc_def0 + at),
            "registry.acme.example/sidecar:1".into(),
        ];
        member
    };
    let app = app((0..400).map(member));
    let about = about(&app, &Marks::Nothing);
    assert_eq!((about.hints().len(), about.images().len(), about.commits().len()), (50, 20, 10));
    let sidecar = &about.images()[1];
    assert!(sidecar.starts_with("registry.acme.example/sidecar:1 — Deployment web-000, "));
    assert!(sidecar.len() <= 4_096 && sidecar.ends_with('…'), "{}", sidecar.len());
    // No more of a commit than tells it.
    let whole = format!("registry.acme.example/web:{}", "0123456789abcdef".repeat(2));
    let one = self::app([Member { images: vec![whole], ..tracked("Deployment", "web", "x") }]);
    let commits = self::about(&one, &Marks::Nothing).commits();
    assert!(commits[0].starts_with("commit 0123456789ab — "), "{commits:?}");
}

#[test]
fn what_argo_cd_deploys_it_may_set_back() {
    let on = |annotations: &[(&str, &str)], labels: &[(&str, &str)]| {
        marked(kind("Deployment"), (Some("acme-pay"), "web"), annotations, labels).marks
    };
    let not_served = Marks::All(Reason::NotServed);
    let said = |marked| may_undo(&marked, &not_served);
    let own = "x:apps/Deployment:acme-pay/web";
    let of_other = "x:apps/Deployment:acme-pay/other";
    let sentence =
        "Argo CD may undo this: whether selfHeal is on is in the Application, in another cluster.";
    assert_eq!(said(on(&[(TRACKING, own)], &[])).as_deref(), Some(sentence));
    assert_eq!(said(on(&[], &[(ARGO, "x")])).as_deref(), Some(sentence));
    assert_eq!(said(on(&[(TRACKING, "what is this")], &[(ARGO, "x")])).as_deref(), Some(sentence));
    assert_eq!(said(on(&[(TRACKING, of_other)], &[(ARGO, "x")])), None, "it is another's");
    assert_eq!(said(on(&[(TRACKING, "what is this")], &[])), None);
    assert_eq!(said(on(&[], &[(LABEL, "x")])), None);
    // Applications that are read say it better.
    let own = on(&[(TRACKING, own)], &[]);
    assert_eq!(may_undo(&own, &Marks::Nothing), None);
    assert_eq!(may_undo(&own, &Marks::Beside(BTreeMap::new())), None);
}

// Whatever there is.

fn what() -> impl Strategy<Value = What> {
    prop::sample::select(&[What::ReplicaSet, What::Pod, What::Job][..])
}

const KINDS: &[&str] = &["Deployment", "Rollout", "StatefulSet", "CronJob", "Job", "Service"];
const OWNERS: &[&str] = &["Deployment", "Rollout", "StatefulSet", "CronJob", "Job", "ReplicaSet"];

prop_compose! {
    fn any_child()(
        what in what(), name in 0..12u8, owner in prop::option::of((0..OWNERS.len(), 0..6u8)),
        ago in 0..4i64, is_zero in any::<bool>(), is_elsewhere in prop::bool::weighted(0.2),
    ) -> Child {
        let owner = owner.map(|(kind, name)| (OWNERS[kind].into(), format!("o{name}")));
        let child = Child { owner, ..set(&format!("o{name}"), ("", ""), ago) };
        let child = if is_zero { at_nothing(child) } else { child };
        let namespace = if is_elsewhere { "acme-web" } else { "acme-pay" };
        Child { what, namespace: namespace.into(), ..child }
    }
}

fn any_member() -> impl Strategy<Value = Member> {
    (0..KINDS.len(), 0..6u8, 0..4u8).prop_map(|(kind, name, how)| {
        let name = format!("o{name}");
        let member = tracked(KINDS[kind], &name, "x");
        match how {
            0 => hook(member, "Sync"),
            1 => ignored(member),
            2 => copied(&name, KINDS[kind], "o0", "x"),
            _ => member,
        }
    })
}

proptest! {
    #[test]
    fn everything_has_one_place(
        members in prop::collection::vec(any_member(), 1..24),
        children in prop::collection::vec(any_child(), 0..60),
    ) {
        let apps = all(members);
        let Some(app) = apps.get(&key("x")) else { return Ok(()) };
        let tree = Tree::of(app, &children);
        let walk = tree.walk();
        let ids: HashSet<&Id> = walk.iter().map(|(_, node)| &node.id).collect();
        prop_assert_eq!(ids.len(), walk.len(), "one twice");
        // Every object of the app's is there: a copy may be so as what a member made,
        // and what a member made may be only counted.
        for member in &app.members {
            prop_assert!(tree.members.iter().any(|node| node.id.object == member.key));
        }
        prop_assert_eq!(tree.hooks.len(), app.hooks.len());
        let copies = walk.iter().filter(|(_, node)| node.id.role == Role::Copy).count();
        prop_assert!(copies <= app.copies.len());
        // What is shown under one is what it made, and of its namespace.
        fn owners(node: &Node, children: &[Child]) -> bool {
            node.below.iter().filter(|below| below.id.role == Role::Owned).all(|below| {
                let is_it = |child: &&Child| {
                    let kind = Kind::of(child.what.kind().group(), child.what.kind().name());
                    let key = MemberKey {
                        kind, namespace: Some(child.namespace.clone()), name: child.name.clone(),
                    };
                    key == below.id.object
                };
                let first = children.iter().find(is_it).unwrap();
                let object = &node.id.object;
                let of = (object.kind.name().to_owned(), object.name.clone());
                first.owner == Some(of) && object.namespace == below.id.object.namespace
                    && owners(below, children)
            })
        }
        prop_assert!(tree.members.iter().all(|node| owners(node, &children)));
        for by in [-3, -1, 1, 3] {
            for (at, (_, node)) in walk.iter().enumerate() {
                let to = at.saturating_add_signed(by).min(walk.len() - 1);
                prop_assert_eq!(tree.step(Some(&node.id), by), Some(&walk[to].1.id));
            }
        }
    }
}
