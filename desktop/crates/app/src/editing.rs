//! A file in a window of its own: what a person tries the editor with until
//! there are tabs to open it in.

use std::ffi::OsString;
use std::path::PathBuf;
use std::sync::Arc;

use gpui::{AnyWindowHandle, App, Context, Entity, Focusable as _, Hsla, Window, prelude::*, rgb};
use overterm_editor::{EditorEvent, EditorPane, Look, Options, Servers, Serving, VimMemory};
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
        cx.subscribe_in(&editor, window, |_, editor, event, window, cx| match event {
            EditorEvent::Unsaved(is_unsaved) => window.set_window_edited(*is_unsaved),
            EditorEvent::SaveAll => {
                editor.update(cx, |editor, cx| editor.save(window, cx)).detach();
            }
            // Vim's. What is unsaved is asked about, `!` or not: as in the
            // app there is, closing always asks.
            EditorEvent::Close { .. } => window.defer(cx, close),
            EditorEvent::CloseAll { .. } => cx.defer(quit),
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
            [vim, one.relative_line_numbers, servers, one.completions]
        };
        assert_eq!(options(""), [false, false, true, true]);
        assert_eq!(options("relativeLineNumbers vimMode"), [true, true, true, true]);
        assert_eq!(options("vimMode languageServers=false"), [true, false, false, true]);
        let asked = "vimMode vimMode=false languageServers=true completions=false";
        assert_eq!(options(asked), [false, false, true, false]);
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
