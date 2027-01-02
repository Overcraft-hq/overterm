use ghostty_config::{Binding, Keybinds};
use gpui::{AnyWindowHandle, Keystroke, TestAppContext, VisualTestContext};
use overterm_editor::{Command, EditorPane, VimMemory};
use overterm_lsp::{Encoding, Location, Position, Range};

use super::*;

#[cfg(unix)]
mod activity;
#[cfg(unix)]
mod answers;
mod closing;
mod disk;
#[cfg(unix)]
mod info;
pub(crate) mod moving;
mod notes;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod pictures;
#[cfg(unix)]
mod usage;

/// A window with a file in it, of an app that knows nothing of the person's.
fn open(file: PathBuf, cx: &mut TestAppContext) -> WindowHandle<Workspace> {
    // Reading a file is a thread's, which a test's clock doesn't know.
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let editing = cx.update(Editing::isolated);
    open_of(&editing, file, cx)
}

/// One of an app that has others.
pub(crate) fn open_of(
    editing: &Editing,
    file: PathBuf,
    cx: &mut TestAppContext,
) -> WindowHandle<Workspace> {
    let window = cx.add_window(|window, cx| workspace(editing, First::File(file), window, cx));
    cx.run_until_parked();
    window
}

fn front(window: WindowHandle<Workspace>, cx: &mut TestAppContext) -> Entity<Document> {
    window.update(cx, |it, _, _| document_of(it.front_item().unwrap()).unwrap()).unwrap()
}

pub(crate) fn editor(
    window: WindowHandle<Workspace>,
    cx: &mut TestAppContext,
) -> Entity<EditorPane> {
    let document = front(window, cx);
    document.read_with(cx, |document, _| document.editor().cloned().unwrap())
}

fn tabs(window: WindowHandle<Workspace>, cx: &mut TestAppContext) -> Vec<String> {
    let names = |it: &mut Workspace| it.tabs().iter().map(|it| it.title().to_owned()).collect();
    window.update(cx, |it, _, _| names(it)).unwrap()
}

fn close(window: WindowHandle<Workspace>, cx: &mut TestAppContext) {
    window.update(cx, |it, window, cx| it.close_window(window, cx)).unwrap();
    cx.run_until_parked();
}

fn answer(answer: &str, cx: &mut TestAppContext) {
    assert!(cx.has_pending_prompt());
    cx.simulate_prompt_answer(answer);
    cx.run_until_parked();
}

fn is_read(editor: &Entity<EditorPane>, cx: &mut TestAppContext) {
    let begun = std::time::Instant::now();
    while editor.read_with(cx, |editor, _| editor.is_reading()) {
        assert!(begun.elapsed().as_secs() < 20);
        cx.run_until_parked();
    }
}

/// `:q` asks like any other way to close, and `:wq` has nothing to ask.
#[gpui::test]
fn vim_closes_the_tab(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("a.rs");
    std::fs::write(&file, "one\n").unwrap();
    let window = open(file.clone(), cx);
    let text = editor(window, cx);
    let any = AnyWindowHandle::from(window);
    let mut inside = VisualTestContext::from_window(any, cx);
    inside.update(|window, cx| {
        let memory = Some(VimMemory::default());
        text.update(cx, |editor, cx| editor.set_vim(memory, window, cx));
    });
    inside.simulate_keystrokes("x : q ! enter");
    answer("Cancel", cx);
    assert_eq!(tabs(window, cx), ["a.rs"]);
    VisualTestContext::from_window(any, cx).simulate_keystrokes(": w q enter");
    cx.run_until_parked();
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "ne\n");
    // It was the only one.
    assert_eq!(cx.windows().len(), 0);
}

fn place(path: &Path, line: u32, characters: std::ops::Range<u32>) -> Target {
    let at = |character| Position { line, character };
    let range = Range { start: at(characters.start), end: at(characters.end) };
    Target::Location(Location { path: path.into(), range, encoding: Encoding::default() })
}

