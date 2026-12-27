//! A file in a window of its own: what a person tries the editor with until
//! there are tabs to open it in.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{AnyWindowHandle, App, Context, Entity, Focusable as _, Window, prelude::*};
use overterm_editor::{
    EditorEvent, EditorPane, Files, Options, Servers, Serving, Target, VimMemory,
};
use overterm_terminal::Launch;

use crate::Workspace;
use crate::config::Configuration;
use crate::document::Document;

/// The file the program was started with.
pub fn asked() -> Option<PathBuf> {
    named(std::env::args_os().nth(1)?)
}

fn named(file: OsString) -> Option<PathBuf> {
    // An option, or the system's own word to a program it starts.
    if file.to_string_lossy().starts_with('-') {
        return None;
    }
    // As the person means it, wherever the program goes later.
    std::path::absolute(file).ok()
}

/// What every file's window is made with.
#[derive(Clone)]
pub struct Editing {
    pub launch: Launch,
    pub configuration: Entity<Configuration>,
    /// Vim's memory, the servers, the checkouts' files and where the person
    /// was, all in it, are the same for all of them.
    pub options: Options,
}

impl Editing {
    pub fn new(
        launch: Launch,
        configuration: Entity<Configuration>,
        servers: &Arc<Servers>,
    ) -> Self {
        let asked = std::env::var("OVERTERM_EDITOR").unwrap_or_default();
        let environment = launch.platform.environment();
        let files = Files::new(&launch.platform, &launch.processes, environment);
        let options = Options { files: Some(files), ..options(&asked, servers) };
        Self { launch, configuration, options }
    }

    /// Nothing of the person's, and no server but one a test sets.
    #[cfg(test)]
    pub fn isolated(cx: &mut App) -> Self {
        let launch = crate::isolated();
        let configuration = Configuration::open(&launch.platform, cx);
        let nothing = overterm_platform::process::Environment::empty();
        let servers = Servers::new(&launch.platform, launch.processes.clone(), nothing);
        Self { launch, configuration, options: options("", &Arc::new(servers)) }
    }
}

/// The settings as `asked` has them, by their names in settings.json without
/// the `editor.`, until they are read from there: `vimMode` is on,
/// `languageServers=false` is off, and what isn't named is as it is by default.
fn options(asked: &str, servers: &Arc<Servers>) -> Options {
    let is_on = |name: &str, by_default: bool| {
        let said = |word: &str| match word.split_once('=') {
            Some((one, value)) => (one == name).then_some(value != "false"),
            None => (word == name).then_some(true),
        };
        asked.split_whitespace().rev().find_map(said).unwrap_or(by_default)
    };
    Options {
        vim: is_on("vimMode", false).then(VimMemory::default),
        breadcrumb: true,
        relative_line_numbers: is_on("relativeLineNumbers", false),
        servers: is_on("languageServers", true).then(|| Serving::new(servers.clone())),
        completions: is_on("completions", true),
        format_on_save: is_on("formatOnSave", false),
        git_marks: is_on("gitGutter", true),
        ..Options::default()
    }
}

