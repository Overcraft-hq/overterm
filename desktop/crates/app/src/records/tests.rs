//! Checkpoints in a repository of the test's own, and the view of them in a window. The
//! agents are only told of; the logs are made up, in a home of the test's own.

use std::process::Command;
use std::time::Instant;

use gpui::{Modifiers, TestAppContext, VisualTestContext, WindowHandle};
use overterm_checkpoints_view::CHECKPOINTS;
use overterm_window::Host as _;

use super::*;
use crate::editing::Editing;
use crate::host::{First, workspace};

struct Rig {
    editing: Editing,
    window: WindowHandle<Workspace>,
    shop: PathBuf,
}

#[track_caller]
fn until(cx: &mut TestAppContext, what: &str, is_so: impl FnMut(&mut TestAppContext) -> bool) {
    until_told(cx, what, is_so, |_| String::new());
}

/// As `until`, with what is there when it gives up.
#[track_caller]
fn until_told(
    cx: &mut TestAppContext,
    what: &str,
    mut is_so: impl FnMut(&mut TestAppContext) -> bool,
    tell: impl Fn(&mut TestAppContext) -> String,
) {
    let begun = Instant::now();
    while !is_so(cx) {
        if begun.elapsed() >= Duration::from_secs(60) {
            panic!("never: {what}{}", tell(cx));
        }
        std::thread::sleep(Duration::from_millis(5));
        cx.executor().advance_clock(Duration::from_millis(20));
        cx.run_until_parked();
    }
}

fn git(folder: &Path, arguments: &[&str]) -> String {
    let mut git = Command::new("git");
    git.args(["-c", "user.name=Somebody", "-c", "user.email=somebody@example.test"]);
    git.args(["-c", "commit.gpgsign=false"]).args(arguments).current_dir(folder);
    git.env("GIT_CONFIG_GLOBAL", folder.join("none")).env("GIT_CONFIG_NOSYSTEM", "1");
    let said = git.output().unwrap();
    assert!(said.status.success(), "git {arguments:?}");
    String::from_utf8(said.stdout).unwrap()
}

impl Rig {
    fn new(settings: Option<&str>, cx: &mut TestAppContext) -> Self {
        cx.executor().allow_parking();
        cx.update(overterm_editor::init);
        let editing = cx.update(|cx| Editing::isolated_with(settings, cx));
        let home = editing.launch.platform.folders().path(Folder::Home).to_owned();
        // As git says it, where the way to it is through a link.
        #[cfg(unix)]
        let home = home.canonicalize().unwrap();
        let shop = home.join("shop");
        std::fs::create_dir_all(&shop).unwrap();
        git(&shop, &["init", "-q", "-b", "main"]);
        std::fs::write(shop.join("cart.txt"), "one\n").unwrap();
        git(&shop, &["add", "--all"]);
        git(&shop, &["commit", "-q", "-m", "first"]);
        let first = First::File(shop.join("cart.txt"));
        let window = cx.add_window(|window, cx| workspace(&editing, first, window, cx));
        window.update(cx, |_, window, _| window.activate_window()).unwrap();
        cx.run_until_parked();
        Self { editing, window, shop }
    }

    fn at(&self, moment: Moment, cx: &mut TestAppContext) {
        let (host, shop) = (self.editing.clone(), self.shop.clone());
        self.window
            .update(cx, |_, _, cx| host.agent_is_at(moment, Agent::Claude, &shop, cx))
            .unwrap();
    }

    fn keeps(&self, moment: Moment, cx: &mut TestAppContext) {
        self.at(moment, cx);
        until(cx, "it is kept", |cx| !self.editing.records.read_with(cx, |it, _| it.is_taking()));
    }

    fn all(&self, cx: &mut TestAppContext) -> Vec<Checkpoint> {
        let kept = self.editing.records.read_with(cx, |it, _| it.checkpoints.clone()).unwrap();
        kept.list(&self.shop, &Cancel::new()).unwrap()
    }

    fn writes(&self, name: &str, text: &str) {
        std::fs::write(self.shop.join(name), text).unwrap();
    }

    fn says(&self, name: &str) -> String {
        std::fs::read_to_string(self.shop.join(name)).unwrap_or_else(|_| "(none)".into())
    }

    fn shown(&self) -> Shown {
        Shown(self.editing.records.clone())
    }

    /// What a task comes to, for which a thread works.
    fn waits<R: 'static>(&self, task: Task<R>, cx: &mut TestAppContext) -> R {
        let done = std::rc::Rc::new(std::cell::RefCell::new(None));
        let tell = done.clone();
        cx.update(|cx| {
            cx.spawn(async move |_| {
                let come = task.await;
                tell.replace(Some(come));
            })
            .detach();
        });
        until(cx, "an answer", |_| done.borrow().is_some());
        done.take().unwrap()
    }

    fn read(&self, cx: &mut TestAppContext) -> Read {
        let task = cx.update(|cx| self.shown().read(self.shop.clone(), None, cx));
        self.waits(task, cx)
    }

    fn corner(&self, cx: &mut TestAppContext) -> Option<String> {
        self.window.update(cx, |it, _, _| it.corner_words().map(|it| it.to_string())).unwrap()
    }

    /// Each prompt's title and words, once it is there.
    #[track_caller]
    fn asked(&self, cx: &mut TestAppContext) -> (String, String) {
        until(cx, "a question", |cx| cx.has_pending_prompt());
        cx.pending_prompt().unwrap()
    }

    fn restores(&self, cx: &mut TestAppContext) {
        let to = self.read(cx).since.unwrap().one.clone();
        let (shown, shop) = (self.shown(), self.shop.clone());
        let does = Does::Restore(Box::new(to));
        self.window.update(cx, |_, window, cx| shown.does(does, shop, window, cx)).unwrap();
    }
}

