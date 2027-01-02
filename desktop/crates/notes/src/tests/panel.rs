use std::fs;

use gpui::TestAppContext;
use overterm_window::Panel as _;

use super::stage::{Stage, put, stage, unchosen, wishes};
use crate::panel::NotesPanel;
use crate::sides::{Side, SideLine};

fn reads(stage: &mut Stage) -> usize {
    stage.panel(|it, _, cx| it.book().map_or(0, |it| it.read(cx).reads))
}

fn shows(stage: &mut Stage, is_shown: bool) {
    stage.panel(|_, window, cx| {
        let panel = NotesPanel(cx.entity());
        window.defer(cx, move |window, cx| panel.set_shown(is_shown, window, cx));
    });
}

#[gpui::test]
fn without_a_vault_it_says_so_and_looks_for_none(cx: &mut TestAppContext) {
    let mut stage = unchosen(cx, &[("Plan.md", "")]);
    assert!(stage.panel(|it, _, _| it.book().is_none()));
    assert!(stage.cx.debug_bounds("choose vault").is_some());
    // Its list of vaults has nothing of Obsidian's: that isn't read in such a run.
    stage
        .panel(|it, window, cx| it.vault_menu(gpui::point(gpui::px(0.), gpui::px(0.)), window, cx));
    stage.until("the menu is up", |it| it.window(|it, _, cx| it.menu_labels(cx).is_some()));
    let labels = stage.window(|it, _, cx| it.menu_labels(cx).unwrap());
    let mut wanted = vec!["Open Folder as Vault…"];
    wanted.extend(cfg!(target_os = "macos").then_some(crate::verbs::IN_ICLOUD));
    assert_eq!(labels, wanted);
    // One is chosen: the settings are asked to name it, and it is what they name.
    let top = stage.top().to_owned();
    stage.panel(|it, _, cx| it.show_vault(&top, cx));
    assert_eq!(*stage.chosen.borrow(), [top]);
    assert!(!stage.top().join(".obsidian").exists());
}

/// The home is made up, as every isolated run's is.
#[gpui::test]
#[cfg(target_os = "macos")]
fn the_folder_in_icloud_is_taken_on_a_press_alone(cx: &mut TestAppContext) {
    let mut stage = unchosen(cx, &[]);
    let platform = stage.hub.read_with(&stage.cx, |it, _| it.platform.clone());
    let folder = overterm_notes::obsidian::in_icloud(&platform).unwrap();
    let press = |stage: &mut Stage| {
        let at = stage.cx.debug_bounds("use icloud").unwrap().center();
        stage.cx.simulate_click(at, gpui::Modifiers::none());
    };
    press(&mut stage);
    stage.until("it is said", |it| it.panel(|it, _, _| it.failed.is_some()));
    assert!(stage.chosen.borrow().is_empty());

    fs::create_dir_all(folder.parent().unwrap()).unwrap();
    stage.cx.run_until_parked();
    assert!(!folder.exists());
    press(&mut stage);
    stage.until("it is chosen", |it| !it.chosen.borrow().is_empty());
    assert_eq!(*stage.chosen.borrow(), std::slice::from_ref(&folder));
    assert!(folder.is_dir());
}

#[gpui::test]
fn it_reads_only_while_it_is_shown(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &[("Plan.md", ""), ("Work/Idea.md", "")]);
    assert_eq!(stage.rows(), ["Work", "Plan"]);
    put(stage.top(), "New.md", "");
    stage.until("a new note is seen", |it| it.rows().contains(&"New".to_owned()));

    shows(&mut stage, false);
    let before = reads(&mut stage);
    put(stage.top(), "Later.md", "");
    std::thread::sleep(std::time::Duration::from_millis(400));
    stage.cx.executor().advance_clock(std::time::Duration::from_secs(10));
    stage.cx.run_until_parked();
    assert_eq!(reads(&mut stage), before);
    assert!(!stage.rows().contains(&"Later".to_owned()));

    shows(&mut stage, true);
    stage.until("it is seen", |it| it.rows().contains(&"Later".to_owned()));
}

