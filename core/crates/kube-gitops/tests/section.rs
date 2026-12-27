//! The section's rows: Argo CD's and Flux's objects and the apps that only marks
//! tell of, in one order. The objects are made up, the answers the Mac app's own.

mod common;

use std::collections::BTreeMap;

use common::apps::{
    LABEL, all, by_row, found, key, kind, marked, of_hub, tracked, tracked_in, unread, with,
};
use common::page::{ARGO, FLUX, Page, named, names, row, rows};
use common::{NOW, SECRET, TOKEN, ago, application};
use overterm_kube_gitops::app::{App, Member};
use overterm_kube_gitops::apps::Apps;
use overterm_kube_gitops::beside::{Beside, Marks, Reason};
use overterm_kube_gitops::filter::{Part, View};
use overterm_kube_gitops::health::{Finding, Health};
use overterm_kube_gitops::hover;
use overterm_kube_gitops::ladder::State;
use overterm_kube_gitops::marked::Installation;
use overterm_kube_gitops::object::{Key, Role};
use overterm_kube_gitops::section::{Chip, Row, Section, chips};
use overterm_kube_gitops::summary::judged;
use overterm_kube_rows::row::RowId;
use overterm_kube_rows::rows::{Limits, Rows};
use overterm_kube_rows::scope::Scope;
use proptest::prelude::*;
use serde_json::json;

fn has(section: &Section, name: &str) -> bool {
    section.rows.iter().any(|row| named(row) == name)
}

fn states(section: &Section) -> Vec<State> {
    section.rows.iter().map(|row| row.state).collect()
}

// Argo CD's and Flux's objects.

#[test]
fn what_is_in_the_scope_is_shown_and_problems_first() {
    let mut page = Page::whole();
    assert_eq!(page.section().rows.len(), page.objects.len());
    page.scope = Scope::of(["shop"]);
    let section = page.section();
    assert!(has(&section, "Application acme-shop-prod"), "by where it deploys to");
    assert!(has(&section, "Kustomization acme-apps"), "by what it deployed");
    assert!(!has(&section, "Application acme-remote"), "to another cluster");
    assert_eq!(row(&section, "Kustomization acme-cron").state, State::Failed);
    let api = row(&section, "Kustomization acme-api");
    assert_eq!((api.state, &*api.word), (State::Blocked, "Blocked"));
    assert!(row(&section, "Kustomization acme-web").why.contains("acme-infra"));
    assert!(states(&section).is_sorted(), "{:?}", states(&section));
    let failed = section.rows.iter().filter(|row| row.state == State::Failed);
    let since: Vec<_> = failed.map(|row| row.since.unwrap_or(i64::MAX)).collect();
    assert!(since.len() > 2 && since.is_sorted(), "the oldest first: {since:?}");
    assert!(section.unplaced.is_empty() && section.unsure == 0);
}

#[test]
fn a_row_says_where_from_where_to_and_what() {
    let section = Page::whole().section();
    let is = |name: &str, into: &str, revision: &str, source: &str| {
        let row = row(&section, name);
        let said = (&*row.into, &*row.revision, &*row.source);
        assert_eq!(said, (into, revision, source), "{name}");
    };
    is("Application acme-web", "→ shop", "5d0c1e2 → 77e1a02", "acme/fleet apps/web @main");
    is("Kustomization acme-apps", "shop", "main@a77b0d1", "acme/shop ./deploy/fake-dev @main");
    is("HelmRelease acme-payments", "→ shop", "1.4.2", "payments@1.5.0");
    is("GitRepository acme-fleet", "", "main@a77b0d1", "acme/shop @main");
    is("HelmChart flux-system-acme-payments", "", "1.5.0", "from helmrepository acme-charts");
    assert_eq!(row(&section, "Application acme-shop-prod").revision, "a77b0d1");
    assert_eq!(row(&section, "Application acme-api").source, "2 sources");
    assert_eq!(row(&section, "Application acme-remote").into, "⇢ https://fake-prod.example:6443");
    assert_eq!(row(&section, "Kustomization acme-cron").revision, "main@a77b0d1");
    assert_eq!(row(&section, "ApplicationSet acme-envs").source, "");
    assert_eq!(row(&section, "Application acme-web").of.kind(), "App");
}

