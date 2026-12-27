//! The section's rows put together, and some of them picked by what is typed. The
//! objects are made up, the answers the Mac app's own.

mod common;

use std::collections::{BTreeSet, HashSet};

use common::apps::{all, tracked, tracked_in};
use common::page::{ARGO, FLUX, Page, names, rows, typed};
use common::{TOKEN, application};
use overterm_kube_gitops::app::Member;
use overterm_kube_gitops::beside::{Marks, Reason};
use overterm_kube_gitops::filter::{Filter, View, WORDS};
use overterm_kube_gitops::groups::{By, Group, Heading, grouped};
use overterm_kube_gitops::ladder::State;
use overterm_kube_gitops::marked::Installation;
use overterm_kube_gitops::object::{Object, Role, Tool};
use overterm_kube_gitops::owner::{Mark, Owner};
use overterm_kube_gitops::section::{Row, Section};
use overterm_kube_rows::scope::Scope;
use proptest::prelude::*;
use serde_json::json;

fn by(section: &Section, by: By) -> Vec<Group<'_>> {
    grouped(&section.rows.iter().collect::<Vec<_>>(), by, section)
}

fn titles(groups: &[Group]) -> Vec<String> {
    groups.iter().map(|group| group.heading.to_string()).collect()
}

#[track_caller]
fn group<'a, 'b>(groups: &'b [Group<'a>], title: &str) -> &'b Group<'a> {
    let is_it = |group: &&Group| group.heading.to_string() == title;
    groups.iter().find(is_it).unwrap_or_else(|| panic!("{title} in {:?}", titles(groups)))
}

fn of(group: &Group) -> Vec<String> {
    names(group.rows.iter().copied())
}

/// Every row is in one group, and no other.
#[track_caller]
fn is_whole(groups: &[Group], section: &Section) {
    let count: usize = groups.iter().map(|group| group.rows.len()).sum();
    assert_eq!(count, section.rows.len());
}

#[test]
fn one_key_goes_through_them() {
    let all = |several| {
        std::iter::successors(By::after(None, several), move |by| By::after(Some(*by), several))
            .collect::<Vec<_>>()
    };
    assert_eq!(all(false), [By::Tool, By::Source, By::Owner, By::Destination]);
    assert_eq!(all(true), By::offered(true));
    assert_eq!(By::offered(true).last(), Some(&By::Installation));
    assert_eq!(By::after(Some(By::Installation), false), None, "it isn't offered any more");
}

#[test]
fn by_tool() {
    let section = Page::whole().section();
    let groups = by(&section, By::Tool);
    assert_eq!(titles(&groups), ["Argo CD", "Flux"]);
    assert!(groups[0].rows.iter().all(|row| row.of.tool() == Tool::ArgoCd));
    assert!(groups[0].rows.iter().map(|row| row.state).is_sorted(), "as they were");
    is_whole(&groups, &section);
    assert!(grouped(&[], By::Tool, &section).is_empty());
}

