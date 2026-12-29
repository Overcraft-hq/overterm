//! Activity's tools over a made-up computer, Disk's over a folder of the test's.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use overterm_activity::beside::Sources;
use overterm_activity::context::{Context, Pane, Tab, TabId, Title};
use overterm_activity::made::{Bullets, Computer, Program};
use overterm_activity::process::Os;
use overterm_activity::sampler::Sampler;
use overterm_bridge::{Feature, Reply, Trial};
use overterm_disk::census::Census;
use overterm_disk::checkout::Checkout;
use overterm_disk::cleaner::Cleaner;
use overterm_disk::git::Git;
use overterm_disk::guard::Guard;
use overterm_disk::reclaim::Live;
use overterm_disk::system::{Computer as Real, Files};
use overterm_disk::tools::{Agents, Scene};
use overterm_platform::process::{Processes, warden};
use overterm_platform::{App, Platform};
use serde_json::{Value, json};

use crate::activity::Activity;
use crate::disk::{self, Place};

const APP: App = App { id: "overterm.test.agent-tools", name: "Test", folder: "test-agents" };
const HOME: &str = "/home/fake";
const WEB: &str = "/home/fake/src/acme-web";
const API: &str = "/home/fake/src/globex-api";

/// The agent of the pane `trial` in one checkout, somebody else's server in another.
fn computer() -> (Computer, Context) {
    let computer = Computer::new(Os::Mac);
    computer.add(Program::new(1, 0, "init").root());
    computer.add(Program::new(1_000, 1, "Overterm"));
    let mut context = Context::new(1_000);
    for (number, tag, title, checkout) in
        [(1, "trial", "web: claude", WEB), (2, "other", "globex secret roadmap", API)]
    {
        let (shell, terminal) = (1_000 + number as u32 * 100, 2 + number);
        let root = Some(computer.add(Program::new(shell, 1_000, "zsh").on(terminal)));
        let tab = TabId(number);
        context.panes.push(Pane { tag: tag.into(), tab, root, terminal: Some(terminal) });
        let mut tab = Tab::new(tab, Title::masked(title, &Bullets));
        tab.checkout = Some(checkout.into());
        context.tabs.push(tab);
        context.checkouts.push(checkout.into());
    }
    computer.add(Program::new(1_101, 1_100, "claude").on(3));
    let words = format!("node {WEB}/server.js --token fake-secret-7");
    let server = Program::new(1_102, 1_101, "node").words(&words).on(3).group(1_102);
    computer.add(server.listens("127.0.0.1", 3_001));
    let database = Program::new(1_201, 1_200, "globex-db").words("globex-db -D data").on(4);
    computer.add(database.listens("127.0.0.1", 5_432));
    (computer, context)
}

/// Of the agent's own worktree.
fn block() -> overterm_activity::tools::PortBlock {
    let (name, variables) = ("feat/web".into(), vec!["API_PORT".into()]);
    overterm_activity::tools::PortBlock {
        checkout: WEB.into(),
        name,
        first: 3_000,
        size: 5,
        variables,
    }
}

fn activity(sampler: &Sampler, is_on: Arc<AtomicBool>) -> Feature {
    let platform = Platform::isolated(APP).unwrap();
    let processes = Processes::new(warden::Guard::Nobody).unwrap();
    let activity = Activity {
        sampler: sampler.clone(),
        sources: Arc::new(Sources::new(&platform, &processes)),
        masker: Arc::new(Bullets),
        home: HOME.into(),
        blocks: Arc::new(|| vec![block()]),
        is_isolated: false,
    };
    activity.feature(move || is_on.load(Ordering::SeqCst), || true)
}

fn trial(feature: Feature) -> Trial {
    Trial::new(vec![feature], |_| -> Reply { panic!("nobody is asked where something is read") })
        .unwrap()
}

/// Swift's names, words and arguments, but for the Mac's own words: the same answers are
/// for every system here.
#[test]
fn the_tools_are_the_ones_that_swift_has() {
    let (computer, _) = computer();
    let activity = activity(&Sampler::made(&computer, || {}), Arc::default());
    let desk = Desk::new();
    let tools = activity.tools().iter().chain(desk.feature.tools());
    let ours: Vec<Value> = tools.map(|it| it.described()).collect();
    let names = [
        "port_holder",
        "port_list",
        "proc_mine",
        "proc_left_behind",
        "proc_list",
        "disk_free",
        "disk_checkout",
        "disk_worktrees",
        "disk_trash",
    ];
    let names = &names[..names.len() - usize::from(!desk.may_move)];
    assert_eq!(ours.iter().map(|it| it["name"].as_str().unwrap()).collect::<Vec<_>>(), names);
    let swift = overterm_answers::load("bridge", "tools");
    let plain = |it: &Value| {
        let text = it
            .to_string()
            // Here a yes never counts for the next call.
            .replace(" unless they allowed it", "")
            // Nothing is production that nobody has marked.
            .replace("it isn't production", "it isn’t marked as production");
        let text = text.replace("macOS", "the system").replace("This Mac", "This computer");
        // Read again: in which order an object is written depends on what else is built.
        serde_json::from_str::<Value>(&text.replace('’', "'")).unwrap()
    };
    for own in &ours {
        let theirs = swift.cases().iter().find(|case| case.answer["name"] == own["name"]);
        assert_eq!(Some(plain(own)), theirs.map(|it| plain(&it.answer)));
    }
}

