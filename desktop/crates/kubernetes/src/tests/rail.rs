//! The checkout's panel: what is bound to it, and what deploys it.

use overterm_git::program::Git;
use overterm_git::review::Source;
use overterm_kube_fake::Reply;
use overterm_kube_fake::lists::refusal;
use overterm_kube_gitops::binding::Binding;
use overterm_kube_gitops::section::Of;
use overterm_layout::Opening;
use overterm_platform::process::warden::Guard;
use serde_json::json;

use super::gitops::{
    FLEET, KUSTOMIZATIONS, REPOSITORIES, SHOP, both, deploys, flux, lists, marked,
};
use super::*;
use crate::page::Shows;
use crate::rail::KUBERNETES_RAIL;
use crate::rail::reading::ask;
use overterm_agents::attention::Mark;

const CART: &str =
    "apiVersion: apps/v1\nkind: Deployment\nmetadata:\n  name: cart\n  namespace: shop\n";
const IN_SHOP: &str = "/apis/apps/v1/namespaces/shop/deployments";
const TILL: &str = "/apis/apps/v1/namespaces/payments/deployments";

pub struct Checkout {
    pub top: PathBuf,
    pub processes: Processes,
}

impl Drop for Checkout {
    fn drop(&mut self) {
        self.processes.shutdown(Duration::from_secs(1));
    }
}

impl Checkout {
    fn git(&self, stage: &Stage, words: &[&str]) -> String {
        let platform = stage.clusters.read_with(&stage.cx, |it, _| it.platform().clone());
        let git = Git::new(&self.processes, &platform.environment()).unwrap();
        let who = ["-c", "user.name=Acme", "-c", "user.email=dev@acme.example"];
        let who = who.iter().chain(&["-c", "commit.gpgsign=false"]);
        let words: Vec<&str> = who.chain(words).copied().collect();
        git.run(&self.top, &words, &Cancel::new()).unwrap().text.trim().into()
    }

    /// A commit of all that is there.
    fn commits(&self, stage: &Stage, path: &str) -> String {
        std::fs::write(self.top.join(path), CART).unwrap();
        self.git(stage, &["add", "."]);
        self.git(stage, &["commit", "-qm", "more"]);
        self.git(stage, &["rev-parse", "HEAD"])
    }
}

impl Stage {
    /// A tab in a checkout, with its panel there. `None` where no git is installed.
    pub fn railed(files: &[(&str, &str)], cx: &mut TestAppContext) -> Option<(Self, Checkout)> {
        let processes = Processes::new(Guard::Nobody).unwrap();
        let mut stage = Self::beside(Some(processes.clone()), options(), cx);
        let platform = stage.clusters.read_with(&stage.cx, |it, _| it.platform().clone());
        let top = platform.folders().make(Folder::Home).unwrap().join("fleet");
        std::fs::create_dir_all(&top).unwrap();
        let top = overterm_platform::real_path(&top).unwrap();
        for (path, text) in files {
            let path = top.join(path);
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(path, text).unwrap();
        }
        let checkout = Checkout { top: top.clone(), processes: processes.clone() };
        let git = Git::new(&processes, &platform.environment())?;
        let remote = "https://git.acme.example/acme/fleet.git";
        for words in [&["init", "-q"][..], &["remote", "add", "origin", remote], &["add", "."]] {
            git.run(&top, words, &Cancel::new()).unwrap();
        }
        let window = stage.window;
        window
            .update(&mut stage.cx, |it, window, cx| {
                it.open_terminal(Some(top), Opening::Here, None, window, cx);
                if it.shown_panel().is_none_or(|it| it.about().id != KUBERNETES_RAIL.id) {
                    it.show_panel(KUBERNETES_RAIL.id, window, cx);
                }
            })
            .unwrap();
        stage.until("the checkout is read", |it| it.rail(|it| it.has_read()));
        Some((stage, checkout))
    }

    fn rail<R>(&mut self, read: impl FnOnce(&Rail) -> R) -> R {
        let rail = self.host.rail.borrow().clone().unwrap();
        self.cx.update(|_, cx| read(rail.read(cx)))
    }

    /// `a` on a line of the panel.
    fn asks_on(&mut self, line: &str) {
        let rail = self.host.rail.borrow().clone().unwrap();
        self.cx.update(|window, cx| rail.update(cx, |it, cx| it.stand_on(line, window, cx)));
        self.keys("a");
    }