#[test]
fn a_source_heads_what_is_deployed_from_it() {
    let section = Page::whole().section();
    let groups = by(&section, By::Source);
    let fleet = group(&groups, "GitRepository flux-system/acme-fleet");
    assert_eq!(fleet.head.map(|head| head.of.name()), Some("acme-fleet"));
    let names = of(fleet);
    assert_eq!(names[0], "GitRepository acme-fleet", "it is the first");
    for name in ["Kustomization acme-apps", "Kustomization acme-cron"] {
        assert!(names.contains(&name.into()), "{names:?}");
    }
    assert!(!names.contains(&"Kustomization acme-api".into()), "from another");

    let broken = group(&groups, "GitRepository flux-system/acme-broken");
    assert_eq!(broken.head.unwrap().state, State::Failed);
    assert_eq!(of(broken), ["GitRepository acme-broken", "Kustomization acme-api"]);
    assert_eq!(
        (broken.to_string(), broken.worst()),
        ("1 object · 1 blocked".into(), State::Failed)
    );

    let charts = of(group(&groups, "HelmRepository flux-system/acme-charts"));
    for name in ["HelmRelease acme-payments", "HelmChart flux-system-acme-payments"] {
        assert!(charts.contains(&name.into()), "{charts:?}");
    }
    let redis = of(group(&groups, "OCIRepository flux-system/globex-charts"));
    assert!(redis.contains(&"HelmRelease globex-redis".into()), "{redis:?}");
    let alone = group(&groups, "OCIRepository flux-system/acme-manifests");
    assert_eq!((of(alone).len(), alone.to_string()), (1, "0 objects".into()));

    let argo = group(&groups, "git.acme.example/acme/fleet");
    assert!(argo.rows.iter().any(|row| row.state == State::Ready));
    assert!(!argo.to_string().contains("ready"), "only what needs a person: {argo}");
    assert!(argo.head.is_none() && of(argo).contains(&"Application acme-web".into()));
    let last = groups.last().unwrap();
    assert_eq!(last.heading.to_string(), "No source");
    assert!(of(last).iter().all(|name| name.starts_with("ApplicationSet")), "{:?}", of(last));
    let worst: Vec<_> =
        groups.iter().filter(|of| !of.heading.is_rest()).map(Group::worst).collect();
    assert!(worst.is_sorted(), "{worst:?}");
    is_whole(&groups, &section);
    assert!(titles(&groups).iter().all(|title| !title.contains(TOKEN) && !title.contains("user:")));
}

/// A source that others only take their values from isn't what is deployed.
#[test]
fn an_application_of_several_sources_is_from_the_first_that_it_deploys() {
    let of = |sources| {
        let spec = json!({ "sources": sources });
        let section = Page::of(vec![common::read(&application("web", spec, json!({})))]).section();
        titles(&by(&section, By::Source)).remove(0)
    };
    let values = json!({ "repoURL": "https://git.acme.example/acme/values", "ref": "values" });
    let chart = json!({ "repoURL": "https://charts.acme.example", "chart": "web" });
    assert_eq!(of(json!([values, chart])), "https://charts.acme.example");
    assert_eq!(of(json!([values])), "git.acme.example/acme/values", "there is no other");
}

/// It heads what is deployed from it though nobody knows yet whether it is in the
/// scope itself.
#[test]
fn a_source_that_cannot_be_placed_heads_its_group() {
    let mut page = Page::whole();
    page.scope = Scope::of(["shop"]);
    page.objects.retain(|object| object.key.role != Role::GitRepository);
    let git: &[(&str, &[&str])] = &[("flux-system/acme-fleet", &["https://git.acme.example/x"])];
    page.lists = vec![(Role::GitRepository, rows(Role::GitRepository, &["URL"], git))];
    let section = page.section();
    assert_eq!(names(&section.unplaced), ["GitRepository acme-fleet"]);
    let groups = by(&section, By::Source);
    let fleet = group(&groups, "GitRepository flux-system/acme-fleet");
    assert!(fleet.head.is_some() && !of(fleet).contains(&"GitRepository acme-fleet".into()));
}

/// A chart that Flux made of a repository is no source of its own.
#[test]
fn a_chart_stands_for_its_repository() {
    let mut objects = common::all();
    let chart = objects.iter().find(|object| object.key.role == Role::HelmChart).unwrap();
    let chart = chart.key.clone();
    let release = common::flux(
        Role::HelmRelease,
        "by-chart",
        json!({ "chartRef": { "kind": "HelmChart", "name": chart.name } }),
        json!({}),
    );
    objects.push(common::read(&release));
    let section = Page::of(objects.clone()).section();
    let of_charts = |section: &Section| {
        of(group(&by(section, By::Source), "HelmRepository flux-system/acme-charts"))
    };
    assert!(of_charts(&section).contains(&"HelmRelease by-chart".into()));
    assert!(typed(&section, "repo:charts.acme.example").contains(&"HelmRelease by-chart".into()));
    objects.retain(|object| object.key.role != Role::HelmChart);
    let section = Page::of(objects).section();
    let groups = by(&section, By::Source);
    let title = format!("HelmChart flux-system/{}", chart.name);
    assert_eq!(of(group(&groups, &title)), ["HelmRelease by-chart"], "it isn't read");
}