#[test]
fn an_agent_reads_whose_a_port_is_and_its_own_in_full() {
    let (computer, context) = computer();
    let sampler = Sampler::made(&computer, || {});
    sampler.set_context(context);
    let is_on = Arc::new(AtomicBool::new(true));
    let trial = trial(activity(&sampler, is_on.clone()));
    let asks = |tool: &str, arguments: Value| -> Value {
        let text = trial.call(tool, arguments).unwrap();
        assert!(!text.contains("fake-secret-7") && !text.contains("globex secret"), "{text}");
        assert!(!text.contains(HOME), "{text}");
        serde_json::from_str(&text).unwrap()
    };
    let own = asks("port_holder", json!({"port": 3001}));
    assert_eq!((&own["yours"], &own["holders"][0]["class"]), (&json!(true), &json!("your pane")));
    let other = asks("port_holder", json!({"port": 5432}));
    assert_eq!(other["state"], "held");
    assert_ne!(other["yours"], true);
    assert_eq!(asks("port_list", json!({}))["ports"][0]["port"], 3001);
    let ports = asks("port_list", json!({}));
    assert_eq!(ports["ports"][0]["blockVariable"], "API_PORT");
    assert_eq!(
        (&ports["reserved"][0]["PORT"], &ports["reserved"][0]["last"]),
        (&json!(3_000), &json!(3_004))
    );
    let mine = asks("proc_mine", json!({})).to_string();
    assert!(mine.contains("node") && !mine.contains("globex-db"), "{mine}");
    asks("proc_left_behind", json!({}));
    asks("proc_list", json!({"sort": "memory", "limit": 5}));
    let why = trial.call("port_holder", json!({"port": 70_000})).unwrap_err();
    assert_eq!(why, "port_holder needs “port”, a number from 1 to 65535.");
    is_on.store(false, Ordering::SeqCst);
    assert!(trial.call("proc_mine", json!({})).unwrap_err().contains("Activity is off"));
}

/// It is asked about anew at each call, and nothing is read for a pane that is gone.
#[test]
fn a_pane_that_no_window_has_reads_nothing() {
    let (computer, mut context) = computer();
    let sampler = Sampler::made(&computer, || {});
    context.panes.retain(|it| &*it.tag != "trial");
    sampler.set_context(context);
    let trial = trial(activity(&sampler, Arc::new(AtomicBool::new(true))));
    let why = trial.call("proc_list", json!({})).unwrap_err();
    assert!(why.contains("from none Overterm knows"), "{why}");
    assert!(sampler.latest().is_none());
}

struct Desk {
    feature: Feature,
    /// Folders go to the trash on this system.
    may_move: bool,
    top: tempfile::TempDir,
    /// Whose home the checkout is in.
    _platform: Platform,
}

struct One(PathBuf);

impl Scene for One {
    fn checkouts(&self) -> Vec<Checkout> {
        let (path, repository) = (self.0.clone(), self.0.clone());
        let tabs = vec!["claude".to_owned()];
        vec![Checkout { path, repository, tabs, is_main: true, ..Checkout::default() }]
    }

    fn production(&self) -> HashSet<PathBuf> {
        HashSet::new()
    }

    fn live(&self, _: &Path) -> Option<Live> {
        Some(Live::quiet(jiff::Timestamp::now()))
    }
}

/// Git, in a checkout of which nothing but `assets` is committed.
struct Ignores;

impl Git for Ignores {
    fn folders(&self, _: &Path) -> Option<HashSet<String>> {
        Some(HashSet::from(["assets".to_owned()]))
    }

    fn tracks_in(&self, _: &Path, folders: &[String]) -> Option<HashSet<String>> {
        Some(folders.iter().filter(|it| *it == "assets").cloned().collect())
    }

    fn ignores(&self, _: &Path, folders: &[String]) -> Option<HashSet<String>> {
        Some(folders.iter().filter(|it| *it != "assets").cloned().collect())
    }
}

