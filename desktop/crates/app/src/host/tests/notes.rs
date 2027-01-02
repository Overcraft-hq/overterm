//! The vault in a window of the app: a folder of the test's own.

use std::cell::RefCell;
use std::path::Path;
use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{
    ClipboardEntry, ClipboardItem, ExternalPaths, Image, ImageFormat, TestAppContext,
    VisualTestContext,
};
use overterm_editor::{CopyNoteLink, EditorEvent, GoToDefinition, NoteLink, NotesMentioning};
use overterm_notes_view::{Notes, Written};
use overterm_window::{AskPanel, ShowPanel};

use super::super::{change_open, open_at, written_in_front};
use super::{front, is_read, open_of};
use crate::editing::Editing;

/// The settings name what was chosen, and the panel's commands are the window's.
#[gpui::test]
fn a_chosen_vault_is_kept_and_its_daily_note_is_a_tab(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("a.txt");
    std::fs::write(&file, "one\n").unwrap();
    let vault = folder.path().join("vault");
    std::fs::create_dir(&vault).unwrap();
    let editing = cx.update(Editing::isolated);
    let window = open_of(&editing, file, cx);
    let mut inside = VisualTestContext::from_window(window.into(), cx);
    inside.dispatch_action(ShowPanel("notes"));
    inside.run_until_parked();
    let shown = window.read_with(cx, |it, _| it.shown_panel().map(|it| it.about().id)).unwrap();
    assert_eq!(shown, Some("notes"));
    // Chosen by nobody: none is.
    assert!(inside.debug_bounds("choose vault").is_some());

    editing.notes.update(cx, |it, cx| it.choose(&vault, cx));
    let named = |cx: &mut TestAppContext| {
        editing.settings.read_with(cx, |it, _| it.value("notes.vaultPath"))
    };
    until(cx, |cx| named(cx).and_then(|it| Some(it.as_str()? == vault.to_str()?)) == Some(true));
    let mut inside = VisualTestContext::from_window(window.into(), cx);
    inside.dispatch_action(AskPanel("notes.daily"));
    let front = |cx: &mut TestAppContext| {
        window.read_with(cx, |it, cx| it.front_item().map(|it| it.file(cx))).unwrap()
    };
    until(cx, |cx| front(cx).is_some_and(|it| it.parent().is_some_and(|it| is_same(it, &vault))));
    let made: Vec<_> = std::fs::read_dir(&vault).unwrap().map(|it| it.unwrap().path()).collect();
    assert_eq!(made.len(), 1, "{made:?}");
}

/// The pages are asked what they show, and with nothing there each says what to do first.
#[gpui::test]
fn what_cannot_be_drawn_is_said(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("a.txt");
    std::fs::write(&file, "one\n").unwrap();
    let vault = folder.path().join("vault");
    std::fs::create_dir(&vault).unwrap();
    let editing = cx.update(Editing::isolated);
    let window = open_of(&editing, file, cx);
    editing.notes.update(cx, |it, cx| it.choose(&vault, cx));
    until(cx, |cx| editing.settings.read_with(cx, |it, _| it.value("notes.vaultPath")).is_some());
    for (command, says) in [
        ("notes.drawCompose", "No compose stack"),
        ("notes.drawPlan", "No Terraform plan"),
        ("notes.drawKubeTree", "No Kubernetes tree"),
    ] {
        let can = overterm_notes_view::can_draw();
        let says = if can { says } else { "A drawing is made of something on a Mac only" };
        let mut inside = VisualTestContext::from_window(window.into(), cx);
        inside.dispatch_action(AskPanel(command));
        until(cx, |cx| {
            let said = window.read_with(cx, |it, _| it.corner_words()).unwrap();
            said.is_some_and(|it| it.starts_with(says))
        });
    }
    assert_eq!(std::fs::read_dir(&vault).unwrap().count(), 0);
}

