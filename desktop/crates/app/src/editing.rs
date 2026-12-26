//! A file in a window of its own: what a person tries the editor with until
//! there are tabs to open it in.

use std::path::PathBuf;

use gpui::{AnyWindowHandle, App, Context, Entity, Focusable as _, Hsla, Window, prelude::*, rgb};
use overterm_editor::{EditorEvent, EditorPane, Look, Options};
use overterm_platform::Platform;
use overterm_terminal::TerminalSettings;

use crate::Workspace;
use crate::config::Configuration;

/// The file the program was started with.
pub fn asked() -> Option<PathBuf> {
    let file = std::env::args_os().nth(1)?;
    // An option, or the system's own word to a program it starts.
    if file.to_string_lossy().starts_with('-') {
        return None;
    }
    // As the person means it, wherever the program goes later.
    std::path::absolute(file).ok()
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
        platform: &Platform,
        configuration: &Entity<Configuration>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let settings = configuration.read(cx).settings().clone();
        let look = look(&settings);
        let editor =
            cx.new(|cx| EditorPane::open(file, platform, Options::default(), look, window, cx));
        window.focus(&editor.focus_handle(cx), cx);
        window.set_window_title(&editor.read(cx).name());
        window.on_window_should_close(cx, |window, cx| {
            let may = !is_unsaved(window, cx);
            if !may {
                close(window, cx);
            }
            may
        });
        cx.subscribe_in(&editor, window, |_, _, event, window, _| {
            if let EditorEvent::Unsaved(is_unsaved) = event {
                window.set_window_edited(*is_unsaved);
            }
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
