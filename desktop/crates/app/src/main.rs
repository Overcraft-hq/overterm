//! Overterm, the app: windows of terminals and files in tabs. It starts with a
//! terminal, or with the file it is given: `overterm-app <file>`.

// A release on Windows opens no console beside its window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod agents;
mod appearance;
mod checkouts;
mod config;
#[cfg(feature = "diagnose")]
mod diagnose;
mod document;
mod editing;
#[cfg(target_os = "macos")]
mod glance;
mod host;
mod kept;
mod menu_bar;
mod notices;
mod panes;
mod session;
mod settings;

use config::Configuration;
use editing::Editing;
use ghostty_config::Keybinds;
use gpui::{App, Entity, actions};
use host::First;
use overterm_editor::Servers;
use overterm_field::chosen;
use overterm_platform::Platform;
use overterm_platform::process::{Processes, warden};
use overterm_terminal::Launch;
use overterm_window::Where;
use overterm_window::commands::NewWindow;
use settings::{KeysChanged, Settings};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

actions!(overterm, [Quit]);

/// GPUI waits 200 ms at most for what is done at quitting; what programs are
/// left after that are the warden's to end.
const GOODBYE: Duration = Duration::from_millis(150);

const NAME: &str = "Overterm";

/// Names of its own while it isn't finished: beside the app people have now, it
/// writes nothing into that one's folders or keychain items.
const APP: overterm_platform::App = overterm_platform::App {
    id: "io.github.overcraft-hq.overterm.preview",
    name: "Overterm Preview",
    folder: "overterm-preview",
};

fn open(launch: Launch, servers: &Arc<Servers>, file: Option<PathBuf>, cx: &mut App) {
    let settings = Settings::open(&launch.platform, cx);
    let configuration = Configuration::open(&launch.platform, &settings, cx);
    appearance::thicken(configuration.read(cx).thickens(), launch.platform.is_isolated());
    bind_keys(&settings, &configuration, cx);
    let own = settings.clone();
    cx.observe(&configuration, move |configuration, cx| bind_keys(&own, &configuration, cx))
        .detach();
    let of = configuration.clone();
    cx.subscribe(&settings, move |settings, _: &KeysChanged, cx| {
        bind_keys(&settings, &of, cx);
        // Menus and tips say what a key is.
        cx.refresh_windows();
    })
    .detach();
    // The app ends with its last window, on every system.
    cx.on_window_closed(|cx, _| {
        if cx.windows().is_empty() {
            cx.quit();
        }
    })
    .detach();
    let editing = Editing::new(launch, settings, configuration, servers, cx);
    // With no window in front there is still a menu to ask for one.
    let another = editing.clone();
    cx.on_action(move |_: &NewWindow, cx| {
        // It is heard by the window in front, but for one that is minimized.
        let others = overterm_window::windows(cx);
        let last = others.last().and_then(|it| it.read(cx).ok()?.place().cloned());
        let place = last.map(Where::Beside).unwrap_or_default();
        host::open_window(another.clone(), First::Terminal(None), &place, cx).detach();
    });
    let (session, panes) = (editing.session.clone(), editing.panes.clone());
    let (told, agents) = (editing.told.clone(), editing.agents.clone());
    cx.on_app_quit(move |cx| {
        session.update(cx, |session, cx| session.quits(cx));
        panes.update(cx, |panes, _| panes.resume_all());
        agents.update(cx, |agents, _| agents.quits());
        // The last: it waits a moment for the system.
        told.update(cx, |told, cx| told.quits(cx));
        std::future::ready(())
    })
    .detach();
    let left = editing.session.update(cx, |session, cx| session.left(cx));
    let mut windows: Vec<_> = left.into_iter().map(host::again).collect();
    // The file is for the window in front, where that has others already.
    let file = match (file, windows.is_empty()) {
        (Some(file), true) => {
            windows.push((First::File(file), Where::Middle));
            None
        }
        (file, _) => file,
    };
    if windows.is_empty() {
        windows.push((First::Terminal(None), Where::Middle));
    }
    cx.spawn(async move |cx| {
        let mut front = None;
        for (first, place) in windows {
            let opened =
                cx.update(|cx| host::open_window(editing.clone(), first, &place, cx)).await;
            front = front.or(opened);
        }
        let Some(front) = front else { std::process::exit(1) };
        cx.update(|cx| cx.activate(true));
        let _ = front.update(cx, |workspace, window, cx| {
            window.activate_window();
            if let Some(file) = file {
                workspace.open_file(&file, window, cx);
            }
        });
    })
    .detach();
}

/// The keys of the app's parts, and the one that is the app's wherever the
/// keyboard is, unless the person's configuration has it do something else.
/// Ghostty's are among a pane's settings. A Mac's menus show them.
fn bind_keys(settings: &Entity<Settings>, configuration: &Entity<Configuration>, cx: &mut App) {
    let said: Vec<_> = settings.read(cx).keys().said().collect();
    chosen::choose(said, cx);
    let configuration = configuration.read(cx);
    let quits = configuration.quits();
    let keybinds = configuration.settings().keybinds.clone();
    cx.clear_key_bindings();
    menu_bar::bind_keys(&keybinds, cx);
    overterm_window::bind_keys(&keybinds, &host::PANELS, cx);
    overterm_editor::bind_keys(cx);
    overterm_preview::bind_keys(cx);
    document::bind_keys(cx);
    if quits || chosen::is_chosen("app.quit", cx) {
        let key = if cfg!(target_os = "macos") { "cmd-q" } else { "ctrl-shift-q" };
        // Ghostty has it on that key as well: it is the same.
        cx.bind_keys(menu_bar::own("app.quit", key, Quit, &Keybinds::new(), cx));
    }
    // Each line is given its key as the bar is made.
    if cfg!(target_os = "macos") {
        cx.set_menus(menu_bar::menus());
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
        cx.on_action(|_: &Quit, cx| overterm_window::quit(cx));
        menu_bar::answer(platform.is_isolated(), cx);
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
        let variables = Vec::new();
        let launch =
            Launch { platform, processes, directory: None, shell: None, started, variables };
        #[cfg(feature = "diagnose")]
        if let Some(folder) = diagnose::asked() {
            diagnose::run(folder, launch, servers, cx);
            return;
        }
        open(launch, &servers, editing::asked(), cx);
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
        variables: Vec::new(),
    }
}
