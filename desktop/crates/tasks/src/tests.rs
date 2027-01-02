//! What is asked in the sheet, and what comes of it: with git, in a repository of the
//! test's own.

use std::cell::RefCell;
use std::fs;
use std::rc::Rc;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use gpui::{Modifiers, TestAppContext, VisualTestContext, px, size};
use overterm_agent_container::Network;
use overterm_agent_container::offer::Docker;
use overterm_agents::isolation::System;
use overterm_platform::process::warden::Guard;
use overterm_platform::process::{Cancel, Processes};
use overterm_platform::{App, Folder, Platform};
use overterm_tasks::ports::Ports;
use overterm_window::Tone;

use super::*;

const APP: App = App { id: "overterm.test.new", name: "Test", folder: "test-new" };

mod board;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod pictures;

fn theme(is_dark: bool) -> ChromeTheme {
    let (ground, text) = (Tone(0.086, 0.09, 0.102), Tone(0.922, 0.922, 0.941));
    if is_dark { ChromeTheme::of(ground, text) } else { ChromeTheme::of(Tone::WHITE, ground) }
}

/// A repository with one commit, and what the sheet is offered of it.
struct Shop {
    /// As if it reserved what it is asked for.
    reserves: Reserves,
    reserved: Arc<Mutex<Vec<(PathBuf, Ports)>>>,
    _platform: Platform,
    top: PathBuf,
    git: Git,
}

impl Shop {
    fn new() -> Self {
        let platform = Platform::isolated(APP).unwrap();
        let home = platform.folders().path(Folder::Home).to_owned();
        #[cfg(unix)]
        let home = home.canonicalize().unwrap();
        let top = home.join("shop");
        fs::create_dir(&top).unwrap();
        let mut environment = platform.environment();
        environment.set("GIT_CONFIG_NOSYSTEM", "1");
        for who in ["AUTHOR", "COMMITTER"] {
            environment.set(format!("GIT_{who}_NAME"), "Somebody");
            environment.set(format!("GIT_{who}_EMAIL"), "somebody@example.test");
        }
        let processes = Processes::new(Guard::Nobody).unwrap();
        let git = Git::new(&processes, &environment).unwrap();
        let reserved: Arc<Mutex<Vec<(PathBuf, Ports)>>> = Arc::default();
        let told = reserved.clone();
        let reserves = move |made: &Made, request: &Request| {
            assert!(made.worktree.is_dir());
            let ports = request.setup.ports.clone();
            let is_on = ports.is_on;
            told.lock().unwrap().push((made.worktree.clone(), ports));
            is_on.then(|| "none are left".to_owned())
        };
        let reserves = Arc::new(reserves);
        let shop = Self { _platform: platform, top, git, reserves, reserved };
        shop.run(&["init", "-q", "-b", "main"]);
        shop.run(&["commit", "-q", "--allow-empty", "-m", "first"]);
        shop.run(&["branch", "release/2"]);
        shop
    }

    fn run(&self, arguments: &[&str]) {
        self.git.run(&self.top, arguments, &Cancel::new()).unwrap();
    }

    fn offer(&self) -> Offer {
        let refused = |why: &str| Some(NotIsolated { why: why.into(), help: None });
        Offer {
            repository: self.top.clone(),
            base: "main".into(),
            location: Location::Beside,
            setup: Setup { command: "npm ci".into(), ..Setup::default() },
            presets: presets(),
            clones: true,
            agents: vec![(Agent::Claude, refused("nobody has tried it")), (Agent::Codex, None)],
            containers: Containers {
                system: System::Mac,
                is_mac_project: false,
                network: Network::Open,
                looks: Arc::new(|| Docker::Silent),
            },
            layouts: Vec::new(),
            agent: Some(Agent::Claude),
            git: self.git.clone(),
            disk: None,
            reserves: self.reserves.clone(),
        }
    }
}

/// One of the repository's, with something in it that isn't here yet.
fn presets() -> Vec<Preset> {
    let mut fix = Preset::new("Bug fix");
    fix.base = "release/2".into();
    fix.agent = Some(Agent::Codex);
    fix.arguments = "--search".into();
    fix.copy = vec![".env".into()];
    fix.command = "make deps".into();
    fix.text = "Fix it on {{branch}}.\nIt comes from {{base}}.".into();
    fix.is_isolated = Some(true);
    fix.starts_stack = true;
    vec![fix]
}

