//! The rail's panel and the right slot: the checkout's stack, what runs
//! elsewhere, what went wrong there while watched, a container opened at the
//! right — against the tests' engine.

use std::collections::HashSet;
use std::time::{Duration, SystemTime};

use gpui::TestAppContext;
use overterm_docker::compose;
use overterm_docker::elsewhere::{Failures, StopsAsked};
use overterm_docker::models::ContainerSummary;

use super::Stage;
use crate::rail::{Item, Seen, items, moved};
use crate::rows::Name;
use crate::slot::SLOT;

fn container(id: &str, state: &str, status: &str, labels: &[(&str, &str)]) -> ContainerSummary {
    let labels: serde_json::Map<String, serde_json::Value> =
        labels.iter().map(|(k, v)| ((*k).to_owned(), (*v).into())).collect();
    serde_json::from_value(serde_json::json!({
        "Id": id, "Names": [format!("/{id}")], "Image": "x", "Created": 1,
        "State": state, "Status": status, "Labels": labels,
    }))
    .unwrap()
}

fn of_shop(id: &str, service: &str, state: &str) -> ContainerSummary {
    let status = if state == "running" { "Up 1 minute" } else { "Exited (0) 1 minute ago" };
    container(
        id,
        state,
        status,
        &[
            ("com.docker.compose.project", "shop"),
            ("com.docker.compose.service", service),
            ("com.docker.compose.project.working_dir", "/work/shop"),
        ],
    )
}

/// The lines' ids and headings, as the keyboard and the eye see them.
fn said(items: &[Item]) -> Vec<String> {
    items
        .iter()
        .map(|it| match it {
            Item::Heading(title) => format!("# {title}"),
            Item::Service { name, .. } => format!("service {name}"),
            Item::Nothing => "nothing".into(),
            Item::Stack(row) => format!("worktree {} {}", row.worktree.name, row.state),
            Item::Container { failed: Some(why), .. } => format!("{} ({why})", it.id().unwrap()),
            _ => it.id().unwrap(),
        })
        .collect()
}

struct Case {
    containers: Vec<ContainerSummary>,
    checkout: Option<&'static str>,
    planned: Option<compose::ComposeProject>,
    folded: HashSet<String>,
    failures: Failures,
    show_all: bool,
    worktrees: Vec<overterm_docker::worktree_stacks::Worktree>,
}

impl Case {
    fn new(containers: Vec<ContainerSummary>) -> Self {
        let (folded, failures) = (HashSet::new(), Failures::default());
        Self {
            containers,
            checkout: Some("/work/shop"),
            planned: None,
            folded,
            failures,
            show_all: true,
            worktrees: Vec::new(),
        }
    }

    fn items(&self) -> Vec<String> {
        let (projects, _) = compose::group(&self.containers);
        let (runs, _) = overterm_docker::testcontainers::sessions(&self.containers);
        let stacks = overterm_docker::worktree_stacks::rows(
            &self.worktrees,
            &projects,
            self.checkout,
            None,
            |_| false,
        );
        said(&items(&Seen {
            containers: &self.containers,
            projects: &projects,
            runs: &runs,
            checkout: self.checkout,
            planned: self.planned.as_ref(),
            folded: &self.folded,
            failures: &self.failures,
            show_all: self.show_all,
            stacks: &stacks,
        }))
    }
}

#[test]
fn the_checkouts_stack_comes_first_then_what_runs_elsewhere() {
    let tests = [("org.testcontainers", "true"), ("org.testcontainers.sessionId", "s1")];
    let mut case = Case::new(vec![
        of_shop("w1", "web", "running"),
        of_shop("k1", "worker", "exited"),
        container("r1", "running", "Up 1 hour", &[]),
        container("old", "exited", "Exited (1) 1 hour ago", &[]),
        container("pg", "running", "Up", &tests),
    ]);
    assert_eq!(
        case.items(),
        ["# This checkout", "project:shop", "w1", "k1", "# Running elsewhere", "r1", "tests"]
    );
    case.folded.insert("project:shop".into());
    assert_eq!(case.items()[..3], ["# This checkout", "project:shop", "# Running elsewhere"]);
    // Settings ▸ Docker listing nothing else: nothing else, test runs neither.
    case.show_all = false;
    assert_eq!(case.items(), ["# This checkout", "project:shop"]);
    // Another checkout: nothing of the stack's here.
    case.checkout = Some("/work/other");
    case.show_all = true;
    let items = case.items();
    assert_eq!(items[..2], ["# This checkout", "nothing"]);
    assert!(items.contains(&"w1".to_owned()), "{items:?}");
}