#[gpui::test]
fn a_turns_end_is_kept_beside_the_repository(cx: &mut TestAppContext) {
    let rig = Rig::new(None, cx);
    let before = git(&rig.shop, &["for-each-ref"]);
    let note = rig.read(cx).note.unwrap();
    assert_eq!(note, "No checkpoints yet: one is taken when an agent’s turn ends here.");
    rig.keeps(Moment::TurnEnded, cx);
    // Nothing is new: the same one.
    rig.keeps(Moment::BeforePrompt, cx);
    assert_eq!(rig.all(cx).len(), 1);
    rig.writes("tax.txt", "new\n");
    rig.keeps(Moment::BeforePrompt, cx);
    let all = rig.all(cx);
    let titles: Vec<String> = all.iter().map(Checkpoint::title).collect();
    assert_eq!(titles, ["Before a prompt", "After turn 1"]);
    assert_eq!(all[0].agent.as_deref(), Some("Claude"));
    // The person's git knows nothing of it.
    assert_eq!(git(&rig.shop, &["for-each-ref"]), before);
    assert_eq!(git(&rig.shop, &["status", "--porcelain"]), "?? tax.txt\n");
}

/// While git is at one, what comes is one more at most, and a turn isn't lost for a prompt.
#[gpui::test]
fn many_moments_at_once_are_two(cx: &mut TestAppContext) {
    let rig = Rig::new(None, cx);
    rig.at(Moment::BeforePrompt, cx);
    for moment in [Moment::TurnEnded, Moment::BeforePrompt, Moment::BeforePrompt] {
        rig.at(moment, cx);
    }
    let next = rig.editing.records.read_with(cx, |it, _| it.taking[&rig.shop]);
    assert_eq!(next, Some((Reason::TurnEnded, Agent::Claude)));
    rig.keeps(Moment::BeforePrompt, cx);
    assert_eq!(rig.all(cx).len(), 1);
}

