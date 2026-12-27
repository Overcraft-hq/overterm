//! Overterm, the app. For now one window with one terminal in it, or with the
//! file it was started with: `overterm-app <file>`.

// A release on Windows opens no console beside its window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod appearance;
mod config;
#[cfg(feature = "diagnose")]
mod diagnose;
mod document;
mod editing;

use config::Configuration;
use document::Document;
use editing::Editing;
use ghostty_config::Action;
use gpui::{
    AnyView, App, Bounds, Context, Entity, Focusable as _, IntoElement, KeyBinding, Render, Rgba,
    TitlebarOptions, Window, WindowBounds, WindowOptions, actions, div, prelude::*, px, rgb, size,
};
use overterm_editor::Servers;
use overterm_platform::Platform;
use overterm_platform::process::{Processes, warden};
use overterm_terminal::{Launch, PaneEvent, TerminalPane, TerminalSettings};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

actions!(overterm, [CloseWindow, Quit]);

/// GPUI waits 200 ms at most for what is done at quitting; what programs are
/// left after that are the warden's to end.
const GOODBYE: Duration = Duration::from_millis(150);

struct Workspace {
    content: AnyView,
    /// Behind it: the terminal's own.
    background: Rgba,
    /// The same, when it is a file: it may have something unsaved.
    document: Option<Entity<Document>>,
}

fn background(settings: &TerminalSettings) -> Rgba {
    let color = settings.colors.background;
    rgb(u32::from_be_bytes([0, color.r, color.g, color.b]))
}

impl Render for Workspace {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .size_full()
            .bg(self.background)
            .on_action(|_: &CloseWindow, window, cx| editing::close(window, cx))
            .child(self.content.clone())
    }
}

/// A terminal that could not be made, said in its place.
struct Failure(String);

impl Render for Failure {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().p_4().text_color(rgb(0x8b909a)).child(self.0.clone())
    }
}

impl Workspace {
    fn new(
        launch: Launch,
        configuration: Entity<Configuration>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let settings = configuration.read(cx).settings().clone();
        let background = background(&settings);
        let pane = match TerminalPane::open(launch, settings, window, cx) {
            Ok(pane) => pane,
            Err(error) => {
                let words = format!("The terminal could not be opened: {error}.");
                let content = cx.new(|_| Failure(words)).into();
                return Self { content, background, document: None };
            }
        };
        window.focus(&pane.focus_handle(cx), cx);
        follow(&configuration, &pane, window, cx);
        cx.subscribe_in(&pane, window, move |_, _, event, window, cx| match event {
            PaneEvent::Title(title) => {
                window.set_window_title(if title.is_empty() { NAME } else { title });
            }
            PaneEvent::Closed => window.remove_window(),
            PaneEvent::Asked(action) => match action {
                Action::Quit => cx.quit(),
                Action::ReloadConfig => configuration.update(cx, Configuration::reload),
                Action::CloseSurface | Action::CloseTab(_) | Action::CloseWindow => {
                    window.remove_window();
                }
                // Not bound, since the app says it can't.
                _ => {}
            },
            // For the parts that come: the tab strip, notifications, the inbox.
            PaneEvent::Bell | PaneEvent::Said(_) => {}
        })
        .detach();
        Self { content: pane.into(), background, document: None }
    }
}