/// What names a source is said of it where the source itself wasn't read.
#[test]
fn a_source_that_was_not_read_is_named() {
    let mut page = Page::whole();
    page.objects.retain(|object| !object.key.role.is_source());
    let section = page.section();
    let source = |name| &*row(&section, name).source;
    let apps = "gitrepository acme-fleet ./deploy/fake-dev";
    assert_eq!(source("Kustomization acme-apps"), apps);
    assert_eq!(source("HelmRelease globex-redis"), "ocirepository globex-charts");
    let whole = Page::whole().section();
    assert_eq!(row(&whole, "HelmRelease globex-redis").source, "oci://ghcr.io/globex/charts/redis");
}

#[test]
fn a_row_shows_no_secret_and_has_an_end() {
    let page = Page::whole();
    let judged = judged(&page.objects, NOW, &[]);
    let hovers: Vec<String> = judged.iter().map(hover::of_object).collect();
    let section = page.section();
    let all = format!("{section:?} {hovers:?}");
    for secret in [SECRET, TOKEN] {
        assert!(!all.contains(secret), "{secret}");
    }
    assert!(section.rows.iter().all(|row| row.why.chars().count() <= 300));
    assert!(hovers.iter().all(|hover| hover.len() <= hover::MOST));

    let of = |name: &str| {
        let at = judged.iter().position(|judged| judged.object.key.name == name).unwrap();
        &*hovers[at]
    };
    let cron = of("acme-cron");
    let first = &row(&section, "Kustomization acme-cron").why;
    assert!(cron.starts_with(&format!("Failed: {first}")), "{cron}");
    assert!(cron.contains("\nReady=False — "), "{cron}");
}

#[test]
fn an_error_the_state_does_not_quote_is_said_too() {
    let read = |status| vec![common::read(&application("acme-web", json!({}), status))];
    let objects = read(json!({
        "sync": { "status": "Synced" }, "health": { "status": "Healthy" },
        "conditions": [{ "type": "SharedResourceWarning", "message": "two have it" }],
    }));
    let hover = hover::of_object(&judged(&objects, NOW, &[])[0]);
    let lines: Vec<_> = hover.lines().collect();
    assert!(lines[0].starts_with("Ready: "), "{hover}");
    let said =
        ["SharedResourceWarning: two have it", "SharedResourceWarning=Unknown — two have it"];
    assert_eq!(lines[1..], said);

    let objects = read(json!({
        "conditions": [{ "type": "ComparisonError", "message": "no such chart" }],
    }));
    let hover = hover::of_object(&judged(&objects, NOW, &[])[0]);
    assert_eq!(hover.matches("no such chart").count(), 2, "once as why, once by its condition");
}

// Lists.

#[test]
fn what_its_list_no_longer_has_is_gone() {
    let mut page = Page::whole();
    page.scope = Scope::of(["shop"]);
    let list = rows(
        Role::Application,
        ARGO,
        &[
            ("argocd/acme-shop-prod", &["Synced", "Healthy", common::APPLIED]),
            ("argocd/acme-later", &["OutOfSync", "Degraded", common::TARGET]),
        ],
    );
    page.lists = vec![(Role::Application, list)];
    let section = page.section();
    assert!(!has(&section, "Application acme-web") && has(&section, "Application acme-shop-prod"));
    assert!(has(&section, "Kustomization acme-apps"), "its kind has no list");

    assert_eq!(names(&section.unplaced), ["Application acme-later"], "it may deploy there");
    assert!(section.unplaced[0].since.is_some());
    let later = &section.unplaced[0];
    assert_eq!((later.state, &*later.why), (State::Failed, "OutOfSync, Degraded …"));
    assert_eq!((&*later.revision, later.is_read), ("77e1a02", false));
    assert_eq!(later.since, Some(NOW - 600_000));

    page.scope = Scope::of(["argocd"]);
    let section = page.section();
    assert!(has(&section, "Application acme-later") && section.unplaced.is_empty(), "it is there");
    page.scope = Scope::all();
    assert!(has(&page.section(), "Application acme-later"));
}

/// Those that can't be placed are in the same order as the others.
#[test]
fn what_cannot_be_placed_has_its_problems_first_too() {
    let mut page = Page::of(vec![]);
    page.scope = Scope::of(["shop"]);
    let cells: &[(&str, &[&str])] = &[
        ("argocd/a", &["Synced", "Healthy"]),
        ("argocd/b", &["Synced", "Degraded"]),
        ("argocd/c", &["Synced", "Progressing"]),
    ];
    page.lists = vec![(Role::Application, rows(Role::Application, ARGO, cells))];
    let unplaced = page.section().unplaced;
    assert_eq!(names(&unplaced), ["b", "c", "a"].map(|name| format!("Application {name}")));
}