#[test]
fn the_stack_before_it_runs_stands_until_a_project_takes_its_place() {
    let config = compose::ComposeConfig::parse(
        r#"{"name":"shop","services":{"web":{"image":"nginx"},"db":{"image":"postgres"}}}"#,
    )
    .unwrap();
    let mut case = Case::new(vec![container("r1", "running", "Up", &[])]);
    case.planned = Some(config.project("/work/shop"));
    let items = case.items();
    assert_eq!(items[..2], ["# This checkout", "planned:shop"]);
    assert!(items.contains(&"service web".to_owned()), "{items:?}");
    assert!(!items.contains(&"nothing".to_owned()));
    case.containers.push(of_shop("w1", "web", "running"));
    assert_eq!(case.items()[..3], ["# This checkout", "project:shop", "w1"]);
}

#[test]
fn what_went_wrong_elsewhere_is_listed_even_when_nothing_else_is() {
    let start = SystemTime::UNIX_EPOCH + Duration::from_secs(1_800_000_000);
    let up = vec![of_shop("w1", "web", "running"), container("r1", "running", "Up", &[])];
    let mut case = Case::new(up.clone());
    case.show_all = false;
    case.failures.note(&case.containers.clone(), start, &StopsAsked::default());
    case.containers = vec![up[0].clone(), container("r1", "exited", "Exited (3) now", &[])];
    let later = start + Duration::from_secs(5);
    case.failures.note(&case.containers.clone(), later, &StopsAsked::default());
    assert_eq!(
        case.items(),
        ["# This checkout", "project:shop", "w1", "# Failed elsewhere", "r1 (exited (3))"]
    );
    case.show_all = true;
    assert_eq!(case.items()[3], "# Elsewhere");
    case.failures.dismiss("r1");
    assert_eq!(case.items().len(), 3, "dismissed, and not running");
}

#[test]
fn the_keyboard_walks_the_rows() {
    let rows: Vec<String> = ["a", "b", "c"].map(str::to_owned).into();
    assert_eq!(moved(None, 1, &rows).as_deref(), Some("a"));
    assert_eq!(moved(None, -1, &rows).as_deref(), Some("c"));
    assert_eq!(moved(Some("b"), 1, &rows).as_deref(), Some("c"));
    assert_eq!(moved(Some("c"), 1, &rows).as_deref(), Some("c"));
    assert_eq!(moved(Some("gone"), -1, &rows).as_deref(), Some("c"));
    assert_eq!(moved(Some("a"), 1, &[]), None);
}

#[gpui::test]
fn the_rail_reads_while_shown_and_opens_a_container_at_the_right(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    let window = stage.window;
    window
        .update(&mut stage.cx, |it, window, cx| it.show_panel("docker-panel", window, cx))
        .unwrap();
    stage.until("listed", |it| it.hub.read_with(&it.cx, |it, _| it.snapshot.containers.len() == 4));
    let rail = stage.rail();
    let slot = rail.read_with(&stage.cx, |it, _| it.page.clone());
    slot.update(&mut stage.cx, |it, cx| {
        it.checkout = Some("/work/shop".into());
        cx.notify();
    });
    let items = rail.read_with(&stage.cx, |it, cx| it.items(cx));
    assert_eq!(
        said(&items),
        ["# This checkout", "project:shop", "d1", "w1", "k1", "# Running elsewhere", "r1"]
    );
    // A press on the web container: the slot shows it.
    let web = items.iter().find(|it| it.id().as_deref() == Some("w1")).unwrap().clone();
    stage.cx.update(|window, cx| rail.update(cx, |it, cx| it.press(&web, window, cx)));
    stage.cx.run_until_parked();
    assert_eq!(
        slot.read_with(&stage.cx, |it, _| it.opened.clone()),
        Some(Name::Container("w1".into()))
    );
    let shown =
        window.read_with(&stage.cx, |it, _| it.shown_aside().map(|it| it.about().id)).unwrap();
    assert_eq!(shown, Some(SLOT.id));
    assert!(slot.read_with(&stage.cx, |it, _| it.is_shown));
    // A container that dies elsewhere while watched is said so.
    stage.fake.engine.set_state("r1", "dead");
    stage.fake.engine.emit("container", "die", "r1");
    stage.until("the death seen", |it| {
        let rail = it.rail();
        rail.read_with(&it.cx, |it, _| it.failures.shows("r1"))
    });
    // Its verbs are the page's: Stop for a running one, from the menu's list.
    let verbs = slot.update(&mut stage.cx, |it, cx| it.verbs(&[Name::Container("w1".into())], cx));
    assert_eq!(verbs.first().map(|it| it.title.as_str()), Some("Stop"));
    // Hidden, the rail lets the engine go.
    window
        .update(&mut stage.cx, |it, window, cx| it.show_panel("docker-panel", window, cx))
        .unwrap();
    window.update(&mut stage.cx, |it, window, cx| it.close_aside(SLOT.id, window, cx)).unwrap();
    stage.cx.run_until_parked();
    assert!(!stage.hub.read_with(&stage.cx, |it, _| it.is_shown()));
}