/// Gives the pane the person's configuration whenever it is another, and the
/// configuration the system's appearance.
fn follow(
    configuration: &Entity<Configuration>,
    pane: &Entity<TerminalPane>,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let pane = pane.clone();
    cx.observe_in(configuration, window, move |workspace, configuration, window, cx| {
        let settings = configuration.read(cx).settings().clone();
        workspace.background = background(&settings);
        pane.update(cx, |pane, cx| pane.apply(settings, window, cx));
        cx.notify();
    })
    .detach();
    let configuration = configuration.clone();
    cx.observe_window_appearance(window, move |_, window, cx| {
        let appearance = window.appearance();
        configuration.update(cx, |configuration, cx| configuration.look(appearance, cx));
    })
    .detach();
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

fn open(launch: Launch, servers: Arc<Servers>, file: Option<PathBuf>, cx: &mut App) {
    let configuration = Configuration::open(&launch.platform, cx);
    appearance::thicken(configuration.read(cx).thickens(), launch.platform.is_isolated());
    bind_keys(&configuration, cx);
    cx.observe(&configuration, |configuration, cx| bind_keys(&configuration, cx)).detach();
    // The app ends with its last window, on every system.
    cx.on_window_closed(|cx, _| {
        if cx.windows().is_empty() {
            cx.quit();
        }
    })
    .detach();
    let options = window_options(cx);
    let window = cx.open_window(options, move |window, cx| {
        appearance::true_colors(window);
        cx.new(|cx| match file {
            Some(file) => {
                let editing = Editing::new(launch, configuration, &servers);
                Workspace::editing(file, &editing, window, cx)
            }
            None => Workspace::new(launch, configuration, window, cx),
        })
    });
    cx.spawn(async move |cx| {
        if let Err(error) = window.await {
            eprintln!("overterm: no window could be opened: {error:#}");
            std::process::exit(1);
        }
        cx.update(|cx| cx.activate(true));
    })
    .detach();
}

/// The keys that are the app's wherever the keyboard is, unless the person's
/// configuration has them do something else. The pane's own are among its
/// settings.
fn bind_keys(configuration: &Entity<Configuration>, cx: &mut App) {
    let mac = cfg!(target_os = "macos");
    let key = |mac_key, other| if mac { mac_key } else { other };
    let configuration = configuration.read(cx);
    let (closes, quits) = (configuration.closes(), configuration.quits());
    cx.clear_key_bindings();
    overterm_editor::bind_keys(cx);
    overterm_preview::bind_keys(cx);
    let context = Some(document::CONTEXT);
    cx.bind_keys([KeyBinding::new(document::SWITCH, document::SwitchView, context)]);
    if closes {
        cx.bind_keys([KeyBinding::new(key("cmd-w", "ctrl-shift-w"), CloseWindow, None)]);
    }
    if quits {
        cx.bind_keys([KeyBinding::new(key("cmd-q", "ctrl-shift-q"), Quit, None)]);
    }
}

fn main() {
    // First: this program is started again as the one that ends its children
    // if it is killed.
    warden::run_if_asked();
    #[cfg(feature = "diagnose")]
    diagnose::started();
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
        // Without them a terminal is drawn in the system's own.
        if let Err(error) = overterm_fonts::register(|fonts| cx.text_system().add_fonts(fonts)) {
            eprintln!("overterm: the app's own fonts can't be used: {error}");
        }
        overterm_editor::init(cx);
        cx.on_action(|_: &Quit, cx| editing::quit(cx));
        // None starts before a file is open that has one.
        let servers = Servers::new(&platform, processes.clone(), platform.environment());
        let servers = Arc::new(servers);
        let (closing, secure) = (processes.clone(), platform.secure_input().cloned());
        let serving = servers.clone();
        cx.on_app_quit(move |cx| {
            if let Some(secure) = &secure {
                secure.end();
            }
            let (processes, servers) = (closing.clone(), serving.clone());
            // Told to end in their own way, for as long as the others have.
            cx.background_executor().spawn(async move { servers.shutdown() }).detach();
            cx.background_executor().spawn(async move { processes.shutdown(GOODBYE) })
        })
        .detach();
        let started = Default::default();
        let launch = Launch { platform, processes, directory: None, shell: None, started };
        #[cfg(feature = "diagnose")]
        if let Some(folder) = diagnose::asked() {
            diagnose::run(folder, launch, servers, cx);
            return;
        }
        open(launch, servers, editing::asked(), cx);
    });
}

/// Where a test starts from: nothing of the person's.
#[cfg(test)]
fn isolated() -> Launch {
    Launch {
        platform: Platform::isolated(APP).unwrap(),
        processes: Processes::new(warden::Guard::Nobody).unwrap(),
        directory: None,
        shell: None,
        started: Default::default(),
    }
}
