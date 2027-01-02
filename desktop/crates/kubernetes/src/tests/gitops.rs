//! The GitOps section, and an object of Argo CD's or Flux's beside a list: how it stands,
//! and why.

use overterm_kube_detail::object::Link;
use overterm_kube_fake::Reply;
use overterm_kube_fake::api::{Group, resource, version};
use overterm_kube_fake::lists::refusal;
use overterm_kube_fake::table::{definitions, table};
use overterm_kube_gitops::groups::By;
use overterm_kube_gitops::object::{Key, Role};
use overterm_kube_gitops::section::Of;
use serde_json::{Value, json};

use super::metrics::stamp;
use super::*;
use crate::gitops::GitOps;
use crate::page::Shows;

pub const FLEET: &str =
    "/apis/source.toolkit.fluxcd.io/v1/namespaces/flux-system/gitrepositories/fleet";
pub const SHOP: &str =
    "/apis/kustomize.toolkit.fluxcd.io/v1/namespaces/flux-system/kustomizations/shop";

fn ready(reason: &str, message: &str) -> Value {
    json!([{ "type": "Ready", "status": "False", "reason": reason, "message": message,
        "lastTransitionTime": stamp(clusters::wall() / 1_000 - 600) }])
}

/// A kind's list, both ways it is asked for: as rows with these cells, and as objects.
pub fn lists(fake: &Fake, path: &str, names: &'static [&'static str], all: Vec<(Value, Value)>) {
    // For the watch that comes after.
    fake.list(path, |_| {});
    fake.makes(&format!("{path}?limit="), move |path| {
        if !path.contains("includeObject") {
            let items: Vec<_> = all.iter().map(|it| &it.0).collect();
            return Reply::json(200, json!({ "metadata": {}, "items": items }).to_string());
        }
        let cells: Vec<_> = all.iter().map(|it| it.1.clone()).collect();
        let mut rows = table(definitions(names), &cells);
        // After all that the server has of its own there.
        rows["metadata"]["resourceVersion"] = json!("9");
        for (at, (object, _)) in all.iter().enumerate() {
            rows["rows"][at]["object"] =
                json!({ "kind": "PartialObjectMetadata", "metadata": object["metadata"] });
        }
        Reply::json(200, rows.to_string())
    });
}

pub const KUSTOMIZATIONS: &str = "/apis/kustomize.toolkit.fluxcd.io/v1/kustomizations";
pub const REPOSITORIES: &str = "/apis/source.toolkit.fluxcd.io/v1/gitrepositories";

/// What [`deploys`] has, one that is well, and one that is none of the namespace's.
pub fn flux(fake: &Fake) {
    deploys(fake);
    let (fleet, shop) = both();
    let of = |name: &str, entry: &str| {
        let mut it = shop.clone();
        it["metadata"]["name"] = json!(name);
        it["spec"]["sourceRef"] = json!({ "kind": "OCIRepository", "name": name });
        it["status"]["inventory"]["entries"][0]["id"] = json!(entry);
        it["status"]["conditions"][0]["status"] = json!("True");
        it["status"]["conditions"][0]["reason"] = json!("ReconciliationSucceeded");
        it["status"]["conditions"][0]["message"] = json!("Applied revision: main@sha1:5d0c1e2");
        it
    };
    let all = vec![
        (shop.clone(), json!(["shop", "False", "Source artifact not found"])),
        (of("tools", "shop_desk_apps_Deployment"), json!(["tools", "True", "Applied"])),
        (of("other", "payments_till_apps_Deployment"), json!(["other", "True", "Applied"])),
    ];
    lists(fake, KUSTOMIZATIONS, &["Name", "Ready", "Status"], all);
    let all = vec![(fleet, json!(["fleet", "False", "failed to checkout"]))];
    lists(fake, REPOSITORIES, &["Name", "Ready", "Status"], all);
}

impl Stage {
    pub fn deploying(cx: &mut TestAppContext, serves: impl Fn(&Fake)) -> Self {
        let mut stage = Self::with(options(), cx);
        serves(&stage.fake);
        stage.toggle();
        stage.until("its pods are there", |it| !it.names().is_empty());
        stage.types("g");
        stage.until("it is read", |it| {
            it.gitops(|it| !it.made.is_reading && it.made.marks.is_some()) == Some(true)
        });
        stage
    }