/// A file is in one tab, whoever goes there.
#[gpui::test]
fn a_place_in_another_file_has_its_tab(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let (first, other) = (folder.path().join("a.rs"), folder.path().join("b.rs"));
    std::fs::write(&first, "one\n").unwrap();
    std::fs::write(&other, "one\nfn two() {}\n").unwrap();
    let window = open(first, cx);
    let from = editor(window, cx);
    let go = |cx: &mut TestAppContext| {
        from.update(cx, |_, cx| cx.emit(EditorEvent::GoTo(place(&other, 1, 3..6))));
        cx.run_until_parked();
        assert_eq!(tabs(window, cx), ["a.rs", "b.rs"]);
        editor(window, cx)
    };
    let is_there = |new: &Entity<EditorPane>, cx: &mut TestAppContext| {
        let selected = new.read_with(cx, |editor, cx| editor.selections(cx));
        assert_eq!(selected.first(), Some(&(7..10)));
    };
    let new = go(cx);
    is_read(&new, cx);
    is_there(&new, cx);
    let start = 0..0;
    new.update(cx, |editor, cx| editor.select(&[start], cx));
    assert_eq!(go(cx), new);
    is_there(&new, cx);
    // And in the window that has it, when that is another.
    let second = open(folder.path().join("a.rs"), cx);
    let from = editor(second, cx);
    from.update(cx, |_, cx| cx.emit(EditorEvent::GoTo(place(&other, 0, 0..1))));
    cx.run_until_parked();
    assert_eq!((tabs(second, cx).len(), tabs(window, cx).len()), (1, 2));
    let selected = new.read_with(cx, |editor, cx| editor.selections(cx));
    assert_eq!(selected.first(), Some(&(0..1)));
}

/// The key that is pressed, however a binding is written: `ctrl-shift-[` and
/// `ctrl-{` are one. On Linux only the second is heard, on Windows the keyboard's
/// layout makes the first of both; a test has no layout, so here it is this one.
fn pressed(key: &Keystroke) -> Keystroke {
    const PLAIN: &str = "`1234567890-=[]\\;',./";
    const SHIFTED: &str = "~!@#$%^&*()_+{}|:\"<>?";
    let mut key = key.clone();
    let mut signs = SHIFTED.chars().zip(PLAIN.chars());
    if let Some((_, plain)) = signs.find(|(shifted, _)| key.key == shifted.to_string()) {
        key.key = plain.into();
        key.modifiers.shift = true;
    }
    key
}

#[test]
fn a_key_is_one_however_it_is_written() {
    let of = |key: &'static str| pressed(&Keystroke::parse(key).unwrap());
    for (one, other) in [("ctrl-shift-[", "ctrl-{"), ("ctrl-_", "ctrl-shift--"), ("?", "shift-/")] {
        assert_eq!(of(one), of(other));
    }
    assert_ne!(of("ctrl-["), of("ctrl-{"));
    assert_ne!(of("ctrl-shift-g"), of("ctrl-g"));
}

/// As the system calls them, on Linux.
const KEYBOARDS: [&str; 8] = [
    "English (US)",
    "Turkish",
    "Turkish (F)",
    "German",
    "French",
    "Spanish",
    "Italian",
    "English (UK)",
];

/// The window's own keys are nothing else's in a file: the editor is nearer to
/// the keyboard, and would have them. Of its own that are two, one after the
/// other, several begin alike, but none is where another begins.
#[gpui::test]
fn the_window_and_the_editor_share_no_key(cx: &mut TestAppContext) {
    // Elsewhere than on Linux GPUI finds the place itself.
    for keyboard in KEYBOARDS {
        cx.update(|cx| {
            overterm_field::keyboard::learn_named(keyboard, cx);
            cx.clear_key_bindings();
            overterm_window::bind_keys(&overterm_terminal::TerminalSettings::keys(), &PANELS, cx);
            overterm_editor::bind_keys(cx);
            let keys = cx.key_bindings();
            let keys = keys.borrow();
            let of = |it: &gpui::KeyBinding| {
                let keys = it.keystrokes().iter().map(|key| pressed(key.inner()));
                (keys.collect::<Vec<_>>(), it.action().name())
            };
            // Those that a menu shows and nobody can press, and what a key does
            // that has nothing to do, are no keys of their own.
            let is_real = |it: &&gpui::KeyBinding| {
                let place = it.predicate().map(|it| format!("{it:?}")).unwrap_or_default();
                !place.contains("OvertermNowhere") && it.action().name() != "window::Nevermind"
            };
            let all: Vec<_> = keys.bindings().filter(is_real).map(of).collect();
            let is_own = |name: &str| name.starts_with("window::");
            let own: Vec<_> = all.iter().filter(|(_, name)| is_own(name)).collect();
            assert!(own.len() > 3);
            for (keys, name) in own {
                let clash = all.iter().filter(|(its, other)| {
                    let begins = its.starts_with(keys) || keys.starts_with(its);
                    begins || (!is_own(other) && its.first() == keys.first())
                });
                let clash: Vec<_> = clash.map(|(_, name)| name).collect();
                assert_eq!(clash, [name], "{keyboard}: {keys:?}");
            }
        });
    }
}