impl Desk {
    fn new() -> Self {
        let platform = Platform::isolated(APP).unwrap();
        // An isolated cleaner looks nowhere else.
        let home = platform.folders().path(overterm_platform::Folder::Home).to_owned();
        let top = tempfile::tempdir_in(&home).unwrap();
        std::fs::create_dir(top.path().join("assets")).unwrap();
        std::fs::write(top.path().join("assets/a.bin"), vec![7; 2_000_000]).unwrap();
        for folder in [".git", "target/debug"] {
            std::fs::create_dir_all(top.path().join(folder)).unwrap();
        }
        std::fs::write(top.path().join("Cargo.toml"), "[package]\nname = \"a\"\n").unwrap();
        std::fs::write(top.path().join("target/debug/a"), vec![7; 2_000_000]).unwrap();
        let read =
            (Census::new(&home, Some(Arc::new(Ignores)), || {}), Guard::new(&platform, || {}));
        // As the app knows its checkouts: on Windows without the `\\?\` before it.
        let scene = One(Files::real(&Real, top.path()).unwrap());
        let cleaner = Cleaner::new(&platform);
        let git: Option<Arc<dyn Git>> = Some(Arc::new(Ignores));
        let agents = Agents::new(read, git, cleaner, scene, &home, str::to_owned);
        let may_move = agents.may_move();
        let at = top.path().to_owned();
        let place = move |pane: &str| {
            let checkout = Some(at.clone());
            (pane == "trial").then_some(Place { checkout, note: Some("nothing is known.".into()) })
        };
        let feature = disk::feature(Arc::new(agents), place, || true);
        Self { feature, may_move, top, _platform: platform }
    }
}

#[test]
fn an_agent_reads_what_its_checkout_takes_and_no_path_of_the_computer() {
    let Desk { feature, top, _platform, .. } = Desk::new();
    let trial = trial(feature);
    let asks = |tool: &str| trial.call(tool, json!({})).unwrap();
    let whole = Files::real(&Real, top.path()).unwrap();
    assert!(asks("disk_free").contains("This tab: nothing is known."));
    let checkout = asks("disk_checkout");
    assert!(
        checkout.contains("target/ 2 MB") && checkout.contains("Source and git: 2 MB"),
        "{checkout}"
    );
    let worktrees = asks("disk_worktrees");
    assert!(worktrees.contains("a tab is open in it"), "{worktrees}");
    assert!(!checkout.contains(whole.parent().unwrap().to_str().unwrap()), "{checkout}");
    let why = trial.call("disk_checkout", json!({"path": "../other"})).unwrap_err();
    assert!(why.contains("never .."), "{why}");
}

#[test]
fn a_folder_goes_to_the_trash_only_after_a_yes_and_each_is_asked_about() {
    let Desk { feature, may_move, top, _platform } = Desk::new();
    if !may_move {
        let trial = trial(feature);
        assert!(trial.call("disk_trash", json!({"paths": ["target"]})).is_err());
        return;
    }
    let (asked, says_yes) = (Arc::new(Mutex::new(Vec::new())), Arc::new(AtomicBool::new(false)));
    let (heard, yes) = (asked.clone(), says_yes.clone());
    let trial = Trial::new(vec![feature], move |request| {
        assert_eq!(request.asker, "Asked through MCP by an agent in the tab “trial”");
        heard.lock().unwrap().push(request.question.clone());
        if yes.load(Ordering::SeqCst) { Reply::Yes(String::new()) } else { Reply::No }
    });
    let trial = trial.unwrap();
    let moves = |folder: &str| trial.call("disk_trash", json!({"paths": [folder]}));
    let target = top.path().join("target");

    // What is committed, and what is elsewhere, is nobody's question.
    assert!(moves("../other").unwrap_err().contains("never .."));
    let said = moves("assets").unwrap_or_else(|why| why);
    assert!(said.contains("assets/:"), "{said}");
    assert!(asked.lock().unwrap().is_empty());

    assert!(moves("target").unwrap_err().contains("declined"));
    assert!(target.exists());
    let question = asked.lock().unwrap().pop().unwrap();
    assert!(question.detail.contains("• target/ — "), "{}", question.detail);
    assert!(question.choices.is_empty(), "no yes for more than this once");
    // Not again at once.
    says_yes.store(true, Ordering::SeqCst);
    assert!(moves("target").unwrap_err().contains("at most once a minute"));
    assert!(asked.lock().unwrap().is_empty() && target.exists());
}

#[test]
fn a_yes_moves_it() {
    let Desk { feature, may_move, top, _platform } = Desk::new();
    if !may_move {
        return;
    }
    let trial = Trial::new(vec![feature], |_| Reply::Yes(String::new())).unwrap();
    let said = trial.call("disk_trash", json!({"paths": ["target"]})).unwrap();
    assert!(said.contains("• target/"), "{said}");
    assert!(!top.path().join("target").exists() && top.path().join("assets").exists());
}