#[test]
fn one_that_says_no_more_is_as_old_as_it_was_made() {
    let mut set = common::object(
        "argoproj.io/v1alpha1",
        "ApplicationSet",
        "argocd",
        "envs",
        json!({ "spec": {}, "status": {} }),
    );
    set = common::with_metadata(set, json!({ "creationTimestamp": ago(900) }));
    let section = Page::of(vec![common::read(&set)]).section();
    assert_eq!(section.rows[0].since, Some(NOW - 900_000));
}

/// What a source that is gone was waited for by isn't waited for by anybody, nor
/// does it say where a Kustomization is from.
#[test]
fn what_is_gone_says_nothing_of_others() {
    let mut page = Page::whole();
    page.lists = vec![(Role::GitRepository, rows(Role::GitRepository, FLUX, &[]))];
    let source = row(&page.section(), "Kustomization acme-apps").source.clone();
    assert_eq!(source, "gitrepository acme-fleet ./deploy/fake-dev");
}

#[test]
fn a_list_that_was_cut_says_nothing_of_what_it_has_not() {
    let mut page = Page::whole();
    let list = rows(Role::Application, ARGO, &[("argocd/a", &[]), ("argocd/b", &[])]);
    let mut cut = Rows::within(list.kind().clone(), Limits { rows: 1, ..Limits::default() });
    let table = rows(Role::Application, ARGO, &[("argocd/a", &[]), ("argocd/b", &[])]);
    let table = overterm_kube_rows::table::Table {
        columns: table.columns().clone(),
        rows: table.iter().map(|listed| listed.row().clone()).collect(),
        version: None,
        next: None,
        remaining: None,
    };
    cut.list(None, table, NOW);
    assert!(cut.is_cut());
    page.lists = vec![(Role::Application, cut)];
    assert!(has(&page.section(), "Application acme-web"));
}

#[test]
fn a_row_alone_says_what_its_cells_say() {
    let of = |role, columns: &[&str], cells: &[&str]| {
        let mut page = Page::of(vec![]);
        page.lists = vec![(role, rows(role, columns, &[("team/x", cells)]))];
        let row = page.section().rows.remove(0);
        (row.state, row.why)
    };
    let app = |sync, health| of(Role::Application, ARGO, &[sync, health, ""]);
    let ks = |ready, status| of(Role::Kustomization, FLUX, &[ready, status]);
    for (is, state, why) in [
        (app("Synced", "Healthy"), State::Ready, "Synced, Healthy …"),
        (app("Synced", "Suspended"), State::Ready, "Synced, Suspended …"),
        // Whether it syncs itself no cell says, so that it drifts isn't said.
        (app("OutOfSync", "Healthy"), State::Unknown, "OutOfSync, Healthy …"),
        (app("OutOfSync", "Progressing"), State::Progressing, "OutOfSync, Progressing …"),
        (app("OutOfSync", "Missing"), State::Progressing, "OutOfSync, Missing …"),
        (app("Synced", "Degraded"), State::Failed, "Synced, Degraded …"),
        (app("", ""), State::Unknown, "no status yet …"),
        (ks("True", "Applied revision: main"), State::Ready, "Applied revision: main …"),
        (ks("True", ""), State::Ready, "Ready …"),
        (ks("False", "boom"), State::Failed, "boom …"),
        (ks("False", ""), State::Failed, "not Ready …"),
        (ks("Unknown", ""), State::Progressing, "reconciling …"),
        (ks("", ""), State::Unknown, "no status yet …"),
        (of(Role::Bucket, &["Age"], &["5m"]), State::Unknown, "no status yet …"),
    ] {
        assert_eq!(is, (state, why.to_owned()));
    }
    let failed = |message: &str| of(Role::Kustomization, FLUX, &["False", message]).1;
    let why = failed(&format!("clone 'https://bot:{TOKEN}@git.acme.example/x' failed"));
    assert!(why.contains("git.acme.example") && !why.contains(TOKEN), "{why}");
    let why = failed(&format!("bad:\nkind: Secret\ndata:\n  pw: {SECRET}"));
    assert_eq!(why, "bad: … manifest omitted …");
    let why = failed(&"long ".repeat(10_000));
    assert!(why.chars().count() <= 302);
}