/// The keys that the window does something with because they are Ghostty's, and
/// that the editor has as well. **In a file they are the editor's**, by these
/// names; in every other tab, and in the sidebar, Ghostty's. On a Mac it is so in
/// the Swift app. A new one is added here and to docs/rust.md, Keys, or gets
/// another key.
const THE_EDITORS_ON_A_MAC: &[(&str, &str)] = &[
    ("cmd-enter", "editor.insertLineBelow"),
    ("cmd-shift-enter", "editor.insertLineAbove"),
    ("cmd-]", "editor.indent"),
    ("cmd-[", "editor.outdent"),
    ("cmd-d", "editor.selectNext"),
];
const THE_EDITORS_ON_WINDOWS: &[(&str, &str)] = &[
    ("ctrl-enter", "editor.insertLineBelow"),
    ("ctrl-shift-enter", "editor.insertLineAbove"),
    ("ctrl-alt-up", "editor.addCaretAbove"),
    ("ctrl-alt-down", "editor.addCaretBelow"),
    ("ctrl-shift-o", "editor.goToSymbol"),
    ("ctrl-shift-left", "editor.selectWordLeft"),
    ("ctrl-shift-right", "editor.selectWordRight"),
];
const THE_EDITORS_ON_LINUX: &[(&str, &str)] = &[
    ("ctrl-enter", "editor.insertLineBelow"),
    ("ctrl-shift-enter", "editor.insertLineAbove"),
    ("ctrl-shift-o", "editor.goToSymbol"),
    ("ctrl-shift-left", "editor.selectWordLeft"),
    ("ctrl-shift-right", "editor.selectWordRight"),
];

/// Ghostty's own on Windows and Linux: read here on a Mac too, so that what is
/// wrong there is seen where most of this is written.
const GHOSTTYS_ELSEWHERE: &str =
    include_str!("../../../../../core/crates/ghostty-config/src/keybinds-other.txt");

/// What Ghostty 1.4 calls the key that is `name` to GPUI (`input/key.zig`, and
/// the older names it still takes).
fn ghosttys(name: &str) -> &str {
    match name {
        "pageup" => "page_up",
        "pagedown" => "page_down",
        "menu" => "context_menu",
        name => name,
    }
}

#[test]
fn a_variable_is_set_in_each_shells_words() {
    let set = |shell| variable(shell, "KUBECONFIG", "/a b/it's.yaml:/c");
    assert_eq!(set("zsh").unwrap(), r"export 'KUBECONFIG=/a b/it'\''s.yaml:/c'");
    assert_eq!(set("bash"), set("zsh"));
    assert_eq!(set("fish").unwrap(), r"set -gx KUBECONFIG '/a b/it\'s.yaml:/c'");
    assert_eq!(set("pwsh").unwrap(), "$env:KUBECONFIG = '/a b/it''s.yaml:/c'");
    assert_eq!((set("cmd"), set("nu")), (None, None), "nobody here knows how");
}

/// What comes after the program has the variable as well: whoever leaves a pod is still in a
/// terminal of that context.
#[test]
fn a_program_runs_behind_its_variable() {
    let words: Vec<String> = ["exec", "a b", "it's && $HOME"].map(Into::into).into();
    let line =
        |shell| set_and_run(shell, "KUBECONFIG", "/a b", Some(&Does::Kubectl(words.clone())));
    let posix = r"export 'KUBECONFIG=/a b'; kubectl exec 'a b' 'it'\''s && $HOME'";
    assert_eq!(line("zsh").unwrap(), posix);
    let fish = r"set -gx KUBECONFIG '/a b'; kubectl exec 'a b' 'it\'s && $HOME'";
    assert_eq!(line("fish").unwrap(), fish);
    let powershell = "$env:KUBECONFIG = '/a b'; kubectl 'exec' 'a b' 'it''s && $HOME'";
    assert_eq!(line("pwsh").unwrap(), powershell);
    assert_eq!(line("cmd"), None);
}

/// By a shell and a `kubectl` that only writes down what it was told.
#[cfg(any(target_os = "macos", target_os = "linux"))]
#[test]
fn kubectl_is_told_each_word_as_it_is() {
    use std::os::unix::fs::PermissionsExt as _;

    let folder = tempfile::tempdir().unwrap();
    let (program, told) = (folder.path().join("kubectl"), folder.path().join("told"));
    std::fs::write(&program, "#!/bin/sh\nprintf '%s\\n' \"$KUBECONFIG\" \"$@\" > \"$TOLD\"\n")
        .unwrap();
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o755)).unwrap();
    let shell = "command -v bash >/dev/null && exec bash || exec sh";
    let words = ["exec", "-it", "cart-0", "--context", "it's dev; rm", "--", "sh", "-c", shell];
    let words: Vec<String> = words.map(Into::into).into();
    let line = set_and_run("bash", "KUBECONFIG", "/a b:/c", Some(&Does::Kubectl(words.clone())));
    let ran = std::process::Command::new("/bin/bash")
        .args(["-c", &line.unwrap()])
        .env("PATH", format!("{}:/usr/bin:/bin", folder.path().display()))
        .env("TOLD", &told)
        .status();
    assert!(ran.unwrap().success());
    let wanted = [vec!["/a b:/c".to_owned()], words].concat().join("\n") + "\n";
    assert_eq!(std::fs::read_to_string(told).unwrap(), wanted);
}

