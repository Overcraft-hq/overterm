//! A new task from its key to the agent's first line: in a repository of the test's own,
//! with a made-up agent.

use std::path::PathBuf;
use std::process::Command;
use std::time::Instant;

use gpui::{Modifiers, TestAppContext, VisualTestContext, WindowHandle};
use overterm_window::commands::NewTask as NewTaskCommand;

use super::*;
use crate::host::{First, workspace};

/// It writes down where it is and what it is told. `~/asks`: it asks something first.
const AGENT: &str = r#"#!/bin/sh
pwd > ~/claude.finding
mv ~/claude.finding ~/claude.where
if [ -e ~/asks ]; then
  printf 'Do you trust the files in this folder?\n\n❯ 1. Yes, proceed\n  2. No, exit\n\nEnter to confirm · Esc to cancel\n'
  read answer
  printf '%s' "$answer" > ~/claude.answer
  printf '\033[2J\033[H'
fi
echo "ready"
read line
printf '%s' "$line" > ~/claude.making
mv ~/claude.making ~/claude.said
read line
"#;

struct Rig {
    editing: Editing,
    window: WindowHandle<Workspace>,
    home: PathBuf,
    shop: PathBuf,
}

fn until(cx: &mut TestAppContext, what: &str, mut is_so: impl FnMut(&mut TestAppContext) -> bool) {
    let begun = Instant::now();
    while !is_so(cx) {
        if begun.elapsed() > Duration::from_secs(40) {
            let stands = cx.update(|cx| {
                let stands = |it: &Workspace, cx: &App| {
                    let question = it.question().map(|it| it.words.clone());
                    (question, it.front_terminal().map(|it| it.read(cx).text()))
                };
                let windows = windows(cx).into_iter();
                windows.map(|it| it.read(cx).map(|it| stands(it, cx)).ok()).collect::<Vec<_>>()
            });
            panic!("never: {what}; there is {stands:#?}");
        }
        std::thread::sleep(Duration::from_millis(5));
        cx.executor().advance_clock(Duration::from_millis(20));
        cx.run_until_parked();
    }
}

fn git(folder: &Path, arguments: &[&str]) {
    let mut git = Command::new("git");
    git.args(["-c", "user.name=Somebody", "-c", "user.email=somebody@example.test"]);
    git.args(arguments).current_dir(folder);
    git.env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_NOSYSTEM", "1");
    assert!(git.status().unwrap().success(), "git {arguments:?}");
}