#[test]
fn a_sources_row_says_where_it_is() {
    let mut page = Page::of(vec![]);
    let url = format!("https://bot:{TOKEN}@git.acme.example/acme/later.git");
    let cells: &[(&str, &[&str])] = &[("flux-system/acme-later", &[&url])];
    page.lists = vec![(Role::GitRepository, rows(Role::GitRepository, &["URL"], cells))];
    let section = page.section();
    assert_eq!(section.rows[0].source, "acme/later");
    assert!(!format!("{section:?}").contains(TOKEN));
}

#[test]
fn what_may_not_be_read_is_said_to_be_so() {
    let mut page = Page::whole();
    let cells: &[(&str, &[&str])] = &[("argocd/acme-web", &[]), ("argocd/x", &["Synced"])];
    page.lists = vec![(Role::Application, rows(Role::Application, ARGO, cells))];
    page.refused = ["acme-web", "x"]
        .map(|name| Key::new(Role::Application, Some("argocd"), name))
        .into_iter()
        .collect();
    let section = page.section();
    let web = &row(&section, "Application acme-web").why;
    assert!(web.ends_with(" · couldn't read it again"), "{web}");
    assert_eq!(row(&section, "Application x").why, "Synced · couldn't read why");
}

// Where there is nothing.

#[test]
fn where_the_objects_are_is_said() {
    let mut page = Page::whole();
    let nowhere = Scope::of(["default"]);
    page.scope = nowhere.clone();
    let section = page.section();
    assert!(section.rows.is_empty());
    let nothing = "No GitOps object lives in or deploys into default.";
    let in_flux = format!("{nothing} Flux's objects are in flux-system.");
    assert_eq!(section.nothing(&nowhere), (in_flux, Some("flux-system")), "where most are");

    page.objects.retain(|object| object.key.role.tool() == Role::Application.tool());
    let in_argocd = format!("{nothing} Argo CD's Applications are in argocd.");
    assert_eq!(page.section().nothing(&nowhere), (in_argocd, Some("argocd")));
    page.objects.clear();
    assert_eq!(page.section().nothing(&nowhere), (nothing.into(), None));
    // Both live there: it is where Argo CD is, whichever is worse.
    let of = |api, kind, body| common::read(&common::object(api, kind, "gitops", "x", body));
    let failed = json!([{ "type": "Ready", "status": "False", "reason": "BuildFailed" }]);
    let body = json!({ "spec": {}, "status": { "conditions": failed } });
    let ks = of("kustomize.toolkit.fluxcd.io/v1", "Kustomization", body);
    let app = of("argoproj.io/v1alpha1", "Application", json!({ "spec": {}, "status": {} }));
    page.objects = vec![app, ks];
    let both = format!("{nothing} Argo CD's Applications are in gitops.");
    assert_eq!(page.section().nothing(&nowhere), (both, Some("gitops")));
    // One that says no namespace lives in none to look in.
    page.objects[0].key.namespace = None;
    page.objects.pop();
    assert_eq!(page.section().nothing(&nowhere), (nothing.into(), None));
    let everywhere = "No GitOps object lives in or deploys into the cluster.";
    assert_eq!(page.section().nothing(&Scope::all()), (everywhere.into(), None));
    let two = page.section().nothing(&Scope::of(["b", "a"])).0;
    assert_eq!(two, "No GitOps object lives in or deploys into a, b.");
}

// Chips and what is hidden.

#[test]
fn each_state_is_counted() {
    let section = Page::whole().section();
    let chips = chips(&section.rows);
    assert!(chips.iter().map(|chip| chip.state).is_sorted());
    assert_eq!(chips.iter().map(|chip| chip.count).sum::<usize>(), section.rows.len());
    let said = |state, count, from_rows| Chip { state, count, from_rows }.to_string();
    assert_eq!(said(State::Failed, 2, 0), "2 failing");
    assert_eq!(said(State::Ready, 878, 31), "878 ready (31 from rows only)");
}

#[test]
fn what_is_well_is_hidden_where_there_are_many() {
    let section = Page::whole().section();
    let shown = |view: View| view.of(&section);
    let failed = shown(View { state: Some(State::Failed), ..View::default() });
    assert!(!failed.is_empty() && failed.iter().all(|row| row.state == State::Failed));
    let is_ready = |row: &&Row| row.state == State::Ready;
    let hiding = View { hides_ready: Some(true), ..View::default() };
    assert!(!shown(hiding.clone()).iter().any(is_ready));
    let ready = shown(View { state: Some(State::Ready), ..hiding.clone() });
    assert!(!ready.is_empty() && ready.iter().all(is_ready), "who picks them sees them");

    assert!(section.rows.len() <= 50 && !View::default().hides_ready(&section));
    let many = (0..51).map(|at| {
        let status = json!({ "conditions": [common::ready("True", "Ok", "Applied", 60)] });
        common::read(&common::flux(Role::Kustomization, &format!("ks-{at}"), json!({}), status))
    });
    let mut page = Page::of(many.collect());
    assert_eq!(View::default().of(&page.section()), Vec::<&Row>::new());
    page.objects.pop();
    assert_eq!(View::default().of(&page.section()).len(), 50);
}