#[gpui::test]
fn obsidians_own_files_are_no_news(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &[("Plan.md", ""), (".obsidian/app.json", "{}")]);
    // The reading that follows the watcher's start is over.
    for _ in 0..40 {
        stage.cx.executor().advance_clock(std::time::Duration::from_secs(1));
        stage.cx.run_until_parked();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let before = reads(&mut stage);
    put(stage.top(), ".obsidian/workspace.json", "{}");
    put(stage.top(), ".trash/Old.md", "");
    std::thread::sleep(std::time::Duration::from_millis(500));
    stage.cx.run_until_parked();
    assert_eq!(reads(&mut stage), before);
}

/// The arrows walk the list while the field has the keyboard, and Return opens a note, not
/// the folder that stands over it.
#[gpui::test]
fn the_filter_walks_the_list(cx: &mut TestAppContext) {
    let files = [("Work/Idea one.md", ""), ("Work/Idea two.md", ""), ("Plan.md", "")];
    let mut stage = stage(cx, &files);
    let filters = |stage: &mut Stage, text: &str| {
        stage.panel(|it, window, cx| {
            it.filter.update(cx, |it, cx| it.set_text("", cx));
            window.focus(&gpui::Focusable::focus_handle(&it.filter, cx), cx);
        });
        stage.cx.run_until_parked();
        stage.cx.simulate_input(text);
        stage.cx.run_until_parked();
    };
    let selected = |stage: &mut Stage| stage.panel(|it, _, _| it.selected.clone());
    filters(&mut stage, "idea");
    assert_eq!(stage.rows(), ["Work", " Idea one", " Idea two"]);
    assert_eq!(selected(&mut stage), None);
    stage.cx.simulate_keystrokes("enter");
    assert_eq!(stage.front().as_deref(), Some("Work/Idea one.md"));
    filters(&mut stage, "idea");
    stage.cx.simulate_keystrokes("down down down");
    assert_eq!(selected(&mut stage).as_deref(), Some("Work/Idea two.md"));
    stage.cx.simulate_input("s");
    stage.cx.run_until_parked();
    assert_eq!(selected(&mut stage), None, "another list");
    stage.cx.simulate_keystrokes("backspace up");
    assert_eq!(selected(&mut stage).as_deref(), Some("Work/Idea two.md"), "the last of them");
    stage.cx.simulate_keystrokes("enter");
    assert_eq!(stage.front().as_deref(), Some("Work/Idea two.md"));
}

#[gpui::test]
fn a_note_is_found_and_opened_and_the_tree_shows_where_it_is(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &[("Plan.md", ""), ("Work/Deep/Idea.md", "[[Plan]]")]);
    stage.panel(|it, _, cx| {
        it.filter.update(cx, |it, cx| it.set_text("idea", cx));
        it.lay(cx);
    });
    assert_eq!(stage.rows(), ["Work", " Deep", "  Idea"]);
    let line = stage.line("Work/Deep/Idea.md");
    stage.panel(|it, window, cx| it.press(&line, window, cx));
    assert_eq!(stage.front().as_deref(), Some("Work/Deep/Idea.md"));
    stage.panel(|it, _, cx| {
        it.filter.update(cx, |it, cx| it.set_text("", cx));
        it.lay(cx);
    });
    assert_eq!(stage.rows(), ["Work", " Deep", "  Idea", "Plan"]);
    let selected = stage.panel(|it, _, _| (it.selected.clone(), it.current.clone()));
    assert_eq!(selected.0.as_deref(), Some("Work/Deep/Idea.md"));
    assert_eq!(selected.0, selected.1);

    // What links to the other one, and at which line.
    let line = stage.line("Plan.md");
    stage.panel(|it, window, cx| it.press(&line, window, cx));
    let from = stage.panel(|it, _, _| it.side_lines.clone());
    assert!(
        matches!(&from[1], SideLine::From { path, line: 0, .. } if path == "Work/Deep/Idea.md")
    );
    stage.panel(|it, window, cx| it.open_at("Work/Deep/Idea.md", 0, window, cx));
    assert_eq!(*stage.lines.borrow(), [(stage.top().join("Work/Deep/Idea.md"), 0)]);
}