struct Stage<'a> {
    shop: Shop,
    sheet: Entity<NewTask>,
    said: Rc<RefCell<Vec<TaskEvent>>>,
    cx: &'a mut VisualTestContext,
}

impl<'a> Stage<'a> {
    fn new(cx: &'a mut TestAppContext) -> Self {
        Self::with(|_| (), cx)
    }

    fn with(change: fn(&mut Offer), cx: &'a mut TestAppContext) -> Self {
        cx.executor().allow_parking();
        let shop = Shop::new();
        let mut offer = shop.offer();
        change(&mut offer);
        let (sheet, cx) = cx.add_window_view(|window, cx| {
            let sheet = NewTask::new(offer, theme(true), cx);
            sheet.focus_handle(cx).focus(window, cx);
            sheet
        });
        cx.simulate_resize(size(px(700.0), px(900.0)));
        cx.update(|window, _| window.activate_window());
        let said = Rc::<RefCell<Vec<TaskEvent>>>::default();
        let hears = said.clone();
        cx.update(|_, cx| {
            let hear =
                move |_, event: &TaskEvent, _: &mut _| hears.borrow_mut().push(event.clone());
            cx.subscribe(&sheet, hear).detach();
        });
        let mut stage = Self { shop, sheet, said, cx };
        stage.until("git has said what there is", |it| {
            it.branches.is_some() && it.resolves.is_some()
        });
        stage
    }

    fn until(&mut self, what: &str, is_so: impl Fn(&NewTask) -> bool) {
        let begun = Instant::now();
        while !self.sheet.read_with(self.cx, |it, _| is_so(it)) {
            assert!(begun.elapsed() < Duration::from_secs(30), "never: {what}");
            std::thread::sleep(Duration::from_millis(5));
            self.cx.executor().advance_clock(Duration::from_millis(50));
            self.cx.run_until_parked();
        }
        self.cx.run_until_parked();
    }

    fn clicks(&mut self, what: &'static str) {
        let at = self.cx.debug_bounds(what).unwrap_or_else(|| panic!("no {what}")).center();
        self.cx.simulate_click(at, Modifiers::none());
        self.cx.run_until_parked();
    }

    fn lacks(&mut self) -> Option<String> {
        self.sheet.read_with(self.cx, |it, cx| it.lacks(cx))
    }

    /// What was asked for and what was made of it.
    fn made(&mut self) -> (Made, Request) {
        self.until("it is made", |it| it.is_made || it.error.is_some());
        assert_eq!(self.sheet.read_with(self.cx, |it, _| it.error.clone()), None);
        let said = self.said.borrow().last().cloned();
        let Some(TaskEvent::Made(made)) = said else { panic!("{said:?}") };
        *made
    }
}

#[gpui::test]
fn what_is_typed_is_what_is_made(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    assert_eq!(stage.lacks().unwrap(), "The task has no branch yet");
    stage.cx.simulate_input("feat/cart");
    assert_eq!(stage.lacks(), None);
    // To From, over the button beside it to the agents: the keys go all the way.
    stage.clicks("text");
    stage.cx.simulate_input("Fix the cart");
    stage.clicks("copy");
    stage.cx.simulate_input("notes.txt");
    assert!(stage.cx.debug_bounds("what runs").is_some(), "the setup is in sight before it runs");
    stage.clicks("create");
    let (made, request) = stage.made();
    assert!(made.worktree.ends_with("shop-wt-feat-cart") && made.is_new_branch);
    assert!(made.lacks().unwrap().starts_with("notes.txt wasn’t copied"));
    let setup =
        Setup { copy: vec!["notes.txt".into()], command: "npm ci".into(), ..Setup::default() };
    let expected = Request {
        repository: stage.shop.top.clone(),
        base: "main".into(),
        agent: Some(Agent::Claude),
        is_isolated: false,
        container: None,
        arguments: String::new(),
        text: "Fix the cart".into(),
        setup,
        preset: None,
        context: None,
        layout: None,
        comparison: None,
        unported: None,
    };
    assert_eq!(request, expected);
}

