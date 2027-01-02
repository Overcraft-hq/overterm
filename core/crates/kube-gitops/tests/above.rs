//! What is said over the section and in its place. The answers are the Mac app's
//! own.

mod common;

use common::apps::{LABEL, all as apps_of, found, kind, marked, tracked};
use common::lists::{all, each, plain, refused, table, whole};
use common::page::{ARGO, Page, rows};
use common::{NOW, application};
use overterm_kube_gitops::above::{Above, When, no_revision, no_verbs};
use overterm_kube_gitops::app::Member;
use overterm_kube_gitops::apps::Apps;
use overterm_kube_gitops::beside::{Beside, Marks, Reason};
use overterm_kube_gitops::health::{Health, Kind};
use overterm_kube_gitops::hover;
use overterm_kube_gitops::lists::looked_in;
use overterm_kube_gitops::marked::Installation;
use overterm_kube_gitops::object::Role;
use overterm_kube_gitops::reading::Reading;
use overterm_kube_rows::discovery::Discovery;
use overterm_kube_rows::scope::Scope;
use serde_json::{Value, json};

const REASONS: [Reason; 4] =
    [Reason::NotServed, Reason::None, Reason::Undiscovered, Reason::Refused];
const FLUX: [Role; 6] = [
    Role::Kustomization,
    Role::HelmRelease,
    Role::GitRepository,
    Role::OciRepository,
    Role::HelmRepository,
    Role::HelmChart,
];
const BOTH: [Role; 2] = [Role::Application, Role::ApplicationSet];

fn reading(of: &Discovery, answer: impl Fn(&str) -> (u16, Value)) -> Reading {
    let looked = looked_in(of);
    Reading::of(&Scope::all(), &looked, each(&all(&looked, &Scope::all(), answer)))
}

/// All of it was read.
fn read() -> Reading {
    reading(&plain(), |_| table(0))
}

fn no_deployments() -> Reading {
    reading(&plain(), |path| if path.contains("/deployments") { refused() } else { table(0) })
}

/// One was refused, and the others are still to come.
fn some_refused_at_first() -> Reading {
    let looked = looked_in(&plain());
    let mut lists = all(&looked, &Scope::all(), |_| refused());
    lists.retain(|(kind, _)| *kind == Kind::Deployment);
    Reading::of(&Scope::all(), &looked, each(&lists))
}

/// The first lists are still to come.
fn at_first() -> Reading {
    Reading::of(&Scope::all(), &looked_in(&plain()), each(&[]))
}

fn of_one(app: &str) -> Member {
    let finding = found(Health::Healthy, "2/2 available");
    Member { finding, ..tracked("Deployment", app, app) }
}

fn four() -> Apps {
    apps_of(["acme-pay", "acme-cart", "acme-api", "acme-web"].map(of_one))
}

/// Of a chart or an operator, whose label says no more than that.
fn probably(name: &str) -> Member {
    marked(kind("Deployment"), (Some("ingress"), name), &[], &[(LABEL, name)])
}

struct World {
    page: Page,
    reading: Reading,
    served: Vec<Role>,
    objects: When,
    marks_read: Option<i64>,
}

impl World {
    fn of(apps: Apps, marks: Marks, reading: Reading) -> Self {
        let page = Page::marked(apps, marks);
        Self { page, reading, served: vec![], objects: When::Never, marks_read: None }
    }

    fn told<T>(&self, tell: impl Fn(Above) -> T) -> T {
        let section = self.page.section();
        tell(Above {
            context: "fake-prod",
            served: &self.served,
            objects: self.objects,
            apps: &self.page.apps,
            marks: &self.page.marks,
            reading: &self.reading,
            marks_read: self.marks_read,
            section: &section,
            now: NOW,
        })
    }

    fn header(&self) -> String {
        self.told(|above| above.header())
    }

    fn lead(&self) -> Option<String> {
        self.told(|above| above.lead())
    }
}

const ANOTHER: &str = "Argo CD runs in another cluster — not in your kubeconfig.";