#[gpui::test]
fn a_new_note_is_asked_a_name(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &[("Plan.md", "kept"), ("Untitled.md", "")]);
    stage.panel(|it, window, cx| it.ask_new_note(None, None, window, cx));
    stage.until("a name is asked", |it| it.panel(|it, _, _| it.sheet.is_some()));
    let offered = stage
        .panel(|it, _, cx| it.sheet.as_ref().unwrap().0.read(cx).field.read(cx).text().to_owned());
    assert_eq!(offered, "Untitled 1");
    // Nothing takes another's place, and nothing leaves the vault.
    stage.name("Plan");
    stage.until("it is refused", |it| it.refusal().is_some());
    assert_eq!(stage.refusal().unwrap(), "There is a note named “Plan” here already.");
    stage.name("../Out");
    stage.until("it is refused", |it| it.refusal().is_some());
    assert_eq!(stage.says("Plan.md"), "kept");
    stage.name("Thought");
    stage.until("it is open", |it| it.front().as_deref() == Some("Thought.md"));
    assert_eq!(stage.says("Thought.md"), "");
    assert!(stage.panel(|it, _, _| it.sheet.is_none()));

    stage.panel(|it, window, cx| it.ask_new_folder(String::new(), window, cx));
    stage.name("Work");
    stage.until("the folder is there", |it| it.rows().contains(&"Work".to_owned()));
}

#[gpui::test]
fn a_new_name_is_written_into_the_links(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &[("Plan.md", "x"), ("Idea.md", "see [[Plan|the plan]]")]);
    let line = stage.line("Plan.md");
    stage.panel(|it, window, cx| it.press(&line, window, cx));
    // What was typed in it would be lost: its tab begins anew at the other place.
    stage.leave_unsaved(true);
    stage.panel(|it, window, cx| it.ask_rename("Plan.md", window, cx));
    stage.name("Scheme");
    assert_eq!(stage.refusal().unwrap(), "“Plan” has unsaved changes: save it first.");
    assert!(stage.top().join("Plan.md").exists());

    stage.leave_unsaved(false);
    stage.name("Scheme");
    stage.until("it is moved", |it| it.top().join("Scheme.md").exists());
    stage.until("the link follows", |it| it.says("Idea.md") == "see [[Scheme|the plan]]");
    let open = stage.top().join("Scheme.md");
    stage.until("its tab follows", |it| {
        it.window(|it, _, cx| it.items().any(|it| it.1.file(cx) == open))
    });

    // And back again, both of them.
    stage.panel(|it, window, cx| it.ask_to_revert(window, cx));
    stage.until("it is asked", |it| it.cx.has_pending_prompt());
    stage.cx.simulate_prompt_answer("Put Back");
    stage.until("it is back", |it| it.top().join("Plan.md").exists());
    stage.until("the link is", |it| it.says("Idea.md") == "see [[Plan|the plan]]");
    // Nothing of it was ever in the vault.
    let mut names: Vec<_> =
        fs::read_dir(stage.top()).unwrap().map(|it| it.unwrap().file_name()).collect();
    names.sort();
    assert_eq!(names, ["Idea.md", "Plan.md"]);
}

#[gpui::test]
fn a_drop_moves_it_into_the_folder(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &[("Plan.md", ""), ("Work/Idea.md", ""), ("Work/Old/Plan.md", "")]);
    // Into itself: nothing happens.
    stage.panel(|it, window, cx| it.drop_on("Work", "Work/Old", window, cx));
    stage.panel(|it, window, cx| it.drop_on("Plan.md", "Work/Old", window, cx));
    let failed = stage.panel(|it, _, _| it.failed.clone());
    assert_eq!(failed.unwrap(), "There is a note named “Plan” here already.");
    stage.panel(|it, window, cx| it.drop_on("Plan.md", "Work", window, cx));
    stage.until("it is moved", |it| it.top().join("Work/Plan.md").exists());
    stage.until("it is seen", |it| it.rows() == ["Work", " Old", " Idea", " Plan"]);
    assert!(stage.top().join("Work/Old/Plan.md").exists());
}