/// As a rename has it: one step to undo, and the person's to save.
#[gpui::test]
fn an_open_text_is_changed_as_an_edit_of_it(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("Idea.md");
    std::fs::write(&file, "[[Plan]]\n").unwrap();
    let editing = cx.update(Editing::isolated);
    let windows = [open_of(&editing, file.clone(), cx), open_of(&editing, file.clone(), cx)];
    let editors = windows.map(|window| {
        let document = front(window, cx);
        document.read_with(cx, |it, _| it.editor().cloned()).unwrap()
    });
    editors.iter().for_each(|it| is_read(it, cx));
    let typed = "before\n[[Plan]]\n";
    windows[1]
        .update(cx, |_, w, cx| editors[1].update(cx, |it, cx| it.set_text(typed, w, cx)))
        .unwrap();
    let change = |text: &str| text.replace("Plan", "Scheme");
    assert!(cx.update(|cx| change_open(&file, &change, cx)));
    let texts = |cx: &mut TestAppContext| {
        editors
            .each_ref()
            .map(|it| it.read_with(cx, |it, _| (it.text().to_string(), it.is_unsaved())))
    };
    // The one that has nothing unsaved goes by the file.
    let untouched = ("[[Plan]]\n".to_owned(), false);
    assert_eq!(texts(cx), [untouched.clone(), ("before\n[[Scheme]]\n".into(), true)]);
    assert_eq!(std::fs::read_to_string(&file).unwrap(), "[[Plan]]\n");
    let mut inside = VisualTestContext::from_window(windows[1].into(), cx);
    inside.dispatch_action(overterm_field::edit::Undo);
    assert_eq!(texts(cx), [untouched, (typed.into(), true)]);

    let nowhere = folder.path().join("Other.md");
    std::fs::write(&nowhere, "").unwrap();
    assert!(!cx.update(|cx| change_open(&nowhere, &change, cx)));
}

/// What it lists comes first, and its text is the other side of it.
#[gpui::test]
fn a_base_and_a_canvas_open_as_what_they_show(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let vault = tempfile::tempdir().unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    let editing = cx.update(Editing::isolated);
    editing.notes.update(cx, |it, cx| it.choose(vault.path(), cx));
    let named = |cx: &mut TestAppContext| {
        editing.settings.read_with(cx, |it, _| it.value("notes.vaultPath"))
    };
    until(cx, |cx| named(cx).is_some_and(|it| it.as_str().is_some_and(|it| !it.is_empty())));
    let scene = "{\"mine\": 1, \"elements\": []}";
    let files = [
        ("All.base", "views: []\n"),
        ("Board.canvas", "{\"mine\": 1, \"nodes\": []}"),
        ("Plan.excalidraw", scene),
    ];
    let places = [(&vault, false), (&elsewhere, true)];
    for ((name, text), (folder, shows_text)) in
        files.iter().flat_map(|it| places.map(|place| (it, place)))
    {
        let file = folder.path().join(name);
        std::fs::write(&file, text).unwrap();
        let window = open_of(&editing, file, cx);
        let document = front(window, cx);
        until(cx, |cx| document.read_with(cx, |it, _| it.editor().is_some()));
        let (shown, has_both) = document.read_with(cx, |it, _| (it.shows_text(), it.has_both()));
        // A drawing's text says more where nothing can lay it.
        let is_text = shows_text || (*text == scene && !overterm_notes_view::can_draw());
        assert_eq!((shown, has_both), (is_text, !shows_text), "{name}");
        // Its text is as it is written, a press away, and nothing here writes it.
        let editor = document.read_with(cx, |it, _| it.editor().unwrap().clone());
        until(cx, |cx| editor.read_with(cx, |it, _| *it.text() == *text));
        assert!(!editor.read_with(cx, |it, _| it.is_live_preview() || it.is_unsaved()));
        assert_eq!(std::fs::read_to_string(folder.path().join(name)).unwrap(), *text);
    }
}