#[test]
fn only_where_that_is_seen_argo_cd_is_said_to_be_elsewhere() {
    let lead = |reason| World::of(four(), Marks::All(reason), read()).lead().unwrap();
    let left = "These 4 apps are read from the marks Argo CD leaves on their objects.";
    let there = "These 4 apps are read from the marks on their objects.";
    assert_eq!(lead(Reason::NotServed), format!("{ANOTHER} {left}"));
    let of_none = "Argo CD's Applications for these aren't in this cluster.";
    assert_eq!(lead(Reason::None), format!("{of_none} {left}"));
    let unknown =
        "Couldn't tell whether Argo CD runs in fake-prod: argoproj.io didn't answer discovery.";
    assert_eq!(lead(Reason::Undiscovered), format!("{unknown} {there}"));
    let forbidden = "Argo CD's Applications can't be read in fake-prod (forbidden).";
    assert_eq!(lead(Reason::Refused), format!("{forbidden} {there}"));

    let one = World::of(apps_of([of_one("acme-web")]), Marks::All(Reason::NotServed), read());
    let said = "This app is read from the marks Argo CD leaves on its objects.";
    assert_eq!(one.lead().unwrap(), format!("{ANOTHER} {said}"));
}

#[test]
fn what_no_mark_says_is_said_to_be_unknown() {
    let limits = |marks| World::of(four(), marks, read()).told(|above| above.limits());
    let of = |place: &str| {
        Some(format!(
            "No sync status, repository or revision: {place}. Health is Argo CD's built-in rules \
             applied to what is here."
        ))
    };
    let elsewhere = of("those are in the Application, in Argo CD's cluster");
    assert_eq!(limits(Marks::All(Reason::NotServed)), elsewhere);
    assert_eq!(limits(Marks::All(Reason::None)), elsewhere);
    let refused = "those are in the Application, which can't be read here";
    assert_eq!(limits(Marks::All(Reason::Refused)), of(refused));
    let unknown = "those are in the Application, which couldn't be looked for here";
    assert_eq!(limits(Marks::All(Reason::Undiscovered)), of(unknown));
    assert_eq!(limits(Marks::Nothing), None);
    let key = common::apps::key("acme-web");
    assert_eq!(limits(Marks::Beside([(key.clone(), Beside::Missing)].into())), elsewhere);
    assert_eq!(limits(Marks::Beside([(key, Beside::Unread)].into())), None, "none is shown");
    let none = World::of(Apps::default(), Marks::All(Reason::NotServed), read());
    assert_eq!(none.told(|above| (above.lead(), above.limits())), (None, None));
}

#[test]
fn what_else_leaves_such_marks_is_said_at_length() {
    let mut world =
        World::of(four(), Marks::All(Reason::NotServed), reading(&whole(), |_| table(0)));
    let hover = world.told(|above| above.limits_hover());
    for said in [
        "“Argo CD runs in another cluster” is read from what is here: its marks, and no \
         Application kind.",
        "An app deleted in Argo CD without deleting its resources leaves the same marks. So does \
         an Argo CD uninstalled from this cluster, or objects restored from another cluster.",
        "Custom health checks configured in Argo CD aren't known here.",
        "Argo Rollouts are read for their apps' health only: a Rollout's phase is its app's, the \
         Deployment it runs said scaled by its Rollout. Promote and abort are Argo Rollouts' — \
         not here.",
    ] {
        assert!(hover.lines().any(|line| line == said), "{said}: {hover}");
    }
    let kinds = "Read here: Deployments, StatefulSets, DaemonSets, Rollouts, ";
    assert!(hover.contains(kinds) && hover.contains("ConfigMaps and Secrets are never listed"));
    assert!(!hover.contains("wouldn't write") && !hover.contains("Helm's instance"), "{hover}");
    assert!(hover.len() <= hover::MOST);

    let foreign = "acme-api:apps/Deployment:shop/acme-other";
    let copy = |name| {
        let marks = [(common::apps::TRACKING, foreign)];
        marked(kind("Deployment"), (Some("shop"), name), &marks, &[])
    };
    let garbled = marked(
        kind("Deployment"),
        (Some("shop"), "acme-garbled"),
        &[(common::apps::TRACKING, "no id at all")],
        &[],
    );
    let of = four().iter().flat_map(|app| app.members.clone()).collect::<Vec<_>>();
    let release = [("meta.helm.sh/release-name", "acme-redis")];
    let redis = (Some("shop"), "acme-redis");
    let helms = marked(kind("Deployment"), redis, &release, &[(LABEL, "acme-redis")]);
    let more = [copy("a"), copy("b"), garbled, helms];
    world.page.apps = apps_of(of.into_iter().chain(more));
    world.page.marks = Marks::All(Reason::None);
    world.reading = read();
    let hover = world.told(|above| above.limits_hover());
    for said in [
        "2 objects carry another object's mark (copied by a controller or an operator): not \
         members",
        "1 mark Argo CD wouldn't write: counted, never shown",
        "1 workload with Helm's instance label alone: not Argo CD's apps",
    ] {
        assert!(hover.lines().any(|line| line == said), "{said}: {hover}");
    }
    for never in ["another cluster”", "Rollouts are read"] {
        assert!(!hover.contains(never), "{hover}");
    }
}