    pub fn binds(&mut self, context: &str, namespace: &str, checkout: &Checkout) {
        let binding = Binding {
            checkout: checkout.top.to_string_lossy().into_owned(),
            context: context.into(),
            namespace: namespace.into(),
            release: None,
            selector: None,
            workloads: Vec::new(),
        };
        self.clusters.update(&mut self.cx, |it, cx| it.bind(binding, cx));
        self.cx.run_until_parked();
    }

    /// The sidebar goes, or comes back.
    fn turns_sidebar(&mut self) {
        let window = self.window;
        window.update(&mut self.cx, |it, window, cx| it.toggle_sidebar(window, cx)).unwrap();
        self.cx.run_until_parked();
    }

    fn opened_object(&mut self) -> Option<(String, String)> {
        self.update(|it, _, _| {
            it.opened_detail().map(|it| (it.place.title.clone(), it.place.name.clone()))
        })
    }

    fn bound_names(&mut self) -> Vec<String> {
        self.rail(|it| it.lines.workloads.iter().map(|it| it.name.clone()).collect())
    }

    /// The lists that aren't of one namespace.
    fn across(&self) -> Vec<String> {
        let lists = |it: &&String| it.contains("limit=") || it.contains("watch=");
        let is_across = |it: &&String| {
            !it.contains("/namespaces/") && !it.contains("customresourcedefinitions")
        };
        let asked = self.all_asked();
        asked.iter().filter(lists).filter(is_across).cloned().collect()
    }
}

/// A Deployment that Flux made, as rows, wherever it is listed.
fn cart(fake: &Fake) {
    let all = || {
        let labels = json!({ "kustomize.toolkit.fluxcd.io/name": "shop",
            "kustomize.toolkit.fluxcd.io/namespace": "flux-system" });
        let object = json!({ "metadata":
            { "name": "cart", "namespace": "shop", "uid": "cart", "labels": labels } });
        vec![(object, json!(["cart", "1/2", 2, 1]))]
    };
    for path in [IN_SHOP, DEPLOYMENTS] {
        lists(fake, path, &["Name", "Ready", "Up-to-date", "Available"], all());
    }
}

/// Flux tried `tried` of the checkout's own repository, and `applied` is what it applied.
fn applies(fake: &Fake, applied: &str, tried: &str, why: &str) {
    deploys(fake);
    let main = |commit: &str| format!("main@sha1:{commit}");
    let (mut fleet, mut shop) = both();
    shop["spec"]["path"] = json!("./k8s");
    shop["status"]["lastAppliedRevision"] = json!(main(applied));
    shop["status"]["lastAttemptedRevision"] = json!(main(tried));
    shop["status"]["conditions"][0]["message"] = json!(why);
    fleet["status"] = json!({ "artifact": { "revision": main(tried) } });
    fake.says(FLEET, Some(Reply::json(200, fleet.to_string())));
    fake.says(SHOP, Some(Reply::json(200, shop.to_string())));
    let shop = vec![(shop, json!(["shop", "False", why]))];
    lists(fake, KUSTOMIZATIONS, &["Name", "Ready", "Status"], shop);
    lists(
        fake,
        REPOSITORIES,
        &["Name", "Ready", "Status"],
        vec![(fleet, json!(["fleet", "", ""]))],
    );
}

/// What the pictures show: one in each namespace, that Flux made.
#[cfg(any(target_os = "macos", target_os = "linux"))]
pub fn deployed(fake: &Fake) {
    flux(fake);
    cart(fake);
    till(fake);
}

fn till(fake: &Fake) {
    let labels = json!({ "kustomize.toolkit.fluxcd.io/name": "shop",
        "kustomize.toolkit.fluxcd.io/namespace": "flux-system" });
    let till = json!({ "metadata":
        { "name": "till", "namespace": "payments", "uid": "till", "labels": labels } });
    let all = vec![(till, json!(["till", "2/2", 2, 2]))];
    lists(fake, TILL, &["Name", "Ready", "Up-to-date", "Available"], all);
}