#[gpui::test]
fn the_trash_is_asked_first(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &[("Plan.md", "x"), ("Idea.md", "[[Plan]]")]);
    let line = stage.line("Plan.md");
    stage.panel(|it, window, cx| it.press(&line, window, cx));
    for (answer, is_there) in [
        ("Cancel", true),
        (if cfg!(windows) { "Move to Recycle Bin" } else { "Move to Trash" }, false),
    ] {
        let line = line.clone();
        stage.panel(|it, window, cx| it.ask_to_trash(&line, window, cx));
        let (_, detail) = stage.cx.pending_prompt().unwrap();
        assert!(detail.contains("1 note links to it — “Idea” —"), "{detail}");
        stage.cx.simulate_prompt_answer(answer);
        if is_there {
            stage.cx.run_until_parked();
            assert!(stage.top().join("Plan.md").exists());
        } else {
            stage.until("it is gone", |it| !it.top().join("Plan.md").exists());
        }
    }
    stage.until("its tab too", |it| {
        it.window(|it, _, _| it.items().all(|it| it.1.as_any().is::<()>()))
    });
    stage.until("and its row", |it| it.rows() == ["Idea"]);
}

#[gpui::test]
fn a_task_is_ticked_where_it_is_written(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &[("Plan.md", "# Plan\r\n- [ ] one\r\n- [ ] two\r\n")]);
    stage.panel(|it, _, cx| {
        it.is_vaults = true;
        it.show_side(Some(Side::Tasks), cx);
    });
    let task = |stage: &mut Stage, words: &str| {
        let lines = stage.panel(|it, _, _| it.side_lines.clone());
        let mut all = lines.into_iter().filter_map(|it| match it {
            SideLine::Task(it) => Some(it),
            _ => None,
        });
        all.find(|it| it.words == words).unwrap()
    };
    let two = task(&mut stage, "two");
    // A line came before it since it was read.
    put(stage.top(), "Plan.md", "# Plan\r\nmore\r\n- [ ] one\r\n- [ ] two\r\n");
    stage.panel(|it, window, cx| it.tick(&two, window, cx));
    let done = "# Plan\r\nmore\r\n- [ ] one\r\n- [x] two\r\n";
    stage.until("it is ticked", |it| it.says("Plan.md") == done);

    let one = task(&mut stage, "one");
    put(stage.top(), "Plan.md", "nothing left");
    stage.panel(|it, window, cx| it.tick(&one, window, cx));
    stage.until("it is said", |it| it.panel(|it, _, _| it.failed.is_some()));
    assert_eq!(stage.says("Plan.md"), "nothing left");

    // What the person typed isn't written over: the note is shown instead.
    put(stage.top(), "Plan.md", "- [ ] one\n");
    stage.panel(|it, window, cx| it.open("Plan.md", window, cx));
    stage.leave_unsaved(true);
    let one = crate::sides::TaskLine { line: 0, ..one };
    stage.panel(|it, window, cx| it.tick(&one, window, cx));
    assert_eq!(stage.lines.borrow().last().unwrap().1, 0);
    assert_eq!(stage.says("Plan.md"), "- [ ] one\n");
}

/// What nobody saved gets the new link where it is now, and stays unsaved.
#[gpui::test]
fn an_open_notes_links_follow_in_its_text(cx: &mut TestAppContext) {
    let notes = [
        ("Plan.md", ""),
        ("Idea.md", "[[Plan]]"),
        ("None.md", "nothing"),
        ("Gone.md", "[[Plan]]"),
        ("Shut.md", "[[Plan]]"),
    ];
    let mut stage = stage(cx, &notes);
    stage.type_in("Idea.md", "a line before\n[[Plan|it]], not where it was");
    // One that has a link only since it was typed, and one that has none any more.
    stage.type_in("None.md", "now [[Plan#Part]]");
    stage.type_in("Gone.md", "nothing");
    stage.panel(|it, window, cx| it.ask_rename("Plan.md", window, cx));
    stage.name("Scheme");
    stage.until("the closed one is written", |it| it.says("Shut.md") == "[[Scheme]]");
    stage.until("the typed one is", |it| it.typed("Idea.md").contains("Scheme"));
    assert_eq!(stage.typed("Idea.md"), "a line before\n[[Scheme|it]], not where it was");
    assert_eq!(stage.typed("None.md"), "now [[Scheme#Part]]");
    assert_eq!(stage.typed("Gone.md"), "nothing");
    // Their files are the person's to save.
    assert_eq!(stage.says("Idea.md"), "[[Plan]]");
    assert_eq!(
        (stage.says("None.md"), stage.says("Gone.md")),
        ("nothing".into(), "[[Plan]]".into())
    );
    assert!(stage.panel(|it, _, _| it.failed.is_none()));
}