/// An app that only a chart's label tells of is Argo CD's perhaps, and every word
/// of it says so.
#[test]
fn what_is_only_probable_says_nothing_of_where_argo_cd_is() {
    let definite = [
        "another cluster.",
        "Argo CD's cluster",
        "kubeconfig",
        "isn't in this cluster",
        "own namespace",
        "Argo CD runs",
    ];
    for reason in REASONS {
        let mut world = World::of(apps_of([probably("nginx")]), Marks::All(reason), read());
        world.marks_read = Some(NOW);
        assert_eq!(
            world.lead().unwrap(),
            "No Argo CD tracking id is here: this app is only probably Argo CD's, grouped by \
             app.kubernetes.io/instance — a label Helm and kustomize set too."
        );
        let header = "Argo CD, probably: by app.kubernetes.io/instance · 1 app · read just now";
        assert_eq!(world.header(), header);
        let limits = world.told(|above| above.limits()).unwrap();
        assert!(limits.contains("if Argo CD deploys these"), "{limits}");
        let hover = world.told(|above| above.limits_hover());
        assert!(hover.contains("may be none of Argo CD's"), "{hover}");
        let verbs = no_verbs(&world.page.marks, "fake-prod", true);
        assert!(verbs.contains("only probably Argo CD's"), "{verbs}");
        let revision = no_revision(&world.page.marks, true);
        for said in [&world.lead().unwrap(), &limits, &verbs, revision] {
            assert!(definite.iter().all(|word| !said.contains(word)), "{reason:?}: {said}");
        }
        assert!(["Argo CD runs", "kubeconfig"].iter().all(|word| !hover.contains(word)));

        world.page.apps = apps_of([probably("nginx"), probably("redis")]);
        world.reading = no_deployments();
        assert_eq!(
            world.lead().unwrap(),
            "No Argo CD tracking id in what could be read: at least 2 apps are only probably Argo \
             CD's, grouped by app.kubernetes.io/instance — a label Helm and kustomize set too. \
             Not read: Deployments refused across the cluster."
        );
        world.reading = at_first();
        assert_eq!(world.lead(), world.told(|above| above.nothing()), "no more yet");
    }
}

#[test]
fn there_is_no_count_while_it_is_read() {
    let mut world = World::of(four(), Marks::All(Reason::NotServed), at_first());
    let still = "Reading the marks on Deployments, StatefulSets and DaemonSets…";
    assert_eq!(world.lead().unwrap(), format!("{ANOTHER} {still}"));
    assert_eq!(world.header(), "Argo CD: from marks · reading marks…");
    assert_eq!(world.told(|above| above.nothing()).as_deref(), Some(still));

    world.reading = no_deployments();
    world.marks_read = Some(NOW - 40_000);
    let part = "At least 4 apps, from what could be read: Deployments refused across the cluster.";
    assert_eq!(world.lead().unwrap(), format!("{ANOTHER} {part}"));
    let header = "Argo CD: from marks · at least 4 apps · read just now";
    assert_eq!(world.header(), header);
    world.reading = read();
    world.marks_read = Some(NOW - 180_000);
    assert_eq!(world.header(), "Argo CD: from marks · 4 apps · read 3m ago");
}