    pub fn gitops<R>(&mut self, read: impl FnOnce(&GitOps) -> R) -> Option<R> {
        self.update(|it, _, cx| Some(read(it.gitops()?.read(cx))))
    }

    pub fn lines(&mut self) -> Vec<String> {
        self.gitops(GitOps::lines).unwrap_or_default()
    }
}

#[gpui::test]
fn what_deploys_here_is_one_section(cx: &mut TestAppContext) {
    let mut stage = Stage::deploying(cx, flux);
    // What isn't well first; what deploys elsewhere isn't here.
    let all = ["Git fleet: Failed", "Ks shop: Blocked"];
    stage.until("its rows", |it| it.lines().len() == 3);
    let lines = stage.lines();
    assert_eq!(lines[..2], all, "{lines:?}");
    assert_eq!(lines[2], "Ks tools: Ready");
    let words = stage.gitops(|it| it.made.words.header.clone()).unwrap();
    assert!(words.starts_with("Flux 2 kinds · summarised"), "{words}");

    // Each list once as rows and once as objects, and nobody asked for one alone.
    assert_eq!(stage.asked(&format!("{KUSTOMIZATIONS}?limit=")), 2);
    assert_eq!((stage.asked(SHOP), stage.asked(FLEET)), (0, 0));

    // A chip shows one state alone, a filter what it says.
    stage.press("gitops blocked");
    assert_eq!(stage.lines(), all[1..]);
    stage.press("gitops blocked");
    stage.types("/");
    stage.types("is:ready");
    assert_eq!(stage.lines(), ["Ks tools: Ready"]);
    stage.keys("escape");
    assert_eq!(stage.lines(), lines);
    stage.keys("escape");
    stage.types(":");
    stage.types("argo");
    stage.keys("enter");
    assert!(stage.lines().is_empty());
    stage.press("gitops tool");

    // By the keys to one of them, and its line for a terminal.
    stage.keys("down down");
    let key = Key::new(Role::Kustomization, Some("flux-system"), "shop");
    assert_eq!(stage.gitops(GitOps::chosen), Some(Some(Of::Object(key))));
    stage.types("k");
    let line = stage.gitops(GitOps::as_commands).flatten();
    assert_eq!(line.unwrap(), "flux get kustomization shop -n flux-system --context fake-dev");
    stage.keys("enter");
    let name =
        |it: &mut Stage| it.update(|it, _, _| it.opened_detail().map(|it| it.place.name.clone()));
    assert_eq!(name(&mut stage).as_deref(), Some("shop"));
    stage.keys("escape");
    assert_eq!((name(&mut stage), stage.lines()), (None, lines));
    assert!(stage.fake.requests().iter().all(|it| it.method == "GET"));
}

#[gpui::test]
fn it_is_grouped_and_folded(cx: &mut TestAppContext) {
    let mut stage = Stage::deploying(cx, flux);
    stage.until("its rows", |it| it.lines().len() == 3);
    stage.types("GG");
    let lines = stage.lines();
    assert!(lines[0].starts_with("# ") && lines.len() > 3, "{lines:?}");
    // The first is what heads them, and Return folds it.
    stage.keys("down enter");
    let folded = stage.lines();
    assert!(folded.len() < lines.len() && folded[0] == lines[0], "{folded:?}");
    stage.keys("right");
    assert_eq!(stage.lines(), lines);
    let of = stage.gitops(|it| it.grouped_by()).unwrap();
    assert_eq!(of, Some(By::Source));
}

#[gpui::test]
fn it_asks_only_while_it_shows(cx: &mut TestAppContext) {
    let mut stage = Stage::deploying(cx, flux);
    stage.until("its rows", |it| it.lines().len() == 3);
    let lines = stage.lines();
    stage.types("2");
    stage.until("only the list is watched", |it| it.fake.watches() == 2);
    let asked = |it: &Stage| it.asked("toolkit.fluxcd.io") - it.asked("customresource");
    let before = asked(&stage);
    stage.cx.executor().advance_clock(Duration::from_secs(120));
    stage.cx.run_until_parked();
    assert_eq!(asked(&stage), before, "nobody looks");
    // Who comes back soon finds it as it was.
    stage.types("g");
    assert_eq!(stage.lines(), lines);
    stage.toggle();
    stage.cx.executor().advance_clock(Duration::from_secs(400));
    stage.cx.run_until_parked();
    assert_eq!(stage.gitops(|it| it.made.section.rows.len()), Some(0), "nobody came back");
    stage.toggle();
    stage.until("it is read anew", |it| it.lines() == lines);
}

