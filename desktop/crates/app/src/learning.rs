//! Getting Started in this app (issue-tracker#189): the one learner (`overterm-onboarding-view`'s
//! `Start`) made with the app, kept in `onboarding.json`, told what happens in its windows,
//! and drawn in every one of them — the card at the sidebar's foot, the tip under the strip.
//! The Setup page, and what a fresh install decides once: the panels whose tool isn't on the
//! computer start hidden, and the terminal follows the system between two themes.
//!
//! - **What happened is read off the windows** as they change (`follow`): a tab in a
//!   checkout, a mark raised, a tab that waited chosen, the Inbox and the changes shown;
//!   and said where the app does it: an agent's tab started, a task made, the palette shown.
//! - **Inert in an isolated run**, but the onboarding scenario's: its `onboarding.json` says
//!   so ([`SCENARIO_KEY`]), and which launch it begins with.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::time::SystemTime;

use gpui::{App, Context, Entity, Window};
use overterm_layout::{Mark, Opening, TabId};
use overterm_onboarding::first_run::Launch;
use overterm_onboarding::fresh_install::{
    self, PANELS_DECIDED_KEY, PANELS_HIDDEN_KEY, THEME_DECIDED_KEY, THEME_KEYS, Tools,
};
use overterm_onboarding::probe::{self, Places};
use overterm_onboarding::start_state::{Event, Mark as Marked, Production};
use overterm_onboarding::welcome::ThemeChoice;
use overterm_onboarding::{Panel, Section};
use overterm_onboarding_view::{Acts, Ground, Probe, SCENARIO_KEY, SetupGround, Start};
use overterm_platform::process::{Environment, find_program};
use overterm_platform::{Folder, Platform};
use overterm_settings::value::Value;
use overterm_window::{SlotPlace, Workspace, set_slot};
use serde_json::{Map, Value as Json};

use crate::editing::Editing;
use crate::first::{FILE, remember_all};
use crate::host::PANELS;
use crate::settings::{Changed, Settings};

/// What `onboarding.json` holds; empty when it can't be read.
fn kept(platform: &Platform) -> Map<String, Json> {
    let file = platform.folders().path(Folder::Support).join(FILE);
    let bytes = std::fs::read(file).unwrap_or_default();
    serde_json::from_slice(&bytes).unwrap_or_default()
}

/// The app's learner, made with the app: active in the person's app, and in an isolated run
/// only where the onboarding scenario asked for it — which begins it at once.
pub fn install(editing: &Editing, cx: &mut App) {
    let platform = &editing.launch.platform;
    let kept = kept(platform);
    let scenario = kept.get(SCENARIO_KEY).and_then(Json::as_str).map(str::to_owned);
    let active = !platform.is_isolated() || scenario.is_some();
    let (read, write) = (editing.settings.clone(), editing.settings.clone());
    let keeping = platform.clone();
    let home = platform.folders().path(Folder::Home).to_string_lossy().into_owned();
    let ground = Ground {
        read: Rc::new(move |key, cx| read.read(cx).value(key)),
        write: Rc::new(move |key, value, cx| write.update(cx, |it, cx| it.set(key, value, cx))),
        keep: Rc::new(move |writes, _| {
            if let Err(error) = remember_all(&keeping, writes) {
                eprintln!("overterm: {FILE} couldn't be written: {error}");
            }
        }),
        probe: probe(editing),
        home,
        permission: Rc::new(|_| None),
        now: Rc::new(SystemTime::now),
    };
    let start = Start::install(active, &kept, ground, cx);
    // The second step said the shell hadn't answered: asked again once it has.
    let asked = start.clone();
    cx.observe(&editing.agents, move |agents, cx| {
        let unanswered = asked.read(cx).setup().is_some_and(|it| !it.shell_answered);
        if unanswered && agents.read(cx).shell_path().is_some() {
            asked.update(cx, |it, cx| it.probe(true, cx));
        }
    })
    .detach();
    let told = start.clone();
    cx.subscribe(&editing.settings, move |_, Changed(keys): &Changed, cx| {
        let keys: BTreeSet<&'static str> = keys.iter().copied().collect();
        told.update(cx, |it, cx| it.settings_changed(&keys, cx));
    })
    .detach();
    // T2: the first pane whose header says production — a terminal pinned to such a
    // context, or a kubectl typed that goes to one. Told once each time that changes.
    let said: RefCell<Option<String>> = RefCell::new(None);
    cx.observe(&editing.clusters, move |clusters, cx| {
        let clusters = clusters.read(cx);
        let now = clusters.pinned_production().or_else(|| clusters.typed_production());
        if *said.borrow() == now {
            return;
        }
        said.replace(now.clone());
        if let Some(context) = now {
            note(Event::ProductionPane(Production::Kubernetes { context }), cx);
        }
    })
    .detach();
    let (card, tip) = overterm_onboarding_view::slots(start.clone(), acts(editing));
    set_slot(SlotPlace::SidebarFoot, Some(card), cx);
    set_slot(SlotPlace::UnderStrip, Some(tip), cx);
    if platform.is_isolated() {
        let launch = match scenario.as_deref() {
            Some("fresh") => Some(Launch::Fresh),
            Some("same") => Some(Launch::Same),
            _ => None,
        };
        if let Some(launch) = launch {
            start.update(cx, |it, cx| it.begin(&launch, cx));
        }
    }
}

