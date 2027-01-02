//! Overterm, the app: windows of terminals and files in tabs. It starts with a
//! terminal, or with the file it is given: `overterm-app <file>`.

// A release on Windows opens no console beside its window.
#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod agents;
mod appearance;
mod asking;
mod awake;
mod between;
mod browsing;
mod checkouts;
mod config;
#[cfg(feature = "diagnose")]
mod diagnose;
mod document;
mod drawings;
#[cfg(test)]
mod e2e;
#[cfg(feature = "e2e")]
mod e2e_window;
mod earlier;
mod editing;
mod first;
#[cfg(target_os = "macos")]
mod glance;
mod handed;
mod helpers;
mod host;
mod kept;
mod layouts;
mod learning;
mod lines;
mod links;
mod menu_bar;
mod named;
mod noted;
mod notices;
mod openers;
mod owners;
mod panes;
mod pinned;
mod prompts;
mod pulls;
mod records;
mod runnables;
mod session;
mod sessions;
mod settings;
mod setup_panels;
mod simulator;
mod taking;
mod tasks;
mod terraform;
mod updates;
mod usage;
mod working_sets;

use config::Configuration;
use editing::{Asked, Editing};
use first::FirstStart;
use futures::StreamExt as _;
use futures::channel::mpsc::{UnboundedReceiver, unbounded};
use ghostty_config::Keybinds;
use gpui::{App, Entity, actions};
use host::First;
use overterm_editor::Servers;
use overterm_field::{chosen, keyboard};
use overterm_platform::Platform;
use overterm_platform::process::{Processes, warden};
use overterm_terminal::Launch;
use overterm_window::Where;
use overterm_window::commands::NewWindow;
use settings::{Changed, KeysChanged, Settings};
use std::sync::Arc;
use std::time::Duration;
use taking::{FromOverterm, Taking};

actions!(overterm, [Quit, QuitWhenAgentsFinish]);

/// GPUI waits 200 ms at most for what is done at quitting; what programs are
/// left after that are the warden's to end.
const GOODBYE: Duration = Duration::from_millis(150);

const NAME: &str = "Overterm";

const APP: overterm_platform::App = overterm_platform::App::PREVIEW;

