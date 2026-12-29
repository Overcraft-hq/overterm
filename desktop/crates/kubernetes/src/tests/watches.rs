//! What bound checkouts deploy, watched while no page is on screen.

use overterm_agents::attention::Mark;
use overterm_kube_fake::Reply;
use overterm_kube_gitops::binding::Binding;
use overterm_layout::{Opening, TabId};
use serde_json::json;

use super::*;

const PODS_OF: &str = "/api/v1/namespaces/shop/pods";
const ROLLOUTS_OF: &str = "/apis/apps/v1/namespaces/shop/deployments";

impl Stage {
    /// A tab in a checkout of that name, which isn't the one in front after.
    fn in_checkout(&mut self, name: &str) -> (TabId, String) {
        let platform = self.clusters.read_with(&self.cx, |it, _| it.platform().clone());
        let home = platform.folders().make(Folder::Home).unwrap();
        let top = home.join(name);
        std::fs::create_dir_all(top.join(".git")).unwrap();
        let bound = overterm_platform::real_path(&top).unwrap();
        let id = self
            .window
            .update(&mut self.cx, |it, window, cx| {
                it.open_terminal(Some(top), Opening::Here, None, window, cx);
                let id = it.tabs().selected_id().unwrap();
                it.open_terminal(Some(home), Opening::Here, None, window, cx);
                id
            })
            .unwrap();
        self.cx.run_until_parked();
        (id, bound.to_string_lossy().into_owned())
    }

    fn is_bound(&mut self, checkout: &str, context: &str, workloads: &[&str]) {
        let binding = Binding {
            checkout: checkout.into(),
            context: context.into(),
            namespace: "shop".into(),
            selector: Some("app=shop".into()),
            workloads: workloads.iter().map(|it| (*it).to_owned()).collect(),
            ..Default::default()
        };
        // In the file, as an earlier run of the app left it.
        let platform = self.clusters.read_with(&self.cx, |it, _| it.platform().clone());
        let mut all = crate::remembered::bindings(&platform).unwrap();
        all.bind(binding);
        crate::remembered::keep_bindings(&platform, &all, false).unwrap();
    }

    fn watches(&mut self) {
        self.clusters.update(&mut self.cx, |it, cx| it.begin_watching(cx));
    }

    fn is_watched(&self, checkout: &str) -> bool {
        self.clusters.read_with(&self.cx, |it, _| it.watches(checkout) == Some(None))
    }

    fn mark_of(&self, tab: TabId) -> Option<(Mark, String)> {
        let read = self.window.read_with(&self.cx, |it, _| {
            let attention = it.attention(tab)?;
            Some((attention.mark(), attention.words()?.to_owned()))
        });
        read.unwrap()
    }
}

#[gpui::test]
fn a_bound_checkouts_tab_is_marked_when_a_pod_fails(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    let (tab, checkout) = stage.in_checkout("shop");
    let (other, _) = stage.in_checkout("elsewhere");
    stage.is_bound(&checkout, "fake-dev", &[]);
    stage.watches();
    stage.until("it is watched", |it| it.is_watched(&checkout));
    // What failed before isn't news.
    assert_eq!(stage.mark_of(tab), None);
    stage.fake.list(PODS, |it| it.put("shop", "cart-7f9", "CrashLoopBackOff"));
    stage.until("its tab is marked", |it| it.mark_of(tab).is_some());
    let (mark, words) = stage.mark_of(tab).unwrap();
    assert_eq!((mark, &*words), (Mark::Failed, "pod/cart-7f9 CrashLoopBackOff — fake-dev · shop"));
    assert_eq!(stage.mark_of(other), None);
    // Gone with the pod.
    stage.fake.list(PODS, |it| it.delete("shop", "cart-7f9"));
    stage.until("the mark goes", |it| it.mark_of(tab).is_none());
    let marked = |it: &Stage, tab| {
        it.clusters.read_with(&it.cx, |it, _| it.marks_for(tab).map(str::to_owned))
    };
    stage.cx.run_until_parked();
    assert_eq!(marked(&stage, tab), None);

    // Only the two lists, by the binding's labels, and only read.
    let asked: Vec<_> = stage.fake.requests().into_iter().map(|it| (it.method, it.path)).collect();
    assert!(!asked.is_empty());
    for (method, path) in asked {
        assert_eq!(method, "GET");
        let is_its = path.starts_with(PODS_OF) || path.starts_with(ROLLOUTS_OF);
        assert!(is_its && path.contains("labelSelector=app%3Dshop"), "{path}");
    }
}

