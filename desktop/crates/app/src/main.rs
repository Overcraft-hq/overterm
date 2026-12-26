//! Overterm, the app. For now one window with one terminal in it.

// A release on Windows opens no console beside its window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

#[cfg(feature = "diagnose")]
mod diagnose;

use gpui::{
    AnyView, App, Bounds, Context, Focusable as _, IntoElement, KeyBinding, Render,
    TitlebarOptions, Window, WindowBounds, WindowOptions, actions, div, prelude::*, px, rgb, size,
};
use overterm_platform::Platform;
use overterm_platform::process::{Processes, warden};
use overterm_terminal::{
    Copy, Find, Launch, PaneEvent, Paste, SelectAll, TerminalPane, TerminalSettings,
};
use std::time::Duration;

actions!(overterm, [CloseWindow, Quit]);

/// GPUI waits 200 ms at most for what is done at quitting; what programs are
/// left after that are the warden's to end.
const GOODBYE: Duration = Duration::from_millis(150);

struct Workspace {
    content: AnyView,
}

impl Render for Workspace {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(rgb(0x0e0f12))
            .on_action(|_: &CloseWindow, window, _| window.remove_window())
            .child(self.content.clone())
    }
}

/// A terminal that could not be made, said in its place.
struct Failure(String);

impl Render for Failure {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().p_4().text_color(rgb(0xd8dae0)).child(self.0.clone())
    }
}

impl Workspace {
    fn new(launch: Launch, window: &mut Window, cx: &mut Context<Self>) -> Self {
        let settings = TerminalSettings::default();
        let pane = match TerminalPane::open(launch, settings, window, cx) {
            Ok(pane) => pane,
            Err(error) => {
                let words = format!("The terminal could not be opened: {error}.");
                return Self { content: cx.new(|_| Failure(words)).into() };
            }
        };
        window.focus(&pane.focus_handle(cx), cx);
        cx.subscribe_in(&pane, window, |_, _, event, window, _| match event {
            PaneEvent::Title(title) => {
                window.set_window_title(if title.is_empty() { NAME } else { title });
            }
            PaneEvent::Closed => window.remove_window(),
            // For the parts that come: the tab strip, notifications, the inbox.
            PaneEvent::Bell | PaneEvent::Said(_) => {}
        })
        .detach();
        Self { content: pane.into() }
    }
}

const NAME: &str = "Overterm";

/// Names of its own while it isn't finished: beside the app people have now, it
/// writes nothing into that one's folders or keychain items.
const APP: overterm_platform::App = overterm_platform::App {
    id: "io.github.overcraft-hq.overterm.preview",
    name: "Overterm Preview",
    folder: "overterm-preview",
};

fn window_options(cx: &App) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
            None,
            size(px(1200.), px(800.)),
            cx,
        ))),
        titlebar: Some(TitlebarOptions { title: Some(NAME.into()), ..Default::default() }),
        ..Default::default()
    }
}

fn open(launch: Launch, cx: &mut App) {
    // The app ends with its last window, on every system.
    cx.on_window_closed(|cx, _| {
        if cx.windows().is_empty() {
            cx.quit();
        }
    })
    .detach();
    let options = window_options(cx);
    let window =
        cx.open_window(options, |window, cx| cx.new(|cx| Workspace::new(launch, window, cx)));
    cx.spawn(async move |cx| {
        if let Err(error) = window.await {
            eprintln!("overterm: no window could be opened: {error:#}");
            std::process::exit(1);
        }
        cx.update(|cx| cx.activate(true));
    })
    .detach();
}

/// The keys that are the app's. On a Mac they are Command's; elsewhere Control
/// alone is the program's, so they take Shift too.
fn bind_keys(cx: &mut App) {
    let mac = cfg!(target_os = "macos");
    let key = |mac_key, other| if mac { mac_key } else { other };
    let pane = Some("Terminal");
    cx.bind_keys([
        KeyBinding::new(key("cmd-c", "ctrl-shift-c"), Copy, pane),
        KeyBinding::new(key("cmd-v", "ctrl-shift-v"), Paste, pane),
        KeyBinding::new(key("cmd-a", "ctrl-shift-a"), SelectAll, pane),
        // In the find bar too, to go back to its text.
        KeyBinding::new(key("cmd-f", "ctrl-shift-f"), Find, Some("Terminal || TerminalFind")),
        KeyBinding::new(key("cmd-w", "ctrl-shift-w"), CloseWindow, None),
        KeyBinding::new(key("cmd-q", "ctrl-shift-q"), Quit, None),
    ]);
}

fn main() {
    // First: this program is started again as the one that ends its children
    // if it is killed.
    warden::run_if_asked();
    let started =
        Platform::from_environment(APP).map_err(|error| error.to_string()).and_then(|platform| {
            let processes = Processes::new(warden::Guard::ThisProgram);
            processes.map(|processes| (platform, processes)).map_err(|error| error.to_string())
        });
    let (platform, processes) = match started {
        Ok(started) => started,
        Err(error) => {
            eprintln!("overterm: {error}");
            std::process::exit(1);
        }
    };
    gpui_platform::application().run(move |cx: &mut App| {
        cx.on_action(|_: &Quit, cx| cx.quit());
        let (closing, secure) = (processes.clone(), platform.secure_input().cloned());
        cx.on_app_quit(move |cx| {
            if let Some(secure) = &secure {
                secure.end();
            }
            let processes = closing.clone();
            cx.background_executor().spawn(async move { processes.shutdown(GOODBYE) })
        })
        .detach();
        bind_keys(cx);
        let launch = Launch { platform, processes, directory: None };
        #[cfg(feature = "diagnose")]
        if let Some(folder) = diagnose::asked() {
            diagnose::run(folder, launch, cx);
            return;
        }
        open(launch, cx);
    });
}