#[gpui::test]
fn a_press_binds_it_and_shows_how_it_is(cx: &mut TestAppContext) {
    let Some((mut stage, checkout)) = Stage::railed(&[("k8s/cart.yaml", CART)], cx) else { return };
    flux(&stage.fake);
    cart(&stage.fake);
    stage.until("it is offered", |it| it.cx.debug_bounds("bind").is_some());
    assert!(stage.all_asked().is_empty(), "nobody bound it");
    stage.press("bind");
    stage.until("its workloads", |it| it.bound_names() == ["cart"]);
    assert_eq!(stage.rail(|it| it.lines.workloads[0].said.clone()), "Unavailable 1/2");
    let said = |it: &Rail| it.deploys.lines.first().map(|it| (it.name.clone(), it.whys.clone()));
    stage.until("who deploys it", |it| {
        it.rail(said).is_some_and(|it| it.1.contains("owns Deployment cart"))
    });
    assert_eq!(stage.rail(said).unwrap().0, "Kustomization flux-system/shop");
    // Its row says no more than that it failed; why, the object does.
    stage.until("it is blocked", |it| it.rail(|it| it.deploys.lines[0].word == "Blocked"));

    // The file is Overterm's, and the repository has none of it.
    let platform = stage.clusters.read_with(&stage.cx, |it, _| it.platform().clone());
    let file = platform.folders().path(Folder::Support).join("Kubernetes").join("bindings.json");
    stage.until("it is kept", |_| file.exists());
    let kept = std::fs::read_to_string(&file).unwrap();
    assert!(kept.contains("deploy/cart") && kept.contains("fake-dev"), "{kept}");
    let mut there: Vec<_> = std::fs::read_dir(&checkout.top)
        .unwrap()
        .map(|it| it.unwrap().file_name().into_string().unwrap())
        .collect();
    there.sort();
    assert_eq!(there, [".git", "k8s"]);
    assert!(stage.fake.requests().iter().all(|it| it.method == "GET"));
    assert_eq!(stage.asked("/secrets") + stage.asked("/configmaps"), 0);
}

#[gpui::test]
fn what_warned_in_the_namespace_is_under_what_is_bound(cx: &mut TestAppContext) {
    let Some((mut stage, checkout)) = Stage::railed(&[], cx) else { return };
    super::glance::busy(&stage.fake);
    stage.cx.run_until_parked();
    assert_eq!(stage.asked("/events?"), 0, "nobody bound it");
    stage.binds("fake-dev", "shop", &checkout);
    stage.until("they are known", |it| it.rail(|it| !it.lines.warnings.is_empty()));
    let known = stage.rail(|it| {
        let all = it.lines.warnings.iter();
        all.map(|it| (it.reason.clone(), it.object.clone())).collect::<Vec<_>>()
    });
    assert_eq!(known, [("BackOff".to_owned(), "pod/desk-2b1".to_owned())]);
    // Of the one namespace, and only what warns.
    let asked = stage.all_asked().into_iter().filter(|it| it.contains("/events?"));
    for path in asked {
        assert!(path.starts_with("/api/v1/namespaces/shop/events?"), "{path}");
        assert!(path.contains("fieldSelector=type%3DWarning"), "{path}");
    }
    stage.press("warning BackOff pod/desk-2b1");
    stage.until("the page is there", |it| it.update(|it, _, _| it.shows == Shows::Overview));
    assert!(stage.rail(|it| it.lines.unwarned.is_none()));
}

#[gpui::test]
fn it_reads_only_while_it_is_on_screen(cx: &mut TestAppContext) {
    let Some((mut stage, checkout)) = Stage::railed(&[], cx) else { return };
    stage.binds("fake-dev", "shop", &checkout);
    stage.until("its workloads", |it| it.bound_names() == ["cart"]);
    stage.until("they are followed", |it| it.fake.watches() > 0);
    stage.turns_sidebar();
    stage.until("nothing is open", |it| it.fake.watches() == 0);
    assert!(stage.bound_names().is_empty(), "nobody looks");
    let asked = stage.all_asked().len();
    stage.cx.executor().advance_clock(Duration::from_secs(300));
    stage.cx.run_until_parked();
    assert_eq!(stage.all_asked().len(), asked);
    stage.turns_sidebar();
    stage.until("it goes on", |it| it.bound_names() == ["cart"]);
}

#[gpui::test]
fn on_production_the_cluster_is_listed_only_when_pressed(cx: &mut TestAppContext) {
    let Some((mut stage, checkout)) = Stage::railed(&[], cx) else { return };
    flux(&stage.fake);
    till(&stage.fake);
    stage.binds("fake-prod", "payments", &checkout);
    stage.until("its workloads", |it| it.bound_names() == ["till"]);
    // The one that its mark names is asked for, alone.
    stage.until("who deploys it", |it| it.rail(|it| !it.deploys.lines.is_empty()));
    stage.cx.executor().advance_clock(Duration::from_secs(130));
    stage.cx.run_until_parked();
    assert_eq!(stage.across(), [""; 0]);
    stage.press("find");
    stage.until("it is looked at", |it| !it.across().is_empty());
}