#[test]
fn that_nothing_is_marked_is_said_in_the_words_of_its_reason() {
    let nothing = |reason, reading| {
        let world = World::of(Apps::default(), Marks::All(reason), reading);
        world.told(|above| above.nothing()).unwrap()
    };
    let none = "No Deployment, StatefulSet or DaemonSet in all namespaces carries Argo CD's marks.";
    for (reason, first) in [
        (Reason::NotServed, "No Argo CD Application is served by fake-prod."),
        (Reason::None, "No Argo CD Application deploys here."),
        (
            Reason::Undiscovered,
            "Couldn't tell whether Argo CD runs in fake-prod: argoproj.io didn't answer discovery.",
        ),
        (Reason::Refused, "Argo CD's Applications can't be read in fake-prod (forbidden)."),
    ] {
        assert_eq!(nothing(reason, read()), format!("{first} {none}"));
        assert_eq!(
            nothing(reason, no_deployments()),
            "No Argo CD marks found in what could be read: Deployments refused across the cluster"
        );
    }
    let nobody = World::of(Apps::default(), Marks::Nothing, read());
    assert_eq!(nobody.told(|above| above.nothing()), None);
}

#[test]
fn the_header_says_what_there_is_and_when_it_was_read() {
    let mut world = World::of(Apps::default(), Marks::All(Reason::None), at_first());
    world.served = BOTH.to_vec();
    world.objects = When::At(NOW - 10_000);
    world.marks_read = Some(NOW - 10_000);
    assert_eq!(world.header(), "Argo CD: from marks · reading marks…");
    world.reading = read();
    assert_eq!(world.header(), "Argo CD 2 kinds · summarised just now", "the kinds it has again");
    world.reading = no_deployments();
    let nothing = "Argo CD: from marks · none found in what could be read · read just now";
    assert_eq!(world.header(), nothing);

    let mut world = World::of(Apps::default(), Marks::All(Reason::NotServed), read());
    world.marks_read = Some(NOW - 30_000);
    world.objects = When::At(NOW - 180_000);
    assert_eq!(world.header(), "", "of a cluster with neither the sentence below says it");
    world.served = FLUX.to_vec();
    let flux = "Flux 6 kinds · summarised 3m ago";
    assert_eq!(world.header(), flux);
    world.reading = no_deployments();
    assert_eq!(world.header(), format!("{nothing} · {flux}"));
    world.reading = read();
    world.page.apps = four();
    let apps = "Argo CD: from marks · 4 apps · read just now";
    assert_eq!(world.header(), format!("{apps} · {flux}"));
    world.objects = When::Now;
    assert_eq!(world.header(), format!("{apps} · Flux 6 kinds · summarising…"));

    // Both have kinds of their own, and one marked app has no Application.
    world.page.marks = Marks::Beside([(common::apps::key("acme-web"), Beside::Missing)].into());
    world.served = [&BOTH[..1], &FLUX[..]].concat();
    world.objects = When::Never;
    world.marks_read = Some(NOW - 120_000);
    let kinds = "Argo CD 1 kind · Flux 6 kinds";
    assert_eq!(world.header(), format!("{kinds} · marked apps read 2m ago"));
    world.reading = at_first();
    assert_eq!(world.header(), format!("{kinds} · reading marked apps…"));
    world.page.marks = Marks::Nothing;
    assert_eq!(world.header(), kinds);
}

