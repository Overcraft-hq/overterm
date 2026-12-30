//! The history over a clipboard and a key of the test's own, its file in a folder of the
//! test's own; the panel over a window whose terminals have no programs.

use std::path::{Path, PathBuf};
use std::rc::Rc;

use ghostty_config::Action;
use gpui::{
    App, AppContext as _, Context, Entity, TestAppContext, VisualTestContext, Window, px, size,
};
use overterm_clipboard::{ClipboardCapture, ClipboardOptions, marks};
use overterm_terminal::{TerminalPane, TerminalSettings};
use overterm_window::{Host, Item, Panel, Runs, Takes, Workspace};

use crate::{
    COPIED_NOTE, History, KeyState, MemoryBoard, RecordedKeys, Shared, Target, image_summary,
};

struct Stage {
    history: Entity<History>,
    board: MemoryBoard,
    keys: RecordedKeys,
    folder: tempfile::TempDir,
}

fn on() -> ClipboardOptions {
    ClipboardOptions { enabled: true, ..ClipboardOptions::default() }
}

impl Stage {
    fn new(cx: &mut TestAppContext) -> Self {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("support").join(crate::FILE);
        let (board, keys) = (MemoryBoard::default(), RecordedKeys::default());
        let (own_board, own_keys) = (Box::new(board.clone()), Box::new(keys.clone()));
        let history = cx.new(|cx| History::for_test(file, own_board, own_keys, cx));
        cx.update(|cx| cx.set_global(Shared(history.clone())));
        Self { history, board, keys, folder }
    }

    fn file(&self) -> PathBuf {
        self.folder.path().join("support").join(crate::FILE)
    }

    fn apply(&self, options: ClipboardOptions, cx: &mut TestAppContext) {
        self.history.update(cx, |it, cx| it.apply(options, cx));
        cx.run_until_parked();
    }

    fn copy(&self, text: &str, types: &[&str], cx: &mut TestAppContext) {
        self.board.copy(text, types, "com.example.editor");
        self.history.update(cx, |it, cx| it.poll(cx));
        cx.run_until_parked();
    }

    fn texts(&self, cx: &mut TestAppContext) -> Vec<(String, bool)> {
        self.history.read_with(cx, |it, _| {
            it.items().iter().map(|it| (it.text.clone(), it.secret)).collect()
        })
    }
}

#[gpui::test]
fn off_it_watches_nothing_takes_no_key_and_makes_no_file(cx: &mut TestAppContext) {
    let stage = Stage::new(cx);
    stage.copy("hello", &[], cx);
    assert!(!stage.file().exists());
    assert!(stage.keys.recorded().registrations.is_empty());
    assert_eq!(stage.history.read_with(cx, |it, _| it.key_state().clone()), KeyState::Off);
    assert!(stage.texts(cx).is_empty());
}

#[gpui::test]
fn on_it_keeps_copies_but_never_overterms_secrets_nor_tokens(cx: &mut TestAppContext) {
    let stage = Stage::new(cx);
    stage.apply(on(), cx);
    assert!(stage.file().exists(), "its file is made");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let mode = std::fs::metadata(stage.file()).unwrap().permissions().mode() & 0o777;
        assert_eq!(mode, 0o600, "no other user reads it");
    }
    assert_eq!(stage.keys.recorded().registered.as_deref(), Some("alt+space"));
    // What was on the clipboard before is not a copy made now.
    assert!(stage.texts(cx).is_empty());

    stage.copy("hello", &[], cx);
    assert_eq!(stage.texts(cx), [("hello".to_owned(), false)]);
    stage.copy("a value", &marks::ON_A_SECRET, cx);
    assert_eq!(stage.texts(cx).len(), 1, "Overterm's own secret isn't kept");
    stage.copy("ghp_0123456789abcdefghijABCDEFGHIJ012345", &[], cx);
    assert_eq!(stage.texts(cx).len(), 1, "nor a token's copy");
    let note = stage.history.read_with(cx, |it, _| it.note().map(str::to_owned));
    assert_eq!(note.as_deref(), Some(ClipboardCapture::SECRET_NOTE));

    stage.apply(ClipboardOptions { record_secrets: true, ..on() }, cx);
    stage.copy("a password", &[marks::CONCEALED], cx);
    assert_eq!(stage.texts(cx)[0], ("a password".to_owned(), true), "kept, marked");
    stage.copy("again", &[marks::OVERTERM_SECRET], cx);
    assert_eq!(stage.texts(cx).len(), 2, "Overterm's own secret still isn't");

    // The same text twice in a row is one item.
    stage.copy("hello", &[], cx);
    stage.copy("hello", &[], cx);
    assert_eq!(stage.texts(cx).len(), 3);
}