#[gpui::test]
fn what_is_pressed_opens_on_the_page(cx: &mut TestAppContext) {
    let Some((mut stage, checkout)) = Stage::railed(&[], cx) else { return };
    flux(&stage.fake);
    cart(&stage.fake);
    stage.binds("fake-dev", "shop", &checkout);
    stage.until("its workloads", |it| it.bound_names() == ["cart"]);
    stage.press("bound Deployment cart");
    let cart = Some(("Deployment".to_owned(), "cart".to_owned()));
    stage.until("it is open", |it| it.opened_object() == cart);
    stage.until("who deploys it", |it| {
        it.cx.debug_bounds("deploys Kustomization flux-system/shop").is_some()
    });
    stage.press("deploys Kustomization flux-system/shop");
    let shop = Some(("Kustomization".to_owned(), "shop".to_owned()));
    stage.until("that is open", |it| it.opened_object() == shop);
    assert!(stage.update(|it, _, _| it.shows == Shows::GitOps));
    assert!(both().1.is_object());
    assert!(!matches!(stage.gitops(|it| it.chosen()), Some(Some(Of::App(_)))));
}

#[gpui::test]
fn an_agent_is_asked_why_from_the_panel(cx: &mut TestAppContext) {
    let Some((mut stage, checkout)) = Stage::railed(&[], cx) else { return };
    applies(&stage.fake, &"a".repeat(40), &"b".repeat(40), "kustomize build failed");
    cart(&stage.fake);
    stage.binds("fake-dev", "shop", &checkout);
    stage.until("its workloads", |it| it.bound_names() == ["cart"]);
    let object = json!({ "apiVersion": "apps/v1", "kind": "Deployment",
        "metadata": { "name": "cart", "namespace": "shop", "uid": "cart" },
        "spec": { "replicas": 2 }, "status": { "replicas": 2, "readyReplicas": 1,
            "conditions": [{ "type": "Progressing", "status": "False",
                "reason": "ProgressDeadlineExceeded", "message": "ReplicaSet has timed out." }] } });
    stage.fake.says(&format!("{IN_SHOP}/cart"), Some(Reply::json(200, object.to_string())));
    stage.asks_on("cart");
    stage.until("it is asked of the workload", |it| it.has_told());
    let told = stage.told();
    assert!(told.text.contains("ReplicaSet has timed out."), "{}", told.text);
    assert!(told.text.contains("shop/cart") && told.text.contains("fake-dev"), "{}", told.text);
    let shop = "Kustomization flux-system/shop";
    stage.until("who deploys it", |it| {
        it.rail(|it| it.deploys.lines.iter().any(|it| it.name == shop && it.goes.is_some()))
    });
    stage.asks_on(shop);
    stage.until("it is asked", |it| it.has_told());
    let told = stage.told();
    assert!(told.text.contains("flux-system/shop"), "{}", told.text);
    assert!(stage.fake.requests().iter().all(|it| it.method == "GET"));
}

#[gpui::test]
fn argo_cds_marks_say_it_where_it_is_elsewhere(cx: &mut TestAppContext) {
    let Some((mut stage, checkout)) = Stage::railed(&[], cx) else { return };
    marked(&stage.fake);
    stage.binds("fake-dev", "shop", &checkout);
    stage.until("its app", |it| {
        it.rail(|it| it.deploys.lines.iter().any(|it| it.name == "Argo CD app acme-shop"))
    });
    stage.press("deploys Argo CD app acme-shop");
    stage.until("it is open", |it| it.gitops(|it| it.has_app()) == Some(true));
    stage.asks_on("Argo CD app acme-shop");
    stage.until("an agent is asked of the app", |it| it.has_told());
    assert!(stage.told().subject.contains("acme-shop"));
}