impl Rig {
    fn new(cx: &mut TestAppContext) -> Self {
        cx.executor().allow_parking();
        cx.update(overterm_editor::init);
        let launch = crate::isolated();
        let home = launch.platform.folders().make(Folder::Home).unwrap();
        let settings = launch.platform.folders().make(Folder::Settings).unwrap();
        let path = format!(r#"{{ "terraform.path": "{}" }}"#, home.join("bin/terraform").display());
        std::fs::write(settings.join("settings.json"), path).unwrap();
        let mut editing = cx.update(|cx| Editing::isolated_in(launch, cx));
        editing.launch.shell = Some("/bin/bash".into());
        let home = editing.launch.platform.folders().path(Folder::Home).to_owned();
        let (bin, shop) = (home.join("bin"), home.join("shop"));
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(&shop).unwrap();
        std::fs::write(bin.join("claude"), AGENT).unwrap();
        let may_run = std::os::unix::fs::PermissionsExt::from_mode(0o755);
        std::fs::set_permissions(bin.join("claude"), may_run).unwrap();
        let files = "PS1='$ '\nPATH=$HOME/bin:$PATH\n";
        std::fs::write(home.join(".profile"), files).unwrap();
        git(&shop, &["init", "-q", "-b", "main"]);
        git(&shop, &["commit", "-q", "--allow-empty", "-m", "first"]);
        let first = First::Terminal(Some(shop.clone()));
        let window = cx.add_window(|window, cx| workspace(&editing, first, window, cx));
        window.update(cx, |_, window, _| window.activate_window()).unwrap();
        cx.run_until_parked();
        Self { editing, window, home, shop }
    }

    fn inside(&self, cx: &TestAppContext) -> VisualTestContext {
        VisualTestContext::from_window(self.window.into(), cx)
    }

    fn reads<R>(&self, cx: &mut TestAppContext, read: impl FnOnce(&Workspace) -> R) -> R {
        self.window.update(cx, |it, _, _| read(it)).unwrap()
    }

    /// The sheet, filled in and sent off by its keys and buttons.
    fn asks_for(&self, branch: &str, setup: &str, text: &str, cx: &mut TestAppContext) {
        self.inside(cx).dispatch_action(NewTaskCommand);
        until(cx, "the sheet", |cx| self.reads(cx, Workspace::has_sheet));
        let mut inside = self.inside(cx);
        inside.simulate_input(branch);
        for (field, words) in [("command", setup), ("text", text)] {
            if !words.is_empty() {
                let at = inside.debug_bounds(field).expect("a field").center();
                inside.simulate_click(at, Modifiers::none());
                inside.simulate_input(words);
            }
        }
        inside.simulate_keystrokes("enter");
        until(cx, "it is made", |cx| !self.reads(cx, Workspace::has_sheet));
    }

    fn has(&self, name: &str) -> bool {
        self.home.join(name).exists()
    }

    fn says(&self, name: &str) -> String {
        std::fs::read_to_string(self.home.join(name)).unwrap()
    }

    fn question(&self, cx: &mut TestAppContext) -> Question {
        until(cx, "a question", |cx| self.reads(cx, |it| it.question().is_some()));
        self.reads(cx, |it| it.question().unwrap().clone())
    }

    fn answers(&self, answer: usize, cx: &mut TestAppContext) {
        self.window.update(cx, |it, window, cx| it.answer(Some(answer), window, cx)).unwrap();
        cx.run_until_parked();
    }
}

#[gpui::test]
fn from_the_sheet_to_the_agents_first_line(cx: &mut TestAppContext) {
    let rig = Rig::new(cx);
    // Had it been typed before the setup was over there would be no `ready` for it.
    let setup = "sleep 0.3 && touch ready";
    rig.asks_for("feat/cart", setup, "Fix the cart", cx);
    let worktree = rig.home.join("shop-wt-feat-cart");
    let (title, folder) = rig.reads(cx, |it| {
        let tab = it.tabs().selected().unwrap();
        (tab.title().to_owned(), tab.directory.clone().unwrap())
    });
    assert_eq!((title.as_str(), &folder), ("feat/cart", &worktree));
    until(cx, "the agent runs", |_| rig.has("claude.where"));
    assert!(worktree.join("ready").is_file());
    assert_eq!(rig.says("claude.where").trim(), worktree.to_str().unwrap());
    until(cx, "it has its task", |_| rig.has("claude.said"));
    assert_eq!(rig.says("claude.said"), "Fix the cart");
    assert!(rig.reads(cx, |it| it.question().is_none()));
    until(cx, "it is kept", |_| !rig.editing.began.all().is_empty());
    let task = rig.editing.began.all().remove(0);
    assert_eq!((task.worktree, task.repository), (worktree, rig.shop.clone()));
    assert_eq!((task.base.as_str(), task.text.as_str()), ("main", "Fix the cart"));
    assert_eq!(task.agent, Some(Agent::Claude));
    // The next one begins with the same setup, and from the worktree too it is the
    // repository's.
    let kept = rig.editing.began.files(|_, setups| setups.of(&rig.shop));
    assert_eq!(kept.command, setup);
}

/// A setup that failed starts nothing by itself.
#[gpui::test]
fn after_a_setup_that_failed_the_person_decides(cx: &mut TestAppContext) {
    let rig = Rig::new(cx);
    rig.asks_for("fix/one", "false", "", cx);
    let question = rig.question(cx);
    assert_eq!(question.title, "Claude Code isn’t started yet.");
    assert_eq!(question.words, "The setup ended with 1: false");
    assert!(!rig.has("claude.where"));
    rig.answers(1, cx);
    let pane = rig.reads(cx, |it| it.front_terminal().unwrap().clone());
    assert!(rig.editing.agents.read_with(cx, |it, _| it.is_started(&pane)), "nothing goes on");
    // It is typed there from the last time.
    rig.asks_for("fix/two", "", "", cx);
    rig.question(cx);
    rig.answers(0, cx);
    until(cx, "the agent runs", |_| rig.has("claude.where"));
    assert!(rig.says("claude.where").trim().ends_with("shop-wt-fix-two"));
}

/// Whether a new folder is trusted is the person's to say: the task is no answer to it.
#[gpui::test]
fn the_task_answers_no_question(cx: &mut TestAppContext) {
    let rig = Rig::new(cx);
    std::fs::write(rig.home.join("asks"), "").unwrap();
    rig.asks_for("fix/trust", "", "Fix the cart", cx);
    let pane = rig.reads(cx, |it| it.front_terminal().unwrap().clone());
    until(cx, "it asks", |cx| pane.read_with(cx, |it, _| it.text().contains("Esc to cancel")));
    // Longer than it waits for a screen that has settled, and for an agent that is slow.
    for _ in 0..400 {
        cx.executor().advance_clock(Duration::from_millis(200));
        cx.run_until_parked();
    }
    assert!(!pane.read_with(cx, |it, _| it.text().contains("Fix the cart")));
    assert!(rig.reads(cx, |it| it.question().is_none()));
    rig.inside(cx).simulate_keystrokes("enter");
    until(cx, "it has its task", |_| rig.has("claude.said"));
    assert_eq!(
        (rig.says("claude.answer"), rig.says("claude.said")),
        (String::new(), "Fix the cart".into())
    );
}

#[gpui::test]
fn in_no_repository_there_is_nothing_to_begin(cx: &mut TestAppContext) {
    let rig = Rig::new(cx);
    std::fs::remove_dir_all(rig.shop.join(".git")).unwrap();
    rig.inside(cx).dispatch_action(NewTaskCommand);
    until(cx, "it says so", |cx| rig.reads(cx, |it| it.corner_words().is_some()));
    let words = rig.reads(cx, |it| it.corner_words().unwrap());
    assert!(words.starts_with("Open a tab inside a git repository first"), "{words}");
    assert!(!rig.reads(cx, Workspace::has_sheet));
}

/// It says where it is and how it is asked, and ends once there is `go` beside it.
const TERRAFORM: &str = r#"#!/bin/sh
here=${0%/*}
case "$1" in init)
  { pwd; echo "$*"; } > "$here/asked"
  mv "$here/asked" "$here/init"
  while [ ! -e "$here/go" ]; do sleep 0.02; done ;;
esac
"#;

/// The agent may ask for a validate at once: what that needs is there first.
#[gpui::test]
fn the_agent_waits_for_the_providers(cx: &mut TestAppContext) {
    let rig = Rig::new(cx);
    let program = rig.home.join("bin/terraform");
    std::fs::write(&program, TERRAFORM).unwrap();
    let may_run = std::os::unix::fs::PermissionsExt::from_mode(0o755);
    std::fs::set_permissions(&program, may_run).unwrap();
    let live = rig.shop.join("live");
    std::fs::create_dir_all(live.join(".terraform")).unwrap();
    std::fs::write(rig.shop.join(".gitignore"), ".terraform/\n").unwrap();
    std::fs::write(live.join("main.tf"), "resource \"acme_disk\" \"a\" {}\n").unwrap();
    let lock = "provider \"registry.terraform.io/hashicorp/acme\" {\n  version = \"1.0.0\"\n}\n";
    std::fs::write(live.join(".terraform.lock.hcl"), lock).unwrap();
    git(&rig.shop, &["add", "."]);
    git(&rig.shop, &["commit", "-q", "-m", "live"]);

    rig.asks_for("feat/cart", "", "", cx);
    until(cx, "it is initialised", |_| rig.has("bin/init"));
    let said = rig.says("bin/init");
    assert!(said.contains("shop-wt-feat-cart/live\n") && said.contains("-backend=false"), "{said}");
    until(cx, "it is said", |cx| {
        let words = rig.reads(cx, |it| it.corner_words());
        words.is_some_and(|it| it.starts_with("Terraform gets the providers of live."))
    });
    // Longer than an agent takes to start.
    for _ in 0..50 {
        std::thread::sleep(Duration::from_millis(20));
        cx.executor().advance_clock(Duration::from_millis(200));
        cx.run_until_parked();
    }
    assert!(!rig.has("claude.where"));
    std::fs::write(rig.home.join("bin/go"), "").unwrap();
    until(cx, "the agent runs", |_| rig.has("claude.where"));
}
