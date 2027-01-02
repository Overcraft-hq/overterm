//! A new task from its key to the agent's first line: in a repository of the test's own,
//! with a made-up agent.

mod asked;
mod cluster;
#[cfg(target_os = "macos")]
mod container;
mod earlier;
mod layout;
mod ports;
#[cfg(unix)]
mod proposed;
mod saved;
mod shown;
mod why;

use std::path::PathBuf;
use std::process::Command;
use std::time::Instant;

use gpui::{Modifiers, TestAppContext, VisualTestContext, WindowHandle};
use overterm_window::commands::NewTask as NewTaskCommand;

use super::*;
use crate::host::{First, workspace};

/// It writes down where it is and what it is told. `~/asks`: it asks something first.
/// `~/pastes`: it takes a paste as one, and writes down the marks around it too.
const AGENT: &str = r#"#!/bin/sh
pwd > ~/claude.finding
mv ~/claude.finding ~/claude.where
if [ -e ~/asks ]; then
  printf 'Do you trust the files in this folder?\n\n❯ 1. Yes, proceed\n  2. No, exit\n\nEnter to confirm · Esc to cancel\n'
  read answer
  printf '%s' "$answer" > ~/claude.answer
  printf '\033[2J\033[H'
fi
if [ -e ~/pastes ]; then
  printf '\033[?2004hready\n'
  while read -r line; do
    printf '%s\n' "$line" >> ~/claude.making
    case "$line" in *'[201~') break ;; esac
  done
  mv ~/claude.making ~/claude.said
  read line
fi
echo "ready"
# Where it can't read, as in a shell that a busy system denies a job of its own, it was
# told nothing.
read line || exit 1
printf '%s' "$line" > ~/claude.making
mv ~/claude.making ~/claude.said
read line
"#;

/// The same for PowerShell, in its profile: what lies in a file it may not be allowed to
/// run. Its own modules and no other: to look through all there are takes too long on
/// GitHub's machines. .NET's functions and no cmdlets, for the same reason.
const PROFILE: &str = r#"$env:PSModulePath = "$PSHOME\Modules"
[Console]::OutputEncoding = New-Object System.Text.UTF8Encoding $false
function prompt { '$ > ' }
function claude {
    $at = $env:USERPROFILE
    function says($name, $text) {
        [IO.File]::WriteAllText("$at\$name.making", $text)
        [IO.File]::Move("$at\$name.making", "$at\$name")
    }
    says 'claude.where' $ExecutionContext.SessionState.Path.CurrentLocation.ProviderPath
    if ([IO.File]::Exists("$at\asks")) {
        $mark, $dot = [char]0x276F, [char]0x00B7
        [Console]::WriteLine("Do you trust the files in this folder?`n")
        [Console]::WriteLine("$mark 1. Yes, proceed`n  2. No, exit`n")
        [Console]::WriteLine("Enter to confirm $dot Esc to cancel")
        says 'claude.answer' ([Console]::ReadLine())
        [Console]::Clear()
    }
    [Console]::WriteLine('ready')
    says 'claude.said' ([Console]::ReadLine())
    [void][Console]::ReadLine()
}
"#;

/// Lines of the shell that is every system's own here.
struct Lines {
    shell: &'static str,
    /// Takes a moment, and leaves a file called `ready`.
    works: &'static str,
    /// Ends with 1.
    fails: &'static str,
}

const LINES: Lines = if cfg!(windows) {
    Lines {
        shell: "powershell",
        works: "[Threading.Thread]::Sleep(300); cmd /c \"echo it> ready\"",
        fails: "cmd /c exit 1",
    }
} else {
    Lines { shell: "/bin/bash", works: "sleep 0.3 && touch ready", fails: "false" }
};

/// One that never says when a command of its is over.
const SAYS_NOTHING: &str = if cfg!(windows) { "cmd" } else { "/bin/sh" };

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
    git.env("GIT_CONFIG_GLOBAL", folder.join("none")).env("GIT_CONFIG_NOSYSTEM", "1");
    assert!(git.status().unwrap().success(), "git {arguments:?}");
}

