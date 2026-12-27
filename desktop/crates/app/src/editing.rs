//! A file in a window of its own: what a person tries the editor with until
//! there are tabs to open it in.

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{AnyWindowHandle, App, Context, Entity, Focusable as _, Hsla, Window, prelude::*, rgb};
use overterm_editor::{
    EditorEvent, EditorPane, Location, Look, Options, Servers, Serving, VimMemory,
};
use overterm_platform::Platform;
use overterm_terminal::TerminalSettings;

use crate::Workspace;
use crate::config::Configuration;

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
    pub platform: Platform,
    pub configuration: Entity<Configuration>,
    pub servers: Arc<Servers>,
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
        relative_line_numbers: is_on("relativeLineNumbers", false),
        servers: is_on("languageServers", true).then(|| Serving::new(servers.clone())),
        completions: is_on("completions", true),
        format_on_save: is_on("formatOnSave", false),
        ..Options::default()
    }
}

/// The terminal's colours, until the app has a look of its own.
pub fn look(settings: &TerminalSettings) -> Look {
    let colors = &settings.colors;
    let color = |(r, g, b)| -> Hsla { rgb(u32::from_be_bytes([0, r, g, b])).into() };
    let palette = std::array::from_fn(|index| {
        let one = colors.palette[index];
        color((one.r, one.g, one.b))
    });
    let (behind, text) = (colors.background, colors.foreground);
    Look::of_terminal(
        color((behind.r, behind.g, behind.b)),
        color((text.r, text.g, text.b)),
        palette,
    )
}

impl Workspace {
    pub fn editing(
        file: PathBuf,
        editing: &Editing,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let Editing { platform, configuration, servers } = editing;
        let settings = configuration.read(cx).settings().clone();
        let look = look(&settings);
        let options = options(&std::env::var("OVERTERM_EDITOR").unwrap_or_default(), servers);
        let editor = cx.new(|cx| EditorPane::open(file, platform, options, look, window, cx));
        window.focus(&editor.focus_handle(cx), cx);
        window.set_window_title(&editor.read(cx).name());
        window.on_window_should_close(cx, |window, cx| {
            let may = !is_unsaved(window, cx);
            if !may {
                close(window, cx);
            }
            may
        });
        let all = editing.clone();
        cx.subscribe_in(&editor, window, move |_, editor, event, window, cx| match event {
            EditorEvent::Unsaved(is_unsaved) => window.set_window_edited(*is_unsaved),
            EditorEvent::SaveAll => {
                editor.update(cx, |editor, cx| editor.save(window, cx)).detach();
            }
            // Vim's. What is unsaved is asked about, `!` or not: as in the
            // app there is, closing always asks.
            EditorEvent::Close { .. } => window.defer(cx, close),
            EditorEvent::CloseAll { .. } => cx.defer(quit),
            EditorEvent::GoTo(location) => {
                let (location, all) = (location.clone(), all.clone());
                cx.defer(move |cx| go_to(location, all, cx));
            }
            _ => {}
        })
        .detach();
        cx.observe_in(configuration, window, |workspace, configuration, _, cx| {
            let settings = configuration.read(cx).settings().clone();
            workspace.background = crate::background(&settings);
            if let Some(editor) = &workspace.editor {
                editor.update(cx, |editor, cx| editor.set_look(self::look(&settings), cx));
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
        let background = crate::background(&settings);
        Self { content: editor.clone().into(), background, editor: Some(editor) }
    }
}

fn editor(window: &Window, cx: &App) -> Option<Entity<EditorPane>> {
    window.root::<Workspace>().flatten()?.read(cx).editor.clone()
}

fn is_unsaved(window: &Window, cx: &App) -> bool {
    editor(window, cx).is_some_and(|editor| editor.read(cx).is_unsaved())
}

/// A place in another file: in the window that has it, or in one of its own.
fn go_to(location: Location, editing: Editing, cx: &mut App) {
    // A server may know the file by another name than the person gave.
    let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_owned());
    let file = real(&location.path);
    for window in cx.windows() {
        let is_there = window.update(cx, |_, window, cx| {
            let editor = editor(window, cx)?;
            editor.read(cx).file().filter(|one| real(one) == file)?;
            window.activate_window();
            editor.update(cx, |editor, cx| editor.go_to(&location, cx));
            Some(())
        });
        if let Ok(Some(())) = is_there {
            return;
        }
    }
    let window = cx.open_window(crate::window_options(cx), move |window, cx| {
        crate::appearance::true_colors(window);
        cx.new(|cx| {
            let workspace = Workspace::editing(location.path.clone(), &editing, window, cx);
            if let Some(editor) = &workspace.editor {
                editor.update(cx, |editor, cx| editor.go_to(&location, cx));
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
    use overterm_platform::process::warden::Guard;
    use overterm_platform::process::{Environment, Processes};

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

    /// None of a person's starts in an isolated run.
    fn servers() -> Arc<Servers> {
        let platform = Platform::isolated(crate::APP).unwrap();
        let processes = Processes::new(Guard::Nobody).unwrap();
        Arc::new(Servers::new(&platform, processes, Environment::empty()))
    }

    #[test]
    fn settings_by_their_names() {
        let servers = servers();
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
        let platform = Platform::isolated(crate::APP).unwrap();
        cx.update(overterm_editor::init);
        let window = cx.add_window(|window, cx| {
            let configuration = Configuration::open(&platform, cx);
            let editing = Editing { platform, configuration, servers: servers() };
            Workspace::editing(file, &editing, window, cx)
        });
        cx.run_until_parked();
        window.into()
    }

    /// A file is in one window, whoever goes there.
    #[gpui::test]
    fn a_place_in_another_file_has_its_window(cx: &mut TestAppContext) {
        use overterm_lsp::{Encoding, Position, Range};

        let folder = tempfile::tempdir().unwrap();
        let other = folder.path().join("b.rs");
        std::fs::write(folder.path().join("a.rs"), "one\n").unwrap();
        std::fs::write(&other, "one\nfn two() {}\n").unwrap();
        let window = open(folder.path().join("a.rs"), cx);
        let place = |character| Position { line: 1, character };
        let range = Range { start: place(3), end: place(6) };
        let location = Location { path: other, range, encoding: Encoding::default() };
        let go = |cx: &mut TestAppContext| {
            let from = cx.update_window(window, |_, window, cx| editor(window, cx).unwrap());
            let there = EditorEvent::GoTo(location.clone());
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
        let begun = std::time::Instant::now();
        while new.read_with(cx, |editor, _| editor.is_reading()) {
            assert!(begun.elapsed().as_secs() < 20);
            cx.run_until_parked();
        }
        is_there(&new, cx);
        let start = 0..0;
        new.update(cx, |editor, cx| editor.select(&[start], cx));
        assert_eq!(go(cx), new);
        is_there(&new, cx);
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