/// Where the system lays the drawing's page is the pane's width, however long its path is.
#[cfg(target_os = "macos")]
#[gpui::test]
fn a_drawing_stays_in_its_pane_under_a_long_path(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let vault = tempfile::tempdir().unwrap();
    let long = ["a folder with a long name"; 24].join("/");
    let folder = vault.path().join(long);
    std::fs::create_dir_all(&folder).unwrap();
    let editing = cx.update(Editing::isolated);
    editing.notes.update(cx, |it, cx| it.choose(vault.path(), cx));
    let named = |cx: &mut TestAppContext| {
        editing.settings.read_with(cx, |it, _| it.value("notes.vaultPath"))
    };
    until(cx, |cx| named(cx).is_some_and(|it| it.as_str().is_some_and(|it| !it.is_empty())));
    let mut places = Vec::new();
    for folder in [vault.path(), &folder] {
        let file = folder.join("Plan.excalidraw");
        std::fs::write(&file, "{\"elements\": []}").unwrap();
        let window = open_of(&editing, file, cx);
        let document = front(window, cx);
        until(cx, |cx| document.read_with(cx, |it, _| it.editor().is_some()));
        let mut inside = VisualTestContext::from_window(window.into(), cx);
        for width in [1200.0, 600.0, 1400.0] {
            inside.simulate_resize(gpui::size(gpui::px(width), gpui::px(700.0)));
            inside.run_until_parked();
            let at = inside.debug_bounds("reader").expect("the drawing");
            assert!(at.left() >= gpui::px(0.0) && at.right() <= gpui::px(width), "{at:?}");
            places.push(at);
        }
    }
    assert_eq!(places[..3], places[3..]);
}

fn is_same(one: &Path, other: &Path) -> bool {
    one.canonicalize().ok() == other.canonicalize().ok()
}

/// From what it looks like read, which is brought for it.
#[gpui::test]
fn a_printed_note_is_brought_as_it_is_read(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let vault = tempfile::tempdir().unwrap();
    let file = vault.path().join("Idea.md");
    std::fs::write(&file, "one\n").unwrap();
    let editing = cx.update(Editing::isolated);
    editing.notes.update(cx, |it, cx| it.choose(vault.path(), cx));
    let window = open_of(&editing, file, cx);
    let document = front(window, cx);
    until(cx, |cx| document.read_with(cx, |it, _| it.has_both() && it.editor().is_some()));
    assert!(document.read_with(cx, |it, _| it.shows_text()));
    window.update(cx, |_, w, cx| document.update(cx, |it, cx| it.print(None, w, cx))).unwrap();
    assert!(!document.read_with(cx, |it, _| it.shows_text()));
}

/// A line of the notes' panel, an outline's or a task's: it counts them from 0.
#[gpui::test]
fn the_panels_lines_are_the_texts(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("Idea.md");
    std::fs::write(&file, "one\ntwo\nthree\n").unwrap();
    let editing = cx.update(Editing::isolated);
    let window = open_of(&editing, file.clone(), cx);
    let editor = super::editor(window, cx);
    is_read(&editor, cx);
    for (line, at) in [(2, 8), (0, 0), (1, 4)] {
        window.update(cx, |_, window, cx| open_at(&file, line, window, cx)).unwrap();
        cx.run_until_parked();
        let caret = editor.read_with(cx, |it, cx| it.selections(cx)[0].clone());
        assert_eq!(caret, at..at);
    }
}

/// The vault's notes are drawn as what they say, and a link pressed in one opens the
/// other where it says; a file outside it is as it is written.
#[gpui::test]
fn a_notes_text_is_in_live_preview(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let vault = tempfile::tempdir().unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    let plan = "# One\n\n# Goals\nit\n";
    std::fs::write(vault.path().join("Plan.md"), plan).unwrap();
    let editing = cx.update(Editing::isolated);
    editing.notes.update(cx, |it, cx| it.choose(vault.path(), cx));
    let mut opened = Vec::new();
    for (folder, is_note) in [(&vault, true), (&elsewhere, false)] {
        let file = folder.path().join("Idea.md");
        std::fs::write(&file, "see [[Plan#Goals]]\nend\n").unwrap();
        let window = open_of(&editing, file, cx);
        let document = front(window, cx);
        until(cx, |cx| document.read_with(cx, |it, _| it.editor().is_some()));
        let editor = super::editor(window, cx);
        is_read(&editor, cx);
        until(cx, |cx| editor.read_with(cx, |it, _| it.is_live_preview() == is_note));
        opened.push((window, document, editor));
    }
    let (window, document, editor) = opened.swap_remove(0);

    // As the person turns it, whatever the settings go on to say.
    let turn = |cx: &mut TestAppContext| {
        window.update(cx, |_, w, cx| document.update(cx, |it, cx| it.turn_live(w, cx))).unwrap();
        editor.read_with(cx, |it, _| it.is_live_preview())
    };
    assert!(!turn(cx));
    window
        .update(cx, |_, w, cx| document.update(cx, |it, cx| it.prefer(&editing.settings, w, cx)))
        .unwrap();
    assert!(!editor.read_with(cx, |it, _| it.is_live_preview()));
    assert!(turn(cx));

    let to =
        NoteLink::Note { target: "Plan".into(), anchor: Some("Goals".into()), is_markdown: false };
    editor.update(cx, |_, cx| cx.emit(EditorEvent::Follow(to)));
    let goals = plan.find("# Goals").unwrap();
    until(cx, |cx| {
        let shown = front(window, cx);
        let editor = shown.read_with(cx, |it, _| it.editor().cloned());
        let is_plan = shown.read_with(cx, |it, _| it.file().ends_with("Plan.md"));
        let at = editor.map(|it| it.read_with(cx, |it, cx| it.selections(cx)[0].clone()));
        is_plan && at == Some(goals..goals)
    });
    let shown = front(window, cx);
    assert!(shown.read_with(cx, |it, _| it.shows_text()), "to be written in");
}