#[gpui::test]
fn a_list_that_is_refused_is_said_while_others_show(cx: &mut TestAppContext) {
    let Some((mut stage, checkout)) = Stage::railed(&[], cx) else { return };
    stage.fake.says(&format!("{IN_SHOP}?"), Some(Reply::json(403, refusal(403, "Forbidden"))));
    stage.binds("fake-dev", "shop", &checkout);
    stage.until("its pods", |it| it.rail(|it| it.lines.pods.len() == 2));
    // The one that fails stands first.
    assert_eq!(stage.rail(|it| it.lines.pods[0].name.clone()), "desk-2b1");
    // Not the only one: the server knows no StatefulSets, and may say so before.
    let is_it = |it: &String| it.starts_with("Deployments can't be listed: ");
    stage.until("it is said", |it| it.rail(|it| it.lines.problems.iter().any(is_it)));
    assert!(stage.cx.debug_bounds("try again").is_some());
}

#[gpui::test]
fn a_person_types_what_it_is_bound_to(cx: &mut TestAppContext) {
    let Some((mut stage, checkout)) = Stage::railed(&[], cx) else { return };
    // Nothing in the files says a namespace, but the context opens in one.
    stage.press("bind another");
    let texts = |it: &Rail, cx: &App| {
        let form = it.form.as_ref()?;
        Some(form.fields.iter().map(|it| it.read(cx).text().to_owned()).collect::<Vec<_>>())
    };
    let rail = stage.host.rail.borrow().clone().unwrap();
    let typed = stage.cx.update(|_, cx| texts(rail.read(cx), cx)).unwrap();
    assert_eq!(typed[..2], ["fake-dev", "shop"]);
    stage.types("x");
    stage.keys("enter");
    let says = stage.rail(|it| it.form.as_ref().unwrap().says.clone()).unwrap();
    assert!(says.starts_with("The kubeconfig has no context “"), "{says}");
    stage.keys("backspace enter");
    let of = checkout.top.to_string_lossy().into_owned();
    let bound = |it: &Stage| it.clusters.read_with(&it.cx, |it, _| it.bindings.of(&of).cloned());
    assert_eq!(bound(&stage).unwrap().to_string(), "fake-dev · shop");
    assert!(stage.rail(|it| it.form.is_none()));
    stage.clusters.update(&mut stage.cx, |it, cx| it.unbind(&of, cx));
    stage.until("it is let go", |it| it.fake.watches() == 0);
    assert_eq!(bound(&stage), None);
}

#[gpui::test]
fn whether_this_branch_has_got_there_is_asked_of_git_alone(cx: &mut TestAppContext) {
    let Some((mut stage, checkout)) = Stage::railed(&[("k8s/cart.yaml", CART)], cx) else { return };
    checkout.git(&stage, &["checkout", "-q", "-B", "main"]);
    let first = checkout.commits(&stage, "k8s/one.yaml");
    checkout.git(&stage, &["update-ref", "refs/remotes/origin/main", "HEAD"]);
    checkout.git(&stage, &["checkout", "-q", "-B", "fix/cart"]);
    let own = checkout.commits(&stage, "k8s/two.yaml");
    applies(&stage.fake, &first, &own, "no such file");
    cart(&stage.fake);
    let reviewed: Rc<RefCell<Vec<Source>>> = Rc::default();
    let (rail, into) = (stage.host.rail.borrow().clone().unwrap(), reviewed.clone());
    stage.cx.update(|_, cx| {
        let opens = move |_, source, _: &mut Window, _: &mut App| into.borrow_mut().push(source);
        KubernetesRail(rail).on_review(opens, cx);
    });
    stage.binds("fake-dev", "shop", &checkout);
    let words = |it: &mut Stage| {
        it.rail(|it| {
            let line = it.deploys.lines.iter().find(|it| it.name.ends_with("/shop"));
            line.map(|line| it.reached(line)).unwrap_or_default()
        })
    };
    let has = |it: &mut Stage, part: &str| words(it).iter().any(|it| it.0.contains(part));
    // It was read before there was a commit: that is looked at again by itself.
    stage.until("where it stands", |it| {
        it.cx.executor().advance_clock(Duration::from_secs(10));
        has(it, "this branch is 1 commit ahead")
    });
    let (short, tried) = (&first[..7], &own[..7]);
    let said: Vec<String> = words(&mut stage).into_iter().map(|it| it.0).collect();
    assert_eq!(
        said[..3],
        [
            format!(
                "manifests at {short}, up to date with origin/main; this branch is 1 commit ahead"
            ),
            "from Flux's applied revision (Kustomization shop, Failed)".into(),
            format!(
                "Flux tried {tried} (this branch's HEAD) and failed: ArtifactFailed: no such \
                 file; {short} is still applied"
            ),
        ],
        "{said:?}"
    );
    assert_eq!(said.last().unwrap(), "as of the last fetch");
    // An agent that is asked why hears it, and which commits lie between.
    stage.asks_on("Kustomization flux-system/shop");
    stage.until("it is asked", |it| it.has_told());
    let told = stage.told();
    let part = |name: &str| {
        let part = told.parts.iter().find(|it| it.title == name);
        part.unwrap_or_else(|| panic!("no {name}")).text.clone()
    };
    assert!(part("Checkout").contains("this branch is 1 commit ahead"), "{}", part("Checkout"));
    let commits = part("Commits");
    assert!(commits.starts_with(&format!("From {short}, which is applied, to {tried}")));
    assert_eq!(commits.lines().skip(1).collect::<Vec<_>>(), [format!("{tried} more")]);
    // While nothing that git reads is another, it isn't asked again.
    let answered = stage.rail(|it| it.reaches.answered);
    for _ in 0..20 {
        stage.cx.executor().advance_clock(Duration::from_secs(10));
        stage.cx.run_until_parked();
    }
    assert_eq!(stage.rail(|it| it.reaches.answered), answered);
    stage.press("review changed");
    stage.press("review deployed");
    let reviewed = reviewed.borrow().clone();
    let files = vec!["k8s/two.yaml".to_owned()];
    assert_eq!(
        reviewed,
        [
            Source::Paths { base: first.clone(), head: own, paths: files },
            Source::Range { base: first, head: "HEAD".into() },
        ]
    );
}