/// This launch, once a window shows.
pub fn begin(launch: &Launch, cx: &mut App) {
    if let Some(start) = overterm_onboarding_view::learner(cx) {
        start.update(cx, |it, cx| it.begin(launch, cx));
    }
}

/// What happened, said where the app does it.
pub fn note(event: Event, cx: &mut App) {
    overterm_onboarding_view::note(event, cx);
}

// Asking the computer.

/// The probe: by the PATH the person's shell said, and files looked at — no tool run. An
/// isolated run's shell isn't asked, and it looks for no `gh` of the person's.
fn probe(editing: &Editing) -> Probe {
    let (agents, platform) = (editing.agents.clone(), editing.launch.platform.clone());
    Rc::new(move |_again, cx| {
        let path = agents.read(cx).shell_path();
        let folders = platform.folders();
        let home = folders.path(Folder::Home);
        let places = Places {
            home: home.to_string_lossy().into_owned(),
            claude_projects: home.join(".claude").join("projects").to_string_lossy().into_owned(),
            codex_sessions: home.join(".codex").join("sessions").to_string_lossy().into_owned(),
        };
        let environment = (!platform.is_isolated()).then(|| platform.environment());
        cx.background_executor().spawn(async move {
            let gh = environment.as_ref().and_then(|it| find_program("gh", it));
            let gemini = environment
                .as_ref()
                .is_some_and(|it| it.get("GEMINI_CLI_SYSTEM_DEFAULTS_PATH").is_some());
            probe::facts(
                path.as_deref(),
                gh.map(|it| it.to_string_lossy().into_owned()),
                &places,
                &mut probe::on_disk::exists,
                &mut probe::on_disk::is_executable,
                gemini,
            )
        })
    })
}

/// A program on this `PATH`, by its name alone.
fn is_on(path: &str, name: &str) -> bool {
    find_program(name, &Environment::empty().with("PATH", path)).is_some()
}