/// The vault offers its notes to `[[` in one of them, and reads them for that; to a file
/// outside it nothing is offered.
#[gpui::test]
fn a_note_is_written_with_what_its_vault_has(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let vault = tempfile::tempdir().unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    std::fs::create_dir(vault.path().join("Work")).unwrap();
    std::fs::write(vault.path().join("Work/Plan.md"), "# Goals\n").unwrap();
    let editing = cx.update(Editing::isolated);
    editing.notes.update(cx, |it, cx| it.choose(vault.path(), cx));
    for (folder, is_note) in [(&vault, true), (&elsewhere, false)] {
        let file = folder.path().join("Idea.md");
        std::fs::write(&file, "- one\n").unwrap();
        let window = open_of(&editing, file, cx);
        let document = front(window, cx);
        until(cx, |cx| document.read_with(cx, |it, _| it.editor().is_some()));
        let editor = super::editor(window, cx);
        is_read(&editor, cx);
        until(cx, |cx| editor.read_with(cx, |it, _| it.is_note() == is_note));
        editor.update(cx, |it, cx| it.select(std::slice::from_ref(&(5..5)), cx));
        let inside = &mut VisualTestContext::from_window(window.into(), cx);
        inside.simulate_input(" [[Pla");
        until(inside, |cx| {
            let offered = editor.update(cx, |it, cx| it.offered(cx));
            offered == if is_note { vec!["Plan".to_owned()] } else { Vec::new() }
        });
        inside.simulate_keystrokes("enter");
        inside.run_until_parked();
        let text = editor.read_with(inside, |it, _| it.text().to_string());
        let wanted = if is_note { "- one [[Plan]]\n" } else { "- one [[Pla\n]]\n" };
        assert_eq!(text, wanted);
    }
}