/// Whoever pushed is told when it is there, and whoever looks at something else sees the tab.
#[gpui::test]
fn what_is_checked_out_is_followed_until_it_is_applied(cx: &mut TestAppContext) {
    let Some((mut stage, checkout)) = Stage::railed(&[("k8s/cart.yaml", CART)], cx) else { return };
    checkout.git(&stage, &["checkout", "-q", "-B", "main"]);
    let first = checkout.commits(&stage, "k8s/one.yaml");
    let own = checkout.commits(&stage, "k8s/two.yaml");
    let processes = checkout.processes.clone();
    stage.clusters.update(&mut stage.cx, |it, _| it.processes = Some(processes));
    applies(&stage.fake, &first, &first, "");
    cart(&stage.fake);
    stage.binds("fake-dev", "shop", &checkout);
    stage.until("it can be waited for", |it| {
        it.cx.executor().advance_clock(Duration::from_secs(10));
        it.cx.debug_bounds("await commit").is_some()
    });
    let follows = |it: &Stage| it.clusters.read_with(&it.cx, |it, _| it.is_following());
    stage.press("await commit");
    assert!(follows(&stage));
    // Pressed again, nobody asks any more.
    stage.press("await commit");
    assert!(!follows(&stage));
    stage.press("await commit");
    let asked = stage.asked(SHOP);
    // It goes on while the panel is put away, and somebody looks at something else.
    stage.turns_sidebar();
    stage.toggle();
    stage.until("it is asked again", |it| {
        it.cx.executor().advance_clock(Duration::from_secs(10));
        it.asked(SHOP) >= asked + 2
    });
    assert!(follows(&stage) && stage.marked().is_none());
    applies(&stage.fake, &own, &own, "");
    stage.until("it is there", |it| {
        it.cx.executor().advance_clock(Duration::from_secs(10));
        it.marked().is_some()
    });
    let words = format!("Kustomization shop has applied {} — fake-dev · flux-system", &own[..7]);
    assert_eq!(stage.marked().unwrap(), (Mark::Done, words));
    assert!(!follows(&stage));
    assert!(stage.fake.requests().iter().all(|it| it.method == "GET"));
}