/// What a fresh install decides once, never over the person's own: the panels whose tool
/// the shell's `PATH` doesn't have start hidden — none before it said —, and the terminal
/// follows the system between two themes unless a theme was chosen anywhere.
pub fn fresh_install(editing: &Editing, launch: Option<&Launch>, cx: &mut App) {
    let platform = editing.launch.platform.clone();
    let kept = kept(&platform);
    let is_fresh = launch == Some(&Launch::Fresh);
    let Some(start) = overterm_onboarding_view::learner(cx) else { return };
    // Whatever was decided, the Ghostty config is read for the done card's theme line.
    let files: Vec<PathBuf> = crate::config::places(&platform).files().collect();
    let home = platform.folders().path(Folder::Home).to_owned();
    let read = cx.background_executor().spawn(async move {
        fresh_install::ghostty_sets_theme(&files, &home, |it| std::fs::read_to_string(it).ok())
    });
    let (settings, theme_decided) =
        (editing.settings.clone(), kept.contains_key(THEME_DECIDED_KEY));
    let (told, keeping) = (start.clone(), platform.clone());
    cx.spawn(async move |cx| {
        let sets = read.await;
        cx.update(|cx| {
            told.update(cx, |it, cx| it.ghostty_theme_read(sets, cx));
            if is_fresh && !theme_decided {
                choose_theme(&settings, &keeping, sets, cx);
            }
        });
    })
    .detach();
    if !is_fresh || kept.contains_key(PANELS_DECIDED_KEY) {
        return;
    }
    let settings = editing.settings.clone();
    let decided = Rc::new(std::cell::Cell::new(false));
    cx.observe(&editing.agents, move |agents, cx| {
        let Some(path) = agents.read(cx).shell_path() else { return };
        // Once: the next word of the shell's says nothing new.
        if !decided.replace(true) {
            decide_panels(path, &settings, &start, &platform, cx);
        }
    })
    .detach();
}

fn choose_theme(settings: &Entity<Settings>, platform: &Platform, ghostty: bool, cx: &mut App) {
    let is_set = THEME_KEYS.iter().any(|it| settings.read(cx).is_set(it));
    if fresh_install::chooses_theme(ghostty, is_set, true) {
        settings.update(cx, |it, cx| {
            for (key, value) in ThemeChoice::System.settings() {
                it.set(key, value, cx);
            }
        });
    }
    let _ = remember_all(platform, vec![(THEME_DECIDED_KEY, Some(true.into()))]);
}

fn decide_panels(
    path: String,
    settings: &Entity<Settings>,
    start: &Entity<Start>,
    platform: &Platform,
    cx: &mut App,
) {
    let looked = cx.background_executor().spawn(async move {
        Tools {
            path_known: true,
            docker: is_on(&path, "docker"),
            kubectl: is_on(&path, "kubectl"),
            terraform: is_on(&path, "terraform") || is_on(&path, "tofu"),
        }
    });
    let (settings, start, platform) = (settings.clone(), start.clone(), platform.clone());
    cx.spawn(async move |cx| {
        let tools = looked.await;
        cx.update(|cx| {
            let hidden = fresh_install::panels_to_hide(tools, |key| settings.read(cx).is_set(key));
            settings.update(cx, |it, cx| {
                for panel in &hidden {
                    if let Some(key) = panel.toggle_key() {
                        it.set(key, Some(Value::Bool(false)), cx);
                    }
                }
            });
            let names: Vec<Json> = hidden.iter().map(|it| it.name().into()).collect();
            let written = remember_all(
                &platform,
                vec![
                    (PANELS_DECIDED_KEY, Some(true.into())),
                    (PANELS_HIDDEN_KEY, Some(names.into())),
                ],
            );
            if let Err(error) = written {
                eprintln!("overterm: {FILE} couldn't be written: {error}");
            }
            start.update(cx, |it, cx| it.panels_hidden(hidden, cx));
        });
    })
    .detach();
}

/// The panels a fresh install hid, as the welcome sheet says them.
pub fn not_found(cx: &App) -> Vec<Panel> {
    overterm_onboarding_view::learner(cx)
        .map(|it| it.read(cx).hidden_at_install().to_vec())
        .unwrap_or_default()
}

/// The palette's hint row (T3), on its first three showings.
pub fn palette_tip(cx: &App) -> Option<String> {
    let start = overterm_onboarding_view::learner(cx)?;
    let key: overterm_onboarding_view::KeyOf =
        Rc::new(|id, cx| overterm_window::key_words(id, &PANELS, cx));
    overterm_onboarding_view::palette_tip(start.read(cx), &key, cx)
}

// What the card asks of the window.