/// A picture pasted into a note is a file of its vault, shown where the caret is, and so
/// are pictures copied as files; anything else is pasted as text.
#[gpui::test]
fn a_picture_pasted_into_a_note_is_kept_in_its_vault(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let vault = tempfile::tempdir().unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    std::fs::create_dir(vault.path().join(".obsidian")).unwrap();
    let says = r#"{"attachmentFolderPath": "Files"}"#;
    std::fs::write(vault.path().join(".obsidian/app.json"), says).unwrap();
    let editing = cx.update(Editing::isolated);
    editing.notes.update(cx, |it, cx| it.choose(vault.path(), cx));
    let file = vault.path().join("Idea.md");
    std::fs::write(&file, "see \n").unwrap();
    let window = open_of(&editing, file, cx);
    let document = front(window, cx);
    until(cx, |cx| document.read_with(cx, |it, _| it.editor().is_some()));
    let editor = super::editor(window, cx);
    is_read(&editor, cx);
    until(cx, |cx| editor.read_with(cx, |it, _| it.is_note()));
    editor.update(cx, |it, cx| it.select(std::slice::from_ref(&(4..4)), cx));
    let inside = &mut VisualTestContext::from_window(window.into(), cx);
    let paste = if cfg!(target_os = "macos") { "cmd-v" } else { "ctrl-v" };
    let text = |cx: &mut TestAppContext| editor.read_with(cx, |it, _| it.text().to_string());

    let image = Image::from_bytes(ImageFormat::Png, vec![1, 2, 3]);
    inside.write_to_clipboard(ClipboardItem::new_image(&image));
    inside.simulate_keystrokes(paste);
    until(inside, |cx| text(cx) != "see \n");
    let kept = std::fs::read_dir(vault.path().join("Files")).unwrap();
    let kept: Vec<_> = kept.map(|it| it.unwrap()).collect();
    let [kept] = &kept[..] else { panic!("{kept:?}") };
    let name = kept.file_name().into_string().unwrap();
    assert!(name.starts_with("Pasted image 20") && name.ends_with(".png"), "{name}");
    assert_eq!(std::fs::read(kept.path()).unwrap(), [1, 2, 3]);
    assert_eq!(text(inside), format!("see ![[{name}]]\n"));

    // Files, of which one's name is taken; what isn't shown in a note isn't kept.
    let files = ["Map.png", "Paper.pdf", "notes.zip"].map(|it| elsewhere.path().join(it));
    for file in &files {
        std::fs::write(file, "it").unwrap();
    }
    std::fs::write(vault.path().join("Files/Map.png"), "another").unwrap();
    let before = text(inside);
    let copied = ExternalPaths(files.iter().cloned().collect());
    let copied = ClipboardItem { entries: vec![ClipboardEntry::ExternalPaths(copied)] };
    inside.write_to_clipboard(copied);
    inside.simulate_keystrokes(paste);
    until(inside, |cx| text(cx) != before);
    let shown = "![[Map 1.png]]\n![[Paper.pdf]]";
    assert_eq!(text(inside), format!("see ![[{name}]]{shown}\n"));
    assert_eq!(std::fs::read(vault.path().join("Files/Map.png")).unwrap(), b"another");
    assert!(!vault.path().join("Files/notes.zip").exists());
}

/// ⌘K finds a note by a letter of it, with the panel never shown, and makes the one that
/// isn't there.
#[gpui::test]
fn the_palette_opens_a_note_and_makes_one(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let folder = tempfile::tempdir().unwrap();
    let vault = folder.path().join("vault");
    std::fs::create_dir_all(vault.join("Work")).unwrap();
    std::fs::write(vault.join("Work/Zeppelin.md"), "# Zeppelin\n").unwrap();
    let file = folder.path().join("a.txt");
    std::fs::write(&file, "one\n").unwrap();
    let editing = cx.update(Editing::isolated);
    let window = open_of(&editing, file, cx);
    editing.notes.update(cx, |it, cx| it.choose(&vault, cx));
    let is_set = |cx: &mut TestAppContext| {
        editing.settings.read_with(cx, |it, _| it.value("notes.vaultPath").is_some())
    };
    until(cx, is_set);
    // Read by then: the list has what comes later too, which is a test of its own.
    let offers = Notes::offers(&editing.notes, None);
    until(cx, |cx| !cx.update(|cx| offers.of("zeppel", cx).0).is_empty());
    let typed = |text: &str, cx: &mut TestAppContext| {
        let mut inside = VisualTestContext::from_window(window.into(), cx);
        inside.dispatch_action(overterm_window::commands::CommandPalette);
        inside.run_until_parked();
        inside.simulate_input(text);
        inside.simulate_keystrokes("enter");
    };
    let shows = |name: &'static str| {
        move |cx: &mut TestAppContext| {
            let shown = front(window, cx);
            shown.read_with(cx, |it, _| it.file().ends_with(name))
        }
    };
    typed("zeppel", cx);
    until(cx, shows("Work/Zeppelin.md"));
    typed("Qwxz plan", cx);
    until(cx, shows("Qwxz plan.md"));
    assert_eq!(std::fs::read_to_string(vault.join("Qwxz plan.md")).unwrap(), "");
}