#[test]
fn what_heads_a_group_counts_though_it_is_hidden() {
    let section = Page::whole().section();
    let rows: Vec<&Row> = section
        .rows
        .iter()
        .filter(|row| row.of.name() == "acme-api" && row.of.kind() == "Ks")
        .collect();
    let groups = grouped(&rows, By::Source, &section);
    let [group] = &*groups else { panic!("{:?}", titles(&groups)) };
    assert_eq!((of(group).len(), group.worst()), (1, State::Failed));
    assert_eq!(group.to_string(), "1 object · 1 blocked");
}

#[test]
fn by_who_deploys_it() {
    let section = Page::whole().section();
    let groups = by(&section, By::Owner);
    let envs = of(group(&groups, "ApplicationSet argocd/acme-envs"));
    assert_eq!(envs[0], "ApplicationSet acme-envs");
    let expected =
        ["ApplicationSet acme-envs", "Application acme-envs-dev", "Application acme-envs-prod"];
    let sorted = |names: &[String]| names.iter().cloned().collect::<BTreeSet<_>>();
    assert_eq!(sorted(&envs), sorted(&expected.map(Into::into)));
    let infra = of(group(&groups, "Kustomization flux-system/acme-infra"));
    assert_eq!(infra[0], "Kustomization acme-infra", "what they wait for first of all");
    assert!(infra.contains(&"Kustomization acme-web".into()));
    let last = groups.last().unwrap();
    assert_eq!(last.heading.to_string(), "No owner");
    assert!(of(last).contains(&"Kustomization acme-cron".into()));
    is_whole(&groups, &section);
}

fn owned(objects: &mut [Object], name: &str, by: (&str, Option<&str>, Mark)) {
    let is_it =
        |object: &&mut Object| object.key.role == Role::Application && object.key.name == name;
    let (owner, namespace, mark) = by;
    objects.iter_mut().find(is_it).unwrap().parent = Some(Owner {
        role: Role::Application,
        namespace: namespace.map(Into::into),
        name: owner.into(),
        mark,
    });
}

#[test]
fn apps_of_apps_are_followed_to_the_first() {
    let mut objects = common::all();
    owned(&mut objects, "acme-web", ("acme-shop-prod", Some("argocd"), Mark::TrackingId));
    owned(&mut objects, "acme-admin", ("acme-web", None, Mark::ArgoInstance));
    owned(&mut objects, "acme-old-fail", ("nobody", None, Mark::AppInstance));
    let section = Page::of(objects.clone()).section();
    let groups = by(&section, By::Owner);
    let root = of(group(&groups, "Application argocd/acme-shop-prod"));
    assert_eq!(root[0], "Application acme-shop-prod");
    for name in ["Application acme-web", "Application acme-admin"] {
        assert!(root.contains(&name.into()), "{root:?}");
    }
    let last = of(groups.last().unwrap());
    assert!(last.contains(&"Application acme-old-fail".into()), "a chart's label names nobody");

    // One that deploys itself, as the first of them often does, heads its own.
    owned(&mut objects, "acme-shop-prod", ("acme-shop-prod", Some("argocd"), Mark::TrackingId));
    let itself = Page::of(objects.clone()).section();
    assert_eq!(of(group(&by(&itself, By::Owner), "Application argocd/acme-shop-prod")), root);

    // One that wasn't read is named by a mark that is sure.
    owned(&mut objects, "acme-new", ("elsewhere", Some("argocd"), Mark::TrackingId));
    let section = Page::of(objects).section();
    let groups = by(&section, By::Owner);
    let elsewhere = group(&groups, "Application argocd/elsewhere");
    assert!(elsewhere.head.is_none());
    assert_eq!(of(elsewhere), ["Application acme-new"]);
}