#[test]
fn a_key_of_ghosttys_that_the_editor_has_is_named() {
    let has = |theirs: &Keybinds, key: &'static str| {
        let Keystroke { modifiers: held, key, .. } = pressed(&Keystroke::parse(key).unwrap());
        let signs = [(held.control, "ctrl+"), (held.alt, "alt+"), (held.shift, "shift+")];
        let signs = signs.into_iter().chain([(held.platform, "super+")]);
        let held: String = signs.filter(|(is_held, _)| *is_held).map(|(_, sign)| sign).collect();
        let own = Keybinds::of(&[&format!("{held}{}=ignore", ghosttys(&key))]);
        let performs = |it: &Binding| it.actions.iter().all(overterm_window::performs);
        own.iter().any(|own| theirs.iter().any(|it| it.trigger == own.trigger && performs(it)))
    };
    let both = |theirs: &Keybinds, keys: fn(&Command) -> &'static [&'static str]| {
        let all = Command::all().iter().flat_map(|it| keys(it).iter().map(|key| (*key, it.id)));
        all.filter(|(key, _)| !key.contains(' ') && has(theirs, key)).collect::<Vec<_>>()
    };
    let elsewhere = Keybinds::of(&GHOSTTYS_ELSEWHERE.lines().skip(1).collect::<Vec<_>>());
    assert!(has(&elsewhere, "ctrl-pagedown") && !has(&elsewhere, "menu"));
    assert_eq!(both(&elsewhere, |it| it.windows), THE_EDITORS_ON_WINDOWS);
    assert_eq!(both(&elsewhere, |it| it.linux), THE_EDITORS_ON_LINUX);
    let here = TerminalSettings::keys();
    if cfg!(target_os = "macos") {
        assert!(has(&here, "cmd-w"));
        assert_eq!(both(&here, |it| it.macos), THE_EDITORS_ON_A_MAC);
    } else {
        assert_eq!(here, elsewhere, "the app has keys of its own there, which are to be looked at");
    }
}

/// Back is where one was, over tabs: also over windows, and when the tab has
/// been closed since.
#[gpui::test]
fn back_is_in_another_tab(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let files = ["a.rs", "b.rs"].map(|name| folder.path().join(name));
    files.iter().for_each(|file| std::fs::write(file, "one\ntwo\n").unwrap());
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let editing = cx.update(Editing::isolated);
    let window = open_of(&editing, files[0].clone(), cx);
    let from = editor(window, cx);
    is_read(&from, cx);
    let title =
        |cx: &mut TestAppContext| VisualTestContext::from_window(window.into(), cx).window_title();
    // As the editor does it for each of its ways to another file.
    let go = |from: &Entity<EditorPane>, file: &Path, cx: &mut TestAppContext| {
        from.update(cx, |editor, cx| {
            editor.select(std::slice::from_ref(&(4..7)), cx);
            editor.leave_place(cx);
            cx.emit(EditorEvent::GoTo(Target::Place { file: file.into(), place: 0..3 }));
        });
        cx.run_until_parked();
    };
    let press = |window: WindowHandle<Workspace>, is_back: bool, cx: &mut TestAppContext| {
        let command = if is_back { "editor.goBack" } else { "editor.goForward" };
        let key = Command::named(command).unwrap().ours()[0];
        VisualTestContext::from_window(window.into(), cx).simulate_keystrokes(key);
        cx.run_until_parked();
    };
    let is_at = |file: &str, place, cx: &mut TestAppContext| {
        assert_eq!(title(cx).as_deref(), Some(file));
        let editor = editor(window, cx);
        is_read(&editor, cx);
        let selected = editor.read_with(cx, |editor, cx| editor.selections(cx));
        assert_eq!(selected.first(), Some(&place));
        let has_keyboard =
            window.update(cx, |_, window, cx| editor.focus_handle(cx).is_focused(window));
        assert!(has_keyboard.unwrap());
        editor
    };
    go(&from, &files[1], cx);
    let other = is_at("b.rs", 0..3, cx);
    press(window, true, cx);
    assert_eq!(is_at("a.rs", 4..4, cx), from);
    press(window, false, cx);
    assert_eq!(is_at("b.rs", 0..0, cx), other);
    assert_eq!(tabs(window, cx), ["a.rs", "b.rs"]);

    window
        .update(cx, |it, window, cx| {
            let first = it.tabs().iter().next().unwrap().id;
            it.close_tabs(vec![first], window, cx);
        })
        .unwrap();
    cx.run_until_parked();
    assert_eq!(tabs(window, cx), ["b.rs"]);
    press(window, true, cx);
    assert_ne!(is_at("a.rs", 4..4, cx), from);
    assert_eq!(tabs(window, cx), ["b.rs", "a.rs"]);

    // From another window, to the one that has the file.
    let third = folder.path().join("c.rs");
    std::fs::write(&third, "one\n").unwrap();
    let second = open_of(&editing, third.clone(), cx);
    let new = editor(second, cx);
    is_read(&new, cx);
    second.update(cx, |_, window, _| window.activate_window()).unwrap();
    go(&editor(window, cx), &third, cx);
    assert_eq!(cx.update(|cx| cx.active_window()), Some(second.into()));
    assert_eq!((tabs(window, cx).len(), tabs(second, cx).len()), (2, 1));
    press(second, true, cx);
    assert_eq!(cx.update(|cx| cx.active_window()), Some(window.into()));
    is_at("a.rs", 4..4, cx);
    assert_eq!((tabs(window, cx).len(), tabs(second, cx).len()), (2, 1));
}