/// Closed while the disk was at work, a note is its file's again.
#[gpui::test]
fn a_note_closed_meanwhile_is_written(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &[("Plan.md", ""), ("Idea.md", "[[Plan]]")]);
    stage.type_in("Idea.md", "[[Plan]] typed");
    stage.open.borrow_mut().clear();
    stage.panel(|it, window, cx| it.ask_rename("Plan.md", window, cx));
    stage.name("Scheme");
    stage.until("it is written", |it| it.says("Idea.md") == "[[Scheme]]");
}

/// A folder that nothing can be written into: which notes have the new link is said.
#[cfg(unix)]
#[gpui::test]
fn what_was_written_and_what_was_not_is_said(cx: &mut TestAppContext) {
    use std::os::unix::fs::PermissionsExt as _;

    let notes =
        [("Plan.md", ""), ("Idea.md", "[[Plan]]"), ("B.md", "[[Plan]]"), ("Shut/C.md", "[[Plan]]")];
    let mut stage = stage(cx, &notes);
    stage.type_in("Idea.md", "[[Plan]]");
    let shut = stage.top().join("Shut");
    let may = |mode| fs::set_permissions(&shut, fs::Permissions::from_mode(mode)).unwrap();
    may(0o555);
    if fs::write(shut.join("probe"), "").is_ok() {
        // Root writes anywhere.
        return may(0o755);
    }
    stage.panel(|it, window, cx| it.ask_rename("Plan.md", window, cx));
    stage.name("Scheme");
    stage.until("it is said", |it| it.panel(|it, _, _| it.failed.is_some()));
    may(0o755);
    let said = stage.panel(|it, _, _| it.failed.clone()).unwrap().to_string();
    assert!(
        said.starts_with("It was moved, but its links weren’t changed in “Shut/C” ("),
        "{said}"
    );
    assert!(said.ends_with(" Changed: “B”, “Idea”."), "{said}");
    assert_eq!(
        (stage.says("Shut/C.md"), stage.says("B.md")),
        ("[[Plan]]".into(), "[[Scheme]]".into())
    );
}

#[gpui::test]
fn todays_note_and_the_days_beside_it(cx: &mut TestAppContext) {
    let daily = r#"{"folder":"Days","format":"YYYY-MM-DD","template":"Templates/Day"}"#;
    let mut stage = stage(
        cx,
        &[
            (".obsidian/daily-notes.json", daily),
            ("Templates/Day.md", "# {{title}}\n"),
            ("Days/2020-01-01.md", "long ago"),
            ("Days/2020-02-01.md", "then"),
        ],
    );
    // Also while the panel isn't on screen.
    shows(&mut stage, false);
    stage.panel(|it, window, cx| it.open_daily(window, cx));
    stage.until("it is open", |it| it.front().is_some());
    let today = stage.front().unwrap();
    let name = today.strip_prefix("Days/").unwrap().strip_suffix(".md").unwrap().to_owned();
    assert_eq!(stage.says(&today), format!("# {name}\n"));
    for (is_after, wanted) in
        [(false, "Days/2020-02-01.md"), (false, "Days/2020-01-01.md"), (true, "Days/2020-02-01.md")]
    {
        // The panel hears what is in front only on screen.
        let file = stage.window(|it, _, cx| it.front_item().map(|it| it.file(cx)));
        stage.panel(|it, window, cx| {
            it.front.file = file;
            it.step_daily(is_after, window, cx);
        });
        stage.until(wanted, |it| it.front().as_deref() == Some(wanted));
    }
    assert_eq!(fs::read_to_string(stage.top().join(".obsidian/daily-notes.json")).unwrap(), daily);
}