#[gpui::test]
fn a_key_another_app_holds_is_said_once(cx: &mut TestAppContext) {
    let stage = Stage::new(cx);
    stage.keys.answer_next(KeyState::Taken(-9878));
    stage.apply(on(), cx);
    let state = stage.history.read_with(cx, |it, _| it.key_state().clone());
    assert_eq!(state, KeyState::Taken(-9878));
    let words = cx.update(|cx| overterm_window::notice(cx).map(|it| it.words.to_string()));
    let words = words.expect("a notice");
    assert!(words.ends_with("is taken by another app"), "{words}");
    if cfg!(target_os = "macos") {
        assert!(words.starts_with("⌥Space"), "{words}");
    }
    // Free again, asked again.
    stage.keys.answer_next(KeyState::Registered);
    stage.history.update(cx, |it, cx| it.retry_key(cx));
    let state = stage.history.read_with(cx, |it, _| it.key_state().clone());
    assert_eq!(state, KeyState::Registered);

    // Off: the key given back, the notice gone.
    stage.apply(ClipboardOptions::default(), cx);
    assert_eq!(stage.keys.recorded().registered, None);
    assert!(cx.update(|cx| overterm_window::notice(cx).is_none()));
}

#[gpui::test]
fn a_pick_for_another_app_is_copied_and_not_kept_again(cx: &mut TestAppContext) {
    let stage = Stage::new(cx);
    stage.apply(on(), cx);
    stage.copy("first", &[], cx);
    stage.copy("second", &[], cx);
    let first = stage.history.read_with(cx, |it, _| it.items()[1].clone());
    stage.history.update(cx, |it, cx| it.pick(&first, Target::App("com.example.mail".into()), cx));
    cx.run_until_parked();
    assert_eq!(stage.board.0.borrow().text.as_deref(), Some("first"));
    assert_eq!(stage.board.0.borrow().pastes, ["com.example.mail"], "recorded, never posted");
    let note = stage.history.read_with(cx, |it, _| it.note().map(str::to_owned));
    assert_eq!(note.as_deref(), Some(COPIED_NOTE));
    stage.history.update(cx, |it, cx| it.poll(cx));
    cx.run_until_parked();
    assert_eq!(stage.texts(cx).len(), 2, "its own copy back isn't a new one");

    // A secret one goes back with Overterm's marks.
    stage.apply(ClipboardOptions { record_secrets: true, ..on() }, cx);
    stage.copy("hunter2", &[marks::CONCEALED], cx);
    let secret = stage.history.read_with(cx, |it, _| it.items()[0].clone());
    stage.history.update(cx, |it, cx| it.copy(&secret, cx));
    assert!(stage.board.0.borrow().types.contains(marks::OVERTERM_SECRET));
}

#[gpui::test]
fn turned_off_it_forgets_what_it_shows_and_deletes_when_asked(cx: &mut TestAppContext) {
    let stage = Stage::new(cx);
    stage.apply(on(), cx);
    stage.copy("kept", &[], cx);
    stage.apply(ClipboardOptions::default(), cx);
    assert!(stage.texts(cx).is_empty());
    assert_eq!(stage.history.read_with(cx, |it, _| it.stored()), 1, "still in its file");
    stage.history.update(cx, |it, cx| it.delete_history(cx));
    cx.run_until_parked();
    assert!(!stage.file().exists());
    assert_eq!(stage.history.read_with(cx, |it, _| it.stored()), 0);
}