/// Where the mark names no namespace the owner is beside it, else where Argo CD is.
#[test]
fn an_owner_without_a_namespace_is_looked_for_in_argo_cds() {
    let app = |namespace, name| {
        let body = json!({ "spec": {}, "status": {} });
        common::read(&common::object("argoproj.io/v1alpha1", "Application", namespace, name, body))
    };
    let mut objects = vec![app("team-a", "web"), app("argocd", "root")];
    owned(&mut objects, "web", ("root", None, Mark::ArgoInstance));
    let section = Page::of(objects.clone()).section();
    let all = ["Application root", "Application web"];
    assert_eq!(of(group(&by(&section, By::Owner), "Application argocd/root")), all);
    objects.push(app("team-a", "root"));
    let section = Page::of(objects).section();
    assert_eq!(of(group(&by(&section, By::Owner), "Application team-a/root")), all);
}

#[test]
fn a_circle_ends_where_it_would_begin_again() {
    let waits = |(name, on): (&str, &str)| {
        let spec = json!({ "dependsOn": [{ "name": on }] });
        common::read(&common::flux(Role::Kustomization, name, spec, json!({})))
    };
    let circle = [("a", "b"), ("b", "c"), ("c", "d"), ("d", "a")];
    let section = Page::of(circle.map(waits).to_vec()).section();
    let groups = by(&section, By::Owner);
    for (name, on) in circle {
        // What `on` waits for last of all is what `name` would come back to.
        let title = format!("Kustomization flux-system/{name}");
        assert_eq!(of(group(&groups, &title)), [format!("Kustomization {on}")]);
    }
}

/// The first of them may be one that an ApplicationSet made.
#[test]
fn an_application_set_is_above_the_apps_of_its_apps() {
    let mut objects = common::all();
    owned(&mut objects, "acme-web", ("acme-envs-dev", Some("argocd"), Mark::TrackingId));
    let section = Page::of(objects).section();
    let envs = of(group(&by(&section, By::Owner), "ApplicationSet argocd/acme-envs"));
    assert!(envs.contains(&"Application acme-web".into()), "{envs:?}");
}

#[test]
fn a_chain_is_followed_five_links() {
    let of_link = |at: usize| {
        let on = json!([{ "name": format!("ks-{}", at + 1) }]);
        let spec = if at < 9 { json!({ "dependsOn": on }) } else { json!({}) };
        common::read(&common::flux(Role::Kustomization, &format!("ks-{at}"), spec, json!({})))
    };
    let section = Page::of((0..10).map(of_link).collect()).section();
    let groups = by(&section, By::Owner);
    assert_eq!(group(&groups, "Kustomization flux-system/ks-5").rows[0].of.name(), "ks-0");
    is_whole(&groups, &section);
}

#[test]
fn by_where_it_deploys_to() {
    let section = Page::whole().section();
    let groups = by(&section, By::Destination);
    let shop = of(group(&groups, "shop"));
    for name in
        ["Application acme-shop-prod", "Kustomization acme-apps", "HelmRelease acme-payments"]
    {
        assert!(shop.contains(&name.into()), "{shop:?}");
    }
    let remote = group(&groups, "⇢ https://fake-prod.example:6443 — another cluster");
    assert!(of(remote).contains(&"Application acme-remote".into()));
    let sources = group(&groups, "Sources — deploy nothing themselves");
    assert!(sources.rows.iter().all(|row| row.of.object().unwrap().role.is_source()));
    assert_eq!(of(group(&groups, "envs-dev")), ["Application acme-envs-dev"]);
    is_whole(&groups, &section);

    let in_all = ["d", "a", "c", "b"].map(|ns| tracked_in(ns, "web", "Deployment", "prod-web"));
    let section = Page::marked(all(in_all), Marks::All(Reason::None)).section();
    assert_eq!(titles(&by(&section, By::Destination)), ["a, b, c +1"]);
}

