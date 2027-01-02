//! The reading view as its owner has it, without a page: what it is handed, and
//! what its messages do.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use gpui::{Entity, TestAppContext, VisualTestContext};

use super::stage::{Stage, put, stage, wishes};
use crate::drawn::{Format, Picture};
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

/// Once the page has drawn it as it is now, and not what it showed before.
#[gpui::test]
fn it_is_printed_as_it_is_now(cx: &mut TestAppContext) {
    let mut it = Reading::new(cx, &[("One.md", NOTE)], "One.md");
    let printed = |it: &mut Reading| it.with(|it, _, _| std::mem::take(&mut it.printed));
    it.with(|it, window, cx| {
        it.set_text(NOTE, cx);
        it.set_hidden(false, window, cx);
        it.print(None, cx);
    });
    it.hear(r#"{"ready":true}"#);
    it.until_run("a task");
    assert_eq!(printed(&mut it), []);
    it.hear(r#"{"rendered":true}"#);
    assert_eq!(printed(&mut it), [None]);
    // Once for each time it is asked.
    it.hear(r#"{"rendered":true}"#);
    assert_eq!(printed(&mut it), []);

    let to = Some(PathBuf::from("One.pdf"));
    it.with(|it, _, cx| {
        it.set_text(NOTE.replace("a task", "typed since"), cx);
        it.print(to.clone(), cx);
    });
    it.until_run("typed since");
    assert_eq!(printed(&mut it), []);
    it.hear(r#"{"rendered":true}"#);
    assert_eq!(printed(&mut it), [to]);
    it.with(|it, _, cx| it.print(None, cx));
    assert_eq!(printed(&mut it), [None]);
    // Hidden before it was drawn: not later either.
    it.with(|it, window, cx| {
        it.set_text(NOTE, cx);
        it.print(None, cx);
        it.set_hidden(true, window, cx);
        it.set_hidden(false, window, cx);
    });
    it.until_run("a task");
    it.hear(r#"{"rendered":true}"#);
    assert_eq!(printed(&mut it), []);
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
    // A shell's block is asked about by who has the terminals; it is looked for again, by
    // its line, in the text that there is now.
    it.with(|it, _, cx| it.set_text("a\n```sh\nmake all\n```\n```js\n1\n```\n", cx));
    it.hear(r#"{"runBlock":1}"#);
    assert_eq!(it.told(), [ReaderEvent::Run("make all".into())]);
    it.hear(r#"{"runBlock":4}"#);
    assert_eq!(it.told(), []);
    assert_eq!(it.failed().as_deref(), Some("That block has nothing to run."));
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

/// Its own page, which runs it over the vault anew when a note of that changes.
/// A tab that was closed as it was: nothing says that it is hidden.
#[gpui::test]
fn one_that_is_closed_reads_the_vault_no_more(cx: &mut TestAppContext) {
    let mut it = Reading::new(cx, &[("One.md", NOTE)], "One.md");
    it.with(|it, window, cx| it.set_hidden(false, window, cx));
    let book = it.stage.hub.read_with(&it.stage.cx, |it, _| it.vault().unwrap());
    let shown = |it: &Stage| book.read_with(&it.cx, |it, _| it.shown.len());
    // The panel and the note.
    assert_eq!(shown(&it.stage), 2);
    let Reading { mut stage, reader, mut window, .. } = it;
    window.update(|window, _| window.remove_window());
    drop(reader);
    // What is held no more goes with the next work.
    stage.cx.update(|_, _| ());
    assert_eq!(shown(&stage), 1);
}

/// Its cards, drawn again when a note on one changes; it is read and never written.
#[gpui::test]
fn a_canvas_is_its_cards(cx: &mut TestAppContext) {
    const CANVAS: &str = r##"{"mine":1,"nodes":[
        {"id":"n","type":"file","file":"Work/One.md","subpath":"#Two","x":0,"y":0,"width":9,"height":9},
        {"id":"l","type":"link","url":"https://a.test/","x":0,"y":0,"width":9,"height":9}],"edges":[]}"##;
    let files = [("Boards/All.canvas", CANVAS), ("Work/One.md", "# Two\nwords"), ("a.pdf", "")];
    let mut it = Reading::new(cx, &files, "Boards/All.canvas");
    it.with(|it, window, cx| {
        bind_keys(cx);
        it.set_text(CANVAS, cx);
        it.set_hidden(false, window, cx);
        window.focus(&it.focus, cx);
    });
    it.hear(r#"{"ready":true}"#);
    let drawn = it.until_run("OT.canvas(");
    assert!(drawn.contains("# Two\\nwords"), "{drawn}");
    // A place in it is no note's.
    it.with(|it, _, cx| it.go_to("Two", cx));
    it.hear(r#"{"rendered":true,"canvas":2}"#);
    assert!(!it.with(|it, _, _| it.ran.iter().any(|it| it.contains("scrollTo"))));
    let top = it.stage.top().to_owned();
    it.hear(r#"{"openFile":"Work/One.md","anchor":"Two","newTab":false}"#);
    let file = top.join("Work/One.md");
    assert_eq!(it.told(), [ReaderEvent::Read { file, anchor: Some("Two".into()) }]);
    it.hear(r#"{"openFile":"a.pdf","anchor":"page=2","newTab":false}"#);
    assert_eq!(it.told(), [ReaderEvent::Open(top.join("a.pdf"))]);
    it.hear(r#"{"external":"https://a.test/"}"#);
    assert_eq!(it.window.opened_url().as_deref(), Some("https://a.test/"));
    it.hear(r#"{"toggleTask":0}"#);
    assert_eq!((it.told(), it.failed()), (vec![], None));
    // Nor does the page's search go over it.
    it.window.simulate_keystrokes(if cfg!(target_os = "macos") { "cmd-f" } else { "ctrl-f" });
    assert!(it.with(|it, _, _| it.finding.is_none()));

    put(&top, "Work/One.md", "# Two\nother words");
    it.until_run("other words");
    it.with(|it, _, cx| it.set_text("{", cx));
    let is_unread = |it: &mut Reading| it.with(|it, _, _| it.is_unread());
    let reader = it.reader.clone();
    it.stage.until("no canvas", |it| reader.read_with(&it.cx, |it, _| it.is_unread()));
    it.with(|it, _, cx| it.set_text("", cx));
    it.until_run(r#""nodes":[]"#);
    assert!(!is_unread(&mut it));
    assert_eq!(it.stage.says("Boards/All.canvas"), CANVAS);
}

#[gpui::test]
fn a_base_is_what_it_lists(cx: &mut TestAppContext) {
    const BASE: &str = "filters: file.folder == \"Work\"\nviews:\n  - type: table\n    name: All\n    order: [file.name, status]\n";
    let files = [("All.base", BASE), ("Work/One.md", "---\nstatus: open\n---\n"), ("Two.md", "")];
    let mut it = Reading::new(cx, &files, "All.base");
    it.with(|it, window, cx| {
        it.set_text(BASE, cx);
        it.set_hidden(false, window, cx);
    });
    it.hear(r#"{"ready":true}"#);
    let drawn = it.until_run("OT.base(");
    assert!(drawn.contains(r#""p":"Work/One.md""#) && !drawn.contains("Two.md"), "{drawn}");
    it.hear(r#"{"rendered":true,"baseRows":1}"#);
    // Its views are the page's to change.
    it.hear(r#"{"rendered":true,"baseView":"All"}"#);
    assert!(!it.with(|it, _, _| it.ran.iter().any(|it| it.contains("loadRemote"))));
    it.hear(r#"{"openFile":"Work/One.md","newTab":false}"#);
    let file = it.stage.top().join("Work/One.md");
    assert_eq!(it.told(), [ReaderEvent::Read { file, anchor: None }]);
    let vault = it.stage.top().to_owned();
    put(&vault, "Work/New.md", "");
    it.until_run("Work/New.md");
    // One that can't be read says why.
    it.with(|it, _, cx| it.set_text("views: 3: 4", cx));
    let drawn = it.until_run(r#""problem":""#);
    assert!(!drawn.contains("One.md"), "{drawn}");
    assert_eq!(it.stage.says("All.base"), BASE);
}

/// The text is on the canvas once the page says so; what is drawn on it is told as the
/// file's text, with the text that it was drawn on.
#[gpui::test]
fn a_drawing_is_drawn_on(cx: &mut TestAppContext) {
    let file = overterm_notes::drawing::new(true, None).replace("# Excal", "mine\n\n# Excal");
    let path = "Art/a.excalidraw.md";
    let mut it = Reading::new(cx, &[(path, &file), ("Plan.md", "# Goals\n")], path);
    let of: Arc<str> = file.clone().into();
    it.with(|it, window, cx| {
        it.set_text(of.clone(), cx);
        it.set_hidden(false, window, cx);
    });
    let change = |scene: &str, words: &str| {
        serde_json::json!({ "change": {
            "scene": scene, "encoding": "json", "texts": [{ "id": "a", "text": words }],
        }})
        .to_string()
    };
    it.hear(r#"{"ready":true}"#);
    let asked = it.until_run("OT.load(asked)");
    assert!(asked.contains(r#""encoding":"json""#), "{asked}");
    // As the plugin saves them where nobody told it otherwise.
    assert!(asked.contains(r#""saveAs":"compressed-json""#), "{asked}");
    // Not there yet: what a page says of another one isn't this one's.
    it.hear(&change("{}", "early"));
    assert_eq!(it.told(), []);
    it.with(|it, _, cx| it.is_laid(of.clone(), None, cx));
    it.hear(&change("{\"elements\":[]}", "Hello"));
    let told = it.told();
    let [ReaderEvent::Drawn { over, text }] = &told[..] else { panic!("{told:?}") };
    assert_eq!(over, &of);
    assert!(text.contains("mine\n") && text.contains("Hello ^a\n"), "{text}");
    // The next one is drawn on that.
    it.hear(&change("{}", "Hello"));
    let next = it.told();
    let [ReaderEvent::Drawn { over, .. }] = &next[..] else { panic!("{next:?}") };
    assert_eq!(over, text);
    // The owner's text is the one that is there: nothing is brought anew.
    let ReaderEvent::Drawn { text, .. } = &next[0] else { unreachable!() };
    let ran = it.with(|it, _, cx| {
        it.set_text(text.clone(), cx);
        it.ran.len()
    });
    it.with(|it, _, _| assert_eq!(it.ran.len(), ran));
    // Another's: the page is asked first for what it holds back.
    let others: Arc<str> = file.replace("mine", "theirs").into();
    it.with(|it, _, cx| {
        it.ran.clear();
        it.set_text(others.clone(), cx);
    });
    let asked = it.until_run("OT.load(asked)");
    assert!(asked.contains("OT.load"), "{asked}");
    let ran = it.with(|it, _, _| it.ran.clone());
    assert_eq!((&*ran[0], ran.len()), ("OT.flush()", 2), "{ran:?}");
}

/// One that can't be read says so, and nothing is taken from its page.
#[gpui::test]
fn no_drawing_is_never_drawn_on(cx: &mut TestAppContext) {
    let path = "a.excalidraw.md";
    let mut it = Reading::new(cx, &[(path, "words\n")], path);
    it.with(|it, window, cx| {
        it.set_text("words\n", cx);
        it.set_hidden(false, window, cx);
    });
    it.hear(r#"{"ready":true}"#);
    let reader = it.reader.clone();
    it.stage.until("it is no drawing", |it| reader.read_with(&it.cx, |it, _| it.is_unread()));
    it.hear(r#"{"change":{"scene":"{}","encoding":"json","texts":[]}}"#);
    assert_eq!(it.told(), []);
}

/// An address goes out, a note's name to the note; a program's own scheme nowhere.
#[gpui::test]
fn a_drawings_links_go_where_a_notes_do(cx: &mut TestAppContext) {
    let path = "Art/a.excalidraw.md";
    let mut it = Reading::new(cx, &[(path, ""), ("Plan.md", "# Goals\n")], path);
    it.with(|it, window, cx| it.set_hidden(false, window, cx));
    for written in ["[[Plan#Goals|the plan]]", "Plan#Goals"] {
        it.hear(&serde_json::json!({ "link": written }).to_string());
        let said = it.said.clone();
        it.stage.until("it is gone to", |_| !said.borrow().is_empty());
        let file = it.stage.top().join("Plan.md");
        assert_eq!(it.told(), [ReaderEvent::Read { file, anchor: Some("Goals".into()) }]);
    }
    it.hear(r#"{"link":"ssh://a.test"}"#);
    assert!(it.failed().is_some_and(|it| it.contains("ssh")));
    it.hear(r#"{"link":"https://a.test/x"}"#);
    assert_eq!(it.window.opened_url().as_deref(), Some("https://a.test/x"));
}

/// Asked of the page once the drawing is on it; and what isn't a picture is written nowhere.
#[gpui::test]
fn a_drawing_is_made_into_a_picture(cx: &mut TestAppContext) {
    let path = "a.excalidraw";
    let mut it = Reading::new(cx, &[(path, "{}")], path);
    let of: Arc<str> = "{}".into();
    let to = it.stage.top().join("Mine.SVG");
    it.with(|it, window, cx| {
        it.set_text(of.clone(), cx);
        it.set_hidden(false, window, cx);
        it.picture(Picture::File(to.clone()), cx);
        it.picture(Picture::Clipboard(Format::Png), cx);
        assert_eq!(it.ran.len(), 0);
        it.is_laid(of.clone(), None, cx);
        let asked = ["svg", "png"].map(|it| format!("return await OT.exportImage(\"{it}\")"));
        assert_eq!(it.ran, asked);
        it.is_pictured(Picture::File(to.clone()), Some("<html>"), cx);
    });
    it.window.run_until_parked();
    assert!(it.failed().is_some_and(|it| it.contains("may be empty")) && !to.exists());
    it.with(|it, _, cx| {
        it.is_pictured(Picture::File(to.clone()), Some("<svg/>"), cx);
        let png = Some("data:image/png;base64,AQID");
        it.is_pictured(Picture::Clipboard(Format::Png), png, cx);
    });
    it.stage.until("it is written", |_| to.exists());
    let copied = it.window.read_from_clipboard().unwrap();
    let [gpui::ClipboardEntry::Image(image)] = copied.entries() else { panic!("{copied:?}") };
    assert_eq!(image.bytes, [1, 2, 3]);
    it.with(|it, _, cx| it.is_pictured(Picture::Clipboard(Format::Svg), Some("<svg/>"), cx));
    let copied = it.window.read_from_clipboard().unwrap();
    assert_eq!(copied.text().as_deref(), Some("<svg/>"));
    assert_eq!(std::fs::read_to_string(&to).unwrap(), "<svg/>");
}