/// By what the system calls it: Windows has short names of folders beside the long ones.
#[track_caller]
fn assert_same(one: impl AsRef<Path>, other: impl AsRef<Path>) {
    let real =
        |it: &Path| it.canonicalize().unwrap_or_else(|why| panic!("{}: {why}", it.display()));
    assert_eq!(real(one.as_ref()), real(other.as_ref()));
}

/// A test that fails half way leaves none of its programs either: nobody else ends them.
impl Drop for Rig {
    fn drop(&mut self) {
        self.editing.launch.processes.shutdown(Duration::from_millis(200));
    }
}

impl Rig {
    fn new(cx: &mut TestAppContext) -> Self {
        Self::with(LINES.shell, cx)
    }

    fn with(shell: &str, cx: &mut TestAppContext) -> Self {
        Self::on(crate::isolated(), shell, cx)
    }

    fn on(launch: overterm_terminal::Launch, shell: &str, cx: &mut TestAppContext) -> Self {
        cx.executor().allow_parking();
        cx.update(overterm_editor::init);
        let home = launch.platform.folders().make(Folder::Home).unwrap();
        let settings = launch.platform.folders().make(Folder::Settings).unwrap();
        let path = serde_json::json!({ "terraform.path": home.join("bin/terraform") });
        std::fs::write(settings.join("settings.json"), path.to_string()).unwrap();
        let mut editing = cx.update(|cx| Editing::isolated_in(launch, cx));
        editing.launch.shell = Some(shell.into());
        let home = editing.launch.platform.folders().path(Folder::Home).to_owned();
        let (bin, shop) = (home.join("bin"), home.join("shop"));
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::create_dir_all(&shop).unwrap();
        std::fs::write(bin.join("claude"), AGENT).unwrap();
        #[cfg(unix)]
        {
            let may_run = std::os::unix::fs::PermissionsExt::from_mode(0o755);
            std::fs::set_permissions(bin.join("claude"), may_run).unwrap();
        }
        let files = "PS1='$ '\nPATH=$HOME/bin:$PATH\n";
        std::fs::write(home.join(".profile"), files).unwrap();
        std::fs::write(home.join("profile.ps1"), PROFILE).unwrap();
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
                for (at, line) in words.lines().enumerate() {
                    if at > 0 {
                        inside.simulate_keystrokes("shift-enter");
                    }
                    inside.simulate_input(line);
                }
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

    /// What the shell and the agent are at, for a failure that only a log tells of.
    fn stands(&self, cx: &mut TestAppContext) -> String {
        let Some(pane) = self.reads(cx, |it| it.front_terminal().cloned()) else {
            return "no pane in front".to_owned();
        };
        let is_started = self.editing.agents.read_with(cx, |it, _| it.is_started(&pane));
        let (waits, runs, said) = pane.read_with(cx, |it, _| {
            let said = format!(
                "takes a paste: {}; typed into: {}; prints: {}\nit shows:\n{}",
                it.takes_a_paste(),
                it.typed_into(),
                it.prints(),
                it.text()
            );
            (it.waits_for_a_line(), it.runs_something(), said)
        });
        let agent = ["claude.where", "claude.said"].map(|name| {
            let words = std::fs::read_to_string(self.home.join(name));
            format!("{name}: {:?}", words.ok())
        });
        format!(
            "the shell waits for a line: {}; something runs in it: {}; an agent was started: \
             {is_started}; {said}\n{}",
            waits(),
            runs(),
            agent.join("\n")
        )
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
    let setup = LINES.works;
    rig.asks_for("feat/cart", setup, "Fix the cart", cx);
    let worktree = rig.home.join("shop-wt-feat-cart");
    let (title, folder) = rig.reads(cx, |it| {
        let tab = it.tabs().selected().unwrap();
        (tab.title().to_owned(), tab.directory.clone().unwrap())
    });
    assert_eq!(title, "feat/cart");
    assert_same(&folder, &worktree);
    until(cx, "the agent runs", |_| rig.has("claude.where"));
    assert!(worktree.join("ready").is_file());
    assert_same(rig.says("claude.where").trim(), &worktree);
    until(cx, "it has its task", |_| rig.has("claude.said"));
    assert_eq!(rig.says("claude.said"), "Fix the cart");
    assert!(rig.reads(cx, |it| it.question().is_none()));
    until(cx, "it is kept", |_| !rig.editing.began.all().is_empty());
    let task = rig.editing.began.all().remove(0);
    assert_same(&task.worktree, &worktree);
    assert_same(&task.repository, &rig.shop);
    assert_eq!((task.base.as_str(), task.text.as_str()), ("main", "Fix the cart"));
    assert_eq!(task.agent, Some(Agent::Claude));
    // The next one begins with the same setup, and from the worktree too it is the
    // repository's.
    let kept = rig.editing.began.files(|it| it.setups.of(&task.repository));
    assert_eq!(kept.command, setup);
}

/// The vault's note of the branch, by the repository the sheet is for.
#[gpui::test]
fn the_sheet_offers_what_the_branchs_note_says(cx: &mut TestAppContext) {
    let rig = Rig::new(cx);
    let vault = rig.home.join("vault");
    std::fs::create_dir_all(vault.join("Branches/shop")).unwrap();
    std::fs::write(vault.join("Branches/shop/fix-tax.md"), "# fix/tax\n\nRound half up.\n")
        .unwrap();
    rig.editing.notes.update(cx, |it, cx| it.choose(&vault, cx));
    cx.run_until_parked();
    rig.inside(cx).dispatch_action(NewTaskCommand);
    until(cx, "the sheet", |cx| rig.reads(cx, Workspace::has_sheet));
    rig.inside(cx).simulate_input("fix/tax");
    until(cx, "it is offered", |cx| {
        cx.executor().advance_clock(Duration::from_millis(100));
        rig.inside(cx).debug_bounds("from the note").is_some()
    });
}

/// A setup that failed starts nothing by itself.
#[gpui::test]
fn after_a_setup_that_failed_the_person_decides(cx: &mut TestAppContext) {
    let rig = Rig::new(cx);
    rig.asks_for("fix/one", LINES.fails, "", cx);
    let question = rig.question(cx);
    assert_eq!(question.title, "Claude Code isn’t started yet.");
    assert_eq!(question.words, format!("The setup ended with 1: {}", LINES.fails));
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

/// A shell that doesn't say when the setup is over: the person looks at it. Nor does
/// anybody know how to type an agent's line into this one, so the pane says that the agent
/// wasn't started, and what it was to do is never typed at the shell.
#[gpui::test]
fn a_shell_that_says_nothing_is_left_to_the_person(cx: &mut TestAppContext) {
    let rig = Rig::with(SAYS_NOTHING, cx);
    rig.asks_for("fix/quiet", "echo it> ready", "Fix the cart", cx);
    let question = rig.question(cx);
    assert_eq!(question.title, "Claude Code isn’t started yet.");
    let says = "This shell doesn’t say when the setup is done. Look at it first: echo it> ready";
    assert_eq!(question.words, says);
    until(cx, "the setup ran", |_| rig.has("shop-wt-fix-quiet/ready"));
    rig.answers(0, cx);
    let pane = rig.reads(cx, |it| it.front_terminal().unwrap().clone());
    let word = |cx: &mut TestAppContext| {
        let says = rig.editing.agents.read_with(cx, |it, _| it.says_of(&pane));
        says.bar.first().map(|it| (it.word.to_string(), it.says.to_string()))
    };
    until(cx, "it says why", |cx| word(cx).is_some_and(|it| it.0.contains("wasn’t started")));
    let (word, says) = word(cx).unwrap();
    assert_eq!(word, "Claude Code wasn’t started");
    assert!(says.starts_with("Overterm doesn’t know how to type its line into "), "{says}");
    for _ in 0..400 {
        cx.executor().advance_clock(Duration::from_millis(200));
        cx.run_until_parked();
    }
    assert!(!pane.read_with(cx, |it, _| it.text().contains("Fix the cart")));
    assert!(!rig.has("claude.where"));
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

const LINED: &str = "Fix the cart:\n\n- its sum\n- its test";

/// Several lines go as one paste, and Return behind them.
#[cfg(unix)]
#[gpui::test]
fn a_task_keeps_its_lines(cx: &mut TestAppContext) {
    let rig = Rig::new(cx);
    std::fs::write(rig.home.join("pastes"), "").unwrap();
    rig.asks_for("fix/lines", "", LINED, cx);
    until(cx, "it has its task", |_| rig.has("claude.said"));
    assert_eq!(rig.says("claude.said"), format!("\u{1b}[200~{LINED}\u{1b}[201~\n"));
    assert_eq!(rig.editing.began.all()[0].text, LINED);
}

/// One that begins slowly shows nothing of its own at first: what it asks then isn't
/// answered by the task.
#[cfg(unix)]
#[gpui::test]
fn a_slow_agents_question_is_not_answered(cx: &mut TestAppContext) {
    let rig = Rig::new(cx);
    let agent = rig.home.join("bin/claude");
    let slow = AGENT.replacen("pwd >", "sleep 1\npwd >", 1);
    std::fs::write(&agent, slow).unwrap();
    std::fs::write(rig.home.join("asks"), "").unwrap();
    rig.asks_for("fix/slow", "", "Fix the cart", cx);
    let pane = rig.reads(cx, |it| it.front_terminal().unwrap().clone());
    until(cx, "it asks", |cx| pane.read_with(cx, |it, _| it.text().contains("Esc to cancel")));
    // It has seen that by the time the person answers.
    for _ in 0..10 {
        cx.executor().advance_clock(Duration::from_millis(200));
        cx.run_until_parked();
    }
    assert!(!pane.read_with(cx, |it, _| it.text().contains("Fix the cart")));
    rig.inside(cx).simulate_keystrokes("enter");
    until(cx, "it has its task", |_| rig.has("claude.said"));
    assert_eq!(
        (rig.says("claude.answer"), rig.says("claude.said")),
        (String::new(), "Fix the cart".into())
    );
}

/// To one that takes no paste as one each line would be sent by itself: nothing is typed,
/// and the person gets it to paste where he likes.
#[gpui::test]
fn lines_arent_sent_one_by_one(cx: &mut TestAppContext) {
    let rig = Rig::new(cx);
    rig.asks_for("fix/lines", "", LINED, cx);
    let question = rig.question(cx);
    let stands = rig.stands(cx);
    assert_eq!(question.title, "The task wasn’t sent to Claude Code.", "{stands}");
    let is_by_lines = question.words.starts_with("It takes only one line at a time");
    assert!(is_by_lines, "{question:?}\n{stands}");
    let pane = rig.reads(cx, |it| it.front_terminal().unwrap().clone());
    assert!(!pane.read_with(cx, |it, _| it.text().contains("its sum")));
    rig.answers(0, cx);
    let copied = rig.window.read_with(cx, |it, cx| it.copied(cx)).unwrap();
    assert_eq!(copied.as_deref(), Some(LINED));
    assert!(!rig.has("claude.said"));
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
#[cfg(unix)]
const TERRAFORM: &str = r#"#!/bin/sh
here=${0%/*}
case "$1" in init)
  { pwd; echo "$*"; } > "$here/asked"
  mv "$here/asked" "$here/init"
  # Not for ever: a test that failed never says so.
  left=3000
  while [ ! -e "$here/go" ] && [ $left -gt 0 ]; do sleep 0.02; left=$((left - 1)); done ;;
esac
"#;

/// The agent may ask for a validate at once: what that needs is there first.
#[cfg(unix)]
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

/// A list of everything has a row for each preset, which opens the sheet with it.
#[gpui::test]
fn a_preset_is_a_row_that_opens_the_sheet(cx: &mut TestAppContext) {
    use overterm_window::RowKind;
    let rig = Rig::new(cx);
    let mut preset = Preset::new("Hot fix");
    (preset.base, preset.command) = ("main".into(), "make".into());
    // Kept under the repository as git names it, which is how its rows find it: on
    // Windows that isn't what canonicalize says (`\\?\C:\…`).
    let launch = &rig.editing.launch;
    let git = Git::new(&launch.processes, &launch.platform.environment()).unwrap();
    let (repository, _) = main_checkout(&git, &rig.shop).unwrap();
    rig.editing.began.presets(&repository, |it| it.save(&repository, &preset)).unwrap();
    let rows = rig.window.update(cx, |it, window, cx| it.ask_rows(window, cx)).unwrap();
    let mut read = Vec::new();
    for reading in rows.reading {
        read.extend(cx.foreground_executor().block_test(reading));
    }
    let of = |kind| read.iter().filter(move |it| it.kind == kind).collect::<Vec<_>>();
    assert_eq!(of(RowKind::Checkout).len(), 1, "the repository's own");
    let [row] = of(RowKind::Preset)[..] else { panic!("one preset") };
    assert_eq!(&*row.title, "New Task: Hot fix");
    assert_eq!(row.detail.as_deref(), Some("Shell only · from main · runs make"));
    rig.window.update(cx, |_, window, cx| row.run(window, cx)).unwrap();
    until(cx, "the sheet", |cx| rig.reads(cx, Workspace::has_sheet));
    let mut inside = rig.inside(cx);
    inside.simulate_input("fix/hot");
    inside.simulate_keystrokes("enter");
    until(cx, "it is made", |cx| !rig.reads(cx, Workspace::has_sheet));
    // The preset's setup ran in it, though nobody typed one.
    until(cx, "it is kept", |_| !rig.editing.began.all().is_empty());
    let task = rig.editing.began.all().remove(0);
    assert_eq!((task.base.as_str(), task.agent), ("main", None));
}

/// The board has no place of its own among the panels: the page that has it hands them on.
#[gpui::test]
fn a_task_is_a_row_of_the_window(cx: &mut TestAppContext) {
    use overterm_window::RowKind;
    let rig = Rig::new(cx);
    let worktree = rig.begun("cart");
    let rows = rig.window.update(cx, |it, window, cx| it.ask_rows(window, cx)).unwrap();
    let mut read = Vec::new();
    for reading in rows.reading {
        read.extend(cx.foreground_executor().block_test(reading));
    }
    let tasks: Vec<_> = read.iter().filter(|it| it.kind == RowKind::Task).collect();
    let [row] = tasks[..] else { panic!("one task") };
    let name = worktree.file_name().unwrap().to_str().unwrap();
    assert!(row.id.starts_with("task:") && row.id.ends_with(name), "{}", row.id);
}

/// Every menu's line that can be chosen, once, and none that puts the app away.
#[gpui::test]
fn the_commands_are_rows(cx: &mut TestAppContext) {
    let rig = Rig::new(cx);
    let rows = rig.window.update(cx, |it, window, cx| it.ask_rows(window, cx)).unwrap();
    let mut ids: Vec<&str> = rows.at_hand.iter().map(|it| it.id.as_str()).collect();
    for id in ["tasks.new", "tabs.new", "splits.right", "files.show", "activity.freePort"] {
        assert!(ids.contains(&id), "{id}: {ids:?}");
    }
    for name in ["Quit Overterm", "Hide Overterm", "Undo", "Copy", "Paste"] {
        assert!(rows.at_hand.iter().all(|it| &*it.title != name), "{name}");
    }
    let count = ids.len();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), count);
}