#[test]
fn what_was_not_read_is_together_until_it_is() {
    let mut page = Page::whole();
    let app: &[(&str, &[&str])] = &[("argocd/acme-later", &["OutOfSync", "Healthy"])];
    let git: &[(&str, &[&str])] =
        &[("flux-system/acme-soon", &["https://git.acme.example/acme/soon"])];
    page.objects
        .retain(|object| !matches!(object.key.role, Role::Application | Role::GitRepository));
    page.lists = vec![
        (Role::Application, rows(Role::Application, ARGO, app)),
        (Role::GitRepository, rows(Role::GitRepository, &["URL"], git)),
    ];
    let section = page.section();
    for how in [By::Source, By::Owner, By::Destination] {
        let groups = by(&section, how);
        let last = groups.last().unwrap();
        assert_eq!(last.heading, Heading::Unread, "{how:?}");
        assert!(of(last).contains(&"Application acme-later".into()), "{how:?}");
        is_whole(&groups, &section);
    }
    // Of a source its kind says as much as it would itself.
    let of = |how, title: &str| of(group(&by(&section, how), title));
    let name = "GitRepository acme-soon".to_owned();
    assert_eq!(of(By::Source, "GitRepository flux-system/acme-soon"), [&*name]);
    assert!(of(By::Destination, "Sources — deploy nothing themselves").contains(&name));
    assert_eq!(typed(&section, "repo:git.acme.example/acme/soon"), [name]);
}

fn hub(mut member: Member) -> Member {
    member.marks.installation = Installation::Named("hub-b".into());
    member
}

fn with_marks() -> Page {
    let image = |name: &str| vec![format!("registry.acme.example/acme/{name}:4.12.0")];
    let of = |name: &str| Member {
        images: image(name),
        ..tracked("Deployment", name, &format!("prod-{name}"))
    };
    let apps = all([of("pay"), of("cart"), of("web"), hub(of("ads"))]);
    let git = json!({
        "repoURL": "https://git.acme.example/acme/fleet.git", "path": "apps/shop",
        "targetRevision": "main",
    });
    let synced = json!({ "sync": { "status": "Synced" }, "health": { "status": "Healthy" } });
    let shop = common::read(&application("acme-shop", json!({ "source": git }), synced));
    let mut page = Page::of(vec![shop]);
    (page.apps, page.marks) = (apps, Marks::All(Reason::NotServed));
    page
}

#[test]
fn apps_that_only_marks_tell_of_are_apart() {
    let section = with_marks().section();
    let titled = |how| titles(&by(&section, how));
    assert_eq!(titled(By::Tool), ["Argo CD", "Argo CD (from marks)"]);
    assert!(titled(By::Source).contains(&"registry.acme.example/acme/pay".into()));
    assert!(titled(By::Destination).contains(&"acme-pay".into()));
    assert_eq!(titled(By::Owner), ["No owner"]);
    assert_eq!(
        titled(By::Installation),
        ["No installation id", "Installation hub-b", "Argo CD's and Flux's own objects"]
    );
    let groups = by(&section, By::Installation);
    assert_eq!((groups[0].rows.len(), groups[2].heading.is_rest()), (3, true));

    let mut page = with_marks();
    page.objects.push(common::read(&common::flux(
        Role::Kustomization,
        "fleet",
        json!({}),
        json!({}),
    )));
    let all = page.section();
    assert_eq!(titles(&by(&all, By::Tool)), ["Argo CD", "Argo CD (from marks)", "Flux"]);
    let view = |tool| View { tool: Some(tool), ..View::default() };
    assert_eq!(names(view(Tool::Flux).of(&all)), ["Kustomization fleet"]);
    assert_eq!(view(Tool::ArgoCd).of(&all).len(), all.rows.len() - 1);
}

// The filter.