#[gpui::test]
fn pins_and_deletes(cx: &mut TestAppContext) {
    let stage = Stage::new(cx);
    stage.apply(on(), cx);
    stage.copy("older", &[], cx);
    stage.copy("newer", &[], cx);
    let older = stage.history.read_with(cx, |it, _| it.items()[1].clone());
    stage.history.update(cx, |it, cx| it.toggle_pin(&older, cx));
    assert_eq!(stage.texts(cx)[0].0, "older", "pinned first");
    stage.history.update(cx, |it, cx| it.delete(&older, cx));
    assert_eq!(stage.texts(cx), [("newer".to_owned(), false)]);
    stage.history.update(cx, |it, cx| it.set_query("zzz", cx));
    assert!(stage.texts(cx).is_empty());
}

#[test]
fn a_pictures_summary_says_its_size() {
    let mut png = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
    png.extend(1440u32.to_be_bytes());
    png.extend(900u32.to_be_bytes());
    png.resize(1_500, 0);
    assert_eq!(image_summary(&png), "Image · 1440×900 · 2 KB");
    assert_eq!(image_summary(b"not one"), "Image · 7 bytes");
}

struct Bare;

impl Host for Bare {
    fn open_with(&self, _: Takes, _: &Workspace, _: &mut App) {}