#[gpui::test]
fn what_is_refused_across_the_cluster_is_read_at_home(cx: &mut TestAppContext) {
    let mut stage = Stage::deploying(cx, |fake| {
        flux(fake);
        let forbidden = refusal(403, "Forbidden");
        fake.says(&format!("{KUSTOMIZATIONS}?"), Some(Reply::json(403, forbidden)));
        let home = "/apis/kustomize.toolkit.fluxcd.io/v1/namespaces/flux-system/kustomizations";
        let all = vec![(both().1, json!(["shop", "False", "Source artifact not found"]))];
        lists(fake, home, &["Name", "Ready", "Status"], all);
    });
    stage.until("its rows", |it| it.lines().iter().any(|it| it.starts_with("Ks shop")));
    let notes = stage.gitops(|it| it.made.words.notes.join("\n")).unwrap();
    assert!(notes.contains("Kustomization") && notes.contains("flux-system"), "{notes}");
}

#[gpui::test]
fn an_empty_place_says_where_they_are(cx: &mut TestAppContext) {
    let mut stage = Stage::deploying(cx, flux);
    stage.update(|it, _, cx| it.show_namespaces(Scope::of(["tools"]), cx));
    stage.until("nothing is there", |it| it.lines().is_empty());
    stage.until("it is offered", |it| it.cx.debug_bounds("gitops elsewhere").is_some());
    stage.press("gitops elsewhere");
    stage.until("their own", |it| it.lines().len() == 4);
    let scope = stage.update(|it, _, _| it.looks.as_ref().unwrap().scope.clone());
    assert_eq!(scope, Scope::of(["flux-system", "tools"]), "it is added, not put in its place");
}

const DEPLOYMENTS_HERE: &str = "/apis/apps/v1/namespaces/shop/deployments";

/// Argo CD runs in another cluster: here are only its marks, on one that is stuck behind
/// cells that are all ready and on one that nobody marked.
pub fn marked(fake: &Fake) {
    let deployment = |name: &str, marks: Value| {
        json!({ "apiVersion": "apps/v1", "kind": "Deployment",
            "metadata": { "name": name, "namespace": "shop", "generation": 4, "uid": name,
                "resourceVersion": "9", "annotations": marks,
                "creationTimestamp": stamp(clusters::wall() / 1_000 - 9_000) },
            "spec": { "replicas": 2, "selector": { "matchLabels": { "app": name } }, "template": { "spec": { "containers": [
                { "name": "app", "image": "git.acme.example/cart:1.4" }] } } },
            "status": { "observedGeneration": 4, "replicas": 3, "updatedReplicas": 1,
                "availableReplicas": 2, "conditions": [{ "type": "Progressing",
                    "status": "False", "reason": "ProgressDeadlineExceeded",
                    "message": "ReplicaSet \"cart-9\" has timed out progressing." }] } })
    };
    let mark = json!({ "argocd.argoproj.io/tracking-id": "acme-shop:apps/Deployment:shop/cart" });
    let cart = deployment("cart", mark);
    fake.says(&format!("{DEPLOYMENTS_HERE}/cart"), Some(Reply::json(200, cart.to_string())));
    let all = vec![
        // Not well by its row alone, for whoever can't read it itself.
        (cart, json!(["cart", "1/2", 1, 1])),
        (deployment("plain", json!({})), json!(["plain", "2/2", 2, 2])),
    ];
    lists(fake, DEPLOYMENTS_HERE, &["Name", "Ready", "Up-to-date", "Available"], all);

    // What is under it, for whoever opens it.
    let mut api = shop();
    api.group("apps").versions[0].resources.push(resource("replicasets", "ReplicaSet", &["rs"]));
    fake.serves(api);
    let under = |path: &str, names: &'static [&'static str], cells: Value, made_by: Value| {
        let mut row = table(definitions(names), std::slice::from_ref(&cells));
        let owner = json!([{ "kind": made_by[0], "name": made_by[1], "controller": true }]);
        row["rows"][0]["object"] = json!({ "kind": "PartialObjectMetadata",
            "metadata": { "name": cells[0], "namespace": "shop", "ownerReferences": owner } });
        fake.makes(path, move |_| Reply::json(200, row.to_string()));
    };
    fake.says("/apis/apps/v1/namespaces/shop/replicasets", None);
    let counts: &[&str] = &["Name", "Desired", "Current", "Ready"];
    let set = "/apis/apps/v1/namespaces/shop/replicasets?";
    under(set, counts, json!(["cart-9", 2, 2, 1]), json!(["Deployment", "cart"]));
    let states: &[&str] = &["Name", "Ready", "Status", "Restarts"];
    let pod = json!(["cart-9-x1", "0/1", "CrashLoopBackOff", "7"]);
    let selected = "/api/v1/namespaces/shop/pods?limit=200&labelSelector=";
    under(selected, states, pod, json!(["ReplicaSet", "cart-9"]));
}