#[test]
fn words_pick_rows() {
    let section = Page::whole().section();
    let rows = |text: &str| {
        let view = View { hides_ready: Some(false), filter: Filter::new(text), ..View::default() };
        view.of(&section)
    };
    let states = |text: &str| rows(text).iter().map(|row| row.state).collect::<HashSet<_>>();
    let kinds = |text: &str| rows(text).iter().map(|row| row.of.kind()).collect::<BTreeSet<_>>();
    assert_eq!(states("is:failed"), HashSet::from([State::Failed]));
    assert_eq!(states("is:failing"), states("is:failed"));
    assert_eq!(states("is:failed,blocked"), HashSet::from([State::Failed, State::Blocked]));
    assert_eq!(states("is:Failed|BLOCKED"), states("is:failed,blocked"));
    assert!(!states("-is:ready").contains(&State::Ready));
    assert_eq!(kinds("kind:ks"), BTreeSet::from(["Ks"]));
    assert_eq!(kinds("kind:hr,app"), BTreeSet::from(["App", "HR"]));
    assert_eq!(kinds("kind:source"), BTreeSet::from(["Chart", "Git", "HelmRepo", "OCI"]));
    assert_eq!(kinds("tool:argocd"), BTreeSet::from(["App", "AppSet"]));
    assert!(rows("tool:flux").iter().all(|row| row.of.tool() == Tool::Flux));
    let typed = |text: &str| typed(&section, text);
    let git = BTreeSet::from_iter(typed("kind:git"));
    assert_eq!(git, ["acme-broken", "acme-fleet"].map(|n| format!("GitRepository {n}")).into());

    assert!(typed("repo:acme/fleet").contains(&"Application acme-web".into()));
    assert!(kinds("repo:git.acme.example").contains("Ks"), "by where its source is");
    assert!(typed(&format!("repo:{TOKEN}")).is_empty());

    let cron = ["Kustomization acme-cron"];
    for text in [
        "cron",
        "CRON",
        "is:failed kind:ks cron",
        "status:failed kind:ks cron",
        "state:failed kind:kustomization cron",
        "name:cron",
        "n:flux-system/acme-cron",
        "label:app=web cron",
        "ns:shop cron",
        "IS:failed Kind:ks cron",
        "is: cron",
        "cron|nothing",
    ] {
        assert_eq!(typed(text), cron, "{text}");
    }
    assert!(typed("kind:ks tool:argo").is_empty() && typed("KIND:app cron").is_empty());
    assert!(!typed("-cron").contains(&cron[0].into()));
    assert!(typed("cron,nothing").is_empty(), "a text may have a comma");
    let sets = typed("appset");
    assert!(!sets.is_empty() && sets.iter().all(|name| name.starts_with("ApplicationSet")));
    assert!(typed("repo:deploy/fake-dev").contains(&"Kustomization acme-apps".into()), "its path");
    assert_eq!(typed("").len(), section.rows.len());
}

#[test]
fn a_dash_and_a_colon_may_be_what_is_looked_for() {
    let named = |name| tracked("Deployment", name, name);
    let page = Page::marked(all(["web", "web-api"].map(named)), Marks::All(Reason::None));
    let section = page.section();
    assert_eq!(typed(&section, "-"), ["web-api"]);
    assert_eq!(typed(&section, "-web-api"), ["web"]);
    assert_eq!(typed(&with_marks().section(), ":4.12.0").len(), 4, "a tag");
    assert!(typed(&section, ":4.12.0").is_empty());
}

