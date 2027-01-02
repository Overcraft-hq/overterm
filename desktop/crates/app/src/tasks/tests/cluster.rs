//! A task whose terminal goes to one of the person's clusters: by a made-up kubeconfig, and
//! nobody who asks a cluster anything.

use overterm_kube::settings::{Class, ContextSettings};

use super::*;

const CONFIG: &str = "contexts:
- {name: dev, context: {cluster: shop, user: jane}}
- {name: live, context: {cluster: shop, user: jane}}
current-context: live
clusters:
- {name: shop, cluster: {server: 'https://shop.acme.example'}}
users:
- {name: jane, user: {token: ghp_fake}}
";
/// Writes down where a `kubectl` would go.
const TELLS: &str = if cfg!(windows) {
    "cmd /c \"echo %KUBECONFIG%> told\""
} else {
    "printf %s \"$KUBECONFIG\" > told"
};

impl Rig {
    fn marks(&self, name: &str, cx: &mut TestAppContext) {
        self.editing.clusters.update(cx, |it, cx| {
            let mut options = it.options().clone();
            let settings = ContextSettings { class: Some(Class::Production), ..Default::default() };
            options.contexts.insert(name.into(), settings);
            it.set(options, cx);
        });
    }

    fn sheet_on(&self, branch: &str, cx: &mut TestAppContext) -> VisualTestContext {
        self.inside(cx).dispatch_action(NewTaskCommand);
        until(cx, "the sheet", |cx| self.reads(cx, Workspace::has_sheet));
        until(cx, "the contexts", |cx| self.inside(cx).debug_bounds("context 1").is_some());
        let mut inside = self.inside(cx);
        inside.simulate_input(branch);
        let at = inside.debug_bounds("command").expect("a field").center();
        inside.simulate_click(at, Modifiers::none());
        inside.simulate_input(TELLS);
        let at = inside.debug_bounds("context 1").unwrap().center();
        inside.simulate_click(at, Modifiers::none());
        inside
    }

    fn creates(&self, inside: &mut VisualTestContext, cx: &mut TestAppContext) {
        let at = inside.debug_bounds("create").unwrap().center();
        inside.simulate_click(at, Modifiers::none());
        until(cx, "it is made", |cx| !self.reads(cx, Workspace::has_sheet));
    }
}

#[gpui::test]
fn a_tasks_terminal_goes_to_its_cluster_first(cx: &mut TestAppContext) {
    let rig = Rig::new(cx);
    std::fs::create_dir_all(rig.home.join(".kube")).unwrap();
    std::fs::write(rig.home.join(".kube/config"), CONFIG).unwrap();
    rig.marks("live", cx);
    let mut inside = rig.sheet_on("feat/cart", cx);
    assert!(inside.debug_bounds("context 2").is_none(), "production isn't offered");
    rig.creates(&mut inside, cx);
    // Before the setup, and so before the agent.
    let told = rig.home.join("shop-wt-feat-cart/told");
    until(cx, "the setup ran", |_| std::fs::read_to_string(&told).is_ok_and(|it| !it.is_empty()));
    let went = std::fs::read_to_string(&told).unwrap();
    let first = std::env::split_paths(went.trim()).next().unwrap();
    let first = std::fs::read_to_string(first).unwrap();
    assert!(first.contains("\"current-context\": \"dev\"") && !first.contains("ghp_fake"));
    let pane = rig.reads(cx, |it| it.front_terminal().unwrap().clone());
    let pin = rig.editing.clusters.read_with(cx, |it, _| it.pin_of(pane.entity_id())).unwrap();
    assert_eq!((pin.context.as_str(), pin.is_production), ("dev", false));
    until(cx, "the agent runs", |_| rig.has("claude.where"));
}

/// The sheet was open while the files changed: nothing runs by itself on the other one.
#[gpui::test]
fn a_task_doesnt_go_to_another_cluster_of_that_name(cx: &mut TestAppContext) {
    let rig = Rig::new(cx);
    std::fs::create_dir_all(rig.home.join(".kube")).unwrap();
    std::fs::write(rig.home.join(".kube/config"), CONFIG).unwrap();
    let mut inside = rig.sheet_on("feat/cart", cx);
    let text = CONFIG.replace("shop.acme.example", "live.acme.example");
    std::fs::write(rig.home.join(".kube/config"), text).unwrap();
    rig.creates(&mut inside, cx);
    let question = rig.question(cx);
    assert_eq!(question.title, "This terminal doesn’t go to dev.");
    assert!(question.words.contains("isn't the cluster and user you picked"), "{}", question.words);
    rig.answers(1, cx);
    assert!(!rig.home.join("shop-wt-feat-cart/told").exists() && !rig.has("claude.where"));
}

/// Marked while the sheet was open: nothing runs by itself on the current one instead.
#[gpui::test]
fn a_task_that_cant_go_there_waits(cx: &mut TestAppContext) {
    let rig = Rig::new(cx);
    std::fs::create_dir_all(rig.home.join(".kube")).unwrap();
    std::fs::write(rig.home.join(".kube/config"), CONFIG).unwrap();
    let mut inside = rig.sheet_on("feat/cart", cx);
    rig.marks("dev", cx);
    rig.creates(&mut inside, cx);
    let question = rig.question(cx);
    assert_eq!(question.title, "This terminal doesn’t go to dev.");
    assert!(question.words.starts_with("dev is production"), "{}", question.words);
    rig.answers(1, cx);
    let pane = rig.reads(cx, |it| it.front_terminal().unwrap().clone());
    assert!(rig.editing.clusters.read_with(cx, |it, _| it.pin_of(pane.entity_id())).is_none());
    assert!(!rig.home.join("shop-wt-feat-cart/told").exists() && !rig.has("claude.where"));
}
