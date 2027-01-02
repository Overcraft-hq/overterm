//! Agents in a container of their worktree, on a made-up engine and with a made-up
//! `docker`: nothing here reaches the person's.

use overterm_agent_container::{IMAGE, Network, Store};
use overterm_docker::fake::{FakeContainer, FakeEngine, FakeImage};
use overterm_platform::Platform;
use overterm_tasks_view::{Does, Source};
use overterm_window::WordIs;
use tempfile::TempDir;

use super::*;
use crate::APP;

/// It writes down what it was given. What isn't an agent's line it runs, as the container
/// would; an agent stays until Return.
const DOCKER: &str = r#"#!/bin/sh
echo "$DOCKER_HOST" > ~/docker.host
for last in "$@"; do :; done
case "$last" in
  claude*)
    printf '%s\0' "$@" > ~/docker.making
    mv ~/docker.making ~/docker.agent
    read line ;;
  *)
    printf '%s\0' "$@" > ~/docker.setup
    exec sh -c "$last" ;;
esac
"#;

const NAME: &str = "overterm-preview-shop-feat-cart";

struct Boxed {
    rig: Rig,
    fake: FakeEngine,
    _root: TempDir,
}

fn boxed(cx: &mut TestAppContext) -> Boxed {
    let fake = FakeEngine::tcp(vec![FakeContainer::new("db", "database", "postgres")]).unwrap();
    fake.set_operating_system("Docker Desktop");
    fake.add_image(FakeImage::new("sha256:1", IMAGE, "arm64"));
    let root = tempfile::tempdir().unwrap();
    let host = fake.host();
    let handed = [("OVERTERM_DOCKER_HOST", host.as_ref())];
    let mut launch = crate::isolated();
    launch.platform = Platform::isolated_handed(APP, root.path(), &handed).unwrap();
    let rig = Rig::on(launch, LINES.shell, cx);
    let at_once = overterm_settings::value::Value::Int(0);
    cx.update(|cx| {
        rig.editing.settings.update(cx, |it, cx| it.set("general.closeGrace", Some(at_once), cx));
    });
    let docker = rig.home.join("bin/docker");
    std::fs::write(&docker, DOCKER).unwrap();
    let may_run = std::os::unix::fs::PermissionsExt::from_mode(0o755);
    std::fs::set_permissions(docker, may_run).unwrap();
    Boxed { rig, fake, _root: root }
}

impl Boxed {
    fn store(&self) -> Store {
        Store::new(self.rig.editing.launch.platform.folders().path(Folder::Support))
    }

    fn words(&self, name: &str) -> Vec<String> {
        let words = self.rig.says(name);
        words.split_terminator('\0').map(str::to_owned).collect()
    }

    fn state(&self, name: &str) -> Option<String> {
        self.fake.containers().into_iter().find(|it| it.name == name).map(|it| it.state)
    }

    fn bar(&self, cx: &mut TestAppContext) -> Vec<String> {
        let pane = self.rig.reads(cx, |it| it.front_terminal().unwrap().clone());
        let bar = self.rig.editing.agents.read_with(cx, |it, _| it.says_of(&pane).bar);
        bar.into_iter().map(|it| it.word.to_string()).collect()
    }

    /// One more agent in `folder`, as the palette opens it.
    fn opens(&self, agent: Agent, folder: &Path, cx: &mut TestAppContext) {
        let folder = Some(folder.to_owned());
        let opens = |it: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>| {
            it.open_agent(agent, folder, window, cx).is_some()
        };
        assert!(self.rig.window.update(cx, opens).unwrap());
        cx.run_until_parked();
    }

    /// A worktree whose task was begun in a container with this network.
    fn begun(&self, network: Network) -> PathBuf {
        let worktree = self.rig.begun("cart");
        let mut task = self.rig.editing.began.all().remove(0);
        task.container = Some(network.key().into());
        self.rig.editing.began.files(|it| it.tasks.begin(task)).unwrap();
        worktree
    }

    fn closes_its_tab(&self, cx: &mut TestAppContext) {
        let close = |it: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>| {
            let tab = it.tabs().selected_id().unwrap();
            it.close_tabs(vec![tab], window, cx);
        };
        self.rig.window.update(cx, close).unwrap();
        cx.run_until_parked();
        until(cx, "it asks first", |cx| cx.has_pending_prompt());
        cx.simulate_prompt_answer("Close Tab");
    }
}