/// A tab that shows a file's preview turns to its text for a place in it, and
/// keeps what is unsaved there; a picture has no text to turn to.
#[gpui::test]
fn a_place_in_a_previewed_file_is_in_its_text(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let (text, drawing) = (folder.path().join("a.rs"), folder.path().join("b.svg"));
    let (model, picture) = (folder.path().join("c.obj"), folder.path().join("d.png"));
    std::fs::write(&text, "one\n").unwrap();
    std::fs::write(&drawing, "<svg xmlns='http://www.w3.org/2000/svg'\n width='3'/>").unwrap();
    std::fs::write(&model, "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n").unwrap();
    std::fs::write(&picture, b"\x89PNG\r\n\x1a\n\0\0").unwrap();
    let window = open(text, cx);
    let from = editor(window, cx);
    let go = |path: &Path, cx: &mut TestAppContext| {
        from.update(cx, |_, cx| cx.emit(EditorEvent::GoTo(place(path, 1, 1..4))));
        cx.run_until_parked();
    };
    let show = |path: &Path, cx: &mut TestAppContext| {
        window.update(cx, |it, window, cx| it.open_file(path, window, cx)).unwrap();
        cx.run_until_parked();
    };
    let shown = |cx: &mut TestAppContext| {
        let document = front(window, cx);
        window
            .update(cx, |_, window, cx| {
                assert!(document.focus_handle(cx).is_focused(window));
                let document = document.read(cx);
                (document.shows_text(), document.editor().cloned())
            })
            .unwrap()
    };
    let is_there = |editor: &Entity<EditorPane>, begin, cx: &mut TestAppContext| {
        is_read(editor, cx);
        let selected = editor.read_with(cx, |editor, cx| editor.selections(cx));
        assert_eq!(selected.first(), Some(&(begin..begin + 3)));
    };

    // One whose text has something unsaved, behind its preview.
    show(&drawing, cx);
    let (_, there) = shown(cx);
    is_read(&there.unwrap(), cx);
    let mut inside = VisualTestContext::from_window(window.into(), cx);
    inside.simulate_input("x");
    inside.dispatch_action(crate::document::SwitchView);
    assert!(!shown(cx).0);
    go(&drawing, cx);
    let (is_text, there) = shown(cx);
    assert!(is_text);
    let there = there.unwrap();
    is_there(&there, 42, cx);
    assert!(there.read_with(cx, |editor, _| editor.is_unsaved()));

    // The file and no place in it: as it is, or as it would open.
    let to_file = |path: &Path, cx: &mut TestAppContext| {
        from.update(cx, |_, cx| cx.emit(EditorEvent::GoTo(Target::File(path.into()))));
        cx.run_until_parked();
    };
    VisualTestContext::from_window(window.into(), cx).dispatch_action(crate::document::SwitchView);
    to_file(&folder.path().join("a.rs"), cx);
    assert_eq!(front(window, cx).read_with(cx, |it, _| it.name()), "a.rs");
    to_file(&drawing, cx);
    assert!(!shown(cx).0);

    // One that opened in its preview, and one that isn't open yet.
    to_file(&model, cx);
    let (is_text, none) = shown(cx);
    assert!(!is_text && none.is_none());
    go(&model, cx);
    let (is_text, there) = shown(cx);
    assert!(is_text);
    is_there(&there.unwrap(), 9, cx);
    assert_eq!(tabs(window, cx).len(), 3);
    let other = folder.path().join("e.obj");
    std::fs::copy(&model, &other).unwrap();
    go(&other, cx);
    assert_eq!(tabs(window, cx).len(), 4);
    let (is_text, there) = shown(cx);
    assert!(is_text);
    is_there(&there.unwrap(), 9, cx);

    show(&picture, cx);
    go(&picture, cx);
    let (is_text, none) = shown(cx);
    assert!(!is_text && none.is_none());
}