/// A block of shell is asked about, whole and with where it goes, and run by a real shell:
/// in a new terminal while there is none beside the note, or else in that one.
#[cfg(unix)]
#[gpui::test]
fn a_block_is_asked_about_and_run(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let folder = tempfile::tempdir().unwrap();
    let vault = folder.path().canonicalize().unwrap();
    let note = vault.join("Steps.md");
    std::fs::write(&note, "# Steps\n\n```sh\necho one >> made\npwd >> made\n```\n").unwrap();
    let mut editing = cx.update(Editing::isolated);
    editing.launch.shell = Some("/bin/bash".into());
    editing.notes.update(cx, |it, cx| it.choose(&vault, cx));
    let window = open_of(&editing, note, cx);
    let document = front(window, cx);
    until(cx, |cx| document.read_with(cx, |it, _| it.editor().is_some()));
    let editor = super::editor(window, cx);
    is_read(&editor, cx);
    until(cx, |cx| editor.read_with(cx, |it, _| it.is_note()));
    let block = |at: usize, cx: &mut TestAppContext| {
        editor.update(cx, |it, cx| it.select(std::slice::from_ref(&(at..at)), cx));
        document.read_with(cx, |it, cx| it.block_at_caret(cx))
    };
    assert_eq!(block(0, cx), None, "the caret is in none");
    let command = block(15, cx).unwrap();
    assert_eq!(command, "echo one >> made\npwd >> made");
    let ask = |cx: &mut TestAppContext| {
        let asks = window.update(cx, |_, window, cx| {
            document.update(cx, |it, cx| it.ask_to_run(command.clone(), window, cx));
        });
        asks.unwrap();
        until(cx, |cx| cx.has_pending_prompt());
        cx.pending_prompt().unwrap()
    };
    let made = vault.join("made");
    let (question, detail) = ask(cx);
    assert!(question.starts_with("Run this in a new terminal in "), "{question}");
    assert!(question.contains(vault.file_name().unwrap().to_str().unwrap()), "{question}");
    assert!(detail.contains("echo one >> made") && detail.contains("pwd >> made"), "{detail}");
    super::answer("Cancel", cx);
    let count =
        |cx: &mut TestAppContext| window.read_with(cx, |it, _| it.tabs().iter().count()).unwrap();
    assert_eq!((count(cx), made.exists()), (1, false));
    ask(cx);
    super::answer("Run", cx);
    let ran = || std::fs::read_to_string(&made).unwrap_or_default();
    let wanted = format!("one\n{}\n", vault.display());
    until(cx, |_| ran() == wanted);
    assert_eq!(count(cx), 2);

    // With a prompt beside it, there; not once something is typed at that.
    let first = window.update(cx, |it, window, cx| {
        let id = it.tabs().iter().next().unwrap().id;
        it.go_to(id, window, cx);
    });
    first.unwrap();
    let mut inside = VisualTestContext::from_window(window.into(), cx);
    inside.dispatch_action(overterm_window::commands::SplitRight);
    let waits = |cx: &mut TestAppContext| {
        window.read_with(cx, |it, cx| !it.free_terminals(cx).is_empty()).unwrap()
    };
    until(cx, waits);
    std::fs::remove_file(&made).unwrap();
    let (question, _) = ask(cx);
    assert!(question.starts_with("Run this in “"), "{question}");
    let terminal = window.read_with(cx, |it, cx| it.free_terminals(cx).remove(0).0).unwrap();
    terminal.update(cx, |it, cx| it.paste_text("no", cx));
    until(cx, |cx| !waits(cx));
    super::answer("Run", cx);
    cx.run_until_parked();
    assert!(!made.exists(), "the line was the person's");
    VisualTestContext::from_window(window.into(), cx).simulate_keystrokes("ctrl-u");
    until(cx, waits);
    ask(cx);
    super::answer("Run", cx);
    until(cx, |_| ran().starts_with("one\n") && ran().lines().count() == 2);
    assert_eq!(count(cx), 2);
}