/// Where the plugin puts them, or where it was asked for; its settings stay as they are.
#[gpui::test]
fn a_new_drawing_is_where_the_plugin_has_them(cx: &mut TestAppContext) {
    const DATA: &str = ".obsidian/plugins/obsidian-excalidraw-plugin/data.json";
    let data = r#"{"folder":"Art","drawingFilenamePrefix":"D","drawingFilenameDateTime":""}"#;
    let mut stage = stage(cx, &[(DATA, data), ("In/Plan.md", "")]);
    for (folder, wanted) in [
        (None, "Art/D.excalidraw.md"),
        (None, "Art/D 1.excalidraw.md"),
        (Some("In"), "In/D.excalidraw.md"),
    ] {
        stage.panel(|it, window, cx| it.new_drawing(folder.map(Into::into), window, cx));
        stage.until(wanted, |it| it.front().as_deref() == Some(wanted));
        assert!(overterm_notes::drawing::is_drawn(wanted, &stage.says(wanted)));
    }
    assert_eq!(stage.says(DATA), data);
}

#[gpui::test]
fn a_checkouts_docs_stand_beside_the_vault(cx: &mut TestAppContext) {
    let mut stage = stage(cx, &[("Plan.md", "")]);
    let checkout = tempfile::tempdir().unwrap();
    put(checkout.path(), "docs/Guide.md", "");
    let top = checkout.path().to_owned();
    stage.panel(|it, _, cx| it.show_docs(Some(top), cx));
    stage.until("they are read", |it| it.rows() == ["Guide"]);
    let vault = stage.top().to_owned();
    // The settings are asked nothing, and the vault is there again.
    assert!(stage.chosen.borrow().is_empty());
    stage.panel(|it, _, cx| it.show_docs(None, cx));
    stage.until("the vault is shown", |it| it.rows() == ["Plan"]);
    // Another one by the settings.
    put(checkout.path(), "Other.md", "");
    let other = wishes(checkout.path());
    stage.hub.clone().update(&mut stage.cx, |it, cx| it.set(other, cx));
    stage.until("it is shown", |it| it.rows() == ["docs", "Other"]);
    assert!(vault.join("Plan.md").exists());
}

/// The filter knows names. What the notes say is the window's search's, with the vault that
/// the panel shows.
#[gpui::test]
fn what_no_note_is_called_is_looked_for_in_them(cx: &mut TestAppContext) {
    let files = [("Work/Idea.md", "one\n\nThe retry budget\n"), ("Budget.md", "")];
    let mut stage = stage(cx, &files);
    stage.panel(|it, _, cx| {
        it.filter.update(cx, |it, cx| it.set_text("retry budget", cx));
        it.lay(cx);
    });
    stage.cx.run_until_parked();
    let button = stage.cx.debug_bounds("search contents").expect("offered").center();
    stage.cx.simulate_click(button, gpui::Modifiers::default());
    stage.cx.run_until_parked();
    let (inside, words) = stage.handed.searches.borrow_mut().pop().expect("asked for");
    assert_eq!(words, "retry budget");

    let lines = stage.cx.update(|_, cx| inside.lines(&words, 5, cx));
    let lines = stage.cx.foreground_executor().block_test(lines);
    assert_eq!((lines.items.len(), lines.is_cut, lines.away), (1, false, 0));
    let line = &lines.items[0];
    assert_eq!((&*line.path, line.line, &*line.text), ("Work/Idea.md", 2, "The retry budget"));
    let names = stage.cx.update(|_, cx| inside.names("budget", 5, cx));
    let names = stage.cx.foreground_executor().block_test(names);
    assert_eq!(names.items, ["Budget.md"]);
    let file = stage.cx.update(|_, cx| inside.file("Budget.md", cx));
    assert!(file.is_some_and(|it| it.ends_with("Budget.md") && it.is_file()));
}