/// Its tab has the new name, the file is in one tab only, and what can be seen
/// of it besides its text is the new one's.
#[gpui::test]
fn a_file_saved_elsewhere(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let path = |name: &str| folder.path().join(name);
    std::fs::write(path("a.txt"), "a,b\n1,2\n").unwrap();
    std::fs::write(path("open.txt"), "theirs\n").unwrap();
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let editing = cx.update(Editing::isolated);
    let other = open_of(&editing, path("open.txt"), cx);
    let window = open_of(&editing, path("a.txt"), cx);
    let (first, from) = (front(window, cx), editor(window, cx));
    is_read(&from, cx);
    let save_to = |name: &str, cx: &mut TestAppContext| {
        let mut inside = VisualTestContext::from_window(window.into(), cx);
        let saved = inside.update(|window, cx| {
            from.update(cx, |editor, cx| editor.save_to(path(name), window, cx))
        });
        cx.run_until_parked();
        saved
    };
    // What another window has isn't written over.
    let saved = save_to("open.txt", cx);
    assert_eq!(cx.pending_prompt().unwrap().0, "“open.txt” could not be saved");
    answer("OK", cx);
    assert_eq!(futures::FutureExt::now_or_never(saved), Some(false));
    assert_eq!(std::fs::read_to_string(path("open.txt")).unwrap(), "theirs\n");
    close(other, cx);

    let has_both = |cx: &mut TestAppContext| first.read_with(cx, |it, _| it.has_both());
    assert!(!has_both(cx));
    let saved = save_to("b.csv", cx);
    assert_eq!(futures::FutureExt::now_or_never(saved), Some(true));
    assert_eq!(tabs(window, cx), ["b.csv"]);
    assert!(has_both(cx) && first.read_with(cx, |it, _| it.shows_text()));
    // Going there finds its tab.
    from.update(cx, |_, cx| cx.emit(EditorEvent::GoTo(place(&path("b.csv"), 1, 0..1))));
    cx.run_until_parked();
    assert_eq!((tabs(window, cx).len(), front(window, cx)), (1, first.clone()));
    // Now nobody has it.
    save_to("open.txt", cx).detach();
    answer("Replace", cx);
    assert_eq!(tabs(window, cx), ["open.txt"]);
    assert!(!has_both(cx));
    assert_eq!(std::fs::read_to_string(path("open.txt")).unwrap(), "a,b\n1,2\n");
}

#[gpui::test]
fn a_window_with_something_unsaved_asks(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("a.rs");
    std::fs::write(&file, "one\n").unwrap();
    let window = open(file.clone(), cx);
    VisualTestContext::from_window(window.into(), cx).simulate_input("x");
    close(window, cx);
    answer("Cancel", cx);
    assert_eq!(cx.windows().len(), 1);
    // Quitting asks the same, and goes on only with a yes.
    cx.update(overterm_window::quit);
    cx.run_until_parked();
    answer("Cancel", cx);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "one\n");
    close(window, cx);
    answer("Save", cx);
    assert_eq!(cx.windows().len(), 0);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "xone\n");
}

#[gpui::test]
fn a_window_with_nothing_unsaved_closes(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("a.rs");
    std::fs::write(&file, "one\n").unwrap();
    let window = open(file, cx);
    close(window, cx);
    assert!(!cx.has_pending_prompt());
    assert_eq!(cx.windows().len(), 0);
}

/// Waits for something outside the test's clock.
#[cfg(unix)]
#[track_caller]
fn until(cx: &mut TestAppContext, mut is_so: impl FnMut(&mut TestAppContext) -> bool) {
    let begun = std::time::Instant::now();
    while !is_so(cx) {
        assert!(begun.elapsed().as_secs() < 20, "never");
        std::thread::sleep(std::time::Duration::from_millis(10));
        cx.executor().advance_clock(std::time::Duration::from_millis(10));
        cx.run_until_parked();
    }
}