/// From the sheet into the container: the setup first, then the agent, with the address of
/// the egress and the key by its name alone.
#[gpui::test]
fn a_task_begins_in_its_container(cx: &mut TestAppContext) {
    let here = boxed(cx);
    let rig = &here.rig;
    rig.inside(cx).dispatch_action(NewTaskCommand);
    until(cx, "the sheet", |cx| rig.reads(cx, Workspace::has_sheet));
    let mut inside = rig.inside(cx);
    inside.simulate_input("feat/cart");
    for (field, words) in [("command", "touch ready"), ("text", "Fix the cart")] {
        let at = inside.debug_bounds(field).unwrap().center();
        inside.simulate_click(at, Modifiers::none());
        inside.simulate_input(words);
    }
    until(cx, "it is offered", |cx| rig.inside(cx).debug_bounds("container").is_some());
    for button in ["container", "network internet", "create"] {
        let mut inside = rig.inside(cx);
        let at = inside.debug_bounds(button).unwrap_or_else(|| panic!("no {button}")).center();
        inside.simulate_click(at, Modifiers::none());
        cx.run_until_parked();
    }
    until(cx, "it is made", |cx| !rig.reads(cx, Workspace::has_sheet));
    until(cx, "the agent is there", |_| rig.has("docker.agent"));
    let worktree = rig.home.join("shop-wt-feat-cart").canonicalize().unwrap();
    assert!(worktree.join("ready").is_file(), "the setup ran first");
    let setup = here.words("docker.setup");
    assert_eq!(setup.last().unwrap(), "touch ready");
    assert!(!setup.iter().any(|it| it.contains("OVERTERM_MCP")), "{setup:?}");

    let record = here.store().all().unwrap().remove(0);
    assert_eq!(
        (record.worktree.as_str(), record.network()),
        (worktree.to_str().unwrap(), Network::Internet)
    );
    assert_eq!(rig.says("docker.host").trim(), here.fake.host());
    let words = here.words("docker.agent");
    assert!(words.windows(2).any(|it| it == ["-w", worktree.to_str().unwrap()]), "{words:?}");
    assert!(words.windows(2).any(|it| it == ["-e", "OVERTERM_MCP_TOKEN"]), "{words:?}");
    assert!(words.contains(&record.name) && words.contains(&"-it".to_owned()), "{words:?}");
    let address = words.iter().find_map(|it| it.strip_prefix("OVERTERM_MCP_URL=")).unwrap();
    assert!(address.starts_with("http://egress:8765/mcp/"), "{address}");
    let tag = address.rsplit('/').next().unwrap();
    let file = here.store().tools(&record.name).unwrap().join(format!("{tag}.json"));
    let config = std::fs::read_to_string(file).unwrap();
    assert!(config.contains(address) && config.contains("${OVERTERM_MCP_TOKEN}"), "{config}");
    assert!(words.last().unwrap().starts_with("claude "), "{words:?}");
    assert!(!words.last().unwrap().contains("--settings"), "{words:?}");

    until(cx, "the bar says it", |cx| here.bar(cx) == ["Container, internet only"]);
    // Nobody types a task into what may ask for a login.
    let question = rig.question(cx);
    assert_eq!(question.title, "The task wasn’t sent to Claude Code.");
    assert!(question.words.contains("paste it"), "{question:?}");
    let task = rig.editing.began.all().remove(0);
    assert_eq!((task.container.as_deref(), task.is_isolated), (Some("internet"), false));
    // The session has it, though no look at this computer's processes finds it.
    let pane = rig.reads(cx, |it| it.front_terminal().unwrap().clone());
    let saved = rig.editing.agents.read_with(cx, |it, _| it.saved(&pane)).unwrap();
    assert_eq!(
        (saved.agent.as_str(), saved.isolation.as_deref()),
        ("claude", Some("container:internet"))
    );
    assert!(!saved.is_new);
}