#[gpui::test]
fn it_ends_with_the_tab_and_the_setting(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    let (tab, checkout) = stage.in_checkout("shop");
    stage.is_bound(&checkout, "fake-dev", &[]);
    stage.watches();
    stage.until("it is watched", |it| it.is_watched(&checkout));
    let off = Options { notifies: false, ..options() };
    stage.clusters.update(&mut stage.cx, |it, cx| it.set(off, cx));
    stage.until("nothing is watched", |it| !it.is_watched(&checkout) && it.fake.watches() == 0);
    stage.clusters.update(&mut stage.cx, |it, cx| it.set(options(), cx));
    stage.until("it is watched again", |it| it.is_watched(&checkout));
    let window = stage.window;
    window.update(&mut stage.cx, |it, window, cx| it.close_tabs(vec![tab], window, cx)).unwrap();
    stage.until("it is asked", |it| it.cx.has_pending_prompt());
    stage.cx.simulate_prompt_answer("Close Tab");
    stage.until("nothing is watched", |it| !it.is_watched(&checkout) && it.fake.watches() == 0);
}

#[gpui::test]
fn there_are_only_so_many_and_a_rollout_takes_a_place(cx: &mut TestAppContext) {
    let mut stage = Stage::with(Options { follows: 1, ..options() }, cx);
    let (_, one) = stage.in_checkout("one");
    let (tab, two) = stage.in_checkout("two");
    stage.is_bound(&one, "fake-dev", &[]);
    stage.is_bound(&two, "fake-prod", &[]);
    // That one is used last.
    let window = stage.window;
    window.update(&mut stage.cx, |it, window, cx| it.go_to(tab, window, cx)).unwrap();
    stage.watches();
    stage.until("one is watched", |it| it.is_watched(&two));
    let why = |stage: &Stage| {
        stage
            .clusters
            .read_with(&stage.cx, |it, _| it.watches(&one).flatten().map(ToOwned::to_owned))
    };
    assert!(why(&stage).unwrap().starts_with("More bound checkouts have a tab open"));
    let web = json!({
        "kind": "Deployment", "metadata": { "name": "web", "namespace": "shop", "uid": "u-1" },
        "spec": { "replicas": 2 }, "status": { "replicas": 2, "updatedReplicas": 1 },
    });
    let path = "/apis/apps/v1/namespaces/shop/deployments/web";
    stage.fake.says(path, Some(Reply::json(200, web.to_string())));
    // Somebody follows a rollout: it has the one place there is.
    let context = stage.clusters.read_with(&stage.cx, |it, _| it.contexts.get("fake-dev").cloned());
    let web = overterm_kube_detail::object::Place::new(
        overterm_kube_rows::kind::Kind::new("apps", "v1", "deployments", true),
        "Deployment",
        Some("shop"),
        "web",
    );
    let follows = stage
        .clusters
        .update(&mut stage.cx, |it, cx| it.follow_rollout(&context.unwrap(), &web, None, cx));
    assert_eq!(follows, Ok(()));
    stage.until("it gave way", |it| !it.is_watched(&two));
}

#[gpui::test]
fn why_one_isnt_watched_is_said(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    let (_, checkout) = stage.in_checkout("shop");
    stage.is_bound(&checkout, "gone", &[]);
    stage.watches();
    let why = |stage: &Stage| {
        stage
            .clusters
            .read_with(&stage.cx, |it, _| it.watches(&checkout).flatten().map(ToOwned::to_owned))
    };
    stage.until("it is said", |it| why(it).is_some());
    assert_eq!(why(&stage).unwrap(), "Your kubeconfig has no context “gone”.");
    assert!(stage.doors.lock().unwrap().opened.is_empty());
}

#[gpui::test]
fn an_agent_is_asked_why_from_the_mark(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    let (tab, checkout) = stage.in_checkout("shop");
    let (other, _) = stage.in_checkout("elsewhere");
    stage.is_bound(&checkout, "fake-dev", &[]);
    stage.watches();
    stage.until("it is watched", |it| it.is_watched(&checkout));
    let asks = |stage: &mut Stage, tab: TabId| {
        let clusters = stage.clusters.clone();
        let window = stage.window;
        window
            .update(&mut stage.cx, |_, window, cx| crate::ask_why(&clusters, tab, window, cx))
            .unwrap();
        stage.cx.run_until_parked();
    };
    super::detail::speaks(&stage.fake);
    // Nothing fails: there is nothing to ask of, and no page comes.
    asks(&mut stage, tab);
    assert!(stage.asked("/api/v1/namespaces/shop/pods/cart-7f9") == 0);
    stage.fake.list(PODS, |it| it.put("shop", "cart-7f9", "CrashLoopBackOff"));
    stage.until("its tab is marked", |it| it.mark_of(tab).is_some());
    stage.cx.run_until_parked();
    let name = |it: &Stage, tab| {
        it.clusters.read_with(&it.cx, |it, _| it.marks_for(tab).map(str::to_owned))
    };
    assert_eq!(name(&stage, tab).as_deref(), Some("pod/cart-7f9"));
    assert_eq!(name(&stage, other), None);
    assert!(!stage.has_told());
    asks(&mut stage, tab);
    let told = stage.told();
    assert!(told.subject.contains("cart-7f9"), "{}", told.subject);
    assert!(told.text.contains("context fake-dev"), "{}", told.text);
    let shown = stage.update(|it, _, _| it.opened_detail().unwrap().place.name.clone());
    assert_eq!(shown, "cart-7f9");
    assert!(stage.fake.requests().iter().all(|it| it.method == "GET"));
}