#[gpui::test]
fn argo_cds_apps_are_read_from_its_marks(cx: &mut TestAppContext) {
    let mut stage = Stage::deploying(cx, marked);
    stage.until("the object itself", |it| it.lines() == ["Marks acme-shop: Failed"]);
    let lead = stage.gitops(|it| it.made.words.lead.clone()).flatten().unwrap();
    assert!(lead.contains("another cluster") && lead.contains("read from the marks"), "{lead}");
    assert_eq!(stage.asked(&format!("{DEPLOYMENTS_HERE}/cart")), 1);
    assert_eq!(stage.asked(&format!("{DEPLOYMENTS_HERE}/plain")), 0, "nobody marked it");
    assert_eq!(stage.asked("/secrets") + stage.asked("/configmaps"), 0);
    stage.keys("down");
    stage.types("k");
    assert_eq!(stage.says(), "Copied.");
    stage.types("l");
    assert!(stage.says().contains("no object of its own"));
}

#[gpui::test]
fn an_app_of_marks_shows_its_objects(cx: &mut TestAppContext) {
    let mut stage = Stage::deploying(cx, marked);
    stage.until("the object itself", |it| it.lines() == ["Marks acme-shop: Failed"]);
    stage.keys("down enter");
    stage.until("what is under it", |it| {
        it.gitops(GitOps::app_lines).is_some_and(|it| it.len() == 3)
    });
    let lines = stage.gitops(GitOps::app_lines).unwrap();
    assert!(lines[0].starts_with("Deployment cart — Degraded: rollout stalled"), "{lines:?}");
    assert!(lines[1].starts_with("  ReplicaSet cart-9 — "), "{lines:?}");
    assert!(lines[2].starts_with("    Pod cart-9-x1 — Degraded"), "{lines:?}");
    assert!(stage.cx.debug_bounds("app").is_some());

    // The keys go into its tree, to an object, and back the same way.
    let name =
        |it: &mut Stage| it.update(|it, _, _| it.opened_detail().map(|it| it.place.name.clone()));
    let is_open = |it: &mut Stage| it.gitops(GitOps::has_app) == Some(true);
    stage.keys("tab down enter");
    assert_eq!(name(&mut stage).as_deref(), Some("cart-9"));
    stage.keys("escape");
    assert_eq!((name(&mut stage), is_open(&mut stage)), (None, true));
    stage.press("node Deployment cart");
    assert_eq!(name(&mut stage).as_deref(), Some("cart"));
    stage.types("[");
    assert_eq!((name(&mut stage), is_open(&mut stage)), (None, true));

    // An agent is told of the app, by what was read for its page.
    stage.press("ask why");
    let told = stage.told();
    assert!(told.question.contains("acme-shop") && told.is_made, "{told:?}");
    assert!(format!("{told:?}").contains("cart-9-x1"), "{told:?}");

    // It is read once, and again when somebody wants it.
    let sets = |it: &Stage| it.asked("replicasets?");
    let before = sets(&stage);
    stage.cx.executor().advance_clock(Duration::from_secs(600));
    stage.cx.run_until_parked();
    assert_eq!(sets(&stage), before, "nothing of it is followed");
    stage.update(|it, _, cx| {
        let gitops = it.gitops().unwrap().clone();
        gitops.update(cx, |it, cx| it.read_app_again(cx));
    });
    stage.until("it is read again", |it| it.asked("replicasets?") == before + 1);
    stage.keys("escape");
    assert!(!is_open(&mut stage));
    assert_eq!(stage.asked("/secrets") + stage.asked("/configmaps"), 0);
    assert!(stage.fake.requests().iter().all(|it| it.method == "GET"));
}