// The apps that only marks tell of.

/// An app of one Deployment, which is so.
fn deployment(app: &str, name: &str, health: Health, why: &str) -> Member {
    let member = with(tracked("Deployment", name, app), health, why);
    Member { images: vec![format!("registry.acme.example/acme/{name}:4.12.0")], ..member }
}

fn of_installation(mut member: Member, id: &str) -> Member {
    member.marks.installation = Installation::Named(id.into());
    member
}

fn spoke() -> Vec<Member> {
    vec![
        deployment(
            "prod-pay",
            "acme-pay",
            Health::Progressing,
            "1 old replica pending termination",
        ),
        deployment("prod-cart", "acme-cart", Health::Degraded, "rollout stalled"),
        by_row(deployment("prod-api", "acme-api", Health::Healthy, "2/2 ready")),
        deployment("prod-web", "acme-web", Health::Healthy, "2/2 available"),
    ]
}

const HUB: Marks = Marks::All(Reason::NotServed);

fn only(members: impl IntoIterator<Item = Member>) -> (Row, App) {
    let page = Page::marked(all(members), HUB);
    let app = App::clone(page.apps.iter().next().unwrap());
    let mut rows = page.section().rows;
    assert_eq!(rows.len(), 1);
    (rows.remove(0), app)
}

#[test]
fn an_apps_row() {
    let app = "prod-pay";
    let (row, app) = only([
        deployment(app, "acme-pay", Health::Degraded, "rollout stalled"),
        deployment(app, "acme-pay-worker", Health::Healthy, "2/2 available"),
        with(tracked("Service", "acme-pay", app), Health::Healthy, "service"),
    ]);
    assert_eq!((row.of.kind(), row.of.name(), row.of.namespace()), ("Marks", "prod-pay", None));
    assert_eq!((row.state, &*row.word), (State::Failed, "Failed"));
    assert_eq!(row.why, "rollout stalled · Deployment acme-pay");
    assert_eq!((&*row.into, &*row.revision), ("acme-pay", ""), "its revision is its Application's");
    assert_eq!(row.source, "…/acme-pay:4.12.0 +1");
    assert_eq!(row.tags, ["2 Deploy · 1 Svc"]);
    assert_eq!(row.images.len(), 2);
    assert!(row.is_read && !row.is_from_rows && !row.is_probable && row.beside.is_none());
    let hover = hover::of_app(&app, None);
    for line in [
        "Failed: rollout stalled · Deployment acme-pay",
        "Argo CD's rule: Degraded",
        "Deployment acme-pay: rollout stalled",
        "Deployment acme-pay-worker: 2/2 available",
        "prod-pay: in Argo CD's own namespace",
    ] {
        assert!(hover.lines().any(|of| of == line), "{line}: {hover}");
    }
    let unknown = "No sync status, repository or revision here: those are in the Application (repo: \
                   matches nothing here).";
    assert!(hover.ends_with(unknown), "{hover}");

    // One in another namespace, and another image without a registry.
    let mut member = deployment("apps_prod-cart", "acme-cart", Health::Healthy, "2/2 available");
    member.images = vec!["nginx:1.27".into()];
    let (row, app) = only([member]);
    assert_eq!((row.of.namespace(), row.of.name()), (Some("apps"), "prod-cart"));
    assert_eq!(row.source, "nginx:1.27");
    assert!(!hover::of_app(&app, None).contains("own namespace"));
}

#[test]
fn where_an_apps_objects_live() {
    let (row, _) = only([
        tracked_in("team-b", "web", "Deployment", "prod-web"),
        tracked_in("team-a", "web", "Deployment", "prod-web"),
        tracked_in("team-a", "web", "Service", "prod-web"),
    ]);
    assert_eq!(row.into, "team-a +1");
}

