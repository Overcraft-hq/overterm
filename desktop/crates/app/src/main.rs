//! Overterm, the app: windows of terminals and files in tabs. It starts with a
//! terminal, or with the file it is given: `overterm-app <file>`.

// A release on Windows opens no console beside its window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod appearance;
mod config;
#[cfg(feature = "diagnose")]
mod diagnose;
mod document;
mod editing;
mod host;
mod kept;

use config::Configuration;
use editing::Editing;
use gpui::{App, Entity, KeyBinding, actions};
use host::First;
use overterm_editor::Servers;
use overterm_platform::Platform;
use overterm_platform::process::{Processes, warden};
use overterm_terminal::Launch;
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
    let first = file.map_or(First::Terminal(None), First::File);
    let opened = host::open_window(Editing::new(launch, configuration, servers), first, cx);
    cx.spawn(async move |cx| {
        if !opened.await {
            std::process::exit(1);
        }
        cx.update(|cx| cx.activate(true));
    })
    .detach();
}

/// The keys of the app's parts, and the one that is the app's wherever the
/// keyboard is, unless the person's configuration has it do something else.
/// Ghostty's are among a pane's settings.
fn bind_keys(configuration: &Entity<Configuration>, cx: &mut App) {
    let configuration = configuration.read(cx);
    let quits = configuration.quits();
    let keybinds = configuration.settings().keybinds.clone();
    cx.clear_key_bindings();
    overterm_window::bind_keys(&keybinds, &host::PANELS, cx);
    overterm_editor::bind_keys(cx);
    overterm_preview::bind_keys(cx);
    let context = Some(document::CONTEXT);
    cx.bind_keys([KeyBinding::new(document::SWITCH, document::SwitchView, context)]);
    if quits {
        let key = if cfg!(target_os = "macos") { "cmd-q" } else { "ctrl-shift-q" };
        cx.bind_keys([KeyBinding::new(key, Quit, None)]);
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
    }
}