#[gpui::test]
fn flux_alone_is_refused_where_it_isnt(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    stage.types(":");
    stage.types("flux");
    stage.keys("enter");
    assert_eq!(stage.says(), "Flux isn't served by fake-dev.");
    assert!(stage.update(|it, _, _| it.shows == Shows::List));
}

/// That repository, and the Kustomization.
pub fn both() -> (Value, Value) {
    let fleet = json!({ "apiVersion": "source.toolkit.fluxcd.io/v1", "kind": "GitRepository",
        "metadata": { "name": "fleet", "namespace": "flux-system" },
        "spec": { "url": "https://ali:ghp_fake@git.acme.example/acme/fleet.git",
            "ref": { "branch": "main" } },
        "status": { "conditions": ready("GitOperationFailed", "failed to checkout: timed out") } });
    let applied = "main@sha1:5d0c1e2f3a4b5c6d7e8f9a0b1c2d3e4f5a6b7c8d";
    let inventory = json!({ "entries": [{ "id": "shop_cart_apps_Deployment", "v": "v1" }] });
    let shop = json!({ "apiVersion": "kustomize.toolkit.fluxcd.io/v1", "kind": "Kustomization",
        "metadata": { "name": "shop", "namespace": "flux-system", "resourceVersion": "3" },
        "spec": { "path": "./shop", "prune": true, "interval": "10m0s",
            "sourceRef": { "kind": "GitRepository", "name": "fleet" } },
        "status": { "lastAppliedRevision": applied, "inventory": inventory,
            "conditions": ready("ArtifactFailed", "Source artifact not found, retrying in 30s") } });
    (fleet, shop)
}

/// A Kustomization that waits for its repository, which can't be fetched.
pub fn deploys(fake: &Fake) -> Link {
    let mut api = shop();
    let mut add = |name, resources| {
        api.groups.push(Group { name, versions: vec![version("v1", resources)] });
    };
    add("kustomize.toolkit.fluxcd.io", vec![resource("kustomizations", "Kustomization", &[])]);
    add("source.toolkit.fluxcd.io", vec![resource("gitrepositories", "GitRepository", &[])]);
    fake.serves(api);
    let (fleet, shop) = both();
    fake.says(FLEET, Some(Reply::json(200, fleet.to_string())));
    fake.says(SHOP, Some(Reply::json(200, shop.to_string())));
    Link::new("kustomize.toolkit.fluxcd.io/v1", "Kustomization", Some("flux-system"), "shop")
}

#[gpui::test]
fn it_leads_to_what_it_waits_for(cx: &mut TestAppContext) {
    let mut stage = Stage::with(options(), cx);
    let shop = deploys(&stage.fake);
    stage.toggle();
    stage.until("its pods are there", |it| !it.names().is_empty());
    assert_eq!(stage.asked("flux-system"), 0);
    stage.update(|it, _, cx| it.follow_link(&shop, cx));
    let cause = |it: &mut Stage| {
        it.update(|it, _, _| {
            let header = it.opened_detail()?.kept.read(|it| it.deploys(clusters::wall()))?;
            Some((header.sentence, header.cause?.link?))
        })
    };
    stage.until("its source is read", |it| cause(it).is_some());
    let (sentence, source) = cause(&mut stage).unwrap();
    assert!(sentence.starts_with("Blocked: ") || sentence.starts_with("Failed: "), "{sentence}");
    stage.until("it is drawn", |it| it.cx.debug_bounds("deploys").is_some());
    assert_eq!(stage.asked(FLEET), 1);
    stage.update(|it, _, cx| it.follow_link(&source, cx));
    let name =
        |it: &mut Stage| it.update(|it, _, _| it.opened_detail().map(|it| it.place.name.clone()));
    stage.until("the source", |it| name(it).as_deref() == Some("fleet"));
}