impl Workspace {
    pub fn editing(
        file: PathBuf,
        editing: &Editing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let configuration = &editing.configuration;
        let settings = configuration.read(cx).settings().clone();
        let background = crate::background(&settings);
        let document = cx.new(|cx| Document::open(file, editing, window, cx));
        window.focus(&document.focus_handle(cx), cx);
        window.set_window_title(&document.read(cx).name());
        window.on_window_should_close(cx, |window, cx| {
            let may = !is_unsaved(window, cx);
            if !may {
                close(window, cx);
            }
            may
        });
        let all = editing.clone();
        cx.subscribe_in(&document, window, move |_, _, event, window, cx| match event {
            EditorEvent::SaveAll => cx.defer(save_all),
            // Vim's. What is unsaved is asked about, `!` or not: as in the
            // app there is, closing always asks.
            EditorEvent::Close { .. } => window.defer(cx, close),
            EditorEvent::CloseAll { .. } => cx.defer(quit),
            EditorEvent::GoTo(target) => {
                let (target, all) = (target.clone(), all.clone());
                cx.defer(move |cx| go_to(target, all, cx));
            }
            _ => {}
        })
        .detach();
        cx.observe_in(configuration, window, |workspace, configuration, _, cx| {
            let settings = configuration.read(cx).settings().clone();
            workspace.background = crate::background(&settings);
            if let Some(document) = &workspace.document {
                document.update(cx, |document, cx| document.set_settings(settings, cx));
            }
            cx.notify();
        })
        .detach();
        let configuration = configuration.clone();
        cx.observe_window_appearance(window, move |_, window, cx| {
            let appearance = window.appearance();
            configuration.update(cx, |configuration, cx| configuration.look(appearance, cx));
        })
        .detach();
        Self { content: document.clone().into(), background, document: Some(document) }
    }
}

fn document(window: &Window, cx: &App) -> Option<Entity<Document>> {
    window.root::<Workspace>().flatten()?.read(cx).document.clone()
}

fn editor(window: &Window, cx: &App) -> Option<Entity<EditorPane>> {
    document(window, cx)?.read(cx).editor().cloned()
}

fn is_unsaved(window: &Window, cx: &App) -> bool {
    editor(window, cx).is_some_and(|editor| editor.read(cx).is_unsaved())
}

/// A place in another file: in the window that has it, or in one of its own.
fn go_to(target: Target, editing: Editing, cx: &mut App) {
    // A server may know the file by another name than the person gave.
    let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_owned());
    let file = real(target.file());
    for window in cx.windows() {
        let is_there = window.update(cx, |_, window, cx| {
            let document = document(window, cx)?;
            Some(document.read(cx).file()).filter(|one| real(one) == file)?;
            window.activate_window();
            document.update(cx, |document, cx| document.go_to(&target, window, cx));
            Some(())
        });
        if let Ok(Some(())) = is_there {
            return;
        }
    }
    let window = cx.open_window(crate::window_options(cx), move |window, cx| {
        crate::appearance::true_colors(window);
        cx.new(|cx| {
            let workspace = Workspace::editing(target.file().to_owned(), &editing, window, cx);
            if let Some(document) = &workspace.document {
                document.update(cx, |document, cx| document.go_to(&target, window, cx));
            }
            workspace
        })
    });
    cx.spawn(async move |_| {
        if let Err(error) = window.await {
            eprintln!("overterm: no window could be opened: {error:#}");
        }
    })
    .detach();
}

/// Writes what is unsaved in every window.
fn save_all(cx: &mut App) {
    for window in cx.windows() {
        let _ = window.update(cx, |_, window, cx| {
            let editor = editor(window, cx).filter(|editor| editor.read(cx).is_unsaved())?;
            editor.update(cx, |editor, cx| editor.save(window, cx)).detach();
            Some(())
        });
    }
}

/// Closes the window, having asked about what is unsaved in it.
pub fn close(window: &mut Window, cx: &mut App) {
    let Some(editor) = editor(window, cx) else {
        window.remove_window();
        return;
    };
    let may = editor.update(cx, |editor, cx| editor.may_close(window, cx));
    window
        .spawn(cx, async move |cx| {
            if may.await {
                let _ = cx.update(|window, _| window.remove_window());
            }
        })
        .detach();
}