/// How many and what they are called is asked once it is wanted. They are reserved before
/// anybody hears that the worktree is there.
#[gpui::test]
fn a_worktree_gets_ports_of_its_own(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    // In a lower one they are scrolled to.
    stage.cx.simulate_resize(size(px(700.0), px(1200.0)));
    stage.cx.simulate_input("feat/cart");
    assert!(stage.cx.debug_bounds("port count").is_none());
    stage.clicks("ports");
    stage.clicks("port count");
    stage.cx.simulate_keystrokes("backspace backspace 1");
    stage.cx.run_until_parked();
    assert_eq!(stage.lacks().as_deref(), Some("A port block holds 2 to 100 ports."));
    stage.cx.simulate_input("2");
    stage.clicks("port variables");
    stage.cx.simulate_input("VITE_PORT, 2nd");
    assert!(stage.lacks().unwrap().starts_with("“2nd” isn’t a variable name"));
    stage.cx.simulate_keystrokes("backspace backspace backspace");
    stage.cx.simulate_input("API_PORT PORT");
    stage.until("git knows it", |it| it.resolves == Some(true));
    assert_eq!(stage.lacks(), None);
    stage.clicks("create");
    let (made, request) = stage.made();
    let variables = vec!["VITE_PORT".into(), "API_PORT".into()];
    let ports = Ports { is_on: true, size: 12, variables };
    assert_eq!(request.setup.ports, ports);
    assert_eq!(*stage.shop.reserved.lock().unwrap(), [(made.worktree, ports)]);
    assert_eq!(request.unported.as_deref(), Some("none are left"));
}

/// Its fields are the preset's, the branch isn't, and what isn't here is said.
#[gpui::test]
fn a_preset_fills_the_sheet(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.cx.simulate_input("fix/cart");
    stage.clicks("preset 1");
    stage.until("git knows it", |it| it.resolves == Some(true));
    let kept = stage.sheet.read_with(stage.cx, |it, cx| it.as_kept("Bug fix", cx));
    assert_eq!(kept, presets()[0]);
    stage.clicks("create");
    let (made, request) = stage.made();
    assert!(made.is_new_branch);
    let expected = Request {
        repository: stage.shop.top.clone(),
        base: "release/2".into(),
        agent: Some(Agent::Codex),
        is_isolated: true,
        container: None,
        arguments: "--search".into(),
        text: "Fix it on fix/cart.\nIt comes from release/2.".into(),
        setup: Setup { copy: vec![".env".into()], command: "make deps".into(), ..Setup::default() },
        preset: Some("Bug fix".into()),
        context: None,
        layout: None,
        comparison: None,
        unported: None,
    };
    assert_eq!(request, expected);
}

/// Kept with what stands there, and what of it has no field stays.
#[gpui::test]
fn the_fields_are_kept_as_a_preset(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.clicks("preset 1");
    stage.clicks("start Claude");
    stage.clicks("save preset");
    stage.cx.simulate_keystrokes("backspace enter");
    assert!(stage.said.borrow().is_empty(), "it has no name");
    stage.cx.simulate_input("Ours");
    stage.cx.simulate_keystrokes("enter");
    let said = stage.said.borrow_mut().pop();
    let Some(TaskEvent::Keeps(kept)) = said else { panic!("{said:?}") };
    let mut expected = presets().remove(0);
    (expected.name, expected.agent) = ("Ours".into(), Some(Agent::Claude));
    // It can't be, for this one.
    expected.is_isolated = Some(false);
    assert_eq!(*kept, expected);
    let full = Err("the disk is full".to_owned());
    stage.sheet.update(stage.cx, |it, cx| it.kept(full, None, cx));
    stage.cx.run_until_parked();
    assert!(stage.cx.debug_bounds("preset name").is_some(), "what was typed is there still");
    let all = Ok(vec![presets().remove(0), *kept]);
    stage.sheet.update(stage.cx, |it, cx| it.kept(all, Some("Ours".into()), cx));
    stage.cx.run_until_parked();
    assert!(stage.cx.debug_bounds("preset name").is_none());
    stage.clicks("delete preset");
    let said = stage.said.borrow_mut().pop();
    assert!(matches!(&said, Some(TaskEvent::Forgets(name)) if name == "Ours"), "{said:?}");
    // Escape leaves the name alone, and only then the sheet.
    stage.clicks("save preset");
    stage.cx.simulate_keystrokes("escape");
    assert!(stage.said.borrow().is_empty());
    stage.clicks("branch");
    stage.cx.simulate_keystrokes("escape");
    assert!(matches!(stage.said.borrow().last(), Some(TaskEvent::Closed)));
}

/// Return in the branch's field is enough, and a second one makes nothing twice.
#[gpui::test]
fn return_makes_it_once(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.cx.simulate_keystrokes("enter");
    assert!(stage.said.borrow().is_empty(), "there is no branch yet");
    stage.cx.simulate_input("fix/one");
    stage.cx.simulate_keystrokes("enter enter escape");
    stage.made();
    stage.cx.simulate_keystrokes("enter escape");
    stage.cx.run_until_parked();
    assert_eq!(stage.said.borrow().len(), 1);
}