/// What wasn't read is said once: under the lead or in place of the rows, else in
/// a note.
#[test]
fn what_was_not_read_is_noted_once() {
    let notes = |world: &World| world.told(|above| above.notes());
    let unread = ["Deployments refused across the cluster"];
    let mut world = World::of(four(), Marks::All(Reason::None), some_refused_at_first());
    assert_eq!(notes(&world), unread, "the lead says only that it is read");
    world = World::of(Apps::default(), Marks::All(Reason::None), no_deployments());
    assert_eq!(notes(&world), [""; 0], "it is said where the rows would be");
    let shop = application("acme-shop", json!({}), json!({}));
    world.page.objects = vec![common::read(&shop)];
    assert_eq!(notes(&world), unread);
    world.page.apps = four();
    assert_eq!(notes(&world), [""; 0], "the lead says it");
    world.page.marks = Marks::Beside([(common::apps::key("acme-web"), Beside::Unread)].into());
    let unsure = "1 marked app whose Application's namespace couldn't be read: not listed";
    assert_eq!(notes(&world), [unsure, unread[0]]);
    assert_eq!(world.told(|above| above.beside()), None);
    world.page.marks = Marks::Nothing;
    assert_eq!(notes(&world), [""; 0]);

    // What an app can be told of without is only ever noted.
    let services = |path: &str| if path.contains("/services") { refused() } else { table(0) };
    world.page.marks = Marks::All(Reason::NotServed);
    world.reading = reading(&whole(), services);
    assert_eq!(notes(&world), ["Services refused across the cluster"]);
}

#[test]
fn whose_marks_there_are_is_noted_where_they_are_of_several() {
    let hub = |name: &str, id: &str| {
        let mut member = of_one(name);
        member.marks.installation = Installation::Named(id.into());
        member
    };
    let of = four().iter().flat_map(|app| app.members.clone()).collect::<Vec<_>>();
    let hubs = [hub("ads", "hub-b"), hub("ops", "hub-a"), hub("bi", "hub-b")];
    let several = apps_of(of.into_iter().chain(hubs));
    let mut world = World::of(several, Marks::All(Reason::NotServed), read());
    let notes = |world: &World| world.told(|above| above.notes());
    let said = "3 Argo CD installations mark objects here: unnamed (4 apps), hub-b (2 apps), hub-a \
                (1 app)";
    assert_eq!(notes(&world), [said]);
    world.page.apps = apps_of([hub("ads", "hub-b"), hub("ops", "hub-b")]);
    assert_eq!(notes(&world), [""; 0]);
}

#[test]
fn the_apps_beside_are_counted() {
    let key = |app: &str| common::apps::key(app);
    let beside = [(key("acme-web"), Beside::Missing), (key("acme-pay"), Beside::Missing)];
    let mut world = World::of(four(), Marks::Beside(beside.into()), read());
    let chip = |world: &World| world.told(|above| above.beside());
    assert_eq!(chip(&world).as_deref(), Some("2 marked apps with no Application here"));
    assert_eq!(world.lead(), None, "Argo CD is here");
    world.page.marks = Marks::Beside([(key("acme-web"), Beside::Missing)].into());
    assert_eq!(chip(&world).as_deref(), Some("1 marked app with no Application here"));
    world.page.lists =
        vec![(Role::Application, rows(Role::Application, ARGO, &[("argocd/x", &[])]))];
    assert_eq!(chip(&world).as_deref(), Some("1 marked app with no Application here"));
}

#[test]
fn why_nothing_can_be_done_to_it_is_said() {
    let first = "Sync, Refresh, Rollback and Diff act on the Application, which ";
    let beside = Marks::Beside([].into());
    for (marks, why) in [
        (
            Marks::All(Reason::NotServed),
            "is in Argo CD's cluster — not in your kubeconfig. Use Argo CD there.",
        ),
        (Marks::All(Reason::None), "isn't in this cluster. Use the Argo CD that deploys these."),
        (Marks::All(Reason::Refused), "can't be read in fake-prod (forbidden)."),
        (
            Marks::All(Reason::Undiscovered),
            "couldn't be looked for in fake-prod: argoproj.io didn't answer discovery.",
        ),
        (beside, "isn't among those read in fake-prod. Use the Argo CD that deploys it."),
    ] {
        assert_eq!(no_verbs(&marks, "fake-prod", false), format!("{first}{why}"));
        let says_where = no_revision(&marks, false).contains("another cluster");
        assert_eq!(says_where, marks == Marks::All(Reason::NotServed));
    }
}