fn acts(editing: &Editing) -> Acts {
    let setup = editing.clone();
    Acts {
        command: Rc::new(command),
        settings: Rc::new(settings_at),
        setup: Rc::new(move |window, cx| show_setup(&setup, window, cx)),
        allow_notifications: Rc::new(|_| {}),
        key: Rc::new(|id, cx| overterm_window::key_words(id, &PANELS, cx)),
    }
}

/// A command by its name, as its menu item does it.
fn command(id: &str, window: &mut Window, cx: &mut App) {
    let Some(workspace) = window.root::<Workspace>().flatten() else { return };
    let panel = match id {
        "inbox.show" => Some("inbox"),
        "changes.toggle" => Some("changes"),
        "review.branch" => Some("review"),
        _ => None,
    };
    if id == "file.openFolder" {
        return open_folder(&workspace, window, cx);
    }
    workspace.update(cx, |it, cx| match panel {
        Some(panel) => it.show_panel(panel, window, cx),
        None => {
            if let Err(why) = it.perform_command(id, window, cx) {
                eprintln!("overterm: {why}");
            }
        }
    });
}

/// Open Folder…: the system's own question, then a tab in what was chosen.
fn open_folder(workspace: &Entity<Workspace>, window: &mut Window, cx: &mut App) {
    let options = gpui::PathPromptOptions {
        files: false,
        directories: true,
        multiple: false,
        prompt: Some("Open".into()),
    };
    let asked = cx.prompt_for_paths(options);
    let workspace = workspace.downgrade();
    window
        .spawn(cx, async move |cx| {
            let Ok(Ok(Some(mut chosen))) = asked.await else { return };
            let Some(folder) = chosen.pop() else { return };
            let _ = workspace.update_in(cx, |it, window, cx| {
                let after = it.tabs().selected_id();
                it.open_terminal(Some(folder), Opening::Here, after, window, cx);
            });
        })
        .detach();
}

/// A Settings page at a setting, or at its section's first.
fn settings_at(section: Section, key: Option<&str>, window: &mut Window, cx: &mut App) {
    let spec = key.and_then(overterm_settings::schema::spec);
    let spec = spec.or_else(|| overterm_settings::schema::in_section(section).next());
    if let Some(spec) = spec {
        overterm_settings_page::open_at(spec.key, window, cx);
    }
}

/// Help ▸ Check Setup…: the Setup page over the window in front.
pub fn show_setup(editing: &Editing, window: &mut Window, cx: &mut App) {
    let Some(workspace) = window.root::<Workspace>().flatten() else { return };
    let ground = setup_ground(editing);
    workspace.update(cx, |it, cx| overterm_onboarding_view::show_setup(it, ground, window, cx));
}

fn setup_ground(editing: &Editing) -> SetupGround {
    let (read, write) = (editing.settings.clone(), editing.settings.clone());
    let opens = editing.launch.platform.clone();
    let home = editing.launch.platform.folders().path(Folder::Home).to_owned();
    SetupGround {
        probe: probe(editing),
        home: home.to_string_lossy().into_owned(),
        read: Rc::new(move |key, cx| read.read(cx).value(key)),
        write: Rc::new(move |key, value, cx| write.update(cx, |it, cx| it.set(key, value, cx))),
        copy: Rc::new(|text, window, cx| {
            if let Some(workspace) = window.root::<Workspace>().flatten() {
                workspace.update(cx, |it, cx| it.copy(text, cx));
            }
        }),
        new_tab: Rc::new(move |line, window, cx| {
            let Some(workspace) = window.root::<Workspace>().flatten() else { return };
            let folder = home.clone();
            workspace
                .update(cx, |it, cx| crate::host::type_in(it, folder, line, false, window, cx));
        }),
        open_url: Rc::new(move |url, cx| {
            // An isolated run opens nothing of the person's.
            if !opens.is_isolated() {
                cx.open_url(url);
            }
        }),
        settings: Rc::new(settings_at),
        allow_notifications: Rc::new(|_| {}),
        reset_tips: Rc::new(|cx| {
            if let Some(start) = overterm_onboarding_view::learner(cx) {
                start.update(cx, |it, cx| it.reset_tips(cx));
            }
        }),
        panels: crate::setup_panels::reader(editing),
        steps: Rc::new(|cx| match overterm_onboarding_view::learner(cx) {
            Some(start) => {
                let start = start.read(cx);
                (start.state().steps.clone(), start.first_launch())
            }
            None => Default::default(),
        }),
    }
}