#[gpui::test]
fn what_is_wrong_is_said_while_it_is_typed(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.cx.simulate_input("a b");
    assert!(stage.lacks().unwrap().starts_with("No spaces in a branch name"));
    stage.cx.simulate_keystrokes("backspace backspace backspace");
    stage.cx.simulate_input("fix/x");
    // The Tab key goes from one field to the next.
    stage.cx.simulate_keystrokes("tab");
    stage.cx.simulate_input("x");
    stage.until("git doesn’t know it", |it| it.resolves == Some(false));
    assert!(stage.lacks().unwrap().contains("is called “"));
    stage.clicks("branches");
    let base = |stage: &mut Stage| {
        stage.sheet.read_with(stage.cx, |it, cx| it.base.read(cx).text().to_owned())
    };
    let typed = base(&mut stage);
    assert_ne!(typed, "main", "the key came to it");
    // The list has those that have it in their names: none, until it is another.
    assert!(stage.cx.debug_bounds("branch release/2").is_none());
    stage.cx.simulate_keystrokes("shift-tab");
    stage.sheet.update(stage.cx, |it, cx| it.begin_at("main", cx));
    stage.clicks("branches");
    stage.clicks("branch release/2");
    assert_eq!(base(&mut stage), "release/2");
    stage.until("git knows it", |it| it.resolves == Some(true));
    assert_eq!(stage.lacks(), None);
    stage.clicks("command");
    stage.sheet.update(stage.cx, |it, cx| {
        it.copy.update(cx, |it, cx| it.set_text("../secrets", cx));
    });
    assert!(stage.lacks().unwrap().starts_with("../secrets can’t be copied"));
}

/// The way of isolating is offered only where it holds, and one that was ticked for another
/// agent isn't asked for.
#[gpui::test]
fn only_an_agent_that_can_be_is_isolated(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    assert!(stage.cx.debug_bounds("isolation").is_none(), "it says why not instead");
    stage.clicks("start Codex");
    stage.clicks("isolation");
    stage.clicks("start Claude");
    stage.cx.simulate_input("fix/iso");
    stage.clicks("start Codex");
    let is_ticked = stage.sheet.read_with(stage.cx, |it, _| it.is_isolated);
    assert!(is_ticked, "it is as it was left");
    stage.clicks("branch");
    stage.sheet.update(stage.cx, |it, cx| {
        it.branch.update(cx, |it, cx| it.set_text("fix/iso", cx));
        it.text.update(cx, |it, cx| it.set_text("never seen", cx));
    });
    stage.clicks("create");
    assert!(stage.made().1.is_isolated);
    let mut stage = Stage::new(stage.cx);
    stage.sheet.update(stage.cx, |it, cx| {
        it.is_isolated = true;
        it.branch.update(cx, |it, cx| it.set_text("fix/shell", cx));
        it.text.update(cx, |it, cx| it.set_text("never seen", cx));
    });
    stage.clicks("start Shell only");
    stage.clicks("create");
    let request = stage.made().1;
    assert_eq!((request.agent, request.is_isolated, request.text.as_str()), (None, false, ""));
}