/// A template of the vault goes in at the caret, filled in for the note.
#[gpui::test]
fn a_template_is_put_into_the_note(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let vault = tempfile::tempdir().unwrap();
    let place = |path: &str| vault.path().join(path);
    for folder in [".obsidian", "Templates"] {
        std::fs::create_dir(place(folder)).unwrap();
    }
    std::fs::write(place(".obsidian/templates.json"), r#"{"folder":"Templates"}"#).unwrap();
    std::fs::write(place("Templates/Meeting.md"), "## {{title}} at noon\n").unwrap();
    std::fs::write(place("Plan.md"), "a\nb\n").unwrap();
    let editing = cx.update(Editing::isolated);
    editing.notes.update(cx, |it, cx| it.choose(vault.path(), cx));
    let window = open_of(&editing, place("Plan.md"), cx);
    let document = front(window, cx);
    until(cx, |cx| document.read_with(cx, |it, _| it.editor().is_some()));
    let editor = super::editor(window, cx);
    is_read(&editor, cx);
    until(cx, |cx| editor.read_with(cx, |it, _| it.is_note()));
    editor.update(cx, |it, cx| it.select(std::slice::from_ref(&(2..2)), cx));
    let found = Rc::new(RefCell::new(None));
    let finds = found.clone();
    cx.update(|cx| {
        let rows = crate::noted::template_rows(&document, cx).unwrap();
        cx.spawn(async move |_| *finds.borrow_mut() = Some(rows.await)).detach();
    });
    until(cx, |_| found.borrow().is_some());
    let rows = found.take().unwrap();
    let titles: Vec<_> = rows.iter().map(|it| it.title.as_ref()).collect();
    assert_eq!(titles, ["Insert Template: Meeting"]);
    let overterm_palette_view::Does::Run(run) = &rows[0].does else { panic!("it is done") };
    VisualTestContext::from_window(window.into(), cx).update(|window, cx| run(window, cx));
    let text = |cx: &mut TestAppContext| editor.read_with(cx, |it, _| it.text().to_string());
    until(cx, |cx| text(cx) != "a\nb\n");
    assert_eq!(text(cx), "a\n## Plan at noon\nb\n");
}

/// Code that a note names opens at its line, from the checkout that a tab beside it is in.
#[gpui::test]
fn code_a_note_names_is_gone_to(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let vault = tempfile::tempdir().unwrap();
    let checkout = tempfile::tempdir().unwrap();
    let place = |path: &str| checkout.path().join(path);
    std::fs::create_dir(place("src")).unwrap();
    for file in ["src/a.rs", "src/b.rs"] {
        std::fs::write(place(file), "1\n2\n3\n").unwrap();
    }
    let git = std::process::Command::new("git")
        .args(["init", "--quiet"])
        .current_dir(checkout.path())
        .env("GIT_CONFIG_GLOBAL", place("none"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .status();
    assert!(git.unwrap().success());
    let mut editing = cx.update(Editing::isolated);
    let platform = editing.launch.platform.clone();
    let checkouts = crate::checkouts::Checkouts::new;
    let environment = platform.environment();
    editing.checkouts = Some(checkouts(&platform, &editing.launch.processes, environment));
    editing.notes.update(cx, |it, cx| it.choose(vault.path(), cx));
    let note = vault.path().join("Idea.md");
    std::fs::write(&note, "in `src/b.rs:2`\n").unwrap();
    let window = open_of(&editing, place("src/a.rs"), cx);
    until(cx, |cx| !cx.update(|cx| crate::host::checkouts(cx)).is_empty());
    window.update(cx, |it, window, cx| it.open_file(&note, window, cx)).unwrap();
    let document = front(window, cx);
    until(cx, |cx| document.read_with(cx, |it, _| it.editor().is_some()));
    let editor = super::editor(window, cx);
    is_read(&editor, cx);
    until(cx, |cx| editor.read_with(cx, |it, _| it.is_note()));
    editor.update(cx, |it, cx| it.select(std::slice::from_ref(&(6..6)), cx));
    let inside = &mut VisualTestContext::from_window(window.into(), cx);
    inside.dispatch_action(GoToDefinition);
    until(inside, |cx| {
        let shown = front(window, cx);
        let editor = shown.read_with(cx, |it, _| it.editor().cloned());
        let is_code = shown.read_with(cx, |it, _| it.file().ends_with("src/b.rs"));
        let at = editor.map(|it| it.read_with(cx, |it, cx| it.selections(cx)[0].clone()));
        is_code && at == Some(2..2)
    });
}

/// What is handed to an agent is what is open, saved or not.
#[gpui::test]
fn the_text_in_front_is_read_as_it_is_there(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("Idea.md");
    std::fs::write(&file, "one\ntwo\n").unwrap();
    let editing = cx.update(Editing::isolated);
    let window = open_of(&editing, file, cx);
    let editor = super::editor(window, cx);
    is_read(&editor, cx);
    let written = |cx: &mut TestAppContext| {
        window.update(cx, |it, _, cx| written_in_front(it, cx)).unwrap().unwrap()
    };
    assert_eq!(written(cx), Written { text: "one\ntwo\n".into(), selected: String::new() });
    let typed = "one\nzwei\n";
    window.update(cx, |_, w, cx| editor.update(cx, |it, cx| it.set_text(typed, w, cx))).unwrap();
    editor.update(cx, |it, cx| it.select(std::slice::from_ref(&(4..8)), cx));
    cx.run_until_parked();
    assert_eq!(written(cx), Written { text: typed.into(), selected: "zwei".into() });
}

#[track_caller]
fn until(cx: &mut TestAppContext, mut is_so: impl FnMut(&mut TestAppContext) -> bool) {
    let begun = Instant::now();
    loop {
        cx.executor().advance_clock(Duration::from_millis(100));
        cx.run_until_parked();
        if is_so(cx) {
            return;
        }
        assert!(begun.elapsed() < Duration::from_secs(30));
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A file of code is named in a note by its checkout's path and its lines, and the notes that
/// name it are looked for. A note itself has neither.
#[gpui::test]
fn code_is_named_for_a_note_and_the_notes_that_name_it_are_found(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    cx.update(overterm_editor::init);
    let (vault, shop) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    std::fs::write(vault.path().join("Plan.md"), "- fix `src/a.rs:2`\n").unwrap();
    std::fs::write(vault.path().join("Other.md"), "a.rs\n").unwrap();
    std::fs::create_dir_all(shop.path().join("src")).unwrap();
    std::fs::create_dir(shop.path().join(".git")).unwrap();
    let file = shop.path().join("src/a.rs");
    std::fs::write(&file, "one\ntwo\nthree\nfour\n").unwrap();
    let editing = cx.update(Editing::isolated);
    let window = open_of(&editing, file, cx);
    let editor = super::editor(window, cx);
    is_read(&editor, cx);
    let copied = |cx: &mut TestAppContext, selected: std::ops::Range<usize>| {
        cx.write_to_clipboard(ClipboardItem::new_string("before".into()));
        editor.update(cx, |it, cx| it.select(std::slice::from_ref(&selected), cx));
        let mut inside = VisualTestContext::from_window(window.into(), cx);
        inside.dispatch_action(CopyNoteLink);
        inside.run_until_parked();
        cx.read_from_clipboard().and_then(|it| it.text()).unwrap()
    };
    let on = editing.notes.update(cx, |it, cx| {
        let is_on = it.is_on();
        it.set(overterm_notes_view::Wishes::default(), cx);
        is_on
    });
    assert_eq!((on, copied(cx, 5..5).as_str()), (true, "before"), "none while notes are off");

    editing.notes.update(cx, |it, cx| it.choose(vault.path(), cx));
    until(cx, |cx| copied(cx, 5..5) == "`src/a.rs:2`");
    // Of the second line and the third, whose end is where the fourth begins.
    assert_eq!(copied(cx, 5..14), "`src/a.rs:2-3`");

    let mut inside = VisualTestContext::from_window(window.into(), cx);
    inside.dispatch_action(NotesMentioning);
    let rows = |cx: &mut TestAppContext| {
        cx.executor().advance_clock(Duration::from_millis(200));
        let view = window.update(cx, |it, window, cx| it.describe(window, cx)).unwrap();
        let rows = view.all("row").into_iter().filter(|it| it.id.starts_with("spotlight."));
        rows.map(|it| it.text.clone()).collect::<Vec<_>>()
    };
    until(cx, |cx| rows(cx) == ["Plan:1 · - fix `src/a.rs:2` · In note"]);

    let window = open_of(&editing, vault.path().join("Plan.md"), cx);
    let editor = super::editor(window, cx);
    is_read(&editor, cx);
    until(cx, |cx| editor.read_with(cx, |it, _| it.is_note()));
    cx.write_to_clipboard(ClipboardItem::new_string("before".into()));
    let mut inside = VisualTestContext::from_window(window.into(), cx);
    inside.dispatch_action(CopyNoteLink);
    inside.run_until_parked();
    assert_eq!(cx.read_from_clipboard().and_then(|it| it.text()).as_deref(), Some("before"));
}