#[test]
fn what_an_app_goes_by_is_said() {
    let argo = |name| {
        let labels = [(common::apps::ARGO, "prod-web")];
        marked(kind("Deployment"), (Some("team-a"), name), &[], &labels)
    };
    assert_eq!(only([argo("web")]).0.tags, ["1 Deploy", "label only"]);
    let (row, _) = only([argo("web"), argo("api"), tracked("Deployment", "db", "prod-web")]);
    assert_eq!(row.tags, ["3 Deploy", "2 label only"]);

    let chart = marked(kind("Deployment"), (Some("ingress"), "nginx"), &[], &[(LABEL, "nginx")]);
    let (row, app) = only([chart]);
    assert_eq!(row.tags, ["1 Deploy", "probably: app.kubernetes.io/instance"]);
    assert!(row.is_probable);
    let hover = hover::of_app(&app, None);
    assert!(hover.contains("if Argo CD deploys it, those are in its Application"), "{hover}");
    assert!(!hover.contains("Argo CD's own namespace"), "{hover}");
}

#[test]
fn whose_an_app_is_is_said_where_there_are_several() {
    let of_hub = || of_installation(deployment("ads", "ads", Health::Healthy, "ok"), "hub-b");
    let section = Page::marked(all(spoke().into_iter().chain([of_hub()])), HUB).section();
    assert_eq!(row(&section, "ads").tags, ["1 Deploy", "installation hub-b"]);
    assert_eq!(row(&section, "prod-web").tags, ["1 Deploy"], "it has none to say");
    assert_eq!(only([of_hub()]).0.tags, ["1 Deploy"], "they are all of one");
}

#[test]
fn apps_and_objects_are_in_one_order() {
    let mut page = Page::whole();
    (page.apps, page.marks) = (all(spoke()), HUB);
    let section = page.section();
    assert_eq!(section.rows.len(), page.objects.len() + 4);
    assert!(states(&section).is_sorted());
    page.marks = Marks::Nothing;
    assert_eq!(page.section().rows.len(), page.objects.len());

    // Those whose state is as old by their names.
    let mut page = Page::marked(all(spoke()), HUB);
    page.scope = Scope::of(["elsewhere"]);
    let named = names(&page.section().rows);
    assert_eq!(
        named,
        ["prod-cart", "prod-pay", "prod-api", "prod-web"],
        "read in the scope already"
    );
}

#[test]
fn those_that_only_rows_say_are_well_are_counted() {
    let mut scaled = by_row(tracked("HorizontalPodAutoscaler", "acme-feed", "prod-feed"));
    scaled.finding.as_mut().unwrap().why = "every target read".into();
    let feed = [deployment("prod-feed", "acme-feed", Health::Healthy, "2/2 available"), scaled];
    let section = Page::marked(all(spoke().into_iter().chain(feed)), HUB).section();
    let ready = chips(&section.rows).pop().unwrap();
    assert_eq!(ready.to_string(), "3 ready (1 from rows only)");
    // One that isn't well is on another chip, which says nothing of rows.
    let failing = by_row(deployment("x", "x", Health::Degraded, "stalled"));
    let section = Page::marked(all([failing]), HUB).section();
    assert_eq!(chips(&section.rows)[0].to_string(), "1 failing");
}

/// What Argo CD calls Unknown is shown where the worst that is known of it is.
#[test]
fn an_unknown_app_is_with_those_that_failed() {
    let app = "prod-search";
    let claim = tracked("PersistentVolumeClaim", "acme-search-data", app);
    let (row, _) = only([
        deployment(app, "acme-search", Health::Degraded, "rollout stalled"),
        with(claim, Health::Unknown, "volume claim Released"),
    ]);
    assert_eq!((row.state, &*row.word), (State::Failed, "Unknown"));
    assert_eq!(row.why, "rollout stalled · Deployment acme-search · and 1 more");
}