fn open(
    launch: Launch,
    servers: &Arc<Servers>,
    asked: Option<Asked>,
    mut others: UnboundedReceiver<Asked>,
    cx: &mut App,
) {
    let (file, link) = match asked {
        Some(Asked::File(file)) => (Some(file), None),
        Some(Asked::Link(link)) => (None, Some(link)),
        None => (None, None),
    };
    // The first: what it takes is read from here on.
    let taking = Taking::at_start(&launch.platform);
    // Only a person's own start can be the first.
    let first = (!launch.platform.is_isolated())
        .then(|| FirstStart::at_start(&launch.platform, menu_bar::VERSION, taking.has_found()));
    let settings = Settings::open(&launch.platform, cx);
    commands_run(&launch.platform, cx);
    let launched = first.as_ref().map(|it| it.launch().clone());
    if let Some(first) = first {
        first.settles(&settings, cx);
    }
    let configuration = Configuration::open(&launch.platform, &settings, cx);
    appearance::thicken(configuration.read(cx).thickens(), launch.platform.is_isolated());
    appearance::moves(&settings, &launch.platform, cx);
    let platform = launch.platform.clone();
    cx.subscribe(&settings, move |settings, _: &Changed, cx| {
        appearance::moves(&settings, &platform, cx);
    })
    .detach();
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
    // On another keyboard a sign is on another key.
    let (own, of) = (settings.clone(), configuration.clone());
    cx.on_keyboard_layout_change(move |cx| {
        bind_keys(&own, &of, cx);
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
    // For a link a scenario in a real window hands the app.
    #[cfg(feature = "e2e")]
    cx.set_global(e2e_window::EditingHere(editing.clone()));
    terraform::asks_before_a_close(&editing.terraforms, &editing.panes, cx);
    editing.reads.asks_before_a_quit(cx);
    let settings = editing.settings.clone();
    // After what would be lost: by then the person knows whether it goes at all.
    editing.reads.asks_what_goes_on(move |cx| settings.read(cx).minds().looks, cx);
    editing.says_what_happens(cx);
    let shell = editing.launch.own_shell(editing.configuration.read(cx).settings());
    if let Some(shell) = shell.filter(|_| !editing.launch.platform.is_isolated()) {
        editing.agents.update(cx, |it, cx| it.asks_the_shell(shell, cx));
    }
    if cfg!(target_os = "macos") {
        let own = editing.settings.clone();
        cx.on_action(move |_: &menu_bar::SecureKeyboardEntry, cx| {
            config::toggle_secure_entry(&own, cx);
        });
        // The tick in the menu.
        let of = editing.configuration.clone();
        let ticks = move |own: Entity<Settings>, Changed(keys): &Changed, cx: &mut App| {
            if keys.contains(config::SECURE) {
                bind_keys(&own, &of, cx);
            }
        };
        cx.subscribe(&editing.settings, ticks).detach();
    }
    // With no window in front there is still a menu to ask for one.
    let another = editing.clone();
    cx.on_action(move |_: &NewWindow, cx| {
        // It is heard by the window in front, but for one that is minimized.
        let others = overterm_window::windows(cx);
        let last = others.last().and_then(|it| it.read(cx).ok()?.place().cloned());
        let place = last.map(Where::Beside).unwrap_or_default();
        host::open_window(another.clone(), First::Terminal(None), &place, cx).detach();
    });
    let (own, of) = (taking.clone(), editing.clone());
    // The window it is asked in can't be reached until that is done.
    cx.on_action(move |_: &FromOverterm, cx| {
        let (taking, editing) = (own.clone(), of.clone());
        cx.defer(move |cx| taking.show(&editing, cx));
    });
    let updates = editing.updates.clone();
    cx.on_action(move |_: &menu_bar::CheckForUpdates, cx| {
        updates.update(cx, |it, cx| it.check(cx));
        // The window it is asked in can't be reached until that is done.
        cx.defer(|cx| {
            let Some(front) = cx.active_window() else { return };
            let _ = front.update(cx, |_, window, cx| {
                overterm_settings_page::open_about(window, cx);
            });
        });
    });
    learning::fresh_install(&editing, launched.as_ref(), cx);
    cx.on_action(|_: &menu_bar::GettingStarted, cx| learning::getting_started(cx));
    cx.on_action(|_: &menu_bar::ResetTips, cx| learning::reset_tips(cx));
    let setup = editing.clone();
    cx.on_action(move |_: &menu_bar::CheckSetup, cx| {
        let setup = setup.clone();
        // The window it is asked in can't be reached until that is done.
        cx.defer(move |cx| {
            let Some(front) = cx.active_window() else { return };
            let _ = front.update(cx, |_, window, cx| learning::show_setup(&setup, window, cx));
        });
    });
    let updates = editing.updates.clone();
    cx.on_action(move |_: &menu_bar::WhatsNew, cx| {
        let updates = updates.clone();
        cx.defer(move |cx| {
            let Some(front) = cx.active_window() else { return };
            let _ = front.update(cx, |_, window, cx| {
                updates.update(cx, |it, cx| it.show_whats_new(window, cx));
            });
        });
    });
    let (session, panes) = (editing.session.clone(), editing.panes.clone());
    let (told, agents) = (editing.told.clone(), editing.agents.clone());
    let (reads, turns) = (editing.reads.clone(), editing.turns.clone());
    cx.on_app_quit(move |cx| {
        session.update(cx, |session, cx| session.quits(cx));
        panes.update(cx, |panes, _| panes.resume_all());
        reads.quits(cx);
        agents.update(cx, |agents, _| agents.quits());
        turns.update(cx, |turns, _| turns.quits());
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
        // Once a day, quiet unless newer, and what's new after an update: not before
        // there is a window to say it in. An isolated run says nothing by itself.
        cx.update(|cx| {
            editing.updates.update(cx, |it, cx| {
                if let Some(launched) = &launched {
                    it.note_launch(launched, cx);
                }
                it.check_if_due(cx);
            });
        });
        let _ = front.update(cx, |workspace, window, cx| {
            window.activate_window();
            taking.tell(&editing, window, cx);
            if let Some(launched) = &launched {
                learning::begin(launched, cx);
            }
            if launched == Some(overterm_onboarding::first_run::Launch::Fresh) {
                first::welcome(&editing, workspace, window, cx);
            }
            if let Some(file) = file {
                workspace.open_file(&file, window, cx);
            }
        });
        // Not before there is a window to say it in.
        if let Some(link) = link {
            cx.update(|cx| links::open(&link, &editing, cx));
        }
        while let Some(asked) = others.next().await {
            cx.update(|cx| handed::does(&asked, &editing, cx));
        }
    })
    .detach();
}

/// The keys of the app's parts, and the one that is the app's wherever the
/// keyboard is, unless the person's configuration has it do something else.
/// Ghostty's are among a pane's settings. A Mac's menus show them.
fn bind_keys(settings: &Entity<Settings>, configuration: &Entity<Configuration>, cx: &mut App) {
    let said: Vec<_> = settings.read(cx).keys().said().collect();
    chosen::choose(said, cx);
    keyboard::learn(cx);
    let configuration = configuration.read(cx);
    let quits = configuration.quits();
    let keybinds = configuration.settings().keybinds.clone();
    cx.clear_key_bindings();
    menu_bar::bind_keys(&keybinds, cx);
    overterm_window::bind_keys(&keybinds, &host::PANELS, cx);
    overterm_editor::bind_keys(cx);
    overterm_preview::bind_keys(cx);
    overterm_browser_column::bind_keys(cx);
    overterm_notes_view::bind_keys(cx);
    document::bind_keys(cx);
    if quits || chosen::is_chosen("app.quit", cx) {
        let key = if cfg!(target_os = "macos") { "cmd-q" } else { "ctrl-shift-q" };
        // Ghostty has it on that key as well: it is the same.
        cx.bind_keys(menu_bar::own("app.quit", key, Quit, &Keybinds::new(), cx));
    }
    // It has a key only where the person gave it one.
    if chosen::is_chosen("app.quitWhenAgentsFinish", cx) {
        let none = Keybinds::new();
        cx.bind_keys(menu_bar::own(
            "app.quitWhenAgentsFinish",
            "",
            QuitWhenAgentsFinish,
            &none,
            cx,
        ));
    }
    // Each line is given its key as the bar is made.
    if cfg!(target_os = "macos") {
        if chosen::is_chosen("app.secureKeyboardEntry", cx) {
            let (id, none) = ("app.secureKeyboardEntry", Keybinds::new());
            cx.bind_keys(menu_bar::own(id, "", menu_bar::SecureKeyboardEntry, &none, cx));
        }
        let is_secure = settings.read(cx).is_on(config::SECURE);
        cx.set_menus(menu_bar::made(is_secure));
    }
}

fn main() {
    // First: this program is started again as the one that ends its children
    // if it is killed.
    warden::run_if_asked();
    // For who packs it, too: nothing is opened or read for that.
    if std::env::args_os().nth(1).is_some_and(|it| it == "--version") {
        println!("{}", menu_bar::version());
        return;
    }
    #[cfg(feature = "diagnose")]
    diagnose::started();
    let cant = |error: &dyn std::fmt::Display| -> ! {
        eprintln!("overterm: {error}");
        std::process::exit(1);
    };
    // A scenario in a real window: its folder and its fakes before the app.
    #[cfg(feature = "e2e")]
    let scenario = e2e_window::asked();
    let platform = Platform::from_environment(APP);
    #[cfg(feature = "e2e")]
    let platform = scenario.as_ref().map_or(platform, |it| it.platform(APP));
    let platform = platform.unwrap_or_else(|error| cant(&error));
    let (came, others) = unbounded();
    // Before anything is started or opened: there may be nothing left to do.
    let asked = editing::asked();
    let Some(mut door) = handed::or_door(&platform, asked.as_ref(), came.clone()) else { return };
    let processes = Processes::new(warden::Guard::ThisProgram).unwrap_or_else(|error| cant(&error));
    let app = gpui_platform::application();
    if links::come_here(&platform) {
        app.on_open_urls(move |all| {
            if let Some(link) = links::first(all) {
                let _ = came.unbounded_send(Asked::Link(link));
            }
        });
    }
    app.run(move |cx: &mut App| {
        // Without them a terminal is drawn in the system's own.
        if let Err(error) = overterm_fonts::register(|fonts| cx.text_system().add_fonts(fonts)) {
            eprintln!("overterm: the app's own fonts can't be used: {error}");
        }
        overterm_editor::init(cx);
        menu_bar::answer(platform.is_isolated(), cx);
        // None starts before a file is open that has one.
        let servers = Servers::new(&platform, processes.clone(), platform.environment());
        let servers = Arc::new(servers);
        let (closing, secure) = (processes.clone(), platform.secure_input().cloned());
        let serving = servers.clone();
        cx.on_app_quit(move |cx| {
            // What comes now is for the next one.
            door.take();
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
        #[cfg(feature = "e2e")]
        let platform = launch.platform.clone();
        open(launch, &servers, asked, others, cx);
        #[cfg(feature = "e2e")]
        if let Some(scenario) = scenario {
            e2e_window::start(scenario, platform, cx);
        }
    });
}

/// Where a test starts from: nothing of the person's.
#[cfg(test)]
fn isolated() -> Launch {
    isolated_on(Platform::isolated(APP).unwrap())
}

/// The same on a run a harness made.
#[cfg(test)]
fn isolated_on(platform: Platform) -> Launch {
    Launch {
        platform,
        processes: Processes::new(warden::Guard::Nobody).unwrap(),
        directory: None,
        shell: None,
        started: Default::default(),
        variables: Vec::new(),
    }
}

/// What this machine ran, for ⌘K: `history.json` in the support folder, kept as the
/// panes end commands; seeded once from the shell's own file, never in an isolated run.
fn commands_run(platform: &Platform, cx: &mut App) {
    use overterm_palette_view::history::{History, shell_history};
    let folders = platform.folders();
    let file = folders.path(overterm_platform::Folder::Support).join("history.json");
    let home = folders.path(overterm_platform::Folder::Home);
    let histfile = platform.environment().get("HISTFILE").map(std::path::PathBuf::from);
    let shell = (!platform.is_isolated()).then(|| shell_history(home, histfile)).flatten();
    let history = History::open(file, shell, cx);
    overterm_blocks_view::on_finished(
        move |done, cx| {
            history.update(cx, |it, cx| {
                it.record(&done.command, done.folder.as_deref(), done.exit, done.seconds, cx);
            });
        },
        cx,
    );
}