#[gpui::test]
fn a_project_pressed_opens_in_the_slot(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    let (window, rail) = (stage.window, stage.rail());
    window
        .update(&mut stage.cx, |it, window, cx| it.show_panel("docker-panel", window, cx))
        .unwrap();
    stage.cx.run_until_parked();
    let slot = rail.read_with(&stage.cx, |it, _| it.page.clone());
    stage.cx.update(|_, cx| {
        slot.update(cx, |it, _| it.checkout = Some("/work/shop".into()));
        rail.update(cx, |_, cx| cx.notify());
    });
    stage.until("the project listed", |it| {
        let rail = it.rail();
        let items = rail.read_with(&it.cx, |it, cx| it.items(cx));
        items.iter().any(|it| it.id().as_deref() == Some("project:shop"))
    });
    let items = rail.read_with(&stage.cx, |it, cx| it.items(cx));
    let shop = items.iter().find(|it| it.id().as_deref() == Some("project:shop")).unwrap().clone();
    stage.cx.update(|window, cx| rail.update(cx, |it, cx| it.press(&shop, window, cx)));
    stage.cx.run_until_parked();
    assert_eq!(
        slot.read_with(&stage.cx, |it, _| it.opened.clone()),
        Some(Name::Group("project:shop".into()))
    );
    assert_eq!(slot.read_with(&stage.cx, |it, _| it.tab), crate::page::Tab::Logs);
    let shown =
        window.read_with(&stage.cx, |it, _| it.shown_aside().map(|it| it.about().id)).unwrap();
    assert_eq!(shown, Some(SLOT.id));
    // The press didn't fold it: its containers are still listed under it.
    let items = rail.read_with(&stage.cx, |it, cx| it.items(cx));
    assert!(items.iter().any(|it| it.id().as_deref() == Some("w1")));
    // Its merged logs are followed while the slot shows them.
    stage.until("its logs followed", |it| slot.read_with(&it.cx, |it, _| it.logs.is_following()));
}

#[test]
fn the_repositorys_worktrees_stacks_are_side_by_side() {
    use overterm_docker::worktree_stacks::Worktree;
    let mut case = Case::new(vec![of_shop("w1", "web", "running")]);
    case.show_all = false;
    case.worktrees = vec![Worktree { path: "/work/shop".into(), name: "main".into() }];
    assert!(
        !case.items().iter().any(|it| it.starts_with("# Worktrees")),
        "one worktree: no section"
    );
    case.worktrees.push(Worktree { path: "/work/shop-fix".into(), name: "fix".into() });
    assert_eq!(
        case.items()[3..],
        ["# Worktrees", "worktree main running", "worktree fix no stack"]
    );
}

/// For a drawing: the stack that runs, else the one that its files say, while it is shown.
#[gpui::test]
fn the_stack_on_screen_is_handed_over(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    let rail = crate::DockerRail(stage.rail());
    let stack = |stage: &mut Stage| stage.cx.update(|_, cx| rail.stack(cx));
    let window = stage.window;
    let toggle = |stage: &mut Stage| {
        window
            .update(&mut stage.cx, |it, window, cx| it.show_panel("docker-panel", window, cx))
            .unwrap();
        stage.cx.run_until_parked();
    };
    toggle(&mut stage);
    stage.until("listed", |it| it.hub.read_with(&it.cx, |it, _| it.snapshot.containers.len() == 4));
    assert!(stack(&mut stage).is_none());
    let page = stage.rail().read_with(&stage.cx, |it, _| it.page.clone());
    page.update(&mut stage.cx, |it, _| it.checkout = Some("/work/shop".into()));
    let (checkout, project) = stack(&mut stage).unwrap();
    assert_eq!((checkout.as_path(), &*project.name), (std::path::Path::new("/work/shop"), "shop"));
    assert!(!project.planned && !project.services.is_empty());
    let config = r#"{"name":"cart","services":{"web":{"image":"nginx"}}}"#;
    let planned = compose::ComposeConfig::parse(config).unwrap().project("/work/cart");
    page.update(&mut stage.cx, |it, _| {
        (it.checkout, it.planned) = (Some("/work/cart".into()), Some(planned));
    });
    assert_eq!(stack(&mut stage).unwrap().1.name, "cart");
    toggle(&mut stage);
    assert!(stack(&mut stage).is_none());
}