/// Where no container can be made it says why, and Docker is asked until one can. Nothing is
/// made meanwhile: an agent that was to be in one isn't started outside.
#[gpui::test]
fn a_container_is_offered_where_docker_makes_one(cx: &mut TestAppContext) {
    static SAID: Mutex<Docker> = Mutex::new(Docker::Silent);
    let says = |it: Docker| *SAID.lock().unwrap() = it;
    says(Docker::Silent);
    let change = |offer: &mut Offer| {
        offer.containers.looks = Arc::new(|| SAID.lock().unwrap().clone());
        offer.containers.network = Network::Allowed;
    };
    let mut stage = Stage::with(change, cx);
    stage.cx.simulate_resize(size(px(700.0), px(1400.0)));
    stage.cx.simulate_input("fix/box");
    let why = |stage: &mut Stage| stage.sheet.read_with(stage.cx, |it, _| it.container_problem());
    stage.until("Docker was asked", |it| it.docker() == Some(&Docker::Silent));
    assert!(stage.cx.debug_bounds("no container").is_some());
    assert!(stage.cx.debug_bounds("container").is_none());
    assert_eq!(stage.lacks(), None, "it isn't asked for");

    says(Docker::Ready { has_image: false });
    stage.sheet.update(stage.cx, |it, cx| it.looks_for_docker(cx));
    stage.until("it is offered", |it| it.docker() == Some(&Docker::Ready { has_image: false }));
    stage.clicks("container");
    assert!(why(&mut stage).unwrap().contains("image isn’t built"));
    stage.clicks("create");
    assert!(stage.said.borrow().is_empty(), "nothing is made without it");
    stage.clicks("build image");
    assert!(matches!(stage.said.borrow_mut().pop(), Some(TaskEvent::Builds)));
    says(Docker::Ready { has_image: true });
    stage.until("it is built", |it| it.container_problem().is_none());

    // Docker went away meanwhile, or another agent was chosen.
    stage.clicks("start Codex");
    stage.clicks("isolation");
    assert_eq!(stage.sheet.read_with(stage.cx, |it, _| it.container()), None, "one or the other");
    stage.clicks("container");
    stage.sheet.read_with(stage.cx, |it, _| assert!(!it.is_isolated));
    stage.clicks("network internet");
    let kept = stage.sheet.read_with(stage.cx, |it, cx| it.as_kept("Box", cx));
    assert_eq!((kept.container.as_deref(), kept.is_isolated), (Some("internet"), None));
    stage.clicks("try several");
    assert!(why(&mut stage).unwrap().contains("Several"));
    stage.clicks("try several");
    stage.clicks("create");
    let request = stage.made().1;
    assert_eq!((request.container.as_deref(), request.is_isolated), (Some("internet"), false));
}

/// What no engine changes: nobody is asked.
#[gpui::test]
fn no_engine_is_asked_where_there_can_be_no_container(cx: &mut TestAppContext) {
    let change = |offer: &mut Offer| {
        offer.containers.system = System::Linux;
        offer.containers.looks = Arc::new(|| panic!("asked"));
    };
    let stage = Stage::with(change, cx);
    stage.sheet.update(stage.cx, |it, cx| it.set_contained(true, cx));
    assert!(
        stage.sheet.read_with(stage.cx, |it, _| it.container_problem()).unwrap().contains("Linux")
    );
}

#[gpui::test]
fn what_went_wrong_is_said_there_and_can_be_mended(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    fs::create_dir(stage.shop.top.with_file_name("shop-wt-fix-cart")).unwrap();
    stage.cx.simulate_input("fix/cart");
    stage.clicks("create");
    stage.until("it says why not", |it| it.error.is_some());
    assert!(stage.cx.debug_bounds("error").is_some());
    assert!(stage.said.borrow().is_empty());
    stage.clicks("branch");
    stage.cx.simulate_input("2");
    assert_eq!(stage.sheet.read_with(stage.cx, |it, _| it.error.clone()), None);
    stage.clicks("create");
    assert!(stage.made().0.worktree.ends_with("shop-wt-fix-cart2"));
}

#[gpui::test]
fn it_goes_by_escape_and_by_its_button(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.cx.simulate_keystrokes("escape");
    assert!(matches!(stage.said.borrow()[..], [TaskEvent::Closed]));
    stage.clicks("cancel");
    assert_eq!(stage.said.borrow().len(), 2);
}

/// What the branch's note says is offered while it isn't what is written already, and only
/// for the branch that is typed.
#[gpui::test]
fn the_branchs_note_is_offered_as_what_to_do(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    let briefs = Rc::new(|branch: &str, _: &gpui::App| {
        Task::ready((branch == "fix/tax").then(|| "Round half up".to_owned()))
    });
    stage.sheet.update(stage.cx, |it, cx| it.set_briefs(briefs, cx));
    stage.cx.simulate_input("fix/tax");
    stage.until("it is known", |it| it.brief.is_some());
    let button = stage.cx.debug_bounds("from the note").expect("offered").center();
    stage.cx.simulate_click(button, Modifiers::none());
    stage.cx.run_until_parked();
    let text = stage.sheet.read_with(stage.cx, |it, cx| it.text.read(cx).text().to_owned());
    assert_eq!(text, "Round half up");
    assert!(stage.cx.debug_bounds("from the note").is_none(), "it is there already");
    let branch = stage.cx.debug_bounds("branch").expect("a field").center();
    stage.cx.simulate_click(branch, Modifiers::none());
    stage.cx.simulate_input("es");
    stage.until("another branch has none", |it| it.brief.is_none());
}