/// Help ▸ Getting Started and Reset Tips.
pub fn getting_started(cx: &mut App) {
    if let Some(start) = overterm_onboarding_view::learner(cx) {
        start.update(cx, |it, cx| it.getting_started(cx));
    }
}

pub fn reset_tips(cx: &mut App) {
    if let Some(start) = overterm_onboarding_view::learner(cx) {
        start.update(cx, |it, cx| it.reset_tips(cx));
    }
}

// What a window says has happened.

/// What a window was at the last look: what changed since is what happened.
#[derive(Default)]
struct Seen {
    selected: Option<TabId>,
    in_repository: bool,
    marks: Vec<(TabId, Mark)>,
    shown: Vec<&'static str>,
}

fn marked(mark: Mark) -> Option<Marked> {
    match mark {
        Mark::Waiting => Some(Marked::Waiting),
        Mark::Done => Some(Marked::Done),
        Mark::Failed => Some(Marked::Failed),
        _ => None,
    }
}

/// Follows a window for what happens in it, and what covers a tip's place.
pub fn follow(window: &mut Window, cx: &mut Context<Workspace>) {
    let seen = Rc::new(RefCell::new(Seen::default()));
    cx.observe_self(move |workspace, cx| {
        let events = look(workspace, &mut seen.borrow_mut());
        let blocked = workspace.is_covered() || workspace.has_sheet();
        cx.defer(move |cx| {
            for event in events {
                note(event, cx);
            }
            if let Some(start) = overterm_onboarding_view::learner(cx) {
                let in_front = start.read(cx).state().in_front;
                start.update(cx, |it, cx| it.room(blocked, in_front, cx));
            }
        });
    })
    .detach();
    cx.observe_window_activation(window, |workspace, window, cx| {
        let (blocked, active) =
            (workspace.is_covered() || workspace.has_sheet(), window.is_window_active());
        cx.defer(move |cx| {
            if let Some(start) = overterm_onboarding_view::learner(cx) {
                start.update(cx, |it, cx| it.room(blocked, active, cx));
            }
        });
    })
    .detach();
}

fn look(workspace: &Workspace, seen: &mut Seen) -> Vec<Event> {
    let mut events = Vec::new();
    let tabs = workspace.tabs();
    let selected = tabs.selected_id();
    let in_repository = tabs.selected().is_some_and(|it| workspace.checkout(it).is_some());
    if in_repository && !seen.in_repository {
        events.push(Event::InRepository);
    }
    let marks: Vec<(TabId, Mark)> = tabs.iter().map(|it| (it.id, it.activity.mark())).collect();
    let before = |id: TabId| seen.marks.iter().find(|it| it.0 == id).map(|it| it.1);
    for tab in tabs.iter() {
        let Some(mark) = marked(tab.activity.mark()) else { continue };
        if before(tab.id) != Some(tab.activity.mark()) {
            let (title, id) = (tab.title().to_owned(), Some(tab.id.number().to_string()));
            events.push(Event::MarkRaised { mark, tab: title, id });
        }
    }
    if selected != seen.selected
        && let Some(id) = selected
        && before(id).and_then(marked).is_some()
    {
        events.push(Event::WaitingTabSelected(Some(id.number().to_string())));
    }
    let shown: Vec<&'static str> = [workspace.shown_panel(), workspace.shown_aside()]
        .into_iter()
        .flatten()
        .map(|it| it.about().id)
        .collect();
    let came = |id: &str| shown.contains(&id) && !seen.shown.contains(&id);
    if came("inbox") {
        let waiting = tabs.iter().any(|it| it.activity.needs_attention());
        events.push(Event::InboxOpened { waiting });
    }
    if came("changes") {
        events.push(Event::ChangesShown);
    }
    *seen = Seen { selected, in_repository, marks, shown };
    events
}