/// What a clone hasn't got is missing: the server isn't asked for it.
#[gpui::test]
fn a_partial_clone_fetches_nothing(cx: &mut TestAppContext) {
    let Some((stage, checkout)) = Stage::railed(&[], cx) else { return };
    checkout.commits(&stage, "one.yaml");
    checkout.git(&stage, &["config", "uploadpack.allowFilter", "true"]);
    let clone = checkout.top.with_file_name("clone");
    let from = format!("file://{}", checkout.top.display());
    let to = clone.to_string_lossy().into_owned();
    let words = ["clone", "-q", "--no-checkout", "--filter=tree:0", &from, &to];
    // Windows' own paths make another address.
    if cfg!(windows) {
        return;
    }
    checkout.git(&stage, &words);
    let platform = stage.clusters.read_with(&stage.cx, |it, _| it.platform().clone());
    let git = Git::new(&checkout.processes, &platform.environment()).unwrap();
    let tree = || vec!["ls-tree".into(), "HEAD".into()];
    assert!(ask(&git, &clone, vec!["rev-parse".into(), "HEAD".into()]).is_ok());
    assert!(ask(&git, &clone, tree()).is_err(), "it was fetched");
    // Which it is where anybody else asks.
    assert!(git.run(&clone, &["ls-tree", "HEAD"], &Cancel::new()).is_ok());
    assert!(ask(&git, &clone, tree()).is_ok());
}

/// What an image was built from, where its tag names a commit that is here.
#[gpui::test]
fn which_commit_runs_is_said_and_can_be_reviewed(cx: &mut TestAppContext) {
    let Some((mut stage, checkout)) = Stage::railed(&[("k8s/cart.yaml", CART)], cx) else { return };
    checkout.git(&stage, &["checkout", "-q", "-B", "main"]);
    let first = checkout.commits(&stage, "one");
    checkout.git(&stage, &["checkout", "-q", "-B", "fix/cart"]);
    checkout.commits(&stage, "two");
    let table = serde_json::json!({
        "kind": "Table", "apiVersion": "meta.k8s.io/v1",
        "metadata": { "resourceVersion": "1" },
        "columnDefinitions": [
            { "name": "Name", "type": "string", "format": "name" },
            { "name": "Ready", "type": "string" }, { "name": "Images", "type": "string" },
        ],
        "rows": [{
            "cells": ["cart", "1/1", format!("registry.acme.example/acme/cart:v2-{}", &first[..7])],
            "object": { "kind": "PartialObjectMetadata", "apiVersion": "meta.k8s.io/v1",
                "metadata": { "name": "cart", "namespace": "shop", "uid": "c1" } },
        }],
    });
    stage.fake.says(&format!("{IN_SHOP}?limit=500"), Some(Reply::json(200, table.to_string())));
    let reviewed: Rc<RefCell<Vec<Source>>> = Rc::default();
    let (rail, into) = (stage.host.rail.borrow().clone().unwrap(), reviewed.clone());
    stage.cx.update(|_, cx| {
        let opens = move |_, source, _: &mut Window, _: &mut App| into.borrow_mut().push(source);
        KubernetesRail(rail).on_review(opens, cx);
    });
    stage.binds("fake-dev", "shop", &checkout);
    let words = |it: &mut Stage| {
        it.rail(|it| it.reaches.runs.answer.as_ref().map(|it| it.words.clone())).unwrap_or_default()
    };
    let wanted =
        format!("deployed {}, up to date with main; this branch is 1 commit ahead", &first[..7]);
    // The panel read the checkout before there was a commit, and looks again by itself.
    stage.until("which commit runs", |it| {
        it.cx.executor().advance_clock(Duration::from_secs(10));
        words(it) == wanted
    });
    stage.press("review what runs");
    assert_eq!(*reviewed.borrow(), [Source::Range { base: first, head: "HEAD".into() }]);
    // Another commit here is another answer.
    checkout.commits(&stage, "three");
    stage.until("it is asked again", |it| {
        it.cx.executor().advance_clock(Duration::from_secs(10));
        words(it).ends_with("this branch is 2 commits ahead")
    });
}

#[gpui::test]
fn what_deploys_it_is_reconciled_from_the_panel(cx: &mut TestAppContext) {
    let Some((mut stage, checkout)) = Stage::railed(&[("k8s/cart.yaml", CART)], cx) else { return };
    flux(&stage.fake);
    cart(&stage.fake);
    super::steering::told(&stage.fake, false);
    stage.binds("fake-dev", "shop", &checkout);
    stage.until("its button", |it| it.cx.debug_bounds("tells").is_some());
    stage.press("tells");
    stage.until("it asks", |it| it.question_of().is_some());
    let asks = stage.question_of().unwrap();
    assert_eq!(asks.title, "Reconcile kustomization flux-system/shop now?");
    let patches = |it: &Stage| it.fake.requests().iter().filter(|it| it.method == "PATCH").count();
    assert_eq!(patches(&stage), 0);
    stage.keys("enter");
    stage.until("it is told", |it| patches(it) == 1);
}