/// A tab of the last time, and one more in the same worktree: both go into the container
/// that is there. With the last one it rests, and with the worktree it goes.
#[gpui::test]
fn it_is_entered_again_rests_and_goes(cx: &mut TestAppContext) {
    let here = boxed(cx);
    let worktree = here.begun(Network::Open);
    here.opens(Agent::Claude, &worktree, cx);
    until(cx, "it is in it", |_| here.rig.has("docker.agent"));
    let id = here.store().all().unwrap().remove(0).id;
    assert_eq!(here.state(NAME).as_deref(), Some("running"));

    // As the session's file has it.
    let folder = Some(worktree.clone());
    std::fs::remove_file(here.rig.home.join("docker.agent")).unwrap();
    let pane = here.rig.window.update(cx, |it, window, cx| {
        it.open_terminal(folder.clone(), Opening::Here, None, window, cx);
        it.front_terminal().unwrap().clone()
    });
    let saved = overterm_layout::SavedAgent {
        agent: "claude".into(),
        isolation: Some("container:open".into()),
        ..Default::default()
    };
    let kept = crate::agents::kept(&saved, folder, here.rig.home.clone()).unwrap();
    let last = overterm_agents::start::Conversation::Last;
    here.rig.editing.agents.update(cx, |it, cx| {
        it.goes_on(&pane.unwrap(), kept, last, saved.isolation, cx);
    });
    until(cx, "it is in it again", |_| here.rig.has("docker.agent"));
    let words = here.words("docker.agent");
    assert!(words.last().unwrap().starts_with("claude --continue"), "{words:?}");
    assert_eq!(here.store().all().unwrap().remove(0).id, id, "the same one");

    let passes = |cx: &mut TestAppContext| {
        for _ in 0..20 {
            cx.executor().advance_clock(Duration::from_secs(1));
            cx.run_until_parked();
        }
    };
    here.closes_its_tab(cx);
    passes(cx);
    assert_eq!(here.state(NAME).as_deref(), Some("running"), "the other is in it");
    here.closes_its_tab(cx);
    until(cx, "it rests", |cx| {
        cx.executor().advance_clock(Duration::from_secs(1));
        here.state(NAME).as_deref() == Some("exited")
    });
    assert_eq!(here.state("database").as_deref(), Some("running"));

    let shown = Shown(here.rig.editing.clone());
    let does = Does::Remove(worktree.clone());
    here.rig.window.update(cx, |it, window, cx| shown.does(does, it, window, cx)).unwrap();
    until(cx, "a question", |cx| cx.has_pending_prompt());
    cx.simulate_prompt_answer("Remove");
    until(cx, "both are gone", |_| !worktree.exists() && here.state(NAME).is_none());
    assert_eq!(here.store().all().unwrap(), []);
    assert_eq!(here.state("database").as_deref(), Some("running"));
}

/// One that can't be in its container is started nowhere, until the person says so.
#[gpui::test]
fn it_isnt_started_outside_unasked(cx: &mut TestAppContext) {
    let here = boxed(cx);
    here.fake.remove_image("sha256:1");
    let worktree = here.begun(Network::Allowed);
    here.opens(Agent::Claude, &worktree, cx);
    let question = here.rig.question(cx);
    assert_eq!(question.title, "Claude Code can’t be isolated here.");
    assert!(question.words.contains("image isn’t built"), "{question:?}");
    assert_eq!(question.answers, ["Start Anyway", "Cancel", "Build Image in a Terminal"]);
    assert!(!here.rig.has("claude.where") && !here.rig.has("docker.agent"));
    assert!(here.fake.requests().iter().all(|it| it.method == "GET"), "nothing was made");

    // He sees it built, on the engine that is to have it.
    here.rig.answers(2, cx);
    until(cx, "it is built", |_| here.rig.has("docker.setup"));
    let words = here.words("docker.setup");
    assert_eq!(&words[..3], ["build", "-t", IMAGE]);
    assert!(Path::new(&words[3]).join("Dockerfile").is_file());
    here.closes_its_tab(cx);

    // Said again by the bar, and started outside by his word alone.
    here.fake.set_operating_system("OrbStack");
    here.opens(Agent::Claude, &worktree, cx);
    let question = here.rig.question(cx);
    assert!(question.words.contains("It needs Docker Desktop"), "{question:?}");
    assert_eq!(question.answers.len(), 2);
    here.rig.answers(0, cx);
    until(cx, "it runs here", |_| here.rig.has("claude.where"));
    until(cx, "the bar says it", |cx| here.bar(cx) == ["Not isolated"]);
    assert!(!here.rig.has("docker.agent"));

    // Nor is one that isn't in the image started beside it.
    here.opens(Agent::Pi, &worktree, cx);
    let question = here.rig.question(cx);
    assert!(question.words.contains("isn’t in the container’s image"), "{question:?}");
    let pane = here.rig.reads(cx, |it| it.front_terminal().unwrap().clone());
    here.rig.answers(1, cx);
    let bar = here.rig.editing.agents.read_with(cx, |it, _| it.says_of(&pane).bar);
    assert!(bar.iter().any(|it| it.is == WordIs::Pressed), "{bar:?}");
}