/// A shell of its own in each tab, in the folder of the one it was opened
/// from; one that ends by itself takes its tab with it, and asks nothing.
#[cfg(unix)]
#[gpui::test]
fn shells_in_tabs(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let real = folder.path().canonicalize().unwrap();
    cx.executor().allow_parking();
    let mut editing = cx.update(Editing::isolated);
    editing.launch.shell = Some("/bin/sh".into());
    let window = cx.add_window(|window, cx| {
        workspace(&editing, First::Terminal(Some(real.clone())), window, cx)
    });
    let text = |cx: &mut TestAppContext| {
        window.update(cx, |it, _, cx| it.front_terminal().unwrap().read(cx).text()).unwrap()
    };
    let enter = |line: &str, cx: &mut TestAppContext| {
        window
            .update(cx, |it, _, cx| {
                let terminal = it.front_terminal().unwrap().clone();
                terminal.update(cx, |pane, cx| pane.type_text(&format!("{line}\r"), cx));
            })
            .unwrap();
    };
    window.update(cx, |it, window, cx| it.new_tab(window, cx)).unwrap();
    until(cx, |cx| !text(cx).trim().is_empty());
    enter("pwd", cx);
    let wanted = real.file_name().unwrap().to_string_lossy().into_owned();
    until(cx, |cx| text(cx).contains(&wanted));
    // What runs in it is found, and named.
    enter("sleep 30", cx);
    until(cx, |cx| {
        let runs =
            window.update(cx, |it, _, cx| it.front_terminal().unwrap().read(cx).runs_something());
        runs.unwrap()()
    });
    window
        .update(cx, |it, window, cx| {
            let tab = it.tabs().selected_id().unwrap();
            it.close_tabs(vec![tab], window, cx);
        })
        .unwrap();
    until(cx, |cx| cx.has_pending_prompt());
    let (_, says) = cx.pending_prompt().unwrap();
    assert!(says.starts_with("Still running:"), "{says}");
    answer("End Now", cx);
    assert_eq!(tabs(window, cx).len(), 1);
    // It starts once it is seen for the first time.
    until(cx, |cx| !text(cx).trim().is_empty());
    enter("exit 0", cx);
    until(cx, |cx| cx.windows().is_empty());
    assert!(!cx.has_pending_prompt());
}

/// A layout's command that the person typed before is said, as every line is that the app
/// doesn't type; of a terminal that was closed there is nothing to say.
#[cfg(unix)]
#[gpui::test]
fn a_command_that_isnt_typed_is_said(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt as _;
    let folder = tempfile::tempdir().unwrap();
    let never_waits = folder.path().join("sh");
    std::fs::write(&never_waits, "#!/bin/sh\nexec sleep 600\n").unwrap();
    std::fs::set_permissions(&never_waits, std::fs::Permissions::from_mode(0o755)).unwrap();
    cx.executor().allow_parking();
    let mut editing = cx.update(Editing::isolated);
    editing.launch.shell = Some(never_waits.to_str().unwrap().into());
    let window = cx.add_window(|window, cx| workspace(&editing, First::Terminal(None), window, cx));
    let starts = |terminal: &Entity<TerminalPane>, cx: &mut TestAppContext| {
        let (commands, panes) = (vec![Some("make run".into())], vec![Some(terminal.downgrade())]);
        let starts = |_: &mut Workspace, window: &mut Window, cx: &mut Context<Workspace>| {
            crate::layouts::start_commands(&editing, commands, panes, false, window, cx);
        };
        window.update(cx, starts).unwrap();
    };
    let said = |cx: &mut TestAppContext| window.update(cx, |it, _, _| it.corner_words()).unwrap();
    let loose = window.update(cx, |it, window, cx| it.loose_terminal(None, window, cx));
    let loose = loose.unwrap().unwrap();
    starts(&loose, cx);
    let gone = loose.downgrade();
    drop(loose);
    until(cx, |_| gone.upgrade().is_none());
    cx.executor().advance_clock(Duration::from_secs(1));
    cx.run_until_parked();
    assert_eq!(said(cx), None);

    let front = window.update(cx, |it, _, _| it.front_terminal().unwrap().clone()).unwrap();
    starts(&front, cx);
    // It looks at the shell, and waits for it.
    cx.run_until_parked();
    front.update(cx, |it, cx| it.type_text("x", cx));
    until(cx, |cx| said(cx).is_some());
    let words = said(cx).unwrap();
    assert_eq!(words, "“make run” wasn’t typed: something else was typed there first");
}

/// The rail has the files, a press on a row of theirs opens a tab, and the
/// sidebar is the next window's as it was left.
#[gpui::test]
fn the_sidebar_is_as_it_was_left(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("a.txt");
    std::fs::write(&file, "one\n").unwrap();
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let editing = cx.update(Editing::isolated);
    let open = |cx: &mut TestAppContext| {
        let (editing, first) = (editing.clone(), First::File(file.clone()));
        cx.add_window(move |window, cx| workspace(&editing, first, window, cx))
    };
    let shown = |window: WindowHandle<Workspace>, cx: &mut TestAppContext| {
        window.read_with(cx, |it, _| it.shown_panel().map(|it| it.about().id)).unwrap()
    };
    let window = open(cx);
    cx.run_until_parked();
    assert_eq!(shown(window, cx), Some("files"));
    window.update(cx, |it, window, cx| it.toggle_sidebar(window, cx)).unwrap();
    cx.run_until_parked();
    assert_eq!(shown(window, cx), None);
    let another = open(cx);
    assert_eq!(shown(another, cx), None);
    let kept = crate::kept::Kept::open(&editing.launch.platform);
    assert!(!kept.sidebar().is_open);
}

