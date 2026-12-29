//! The reading view as its owner has it, without a page: what it is handed, and
//! what its messages do.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use gpui::{Entity, TestAppContext, VisualTestContext};

use super::stage::{Stage, stage, wishes};
use crate::finding::{bind_keys, finds};
use crate::hub::Wishes;
use crate::reader::{Reader, ReaderEvent};

struct Reading {
    stage: Stage,
    reader: Entity<Reader>,
    window: VisualTestContext,
    said: Rc<RefCell<Vec<ReaderEvent>>>,
}

impl Reading {
    fn new(cx: &mut TestAppContext, files: &[(&str, &str)], path: &str) -> Self {
        let stage = stage(cx, files);
        let (hub, file) = (stage.hub.clone(), stage.top().join(path));
        let window = cx.add_window(|window, cx| {
            Reader::new(hub, file, crate::ReaderLook::default(), window, cx)
        });
        let reader = window.root(cx).unwrap();
        let said = Rc::new(RefCell::new(Vec::new()));
        let hears = said.clone();
        cx.update(|cx| {
            cx.subscribe(&reader, move |_, it: &ReaderEvent, _| hears.borrow_mut().push(it.clone()))
        })
        .detach();
        let window = VisualTestContext::from_window(window.into(), cx);
        Self { stage, reader, window, said }
    }

    fn with<R>(
        &mut self,
        does: impl FnOnce(&mut Reader, &mut gpui::Window, &mut gpui::Context<Reader>) -> R,
    ) -> R {
        let reader = self.reader.clone();
        let done = self.window.update(|w, cx| reader.update(cx, |it, cx| does(it, w, cx)));
        self.window.run_until_parked();
        done
    }

    fn hear(&mut self, said: &str) {
        self.with(|it, _, cx| it.heard(said, cx));
    }

    /// The last thing the page was to do.
    fn until_run(&mut self, what: &str) -> String {
        let reader = self.reader.clone();
        let mut found = None;
        self.stage.until(what, |it| {
            let ran = reader.read_with(&it.cx, |it, _| it.ran.last().cloned());
            found = ran.filter(|it| it.contains(what));
            found.is_some()
        });
        found.unwrap()
    }

    fn told(&mut self) -> Vec<ReaderEvent> {
        self.said.borrow_mut().drain(..).collect()
    }

    fn failed(&mut self) -> Option<String> {
        self.with(|it, _, _| it.failed().map(str::to_owned))
    }
}

const NOTE: &str = "# One\n\n- [ ] a task\n\n[[Other#Two]] [[New]] ![[dot.png]]\n";

