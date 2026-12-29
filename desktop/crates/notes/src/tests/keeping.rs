//! What is put into a note from elsewhere, and a branch's note.

use std::path::{Path, PathBuf};
use std::process::Command;

use gpui::{Modifiers, TestAppContext};
use overterm_platform::Folder;
use overterm_window::{Panel as _, Selected};

use super::stage::{Stage, put, stage, unchosen, wishes};
use crate::panel::NotesPanel;
use crate::quick::To;

const DAILY: (&str, &str) =
    (".obsidian/daily-notes.json", r#"{"folder":"Days","format":"YYYY-MM-DD"}"#);

/// A checkout named `shop`, on `branch`, with a file of it in front.
struct Shop(tempfile::TempDir);

impl Shop {
    fn new(stage: &mut Stage, branch: &str) -> Self {
        let it = Self(tempfile::tempdir().unwrap());
        put(it.0.path(), "shop/main.rs", "");
        it.git(stage, &["init", "--quiet", &format!("--initial-branch={branch}")]);
        let file = it.top().join("main.rs");
        stage.window(|it, window, cx| it.open_file(&file, window, cx));
        it
    }

    fn top(&self) -> PathBuf {
        self.0.path().canonicalize().unwrap().join("shop")
    }

    /// With nobody's settings of git.
    fn git(&self, stage: &mut Stage, arguments: &[&str]) {
        let platform = stage.hub.read_with(&stage.cx, |it, _| it.platform.clone());
        let home = platform.folders().path(Folder::Home);
        let ended = Command::new("git")
            .args(["-c", "user.name=Nobody", "-c", "user.email=nobody@example.invalid"])
            .args(arguments)
            .current_dir(self.top())
            .env("GIT_CONFIG_GLOBAL", home.join("no-config"))
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("HOME", home)
            .status();
        assert!(ended.unwrap().success());
    }
}

fn today(stage: &Stage) -> String {
    let days = stage.top().join("Days");
    let mut all = std::fs::read_dir(&days).into_iter().flatten();
    let day = all.next().map(|it| it.unwrap().file_name().into_string().unwrap());
    day.map(|it| stage.says(&format!("Days/{it}"))).unwrap_or_default()
}

fn asks(stage: &mut Stage) {
    stage.panel(|it, window, cx| it.ask_quick(window, cx));
    stage.until("the field is up", |it| it.cx.debug_bounds("quick note").is_some());
}

fn presses(stage: &mut Stage, name: &'static str) {
    let at = stage.cx.debug_bounds(name).unwrap().center();
    stage.cx.simulate_click(at, Modifiers::none());
}

fn takes(stage: &mut Stage) -> Option<&'static str> {
    let panel = NotesPanel(stage.panel(|_, _, cx| cx.entity()));
    stage.window(|_, _, cx| panel.takes_text(cx))
}

/// A line without the time in it.
fn untimed(text: &str) -> Vec<String> {
    let line = |line: &str| match line.strip_prefix("#### ") {
        Some(rest) => format!("####{}", &rest[5..]),
        None => line.to_owned(),
    };
    text.lines().filter(|it| !it.is_empty()).map(line).collect()
}

#[gpui::test]
fn a_quick_line_goes_under_its_time_in_todays_note(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &[DAILY]);
    let shop = Shop::new(&mut stage, "fix/tax");
    // As git says it, on Windows too.
    let top = overterm_platform::real_path(&shop.top()).unwrap();
    let shown = top.to_string_lossy().replace('\\', "/");
    let front = stage.window(|it, _, cx| it.front_item().map(|it| it.file(cx)));
    asks(&mut stage);
    // The keyboard is in it at once.
    stage.cx.simulate_input("call the bank");
    stage.cx.simulate_keystrokes("enter");
    stage.until("it is put away", |it| it.panel(|it, _, _| it.quick.is_none()));
    let heading = format!("#### — {shown} (fix/tax)");
    assert_eq!(untimed(&today(&stage)), [heading.clone(), "- call the bank".into()]);
    // The note isn't opened for it.
    assert_eq!(stage.window(|it, _, cx| it.front_item().map(|it| it.file(cx))), front);
    assert!(stage.cx.debug_bounds("quick note").is_none());

    // A task, and it is one the next time too.
    asks(&mut stage);
    presses(&mut stage, "quick task");
    stage.cx.simulate_input("and the tax");
    stage.cx.simulate_keystrokes("enter");
    stage.until("it is written", |it| today(it).contains("- [ ] and the tax"));
    stage.until("it is put away", |it| it.panel(|it, _, _| it.quick.is_none()));
    asks(&mut stage);
    assert!(stage.panel(|it, _, cx| it.quick.as_ref().unwrap().0.read(cx).choice.is_task));
    // An empty line is none, and so is one left with Escape.
    let before = today(&stage);
    stage.cx.simulate_keystrokes("enter");
    stage.until("it is put away", |it| it.panel(|it, _, _| it.quick.is_none()));
    asks(&mut stage);
    stage.cx.simulate_input("never mind");
    stage.cx.simulate_keystrokes("escape");
    stage.until("it is put away", |it| it.panel(|it, _, _| it.quick.is_none()));
    assert_eq!(today(&stage), before);
}