/// A pull request picked in Overgit comes in its pane, and Overgit stays beside it however
/// narrow the window: its row says which one the pane shows.
#[gpui::test]
fn overgit_stays_beside_the_pull_request_it_opened(cx: &mut TestAppContext) {
    let folder = tempfile::tempdir().unwrap();
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let editing = cx.update(Editing::isolated);
    let first = First::Terminal(Some(folder.path().to_owned()));
    let window = cx.add_window(move |window, cx| workspace(&editing, first, window, cx));
    let mut inside = VisualTestContext::from_window(window.into(), cx);
    inside.simulate_resize(gpui::size(gpui::px(900.0), gpui::px(800.0)));
    window.update(&mut inside, |it, window, cx| it.show_panel(OVERGIT.id, window, cx)).unwrap();
    inside.run_until_parked();
    window
        .update(&mut inside, |_, window, cx| {
            let overgit = crate::pulls::overgit_of(cx.entity_id(), cx).unwrap();
            overgit.open_pull(7, window, cx);
        })
        .unwrap();
    inside.run_until_parked();
    let shown = window
        .read_with(&inside, |it, _| {
            let id = |it: &Rc<dyn overterm_window::Panel>| it.about().id;
            (it.shown_panel().map(id), it.shown_aside().map(id))
        })
        .unwrap();
    assert_eq!(shown, (Some(OVERGIT.id), Some(overterm_pullrequests::PULL_REQUEST.id)));
}

/// Each terminal's programs carry a name that is its alone, and this run's.
#[gpui::test]
fn a_panes_programs_are_marked(cx: &mut TestAppContext) {
    use overterm_activity::origin::{Run, RunKind};
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let editing = cx.update(Editing::isolated);
    let window = cx.add_window(|window, cx| workspace(&editing, First::Terminal(None), window, cx));
    let open = |cx: &mut TestAppContext| {
        let host = editing.clone();
        window.update(cx, |_, window, cx| host.terminal(None, window, cx).unwrap()).unwrap()
    };
    let (one, two) = (open(cx), open(cx));
    let tag = |pane: &_, cx: &TestAppContext| editing.panes.read_with(cx, |it, _| it.tag(pane));
    let (first, second) = (tag(&one, cx).unwrap(), tag(&two, cx).unwrap());
    assert_ne!(first, second);
    // A name the bridge takes as well.
    let is_plain = |c: char| c.is_ascii_alphanumeric() || c == '-';
    assert!(first.len() <= 64 && first.chars().all(is_plain), "{first}");
    let variables = editing.panes.read_with(cx, |it, _| it.variables(&first));
    let [(tab, said), (run, by)] = &variables[..] else { panic!("{variables:?}") };
    assert_eq!((tab.as_str(), &**said, run.as_str()), ("OVERTERM_TAB_ID", &*first, "OVERTERM_RUN"));
    let run: Run = by.parse().unwrap();
    assert_eq!((run.kind, run.id.pid), (RunKind::Isolated, std::process::id()));
    // One that is gone is forgotten.
    let count = |cx: &TestAppContext| editing.panes.read_with(cx, |it, _| it.len());
    assert_eq!(count(cx), 3);
    drop((one, two));
    cx.run_until_parked();
    cx.update(|_| {});
    assert_eq!(count(cx), 1);
}

/// Each shell has its own words for what a saved command is filled with.
#[test]
fn a_saved_command_is_filled_in_the_words_of_the_shell() {
    let filled = overterm_kubernetes::Filled {
        command: "echo ${context} ${name}".into(),
        values: vec![("context", "it's".into()), ("name", "cart-0".into())],
    };
    let line = |shell| set_and_run(shell, "KUBECONFIG", "/a", Some(&Does::Line(filled.clone())));
    assert_eq!(line("zsh").unwrap(), r"export KUBECONFIG=/a; echo 'it'\''s' cart-0");
    assert_eq!(line("fish").unwrap(), r"set -gx KUBECONFIG /a; echo 'it\'s' cart-0");
    assert_eq!(line("pwsh").unwrap(), "$env:KUBECONFIG = '/a'; echo 'it''s' 'cart-0'");
    assert_eq!(line("cmd"), None);
}