/// As it is in the editor, once the page is there, and once only.
#[gpui::test]
fn it_draws_what_the_editor_holds(cx: &mut TestAppContext) {
    let mut it = Reading::new(cx, &[("a/One.md", NOTE), ("Other.md", "# Two\n")], "a/One.md");
    it.with(|it, window, cx| {
        it.set_text(NOTE, cx);
        // Hidden: nothing of the vault is read for it.
        assert!(it.ran.is_empty());
        it.set_hidden(false, window, cx);
    });
    it.hear(r#"{"ready":true}"#);
    let drawn = it.until_run("a task");
    assert!(drawn.starts_with("OT.render({"), "{drawn}");
    assert!(drawn.contains(r#""base":"overterm-note://vault/a/""#), "{drawn}");
    assert!(drawn.contains(r#""path":"Other.md""#), "{drawn}");
    it.with(|it, _, cx| it.set_text(NOTE.replace("a task", "words not saved"), cx));
    it.until_run("words not saved");

    // A place asked for before it is drawn is gone to then.
    it.with(|it, _, cx| it.go_to("Two \"x\"", cx));
    it.hear(r#"{"rendered":true}"#);
    assert_eq!(it.until_run("scroll"), r#"OT.scrollToAnchor("Two \"x\"")"#);
    // WebKit loaded the page anew: the note is drawn again.
    it.hear(r#"{"ready":true}"#);
    it.until_run("words not saved");
    // Remote images only when the settings say so, or one is pressed.
    let ran = it.with(|it, _, _| it.ran.join("\n"));
    assert!(!ran.contains("Remote"));
    let vault = wishes(it.stage.top());
    it.stage
        .hub
        .clone()
        .update(&mut it.window, |it, cx| it.set(Wishes { loads: true, ..vault }, cx));
    it.hear(r#"{"rendered":true}"#);
    it.until_run("OT.loadRemoteImages()");
}

#[gpui::test]
fn a_press_in_it_is_a_link_or_a_task(cx: &mut TestAppContext) {
    let files = [("One.md", NOTE), ("Other.md", "# Two\n"), ("dot.png", ""), ("run.command", "")];
    let mut it = Reading::new(cx, &files, "One.md");
    it.with(|it, window, cx| {
        it.set_text(NOTE, cx);
        it.set_hidden(false, window, cx);
    });
    it.hear(r#"{"ready":true}"#);
    it.until_run("OT.render");
    let top = it.stage.top().to_owned();
    let read = |path: &str, anchor: Option<&str>| {
        let file: PathBuf = top.join(path);
        vec![ReaderEvent::Read { file, anchor: anchor.map(str::to_owned) }]
    };

    it.hear(r#"{"toggleTask":2}"#);
    assert_eq!(it.told(), [ReaderEvent::Tick { line: 2, words: "a task".into() }]);
    it.hear(r#"{"toggleTask":4}"#);
    assert_eq!(it.told(), []);
    assert!(it.failed().unwrap().starts_with("The task is no longer in “One”"));

    it.hear(r#"{"open":"Other","anchor":"Two","newTab":false}"#);
    assert_eq!(it.told(), read("Other.md", Some("Two")));
    assert_eq!(it.failed(), None);
    it.hear(r#"{"open":"dot.png","anchor":null,"markdown":true}"#);
    assert_eq!(it.told(), [ReaderEvent::Open(top.join("dot.png"))]);
    it.hear(r##"{"tag":"#work"}"##);
    assert_eq!(it.told(), [ReaderEvent::Tag("work".into())]);
    // One that nobody wrote yet is made.
    it.hear(r#"{"open":"New","anchor":null}"#);
    let said = it.said.clone();
    it.stage.until("a new note", |_| !said.borrow().is_empty());
    assert_eq!(it.told(), read("New.md", None));
    assert_eq!(it.stage.says("New.md"), "");
    // A picture that isn't there is none to write, nor is a place outside.
    it.hear(r#"{"open":"none.png","anchor":null}"#);
    assert_eq!(it.failed().unwrap(), "“none.png” isn’t in the vault.");
    it.hear(r#"{"open":"../../out","anchor":null,"markdown":true}"#);
    assert_eq!(
        it.failed().unwrap(),
        "“../../out” couldn't be made: “../../out” isn't in the vault."
    );
    // Another program's address, and a file that is a program.
    it.hear(r#"{"external":"vscode://x"}"#);
    assert!(it.failed().unwrap().contains("“vscode”"));
    it.hear(r#"{"external":"HTTPS://a.test/"}"#);
    assert_eq!(it.window.opened_url().as_deref(), Some("HTTPS://a.test/"));
    assert_eq!(it.told(), []);
    it.hear("no JSON");
    assert_eq!(it.told(), []);
}

#[gpui::test]
fn words_are_found_in_it(cx: &mut TestAppContext) {
    let mut it = Reading::new(cx, &[("One.md", NOTE)], "One.md");
    it.with(|it, window, cx| {
        bind_keys(cx);
        it.set_text(NOTE, cx);
        it.set_hidden(false, window, cx);
        window.focus(&it.focus, cx);
    });
    let ran = |it: &mut Reading| it.with(|it, _, _| it.ran.last().cloned().unwrap_or_default());
    let shown =
        |it: &mut Reading| it.with(|it, _, _| it.finding.as_ref().is_some_and(|it| it.is_shown));
    // With nothing looked for yet, the next is asked what.
    it.window.simulate_keystrokes("f3");
    assert!(shown(&mut it));
    it.window.simulate_input("a t");
    assert_eq!(ran(&mut it), finds("a t", true, false));
    it.window.simulate_keystrokes("enter");
    assert_eq!(ran(&mut it), finds("a t", false, false));
    it.window.simulate_keystrokes("shift-enter");
    assert_eq!(ran(&mut it), finds("a t", false, true));
    it.window.simulate_keystrokes("f3");
    assert_eq!(ran(&mut it), finds("a t", false, false));
    let next = it.window.debug_bounds("find previous").unwrap().center();
    it.window.simulate_click(next, gpui::Modifiers::none());
    assert_eq!(ran(&mut it), finds("a t", false, true));
    // Asked again, what is there is typed over.
    it.window.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-f" } else { "ctrl-f" });
    it.window.simulate_input("j");
    assert_eq!(ran(&mut it), finds("j", true, false));
    it.window.simulate_keystrokes("escape");
    assert!(!shown(&mut it));
    assert!(it.with(|it, window, _| it.focus.is_focused(window)));
}