#[test]
fn a_hover_says_how_each_object_counts() {
    let app = "prod-canary";
    let rollout = Member {
        stands_for: Some("canary".into()),
        ..with(tracked("Rollout", "canary", app), Health::Healthy, "rollout healthy")
    };
    let mut stood_for = with(tracked("Deployment", "canary", app), Health::Healthy, "scaled to 0");
    stood_for.finding.as_mut().unwrap().is_scaled_to_zero = true;
    let mut job = with(tracked("Job", "migrate", app), Health::Degraded, "job failed");
    job.marks.hook = Some("PreSync".into());
    let mut ignored = with(tracked("StatefulSet", "db", app), Health::Degraded, "0/1 ready");
    ignored.marks.is_health_ignored = true;
    let by_its_row =
        by_row(with(tracked("Ingress", "web", app), Health::Healthy, "has an address"));
    let waiting = unread(tracked("CronJob", "nightly", app), "not read");
    let plain = Member { finding: None, ..tracked("PodDisruptionBudget", "web", app) };
    let (row, app) = only([rollout, stood_for, job, ignored, by_its_row, waiting, plain]);
    let hover = hover::of_app(&app, None);
    let lines: Vec<_> = hover.lines().collect();
    for line in [
        "Rollout canary: rollout healthy",
        "Deployment canary: scaled by its Rollout",
        "StatefulSet db: 0/1 ready (not counted)",
        "Ingress web: has an address (from its row)",
        "Job migrate: a hook, not counted, as in Argo CD",
    ] {
        assert!(lines.contains(&line), "{line}: {hover}");
    }
    for never in ["scaled to 0", "job failed", "PodDisruptionBudget", "nightly: not read"] {
        assert!(!hover.contains(never), "{never}: {hover}");
    }
    assert_eq!(row.state, State::Ready);
}

#[test]
fn a_hover_names_the_first_causes_and_counts_the_rest() {
    let app = "prod-web";
    let failed = (0..5).map(|at| {
        let mut member = deployment(app, &format!("web-{at}"), Health::Degraded, "rollout stalled");
        member.finding.as_mut().unwrap().detail = Some("ProgressDeadlineExceeded".into());
        member
    });
    let (row, app) = only(failed);
    assert_eq!(row.why, "rollout stalled · Deployment web-0 · and 4 more");
    let hover = hover::of_app(&app, None);
    assert!(
        hover.contains("Deployment web-2: rollout stalled — ProgressDeadlineExceeded\nand 2 more")
    );
    assert!(hover.contains("\nDeployment web-3: rollout stalled\n"), "{hover}");
    assert_eq!(hover.matches("Deployment web-2: ").count(), 1, "each once: {hover}");
}

#[test]
fn a_hover_has_an_end() {
    let members = (0..200).map(|at| {
        let name = format!("acme-big-{at:03}");
        deployment("prod-big", &name, Health::Healthy, "2/2 available, żółw")
    });
    let (row, app) = only(members);
    assert_eq!(row.why, "200 objects ready");
    let hover = hover::of_app(&app, Some(&Beside::Missing));
    assert!(hover.len() <= hover::MOST && hover.len() > hover::MOST - 8, "{}", hover.len());
    assert!(hover.ends_with('…'));
    assert_eq!(hover.lines().nth(1), Some("Its Application isn't in this cluster."));

    let images: Vec<String> = (0..11).map(|at| format!("acme/{at}")).collect();
    let said = "Images, not a repository: acme/0, acme/1, acme/2, acme/3, acme/4, acme/5, acme/6, \
                acme/7 +3";
    assert_eq!(hover::of_images(&images), said);
    assert_eq!(hover::of_images(&images[..1]), "Images, not a repository: acme/0");
    assert!(hover::of_images(&vec!["x".repeat(1_000); 8]).len() <= hover::MOST);
}

// Beside Applications.

fn beside(apps: Vec<(&str, Beside)>) -> Marks {
    Marks::Beside(apps.into_iter().map(|(app, how)| (key(app), how)).collect::<BTreeMap<_, _>>())
}

#[test]
fn an_app_without_an_application_says_how_it_stands() {
    let hub = of_installation(deployment("ads", "ads", Health::Healthy, "ok"), "globex-hub-b");
    let apps: Apps = all(spoke().into_iter().chain([hub]));
    let maybe = Beside::Maybe(RowId::new(Some("apps"), "prod-web"));
    let Marks::Beside(mut stands) = beside(vec![
        ("prod-cart", Beside::Missing),
        ("prod-web", maybe.clone()),
        ("prod-api", Beside::Unread),
        ("gone", Beside::Missing),
    ]) else {
        unreachable!()
    };
    stands.insert(of_hub("ads"), Beside::OtherInstallation);
    let mut page = Page::marked(apps, Marks::Beside(stands));
    let section = page.section();
    assert_eq!(names(&section.rows), ["prod-cart", "ads", "prod-web"], "the others have one");
    assert_eq!(section.unsure, 1);
    assert_eq!(section.beside().count(), 3);
    let last = |name| row(&section, name).tags.last().unwrap().clone();
    assert_eq!(last("prod-cart"), "not in this cluster");
    assert_eq!(last("prod-web"), "may be apps/prod-web");
    assert_eq!(last("ads"), "installation globex-hub-b");

    let hover = |app: &_, how: &Beside| {
        let hover = hover::of_app(page.apps.get(app).unwrap(), Some(how));
        hover.lines().nth(1).unwrap().to_owned()
    };
    assert_eq!(
        hover(&key("prod-cart"), &Beside::Missing),
        "Its Application isn't in this cluster."
    );
    assert_eq!(
        hover(&key("prod-web"), &maybe),
        "An Application of the same name lives in apps: it may be apps/prod-web."
    );
    assert_eq!(
        hover(&of_hub("ads"), &Beside::OtherInstallation),
        "Installation globex-hub-b: can't tell whether it is this cluster's Argo CD (an Application \
         carries no installation id)."
    );

    // Picked, they are alone, and those that are well with them.
    let view = View { part: Part::Beside, hides_ready: Some(true), ..View::default() };
    assert_eq!(names(view.of(&section)).len(), 3);
    let hidden = View { hides_ready: Some(true), ..View::default() };
    assert_eq!(names(hidden.of(&section)), ["prod-cart"]);
    page.objects = common::all();
    assert_eq!(names(view.of(&page.section())).len(), 3);
    let none = Page::whole().section();
    assert!(!view.of(&none).is_empty(), "the last of them is gone, and all is shown");
}