/// The repository's own is taken until the person or a preset says another.
#[gpui::test]
fn a_task_may_go_to_a_cluster(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    let offered = Contexts {
        choices: [("dev", "dev · shop"), ("stage", "stage")]
            .map(|(name, title)| Choice {
                name: name.into(),
                title: title.into(),
                way: format!("to {name}"),
            })
            .to_vec(),
        suggested: Some("dev".into()),
        note: None,
    };
    assert!(stage.cx.debug_bounds("context 0").is_none(), "nothing is read yet");
    let pick = |stage: &mut Stage, context: Option<&str>| {
        let mut preset = Preset::new("Ours");
        preset.kube_context = context.map(Into::into);
        stage.sheet.update(stage.cx, |it, cx| {
            it.kept(Ok(vec![preset]), None, cx);
            it.pick(Some("Ours"), cx);
            (it.pinned.asked(), it.presets.notes.len())
        })
    };
    // One that a preset wants is there from the start, and looked for once they are read.
    let asked =
        |name: &str, way: Option<&str>| Some(Asked { name: name.into(), way: way.map(Into::into) });
    // By its name alone: no more is known of it.
    assert_eq!(pick(&mut stage, Some("gone")), (asked("gone", None), 0));
    stage.sheet.update(stage.cx, |it, cx| {
        it.set_contexts(offered.clone(), cx);
        assert_eq!((it.pinned.asked(), it.presets.notes.len()), (None, 1));
        // It stays in the preset all the same.
        assert_eq!(it.as_kept("Ours", cx).kube_context.as_deref(), Some("gone"));
    });
    assert_eq!(pick(&mut stage, Some("stage")), (asked("stage", Some("to stage")), 0));
    assert_eq!(pick(&mut stage, None), (None, 0));
    stage.sheet.update(stage.cx, |it, cx| {
        it.pinned = Default::default();
        it.set_contexts(offered, cx);
        assert_eq!(it.pinned.asked(), asked("dev", Some("to dev")));
    });
    stage.cx.simulate_input("feat/cart");
    stage.clicks("context 2");
    assert_eq!(pick_of(&mut stage).as_deref(), Some("stage"));
    stage.clicks("create");
    assert_eq!(stage.made().1.context, asked("stage", Some("to stage")));
}

fn pick_of(stage: &mut Stage) -> Option<String> {
    stage.sheet.update(stage.cx, |it, cx| it.as_kept("Ours", cx).kube_context)
}

/// Only where there are any, for one agent, and one that is gone stays in its preset.
#[gpui::test]
fn a_saved_layout_is_offered_and_kept(cx: &mut TestAppContext) {
    let wide = |offer: &mut Offer| {
        offer.layouts = ["Morning", "Wide"].map(|it| (it.into(), "2 tabs".into())).to_vec();
        let named = |name: &str, layout: &str| {
            let mut preset = Preset::new(name);
            (preset.layout, preset.agent) = (Some(layout.into()), Some(Agent::Codex));
            preset
        };
        offer.presets = vec![named("A", "Wide"), named("B", "Old")];
    };
    let mut stage = Stage::with(wide, cx);
    stage.cx.simulate_resize(size(px(700.0), px(1400.0)));
    let now = |stage: &mut Stage| {
        stage.sheet.read_with(stage.cx, |it, cx| {
            (it.layout.clone(), it.as_kept("B", cx).layout, it.presets.notes.clone())
        })
    };
    let some = |it: &str| Some(it.to_owned());
    stage.clicks("preset 1");
    let (chosen, _, notes) = now(&mut stage);
    assert_eq!((chosen, notes), (some("Wide"), vec![]));
    stage.clicks("preset 2");
    let (chosen, kept, notes) = now(&mut stage);
    assert_eq!((chosen, kept), (None, some("Old")));
    assert_eq!(notes, ["Its layout “Old” is no longer saved."]);
    stage.clicks("layout 1");
    assert_eq!(now(&mut stage).1, some("Morning"));
    stage.clicks("try several");
    assert!(stage.cx.debug_bounds("layout 1").is_none());
    stage.clicks("try several");
    stage.clicks("branch");
    stage.cx.simulate_input("feat/cart");
    stage.until("git knows it", |it| it.resolves == Some(true));
    stage.clicks("create");
    assert_eq!(stage.made().1.layout, some("Morning"));
}

#[gpui::test]
fn without_a_saved_layout_none_is_offered(cx: &mut TestAppContext) {
    let stage = Stage::new(cx);
    stage.cx.simulate_resize(size(px(700.0), px(1400.0)));
    assert!(stage.cx.debug_bounds("layout 0").is_none());
}