/// Beside an agent in a container the layout's agent goes into the same one, whatever it was
/// kept as, and a command, which would run outside it, is left for the person's Return.
#[gpui::test]
fn a_layout_beside_one_in_a_container_runs_nothing_outside(cx: &mut TestAppContext) {
    let here = boxed(cx);
    let rig = &here.rig;
    rig.keeps(&layout::morning("echo ran-$((1+1))"));
    rig.inside(cx).dispatch_action(NewTaskCommand);
    until(cx, "the sheet", |cx| rig.reads(cx, Workspace::has_sheet));
    rig.inside(cx).simulate_resize(gpui::size(gpui::px(900.0), gpui::px(1400.0)));
    rig.inside(cx).simulate_input("feat/cart");
    until(cx, "it is offered", |cx| rig.inside(cx).debug_bounds("container").is_some());
    for button in ["container", "network internet", "layout 1", "create"] {
        let mut inside = rig.inside(cx);
        let at = inside.debug_bounds(button).unwrap_or_else(|| panic!("no {button}")).center();
        inside.simulate_click(at, Modifiers::none());
        cx.run_until_parked();
    }
    until(cx, "its tabs", |cx| rig.reads(cx, |it| it.tabs().iter().count()) == 4);
    let panes = rig.reads(cx, |it| {
        let tabs: Vec<TabId> = it.tabs().iter().skip(2).map(|it| it.id).collect();
        crate::layouts::panes_of(it, &tabs)
    });
    let panes: Vec<_> = panes.into_iter().map(|it| it.unwrap().upgrade().unwrap()).collect();
    until(cx, "its agent is started", |cx| {
        rig.editing.agents.read_with(cx, |it, _| it.is_started(&panes[1]))
    });
    let (saved, bar) = rig.editing.agents.read_with(cx, |it, _| {
        let bar = it.says_of(&panes[1]).bar.into_iter().map(|it| it.word.to_string());
        (it.saved(&panes[1]).unwrap(), bar.collect::<Vec<_>>())
    });
    assert_eq!(saved.isolation.as_deref(), Some("container:internet"));
    assert_eq!(bar, ["Container, internet only"]);
    assert_eq!(here.store().all().unwrap().len(), 1, "the same one");
    assert!(!rig.has("claude.where"), "none runs outside");

    let text = |cx: &mut TestAppContext| panes[0].read_with(cx, |it, _| it.text());
    until(cx, "it is typed", |cx| text(cx).contains("echo ran-"));
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(10));
        cx.executor().advance_clock(Duration::from_millis(200));
        cx.run_until_parked();
    }
    assert!(!text(cx).contains("ran-2"), "left for Return: {}", text(cx));
}

/// Opened by hand in that worktree, a layout's agents are held as the task's is, and its
/// commands wait for the person; in another folder all is as it was kept.
#[gpui::test]
fn a_layout_opened_in_its_worktree_is_held_too(cx: &mut TestAppContext) {
    let here = boxed(cx);
    let worktree = here.begun(Network::Allowed);
    let opened = |folder: &Path, cx: &mut TestAppContext| {
        let mut opened = cx.update(|cx| {
            let layout = layout::morning("echo ran");
            layouts::opened_at(&here.rig.editing, &layout, &folder.to_string_lossy(), cx)
        });
        let hows: Vec<_> = opened.session.agents_mut().map(|it| it.1.isolation.clone()).collect();
        (hows, opened.is_left)
    };
    assert_eq!(opened(&worktree, cx), (vec![Some("container:allowed".into())], true));
    assert_eq!(opened(&here.rig.shop, cx), (vec![None], false));
}