#[gpui::test]
fn who_doesnt_want_them_has_none(cx: &mut TestAppContext) {
    let rig = Rig::new(Some(r#"{"agents.checkpoints": false}"#), cx);
    rig.keeps(Moment::TurnEnded, cx);
    assert!(rig.all(cx).is_empty());
    let note = rig.read(cx).note.unwrap();
    assert_eq!(note, "Checkpoints are off: Settings ▸ Agents ▸ Checkpoints.");
}

/// Git's own lock: the person's git is at work there.
#[gpui::test]
fn why_one_wasnt_taken_is_said(cx: &mut TestAppContext) {
    let rig = Rig::new(None, cx);
    rig.keeps(Moment::TurnEnded, cx);
    let lock = rig.shop.join(".git/index.lock");
    std::fs::write(&lock, "").unwrap();
    rig.keeps(Moment::TurnEnded, cx);
    std::fs::remove_file(&lock).unwrap();
    let read = rig.read(cx);
    assert_eq!(read.note.as_deref(), Some("Not taken: git is busy in this checkout"));
    assert!(read.since.is_some());
    rig.keeps(Moment::TurnEnded, cx);
    assert_eq!(rig.read(cx).note, None);
}

#[gpui::test]
fn the_way_back_is_asked_about_and_can_be_undone(cx: &mut TestAppContext) {
    let rig = Rig::new(None, cx);
    rig.keeps(Moment::TurnEnded, cx);
    rig.writes("cart.txt", "two\n");
    rig.writes("new.txt", "made\n");
    rig.restores(cx);
    let (title, detail) = rig.asked(cx);
    assert_eq!(title, "Restore the checkout to “After turn 1”?");
    assert!(detail.contains("• new.txt: ") && detail.contains("• cart.txt: "), "{detail}");
    cx.simulate_prompt_answer("Cancel");
    cx.run_until_parked();
    assert_eq!((rig.says("cart.txt"), rig.says("new.txt")), ("two\n".into(), "made\n".into()));

    rig.restores(cx);
    rig.asked(cx);
    // Made while the question stood: nobody was asked about it.
    rig.writes("more.txt", "later\n");
    cx.simulate_prompt_answer("Restore");
    let (_, detail) = rig.asked(cx);
    assert!(detail.starts_with("The checkout changed since you were asked."), "{detail}");
    assert!(detail.contains("more.txt"), "{detail}");
    assert_eq!(rig.says("cart.txt"), "two\n");
    cx.simulate_prompt_answer("Restore");
    until(cx, "it says so", |cx| rig.corner(cx).is_some());
    assert_eq!(rig.corner(cx).unwrap(), "1 file restored, 2 removed.");
    assert_eq!((rig.says("cart.txt"), rig.says("new.txt")), ("one\n".into(), "(none)".into()));

    // The one that undoes it is the first that differs.
    let since = rig.read(cx).since.unwrap();
    assert_eq!(since.one.title(), "Before Restore");
    rig.restores(cx);
    rig.asked(cx);
    cx.simulate_prompt_answer("Restore");
    let tell = |cx: &mut TestAppContext| {
        format!("; the corner says {:?}, asked {:?}", rig.corner(cx), cx.pending_prompt())
    };
    until_told(cx, "all is there again", |_| rig.says("more.txt") == "later\n", tell);
    assert_eq!((rig.says("cart.txt"), rig.says("new.txt")), ("two\n".into(), "made\n".into()));
}

/// What an editor has and the disk hasn't is in no checkpoint.
#[gpui::test]
fn text_that_isnt_saved_stops_it(cx: &mut TestAppContext) {
    let rig = Rig::new(None, cx);
    rig.keeps(Moment::TurnEnded, cx);
    rig.writes("cart.txt", "two\n");
    let document = rig
        .window
        .update(cx, |it, _, _| crate::host::document_of(it.front_item().unwrap()).unwrap())
        .unwrap();
    until(cx, "the file is read", |cx| {
        let editor = document.read_with(cx, |it, _| it.editor().cloned());
        editor.is_some_and(|it| it.read_with(cx, |it, _| !it.is_reading()))
    });
    let mut inside = VisualTestContext::from_window(rig.window.into(), cx);
    inside.simulate_input("typed");
    rig.restores(cx);
    rig.asked(cx);
    cx.simulate_prompt_answer("Restore");
    until(cx, "it says so", |cx| rig.corner(cx).is_some());
    let words = rig.corner(cx).unwrap();
    assert!(words.contains("cart.txt has changes that aren't saved."), "{words}");
    assert_eq!(rig.says("cart.txt"), "two\n");
}

/// As Claude Code writes one down, in the test's own home.
#[gpui::test]
fn the_view_says_what_changed_and_why(cx: &mut TestAppContext) {
    let rig = Rig::new(None, cx);
    rig.keeps(Moment::TurnEnded, cx);
    rig.writes("cart.txt", "two\n");
    let file = rig.shop.join("cart.txt").display().to_string();
    let folder = rig.shop.display().to_string();
    let line = |role: &str, content: serde_json::Value| {
        serde_json::json!({"type": role, "cwd": folder, "timestamp": Timestamp::now().to_string(),
            "message": {"role": role, "content": content}})
        .to_string()
    };
    let input = serde_json::json!({"file_path": file, "old_string": "one", "new_string": "two"});
    let call =
        serde_json::json!([{"type": "tool_use", "id": "t1", "name": "Edit", "input": input}]);
    let done = serde_json::json!([{"type": "tool_result", "tool_use_id": "t1", "content": "ok"}]);
    let said = serde_json::json!([{"type": "text", "text": "The cart counts two."}]);
    let lines = [
        line("user", "Fix the cart".into()),
        line("assistant", said),
        line("assistant", call),
        line("user", done),
    ];
    let home = rig.editing.launch.platform.folders().path(Folder::Home).to_owned();
    let letters = |it: char| if it.is_ascii_alphanumeric() { it } else { '-' };
    let project =
        home.join(".claude/projects").join(folder.chars().map(letters).collect::<String>());
    std::fs::create_dir_all(&project).unwrap();
    let log = project.join("0199a1b2-0000-7000-8000-000000000001.jsonl");
    std::fs::write(log, lines.join("\n") + "\n").unwrap();

    let since = rig.read(cx).since.unwrap();
    assert_eq!(since.files.len(), 1);
    let task = cx.update(|cx| rig.shown().why(rig.shop.clone(), since.clone(), cx));
    let why = rig.waits(task, cx);
    let edits = &why.edits["cart.txt"];
    assert_eq!(edits[0].reason.text, "The cart counts two.");
    let file = since.files[0].clone();
    let task = cx.update(|cx| rig.shown().diff(rig.shop.clone(), since, file, cx));
    assert_ne!(rig.waits(task, cx).unwrap(), Diff::default());

    // In the window, by its key's action.
    rig.window.update(cx, |it, window, cx| it.show_panel(CHECKPOINTS.id, window, cx)).unwrap();
    let mut inside = VisualTestContext::from_window(rig.window.into(), cx);
    until(cx, "the file is listed", |_| {
        inside.update(|window, _| window.refresh());
        inside.run_until_parked();
        inside.debug_bounds("changed cart.txt").is_some()
    });
    let at = inside.debug_bounds("Restore…").unwrap().center();
    inside.simulate_click(at, Modifiers::none());
    rig.asked(cx);
    cx.simulate_prompt_answer("Cancel");
}