#[gpui::test]
fn a_quick_line_goes_into_the_branchs_note(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &[DAILY]);
    let _shop = Shop::new(&mut stage, "fix/tax");
    asks(&mut stage);
    presses(&mut stage, "quick Branch Note");
    stage.cx.simulate_input("rounds half up");
    stage.cx.simulate_keystrokes("enter");
    stage.until("it is put away", |it| it.panel(|it, _, _| it.quick.is_none()));
    let note = stage.says("Branches/shop/fix-tax.md");
    assert!(note.contains("# fix/tax\n"), "{note}");
    let lines = untimed(&note);
    assert_eq!(lines[lines.len() - 2..], ["####", "- rounds half up"]);
    assert_eq!(today(&stage), "");

    // In a tab of no checkout there is only today's.
    let plain = tempfile::tempdir().unwrap();
    put(plain.path(), "a.txt", "");
    stage.window(|it, window, cx| it.open_file(&plain.path().join("a.txt"), window, cx));
    asks(&mut stage);
    stage.until("it is today's", |it| {
        it.panel(|it, _, cx| it.quick.as_ref().unwrap().0.read(cx).choice.to == To::Today)
    });
}

/// Put into what the person has open and hasn't saved, and not under it.
#[gpui::test]
fn it_goes_into_the_open_text(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &[DAILY]);
    stage.panel(|it, window, cx| it.open_daily(window, cx));
    stage.until("it is open", |it| it.front().is_some());
    let day = stage.front().unwrap();
    stage.until("it is listed", |it| {
        it.panel(|it, _, cx| it.book().unwrap().read(cx).index.note(&day).is_some())
    });
    stage.leave_unsaved(true);
    let file = stage.top().join(&day).canonicalize().unwrap();
    stage.open.borrow_mut().insert(file, "typed\n".into());
    asks(&mut stage);
    stage.cx.simulate_input("one more");
    stage.cx.simulate_keystrokes("enter");
    stage.until("it is put away", |it| it.panel(|it, _, _| it.quick.is_none()));
    let typed = stage.typed(&day);
    assert!(typed.starts_with("typed\n") && typed.ends_with("- one more\n"), "{typed}");
    assert_eq!(stage.says(&day), "");
}

/// Also while the panel isn't on screen, where a problem is in the window's corner.
#[gpui::test]
fn a_branchs_note_is_made_once_and_opened(cx: &mut TestAppContext) {
    let template = ("Templates/Branch.md", "{{repo}} on {{branch}}\n");
    let mut stage = stage(cx, &[template]);
    let mut wishes = wishes(stage.top());
    wishes.branch_template = "Templates/Branch".into();
    stage.hub.clone().update(&mut stage.cx, |it, cx| it.set(wishes, cx));
    let shop = Shop::new(&mut stage, "fix/tax");
    let opens = |stage: &mut Stage| {
        stage.panel(|it, window, cx| it.open_branch_note(window, cx));
        stage.until("it is open", |it| it.front().as_deref() == Some("Branches/shop/fix-tax.md"));
    };
    opens(&mut stage);
    assert_eq!(stage.says("Branches/shop/fix-tax.md"), "shop on fix/tax\n");
    put(stage.top(), "Branches/shop/fix-tax.md", "mine");
    let back = |stage: &mut Stage, shop: &Path| {
        let file = shop.join("main.rs");
        stage.window(|it, window, cx| it.open_file(&file, window, cx));
    };
    back(&mut stage, &shop.top());
    opens(&mut stage);
    assert_eq!(stage.says("Branches/shop/fix-tax.md"), "mine");

    back(&mut stage, &shop.top());
    shop.git(&mut stage, &["commit", "--quiet", "--allow-empty", "--message=one"]);
    shop.git(&mut stage, &["checkout", "--quiet", "--detach"]);
    stage.panel(|it, window, cx| it.open_branch_note(window, cx));
    stage.until("it is said", |it| it.panel(|it, _, _| it.failed.is_some()));
    let said = stage.panel(|it, _, _| it.failed.clone()).unwrap();
    assert!(said.starts_with("“shop” isn’t on a branch"), "{said}");
}

/// Under its command, with no token of it, and nothing opened.
#[gpui::test]
fn what_a_terminal_printed_goes_to_todays_note(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &[DAILY]);
    assert_eq!(takes(&mut stage), Some("To Note"));
    let token = format!("ghp_{}", "a1B2c3D4e5F6".repeat(3));
    let what = Selected {
        text: format!("two\nlines {token}\n"),
        command: Some("make".into()),
        folder: Some("/x/shop".into()),
    };
    let panel = NotesPanel(stage.panel(|_, _, cx| cx.entity()));
    stage.window(|_, window, cx| {
        panel.take_text(what, window, cx);
    });
    stage.until("it is written", |it| !today(it).is_empty());
    let note = today(&stage);
    assert_eq!(untimed(&note)[..3], ["#### — `make` in /x/shop", "```", "two"]);
    assert!(note.contains("\nlines ") && !note.contains(&token), "{note}");
    assert_eq!(stage.front(), None);

    // A file is in front, and no terminal.
    let _shop = Shop::new(&mut stage, "main");
    stage.panel(|it, window, cx| it.keep_output(window, cx));
    assert_eq!(
        stage.panel(|it, _, _| it.failed.clone()).unwrap(),
        "There is no terminal in front."
    );
}

/// With no vault there is nowhere for it: the panel is what is shown.
#[gpui::test]
fn without_a_vault_nothing_is_asked(cx: &mut TestAppContext) {
    let mut stage = unchosen(cx, &[]);
    stage.panel(|it, window, cx| it.ask_quick(window, cx));
    assert!(stage.panel(|it, _, _| it.quick.is_none()));
    assert!(stage.cx.debug_bounds("choose vault").is_some());
    assert_eq!(takes(&mut stage), None);
}