    fn terminal(
        &self,
        _: Option<PathBuf>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Entity<TerminalPane>, String> {
        TerminalPane::scripted(TerminalSettings::default(), window, cx).map_err(|it| it.to_string())
    }

    fn runs(&self, _: &Entity<TerminalPane>, _: &App) -> Runs {
        Box::new(|| false)
    }

    fn file(&self, _: &Path, _: &mut Window, _: &mut Context<Workspace>) -> Rc<dyn Item> {
        unreachable!("no file is opened here")
    }

    fn panels(&self, _: &mut Window, _: &mut Context<Workspace>) -> Vec<Rc<dyn Panel>> {
        Vec::new()
    }

    fn perform(&self, _: &Action, _: &Workspace, _: &mut App) {}
}

#[gpui::test]
fn the_panel_pastes_into_the_terminal_it_was_opened_over(cx: &mut TestAppContext) {
    let stage = Stage::new(cx);
    stage.apply(on(), cx);
    stage.copy("echo picked", &[], cx);
    let window = cx.open_window(size(px(1_000.), px(700.)), |window, cx| {
        Workspace::new(Rc::new(Bare), TerminalSettings::default(), true, window, cx)
    });
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    let id = window.update(&mut cx, |it, window, cx| it.new_tab(window, cx)).unwrap();
    let terminal = window
        .update(&mut cx, |it, _, _| it.terminals().find(|it| it.0 == id).map(|it| it.1.clone()))
        .unwrap()
        .unwrap();
    window.update(&mut cx, crate::toggle).unwrap();
    cx.run_until_parked();
    let view = window.update(&mut cx, |it, window, cx| it.describe(window, cx)).unwrap();
    assert!(view.find("clipboard.target").is_some_and(|it| it.text == "terminal"), "{view}");
    assert!(view.find("clipboard.state").is_some_and(|it| it.text == "on"), "{view}");
    cx.simulate_keystrokes("enter");
    cx.run_until_parked();
    let written = cx.update(|_, cx| terminal.read(cx).written());
    assert!(String::from_utf8_lossy(&written).contains("echo picked"));
    let gone = window.update(&mut cx, |it, _, _| it.laid_over().is_none()).unwrap();
    assert!(gone, "the panel goes with the pick");
}

#[gpui::test]
fn the_detail_shows_the_marked_one_and_a_secret_only_when_shown(cx: &mut TestAppContext) {
    let stage = Stage::new(cx);
    stage.apply(ClipboardOptions { record_secrets: true, ..on() }, cx);
    stage.copy("hunter2", &[marks::CONCEALED], cx);
    stage.copy("line one\nline two", &[], cx);
    let window = cx.open_window(size(px(1_000.), px(700.)), |window, cx| {
        Workspace::new(Rc::new(Bare), TerminalSettings::default(), true, window, cx)
    });
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    window.update(&mut cx, crate::toggle).unwrap();
    cx.run_until_parked();
    let detail = |cx: &mut VisualTestContext| {
        let view = window.update(cx, |it, window, cx| it.describe(window, cx)).unwrap();
        view.find("clipboard.detail").map(|it| (it.text.clone(), it.states.clone()))
    };
    assert_eq!(detail(&mut cx).unwrap().0, "line one\nline two", "the whole text");
    cx.simulate_keystrokes("down");
    let (text, states) = detail(&mut cx).unwrap();
    assert_eq!(text, overterm_clipboard::format::HIDDEN);
    assert!(states.contains(&"hidden".to_owned()));
    let picker = window
        .update(&mut cx, |it, _, _| it.laid_over().cloned().unwrap().downcast::<crate::Picker>())
        .unwrap()
        .unwrap();
    picker.update(&mut cx, |it, cx| it.reveal(cx));
    assert_eq!(detail(&mut cx).unwrap().0, "hunter2", "shown when asked");
}

#[gpui::test]
fn tab_lists_the_snippets_and_a_pick_fills_its_fields(cx: &mut TestAppContext) {
    let stage = Stage::new(cx);
    stage.apply(on(), cx);
    let snippets = vec![
        overterm_snippets::Snippet::new("A", "Logs", "kubectl logs {{pod}}"),
        overterm_snippets::Snippet::new("B", "Status", "git status"),
    ];
    stage.history.update(cx, |it, _| it.set_snippets(Rc::new(move |_| snippets.clone())));
    let window = cx.open_window(size(px(1_000.), px(700.)), |window, cx| {
        Workspace::new(Rc::new(Bare), TerminalSettings::default(), true, window, cx)
    });
    let mut cx = VisualTestContext::from_window(window.into(), cx);
    let id = window.update(&mut cx, |it, window, cx| it.new_tab(window, cx)).unwrap();
    let terminal = window
        .update(&mut cx, |it, _, _| it.terminals().find(|it| it.0 == id).map(|it| it.1.clone()))
        .unwrap()
        .unwrap();
    window.update(&mut cx, crate::toggle).unwrap();
    cx.run_until_parked();
    cx.simulate_keystrokes("tab");
    let view = window.update(&mut cx, |it, window, cx| it.describe(window, cx)).unwrap();
    assert!(view.find("clipboard.mode").is_some_and(|it| it.text == "snippets"), "{view}");
    assert!(view.find("clipboard.snippet.1").is_some_and(|it| it.text == "Status"), "{view}");
    assert!(view.find("clipboard.snippet.value.pod").is_some(), "its field: {view}");
    // Typed into its field, the command is filled in as it is pasted.
    let picker = window
        .update(&mut cx, |it, _, _| it.laid_over().cloned().unwrap().downcast::<crate::Picker>())
        .unwrap()
        .unwrap();
    let field = picker.read_with(&cx, |it, _| it.field_of("pod")).unwrap();
    field.update(&mut cx, |it, cx| it.set_text("api-0", cx));
    picker.update_in(&mut cx, |it, window, cx| it.choose(window, cx));
    cx.run_until_parked();
    let written = cx.update(|_, cx| terminal.read(cx).written());
    assert!(String::from_utf8_lossy(&written).contains("kubectl logs api-0"));
}

#[gpui::test]
fn settings_offers_try_again_and_delete_history(cx: &mut TestAppContext) {
    let stage = Stage::new(cx);
    stage.keys.answer_next(KeyState::Taken(-9878));
    stage.apply(on(), cx);
    stage.copy("kept", &[], cx);
    let (key, kept) = stage.history.read_with(cx, |it, _| {
        (crate::SettingsPart::key_line(it), crate::SettingsPart::kept_line(it))
    });
    let (words, again) = key.unwrap();
    assert!(words.ends_with("is taken by another app.") && again, "{words}");
    assert_eq!(kept.as_deref(), Some("1 item kept, in Overterm's folder."));
    stage.apply(ClipboardOptions::default(), cx);
    let key = stage.history.read_with(cx, |it, _| crate::SettingsPart::key_line(it));
    assert_eq!(key, None, "off: no key to speak of");
}