/// Ends the app, having asked in each window that has something unsaved.
pub fn quit(cx: &mut App) {
    let windows: Vec<AnyWindowHandle> = cx.windows();
    cx.spawn(async move |cx| {
        for window in windows {
            let may = window.update(cx, |_, window, cx| {
                let editor = editor(window, cx)?;
                Some(editor.update(cx, |editor, cx| editor.may_close(window, cx)))
            });
            // A window that is gone has nothing left to ask.
            if let Ok(Some(may)) = may
                && !may.await
            {
                return;
            }
        }
        cx.update(|cx| cx.quit());
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use gpui::{TestAppContext, VisualTestContext};

    use super::*;

    #[test]
    fn a_file_is_named_and_an_option_is_none() {
        assert_eq!(named("-psn_0_1".into()), None);
        assert_eq!(named("--version".into()), None);
        assert_eq!(named("".into()), None);
        let here = std::env::current_dir().unwrap();
        assert_eq!(named("a file.rs".into()), Some(here.join("a file.rs")));
        let whole = here.join("b.rs");
        assert_eq!(named(whole.clone().into()), Some(whole));
    }

    /// `:q` asks like any other way to close, and `:wq` has nothing to ask.
    #[gpui::test]
    fn vim_closes_the_window(cx: &mut TestAppContext) {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("a.rs");
        std::fs::write(&file, "one\n").unwrap();
        let window = open(file.clone(), cx);
        let mut inside = VisualTestContext::from_window(window, cx);
        inside.update(|window, cx| {
            let editor = editor(window, cx).unwrap();
            let memory = Some(VimMemory::default());
            editor.update(cx, |editor, cx| editor.set_vim(memory, window, cx));
        });
        inside.simulate_keystrokes("x : q ! enter");
        assert!(cx.has_pending_prompt());
        cx.simulate_prompt_answer("Cancel");
        cx.run_until_parked();
        assert_eq!(cx.windows().len(), 1);
        VisualTestContext::from_window(window, cx).simulate_keystrokes(": w q enter");
        cx.run_until_parked();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "ne\n");
        assert_eq!(cx.windows().len(), 0);
    }

    #[test]
    fn settings_by_their_names() {
        let Launch { platform, processes, .. } = crate::isolated();
        let nothing = overterm_platform::process::Environment::empty();
        let servers = Arc::new(Servers::new(&platform, processes, nothing));
        let options = |asked: &str| {
            let one = options(asked, &servers);
            let (vim, servers) = (one.vim.is_some(), one.servers.is_some());
            [vim, one.relative_line_numbers, servers, one.completions, one.format_on_save]
        };
        assert_eq!(options(""), [false, false, true, true, false]);
        assert_eq!(options("relativeLineNumbers vimMode"), [true, true, true, true, false]);
        assert_eq!(options("vimMode languageServers=false"), [true, false, false, true, false]);
        let asked = "vimMode vimMode=false languageServers=true completions=false formatOnSave";
        assert_eq!(options(asked), [false, false, true, false, true]);
    }

    fn open(file: PathBuf, cx: &mut TestAppContext) -> AnyWindowHandle {
        // Reading a file is a thread's, which a test's clock doesn't know.
        cx.executor().allow_parking();
        cx.update(overterm_editor::init);
        let window = cx.add_window(|window, cx| {
            let editing = Editing::isolated(cx);
            Workspace::editing(file, &editing, window, cx)
        });
        cx.run_until_parked();
        window.into()
    }

    /// A file is in one window, whoever goes there.
    #[gpui::test]
    fn a_place_in_another_file_has_its_window(cx: &mut TestAppContext) {
        use overterm_lsp::{Encoding, Location, Position, Range};

        let folder = tempfile::tempdir().unwrap();
        let other = folder.path().join("b.rs");
        std::fs::write(folder.path().join("a.rs"), "one\n").unwrap();
        std::fs::write(&other, "one\nfn two() {}\n").unwrap();
        let window = open(folder.path().join("a.rs"), cx);
        let place = |character| Position { line: 1, character };
        let range = Range { start: place(3), end: place(6) };
        let location = Location { path: other, range, encoding: Encoding::default() };
        let target = Target::Location(location);
        let go = |cx: &mut TestAppContext| {
            let from = cx.update_window(window, |_, window, cx| editor(window, cx).unwrap());
            let there = EditorEvent::GoTo(target.clone());
            from.unwrap().update(cx, |_, cx| cx.emit(there));
            cx.run_until_parked();
            assert_eq!(cx.windows().len(), 2);
            let new = cx.windows().into_iter().find(|one| *one != window).unwrap();
            cx.update_window(new, |_, window, cx| editor(window, cx).unwrap()).unwrap()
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
    }

    /// Back is where one was, though that is another window; also when it has
    /// been closed since.
    #[gpui::test]
    fn back_is_in_another_window(cx: &mut TestAppContext) {
        let folder = tempfile::tempdir().unwrap();
        let files = ["a.rs", "b.rs"].map(|name| folder.path().join(name));
        files.iter().for_each(|file| std::fs::write(file, "one\ntwo\n").unwrap());
        let window = open(files[0].clone(), cx);
        let editor_of = |window: AnyWindowHandle, cx: &mut TestAppContext| {
            cx.update_window(window, |_, window, cx| editor(window, cx).unwrap()).unwrap()
        };
        let from = editor_of(window, cx);
        is_read(&from, cx);
        let file = files[1].clone();
        from.update(cx, |editor, cx| {
            let (place, start) = (4..7, 0..0);
            editor.select(&[place], cx);
            editor.leave_place(cx);
            cx.emit(EditorEvent::GoTo(Target::Place { file, place: start.clone() }));
            editor.select(&[start], cx);
        });
        cx.run_until_parked();
        let new = cx.windows().into_iter().find(|one| *one != window).unwrap();
        is_read(&editor_of(new, cx), cx);
        let back = |cx: &mut TestAppContext| {
            VisualTestContext::from_window(new, cx).dispatch_action(overterm_editor::GoBack);
            cx.run_until_parked();
            assert_eq!(cx.windows().len(), 2);
            let there = cx.windows().into_iter().find(|one| *one != new).unwrap();
            let editor = editor_of(there, cx);
            is_read(&editor, cx);
            let selections = editor.read_with(cx, |editor, cx| editor.selections(cx));
            assert_eq!(selections.first(), Some(&(4..4)));
            there
        };
        assert_eq!(back(cx), window);
        assert_eq!(cx.update(|cx| cx.active_window()), Some(window));
        cx.update_window(window, |_, window, _| window.remove_window()).unwrap();
        cx.run_until_parked();
        from.update(cx, |editor, cx| editor.leave_place(cx));
        assert_ne!(back(cx), window);
    }

    fn is_read(editor: &Entity<EditorPane>, cx: &mut TestAppContext) {
        let begun = std::time::Instant::now();
        while editor.read_with(cx, |editor, _| editor.is_reading()) {
            assert!(begun.elapsed().as_secs() < 20);
            cx.run_until_parked();
        }
    }

    /// A window that shows a file's preview turns to its text for a place in
    /// it, and keeps what is unsaved there; a picture has no text to turn to.
    #[gpui::test]
    fn a_place_in_a_previewed_file_is_in_its_text(cx: &mut TestAppContext) {
        use overterm_lsp::{Encoding, Location, Position, Range};

        let folder = tempfile::tempdir().unwrap();
        let (text, drawing) = (folder.path().join("a.rs"), folder.path().join("b.svg"));
        let (model, picture) = (folder.path().join("c.obj"), folder.path().join("d.png"));
        std::fs::write(&text, "one\n").unwrap();
        std::fs::write(&drawing, "<svg xmlns='http://www.w3.org/2000/svg'\n width='3'/>").unwrap();
        std::fs::write(&model, "v 0 0 0\nv 1 0 0\nv 0 1 0\nf 1 2 3\n").unwrap();
        std::fs::write(&picture, b"\x89PNG\r\n\x1a\n\0\0").unwrap();
        let from = open(text, cx);
        let go = |path: &Path, cx: &mut TestAppContext| {
            let place = |character| Position { line: 1, character };
            let range = Range { start: place(1), end: place(4) };
            let location = Location { path: path.into(), range, encoding: Encoding::default() };
            let from = cx.update_window(from, |_, window, cx| editor(window, cx).unwrap());
            from.unwrap()
                .update(cx, |_, cx| cx.emit(EditorEvent::GoTo(Target::Location(location))));
            cx.run_until_parked();
        };
        let shown = |window: AnyWindowHandle, cx: &mut TestAppContext| {
            cx.update_window(window, |_, window, cx| {
                let document = document(window, cx).unwrap();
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
        let window = open(drawing.clone(), cx);
        let (_, there) = shown(window, cx);
        is_read(&there.unwrap(), cx);
        let mut inside = VisualTestContext::from_window(window, cx);
        inside.simulate_input("x");
        inside.dispatch_action(crate::document::SwitchView);
        assert!(!shown(window, cx).0);
        go(&drawing, cx);
        let (is_text, there) = shown(window, cx);
        assert!(is_text);
        let there = there.unwrap();
        is_there(&there, 42, cx);
        assert!(there.read_with(cx, |editor, _| editor.is_unsaved()));

        // The file and no place in it: as it is, or as it would open.
        let to_file = |path: &Path, cx: &mut TestAppContext| {
            let from = cx.update_window(from, |_, window, cx| editor(window, cx).unwrap());
            let target = Target::File(path.to_owned());
            from.unwrap().update(cx, |_, cx| cx.emit(EditorEvent::GoTo(target)));
            cx.run_until_parked();
        };
        VisualTestContext::from_window(window, cx).dispatch_action(crate::document::SwitchView);
        to_file(&drawing, cx);
        assert!(!shown(window, cx).0);

        // One that opened in its preview, and one that isn't open yet.
        to_file(&model, cx);
        let window = cx.windows()[2];
        let (is_text, none) = shown(window, cx);
        assert!(!is_text && none.is_none());
        go(&model, cx);
        let (is_text, there) = shown(window, cx);
        assert!(is_text);
        is_there(&there.unwrap(), 9, cx);
        assert_eq!(cx.windows().len(), 3);
        let other = folder.path().join("e.obj");
        std::fs::copy(&model, &other).unwrap();
        go(&other, cx);
        assert_eq!(cx.windows().len(), 4);
        let (is_text, there) = shown(cx.windows()[3], cx);
        assert!(is_text);
        is_there(&there.unwrap(), 9, cx);

        let window = open(picture.clone(), cx);
        go(&picture, cx);
        let (is_text, none) = shown(window, cx);
        assert!(!is_text && none.is_none());
    }

    #[gpui::test]
    fn a_window_with_something_unsaved_asks(cx: &mut TestAppContext) {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("a.rs");
        std::fs::write(&file, "one\n").unwrap();
        let window = open(file.clone(), cx);
        let mut inside = VisualTestContext::from_window(window, cx);
        inside.simulate_input("x");
        inside.update(close);
        inside.run_until_parked();
        assert!(cx.has_pending_prompt());
        cx.simulate_prompt_answer("Cancel");
        cx.run_until_parked();
        assert_eq!(cx.windows().len(), 1);
        // Quitting asks the same, and goes on only with a yes.
        cx.update(quit);
        cx.run_until_parked();
        assert!(cx.has_pending_prompt());
        cx.simulate_prompt_answer("Cancel");
        cx.run_until_parked();
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "one\n");
        let mut inside = VisualTestContext::from_window(window, cx);
        inside.update(close);
        inside.run_until_parked();
        cx.simulate_prompt_answer("Save");
        cx.run_until_parked();
        assert_eq!(cx.windows().len(), 0);
        assert_eq!(std::fs::read_to_string(&file).unwrap(), "xone\n");
    }

    #[gpui::test]
    fn a_window_with_nothing_unsaved_closes(cx: &mut TestAppContext) {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("a.rs");
        std::fs::write(&file, "one\n").unwrap();
        let window = open(file, cx);
        VisualTestContext::from_window(window, cx).update(close);
        cx.run_until_parked();
        assert!(!cx.has_pending_prompt());
        assert_eq!(cx.windows().len(), 0);
    }
}