#[test]
fn what_cannot_be_placed_is_shown_alone() {
    let mut page = Page::whole();
    page.scope = Scope::of(["shop"]);
    let cells: &[(&str, &[&str])] = &[("argocd/x", &["Synced", "Healthy"])];
    page.lists = vec![(Role::Application, rows(Role::Application, ARGO, cells))];
    let view = View { part: Part::Unplaced, hides_ready: Some(true), ..View::default() };
    assert_eq!(names(view.of(&page.section())), ["Application x"]);
}

fn any_finding() -> impl Strategy<Value = Option<Finding>> {
    let health = prop_oneof![
        Just(Health::Healthy),
        Just(Health::Degraded),
        Just(Health::Progressing),
        Just(Health::Suspended),
        Just(Health::Unknown),
        Just(Health::Missing),
    ];
    prop_oneof![
        1 => Just(None),
        1 => Just(Some(Finding::default())),
        6 => (health, "[ -~żó…]{0,40}").prop_map(|(health, why)| found(health, &why)),
    ]
}

proptest! {
    /// Whatever a cluster says, a row is made of it, and nothing is lost or has no
    /// end.
    #[test]
    fn a_row_of_anything(
        cells in prop::collection::vec("\\PC{0,30}|True|False|Synced|Degraded|\u{202e}.{0,9}", 0..4),
        columns in prop::collection::vec("Ready|Status|URL|Revision|Sync Status|Health Status|.{0,9}", 0..5),
        role in prop::sample::select(Role::ALL.to_vec()),
        findings in prop::collection::vec(("[a-z]{1,3}", "[a-z]{1,3}", any_finding()), 0..8),
    ) {
        let members = findings.into_iter().map(|(app, name, finding)| Member {
            finding, ..tracked("Deployment", &name, &app)
        });
        let mut page = Page::marked(all(members), HUB);
        let columns: Vec<&str> = columns.iter().map(|text| &**text).collect();
        let cells: Vec<&str> = cells.iter().map(|text| &**text).take(columns.len()).collect();
        page.lists = vec![(role, rows(role, &columns, &[("team/x", &cells)]))];
        let section = page.section();
        prop_assert_eq!(section.rows.len(), page.apps.iter().count() + 1);
        for row in &section.rows {
            prop_assert!(row.why.chars().count() <= 330);
            let turns = row.why.contains('\u{202e}') || row.source.contains('\u{202e}');
            prop_assert!(!turns, "{:?}", row);
        }
        prop_assert!(section.rows.iter().map(|row| row.state).is_sorted());
        for app in page.apps.iter() {
            prop_assert!(hover::of_app(app, None).len() <= hover::MOST);
        }
    }
}

#[test]
fn a_moment_is_said_as_it_is_now() {
    let status = |finished| {
        json!({
            "sync": { "status": "Synced", "revision": common::TARGET },
            "health": { "status": "Healthy" },
            "operationState": {
                "phase": "Failed", "finishedAt": finished,
                "syncResult": { "revision": common::OLDER },
            },
        })
    };
    let objects = vec![common::read(&application("a", json!({}), status(ago(7_200))))];
    let tags = Page::of(objects).section().rows.remove(0).tags;
    assert_eq!(tags, ["manual", "last sync failed 120m ago"]);
}