#[test]
fn a_value_nobody_knows_is_said() {
    let refusal = |text: &str| Filter::new(text).refusal();
    let states = "is: failed, blocked, stuck, drift, progressing, paused, ready, unknown, marks";
    assert_eq!(refusal("is:nope kind:ks"), Some(format!("Not read: is:nope — {states}")));
    assert_eq!(refusal("status:Nope"), Some(format!("Not read: is:Nope — {states}")));
    assert_eq!(
        refusal("tool:jenkins").as_deref(),
        Some("Not read: tool:jenkins — tool: argo, flux")
    );
    assert_eq!(
        refusal("-kind:pod is:failed,nope").as_deref(),
        Some(
            "Not read: -kind:pod is:failed,nope — kind: app, appset, ks, hr, source, git, oci, \
             helmrepo, chart, bucket, marks"
        )
    );
    assert_eq!(refusal("image:,").as_deref(), Some("Not read: image:, — image: some text"));
    for text in
        ["label:app=web ns:shop cron", "is:marks kind:marked image:x", "http://x", "is:", ""]
    {
        assert_eq!(refusal(text), None, "{text}");
    }
    let section = Page::whole().section();
    assert_eq!(typed(&section, "is:nope kind:ks"), typed(&section, "kind:ks"), "it holds of all");
    assert!(Filter::new("is:nope").is_empty());
}

/// Whatever a word may be is understood.
#[test]
fn the_help_says_what_there_is() {
    for word in WORDS {
        let name = word.names[0];
        for value in ["is", "kind", "tool"]
            .contains(&name)
            .then(|| word.takes.split(", "))
            .into_iter()
            .flatten()
        {
            let filter = Filter::new(&format!("{name}:{value}"));
            assert_eq!((filter.refusal(), filter.is_empty()), (None, false), "{name}:{value}");
        }
    }
    let names: Vec<_> = WORDS.iter().flat_map(|word| word.names).collect();
    assert_eq!(names.iter().collect::<HashSet<_>>().len(), names.len());
}

#[test]
fn a_state_that_is_asked_for_is_not_hidden() {
    let section = Page::whole().section();
    let shown = |text: &str| {
        let view = View { hides_ready: Some(true), filter: Filter::new(text), ..View::default() };
        view.of(&section).iter().any(|row| row.state == State::Ready)
    };
    assert!(shown("is:ready") && !shown("") && !shown("acme"));
    assert!(!shown("-is:failed"), "that is no asking for it");
    assert!(!shown("is:marks") && !shown("kind:ks"), "nor is this a state");
}

#[test]
fn an_app_that_only_marks_tell_of_has_no_repository() {
    let section = with_marks().section();
    let typed = |text: &str| typed(&section, text);
    let marked = typed("is:marks");
    assert_eq!((marked.len(), &typed("kind:marks"), &typed("kind:marked")), (4, &marked, &marked));
    let shop = ["Application acme-shop"];
    assert_eq!(typed("-is:marks"), shop);
    assert_eq!(typed("kind:app"), shop);
    assert_eq!(typed("tool:argo").len(), 5);
    assert_eq!(typed("repo:acme"), shop);
    assert!(typed("repo:pay").is_empty(), "nor by its image");
    assert_eq!(typed("image:ACME/cart"), ["prod-cart"]);
    assert!(typed("image:nope").is_empty());
}

proptest! {
    /// Whatever is typed, and whatever is put together, each row is there once.
    #[test]
    fn any_words(text in "\\PC{0,60}|((-?(is|kind|tool|repo|image|n):[a-z,|]{0,8}|[a-z]{1,4}) ?){0,6}") {
        let section = with_marks().section();
        let view = View { filter: Filter::new(&text), ..View::default() };
        let shown = view.of(&section);
        for how in By::offered(true) {
            let groups = grouped(&shown, *how, &section);
            let count: usize = groups.iter().map(|group| group.rows.len()).sum();
            prop_assert_eq!(count, shown.len());
        }
        let _ = view.filter.refusal();
    }
}

#[test]
fn a_row_of_flux_is_not_ready_by_its_cells_in_no_group_of_its_own() {
    let mut page = Page::of(vec![]);
    let cells: &[(&str, &[&str])] = &[("flux-system/a", &["False", "boom"])];
    page.lists = vec![(Role::Kustomization, rows(Role::Kustomization, FLUX, cells))];
    let section = page.section();
    let groups = by(&section, By::Owner);
    assert_eq!(
        (groups[0].to_string(), groups[0].worst()),
        ("1 object · 1 failing".into(), State::Failed)
    );
}
