//! A window whose terminals have no programs, with the page over it and the
//! settings in memory.

use std::cell::RefCell;
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use ghostty_config::Action;
use gpui::{
    App, Context, Entity, Subscription, Task, TestAppContext, VisualTestContext, Window,
    WindowHandle, px, size,
};
use overterm_settings::schema::{Kind, SPECS, Section, spec};
use overterm_settings::value::Value;
use overterm_terminal::{TerminalPane, TerminalSettings};
use overterm_window::{Host, Item, Panel, Runs, ShowPanel, Takes, Workspace};

use crate::picker::Target;
use crate::{File, Hands, SETTINGS, Settings, SettingsPage};

/// The settings, in memory: what was set, and every change heard.
#[derive(Default)]
struct Memory {
    set: RefCell<BTreeMap<&'static str, Value>>,
    said: RefCell<Vec<(&'static str, Option<Value>)>>,
    followers: RefCell<usize>,
    /// keybindings.json, and every time it was written.
    keys: RefCell<Option<String>>,
    keys_written: RefCell<usize>,
    /// The person's folder of themes, and what went to the Trash.
    themes: RefCell<Option<PathBuf>>,
    trashed: RefCell<Vec<PathBuf>>,
    /// settings.json as the JSON view saved it.
    text: RefCell<Option<String>>,
    /// About's buttons pressed, by their words.
    pressed: Rc<RefCell<Vec<&'static str>>>,
    /// The security settings' history, and how many times it was read.
    history: RefCell<overterm_settings::history::Reading>,
    history_reads: RefCell<usize>,
}

#[derive(Clone, Default)]
struct Fake(Rc<Memory>);

impl Hands for Fake {
    fn value(&self, key: &str, _: &App) -> Option<Value> {
        let set = self.0.set.borrow().get(key).cloned();
        set.or_else(|| spec(key).and_then(|it| it.default_value()))
    }

    fn is_set(&self, key: &str, _: &App) -> bool {
        self.0.set.borrow().contains_key(key)
    }

    fn set(&self, key: &'static str, value: Option<Value>, _: &mut App) {
        match &value {
            Some(value) => self.0.set.borrow_mut().insert(key, value.clone()),
            None => self.0.set.borrow_mut().remove(key),
        };
        self.0.said.borrow_mut().push((key, value));
    }

    fn file(&self, which: File, _: &App) -> PathBuf {
        PathBuf::from(match which {
            File::Settings => "/nowhere/settings.json",
            File::Keys => "/nowhere/keybindings.json",
        })
    }

    fn themes_folder(&self, _: &App) -> Option<PathBuf> {
        self.0.themes.borrow().clone()
    }

    fn trash(&self, path: &Path, _: &App) -> Result<(), String> {
        self.0.trashed.borrow_mut().push(path.to_owned());
        std::fs::remove_file(path).map_err(|it| it.to_string())
    }

    fn text(&self, which: File, _: &App) -> String {
        match which {
            File::Settings => self.0.text.borrow().clone().unwrap_or_else(|| "{\n}\n".into()),
            File::Keys => self.0.keys.borrow().clone().unwrap_or_else(|| "[\n]\n".into()),
        }
    }

    fn save(&self, which: File, text: String, _: &mut App) -> Task<bool> {
        match which {
            File::Settings => self.0.text.replace(Some(text)),
            File::Keys => {
                *self.0.keys_written.borrow_mut() += 1;
                self.0.keys.replace(Some(text))
            }
        };
        Task::ready(true)
    }

    fn history(&self, _: &App) -> Task<overterm_settings::history::Reading> {
        *self.0.history_reads.borrow_mut() += 1;
        Task::ready(self.0.history.borrow().clone())
    }

    fn agents(&self, _: &App) -> Vec<crate::AgentRow> {
        let facts = vec![("Overterm's tools", "No — nothing it takes for one start".to_owned())];
        vec![crate::AgentRow { id: "pi", name: "pi", line: "pi -e x".into(), facts }]
    }

    fn follows(&self, key: &str, _: &App) -> Option<bool> {
        (key == "accessibility.motion").then_some(true)
    }

    fn fonts(&self, _: &App) -> Task<overterm_typefaces::Families> {
        let names = |all: &[&str]| all.iter().map(|it| (*it).to_owned()).collect();
        Task::ready(overterm_typefaces::Families {
            all: names(&["Fira Code", "Helvetica", "JetBrains Mono", "Menlo", "SF Mono"]),
            monospaced: names(&["Fira Code", "JetBrains Mono", "Menlo", "SF Mono"]),
        })
    }

    fn follow(&self, _: Box<dyn Fn(&mut App)>, _: &mut App) -> Subscription {
        *self.0.followers.borrow_mut() += 1;
        let memory = self.0.clone();
        Subscription::new(move || *memory.followers.borrow_mut() -= 1)
    }

    fn about(&self, _: &App) -> Option<crate::AboutPart> {
        let pressed = self.0.pressed.clone();
        let press = Rc::new(move |_: &mut Window, _: &mut App| pressed.borrow_mut().push("Check"));
        Some(crate::AboutPart {
            version: "Overterm Preview 3.0.0-preview.1 (abc)".into(),
            said: "Overterm Preview 3.0.0-preview.1 is the newest.".into(),
            buttons: vec![crate::AboutButton { words: "Check for Updates", press }],
            changes: vec![("3.0.0-preview.1".into(), vec!["The first".into()])],
        })
    }
}

struct Scripted {
    hands: Fake,
    page: RefCell<Option<Entity<SettingsPage>>>,
}

impl Host for Scripted {
    fn open_with(&self, _: Takes, _: &Workspace, _: &mut App) {}

    fn terminal(
        &self,
        _: Option<PathBuf>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Entity<TerminalPane>, String> {
        TerminalPane::scripted(TerminalSettings::default(), window, cx).map_err(|it| it.to_string())
    }

    fn runs(&self, _: &Entity<TerminalPane>, _: &App) -> Runs {
        Box::new(|| false)
    }

    fn file(&self, _: &Path, _: &mut Window, _: &mut Context<Workspace>) -> Rc<dyn Item> {
        unreachable!("no file is opened here")
    }

    fn panels(&self, window: &mut Window, cx: &mut Context<Workspace>) -> Vec<Rc<dyn Panel>> {
        let settings = Settings::new(self.hands.clone(), window, cx);
        self.page.replace(Some(settings.page().clone()));
        vec![Rc::new(settings)]
    }

    fn perform(&self, _: &Action, _: &Workspace, _: &mut App) {}
}

struct Stage {
    cx: VisualTestContext,
    window: WindowHandle<Workspace>,
    host: Rc<Scripted>,
}

impl Stage {
    fn new(cx: &mut TestAppContext) -> Self {
        let host = Rc::new(Scripted { hands: Fake::default(), page: RefCell::default() });
        let made = host.clone();
        let window = cx.open_window(size(px(1_300.), px(800.)), |window, cx| {
            Workspace::new(made, TerminalSettings::default(), true, window, cx)
        });
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.update(|window, cx| {
            overterm_editor::init(cx);
            overterm_window::bind_keys(&ghostty_config::Keybinds::default(), &[&SETTINGS], cx);
            window.activate_window();
        });
        let mut stage = Self { cx, window, host };
        stage.update(|it, window, cx| it.new_tab(window, cx));
        stage.cx.run_until_parked();
        stage
    }

    fn update<R>(
        &mut self,
        update: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) -> R,
    ) -> R {
        self.window.update(&mut self.cx, update).unwrap()
    }

    fn page(&self) -> Entity<SettingsPage> {
        self.host.page.borrow().clone().unwrap()
    }

    fn show(&mut self) {
        self.cx.dispatch_action(ShowPanel("settings"));
        self.cx.run_until_parked();
    }

    fn on_page<R>(
        &mut self,
        does: impl FnOnce(&mut SettingsPage, &mut Window, &mut Context<SettingsPage>) -> R,
    ) -> R {
        let page = self.page();
        let done = self.cx.update(|window, cx| page.update(cx, |it, cx| does(it, window, cx)));
        self.cx.run_until_parked();
        done
    }

    fn read<R>(&mut self, read: impl FnOnce(&SettingsPage, &App) -> R) -> R {
        let page = self.page();
        self.cx.update(|_, cx| read(page.read(cx), cx))
    }

    fn said(&self) -> Vec<(&'static str, Option<Value>)> {
        self.host.hands.0.said.borrow().clone()
    }
}

#[gpui::test]
fn its_key_shows_it_and_it_follows_only_while_shown(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    assert_eq!(*stage.host.hands.0.followers.borrow(), 0, "nothing followed off screen");
    stage.show();
    assert_eq!(stage.update(|it, _, _| it.shown_page().map(|it| it.about().id)), Some("settings"));
    assert_eq!(*stage.host.hands.0.followers.borrow(), 1, "followed on screen");
    let shown = stage.read(|it, cx| it.shown(cx));
    assert!(shown.contains(&"general.confirmClose"), "General first: {shown:?}");
    stage.show();
    assert!(stage.update(|it, _, _| it.shown_page().is_none()), "again: away");
    assert_eq!(*stage.host.hands.0.followers.borrow(), 0);
}

#[gpui::test]
fn the_search_lists_each_section_with_what_it_finds(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.show();
    stage.on_page(|it, _, cx| it.search("vim", cx));
    let page = stage.page();
    let listed = stage.cx.update(|_, cx| page.read(cx).listed(cx));
    let editor = listed.iter().find(|it| it.0 == Section::Editor).expect("Editor listed");
    assert!(editor.1 >= 1);
    let shown = stage.cx.update(|_, cx| page.read(cx).shown(cx));
    assert!(shown.contains(&"editor.vimMode"), "{shown:?}");
    assert!(!shown.contains(&"general.confirmClose"));
    stage.on_page(|it, _, cx| it.search("no such thing anywhere", cx));
    assert!(stage.cx.update(|_, cx| page.read(cx).listed(cx)).is_empty());
}

#[gpui::test]
fn a_toggle_is_turned_and_reset(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.show();
    stage.on_page(|it, _, cx| it.toggle("editor.vimMode", cx));
    assert_eq!(stage.said(), [("editor.vimMode", Some(Value::Bool(true)))]);
    stage.on_page(|it, _, cx| it.toggle("editor.vimMode", cx));
    stage.on_page(|it, _, cx| it.reset("editor.vimMode", cx));
    assert_eq!(stage.said().last(), Some(&("editor.vimMode", None)));
    assert!(!stage.host.hands.0.set.borrow().contains_key("editor.vimMode"));
}

#[gpui::test]
fn a_number_typed_outside_its_range_is_refused_in_words(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.show();
    let integer = SPECS
        .iter()
        .find(|it| matches!(it.kind, Kind::Integer { min, max, .. } if min > 0 && max < 100_000))
        .unwrap();
    let Kind::Integer { min, max, .. } = integer.kind else { unreachable!() };
    let key = integer.key;
    stage.on_page(|it, window, cx| {
        it.go(integer.section, cx);
        it.begin_edit(key, window, cx);
    });
    let field = stage.read(|it, _| it.editing()).expect("a line");
    stage.cx.update(|_, cx| field.update(cx, |it, cx| it.set_text(&(max + 1).to_string(), cx)));
    stage.on_page(|it, window, cx| it.commit_edit(window, cx));
    assert!(stage.read(|it, _| it.problem().map(str::to_owned)).is_some());
    assert!(stage.said().is_empty(), "nothing written");
    stage.cx.update(|_, cx| field.update(cx, |it, cx| it.set_text(&min.to_string(), cx)));
    stage.on_page(|it, window, cx| it.commit_edit(window, cx));
    assert_eq!(stage.said(), [(key, Some(Value::Int(min)))]);
    assert!(stage.read(|it, _| it.editing()).is_none(), "done");
}

#[gpui::test]
fn a_font_is_searched_for_picked_and_refused_when_not_installed(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.show();
    let key = "editor.fontFamily";
    stage.on_page(|it, window, cx| {
        it.go(Section::Editor, cx);
        it.begin_edit(key, window, cx);
    });
    stage.cx.run_until_parked();
    let field = stage.read(|it, _| it.editing()).expect("a line");
    let shown = |stage: &mut Stage| {
        stage.read(|it, cx| {
            let typed = it.editing().map(|it| it.read(cx).text().to_owned()).unwrap_or_default();
            it.fonts_matching(&typed)
        })
    };
    assert_eq!(shown(&mut stage).map(|it| it.0.len()), Some(4), "the fixed-pitch ones alone");
    stage.cx.update(|_, cx| field.update(cx, |it, cx| it.set_text("mono", cx)));
    let found = shown(&mut stage).expect("read").0;
    assert_eq!(found, ["JetBrains Mono", "SF Mono"], "searched as it is typed");
    // Typed in another case: taken as installed.
    stage.cx.update(|_, cx| field.update(cx, |it, cx| it.set_text("menlo", cx)));
    stage.on_page(|it, window, cx| it.commit_edit(window, cx));
    assert_eq!(stage.said(), [(key, Some(Value::String("Menlo".into())))]);
    // Not installed: refused in words, nothing written.
    stage.on_page(|it, window, cx| it.begin_edit(key, window, cx));
    let field = stage.read(|it, _| it.editing()).expect("a line");
    stage.cx.update(|_, cx| field.update(cx, |it, cx| it.set_text("Comic Mono", cx)));
    stage.on_page(|it, window, cx| it.commit_edit(window, cx));
    let problem = stage.read(|it, _| it.problem().map(str::to_owned)).unwrap_or_default();
    assert!(problem.starts_with("No font named “Comic Mono” is installed"), "{problem}");
    assert_eq!(stage.said().len(), 1);
    // Pressed in the list: taken.
    stage.on_page(|it, window, cx| it.pick_font(key, "SF Mono", window, cx));
    assert_eq!(stage.said().last(), Some(&(key, Some(Value::String("SF Mono".into())))));
    assert!(stage.read(|it, _| it.editing()).is_none(), "done");
}

#[gpui::test]
fn general_lists_the_security_settings_history_only_while_it_shows(cx: &mut TestAppContext) {
    use overterm_settings::history::{Event, Kind, Reading};
    let mut stage = Stage::new(cx);
    let events: Vec<Event> = (0..40)
        .map(|it| {
            let on = Value::Bool(it % 2 == 0);
            let date = "2026-12-31T10:00:00Z".to_owned();
            Event::make("docker.agentWrites", Kind::Kept, None, None, Some(&on), date)
        })
        .collect();
    *stage.host.hands.0.history.borrow_mut() = Reading { events, ..Reading::default() };
    assert_eq!(*stage.host.hands.0.history_reads.borrow(), 0, "nothing read off screen");
    stage.show();
    let (shown, count) = stage.read(|it, _| {
        let (shown, count) = it.history_shown();
        (shown.len(), count)
    });
    assert_eq!((shown, count), (30, 40), "the first thirty, then Show All");
    stage.on_page(|it, _, cx| it.show_all_history(cx));
    assert_eq!(stage.read(|it, _| it.history_shown().0.len()), 40);
    stage.on_page(|it, _, cx| it.go(Section::Editor, cx));
    assert!(stage.read(|it, _| it.history.reading.is_none()), "nothing kept once it goes");
    let reads = *stage.host.hands.0.history_reads.borrow();
    stage.on_page(|it, _, cx| it.toggle("editor.vimMode", cx));
    assert_eq!(*stage.host.hands.0.history_reads.borrow(), reads, "not read elsewhere");
}

#[gpui::test]
fn a_row_that_follows_the_system_says_what_it_says_now(cx: &mut TestAppContext) {
    use overterm_settings::follow;
    use overterm_settings::keybindings::System;
    let mut stage = Stage::new(cx);
    stage.show();
    let motion = spec("accessibility.motion").unwrap();
    let line = stage.read(|it, cx| it.follow_line(motion, cx));
    assert_eq!(line, follow::line(motion.key, System::current(), Some(true)));
    assert!(line.is_some(), "untouched, it follows the system");
    let said = crate::rows::said(motion, Some(&Value::String("system".into())));
    assert_eq!(Some(said.as_str()), follow::label(motion.key, System::current()));
    stage.on_page(|it, _, cx| it.choose(motion.key, "full", cx));
    assert_eq!(stage.read(|it, cx| it.follow_line(motion, cx)), None, "set, it doesn't");
    let vim = spec("editor.vimMode").unwrap();
    assert_eq!(stage.read(|it, cx| it.follow_line(vim, cx)), None);
}

#[gpui::test]
fn agents_has_the_table_of_what_each_gets(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.show();
    stage.on_page(|it, _, cx| it.go(Section::Agents, cx));
    stage.draw();
    let nodes = stage.read(|it, cx| it.nodes(cx));
    let row = nodes.iter().find(|it| it.id == "settings.agentTable.pi").expect("pi's row");
    assert_eq!(row.text, "pi -e x");
    assert_eq!(row.children[0].text, "Overterm's tools: No — nothing it takes for one start");
    stage.on_page(|it, _, cx| it.go(Section::General, cx));
    let nodes = stage.read(|it, cx| it.nodes(cx));
    assert!(!nodes.iter().any(|it| it.id == "settings.agentTable.pi"), "only on Agents");
}

#[gpui::test]
fn a_choice_is_chosen(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.show();
    stage.on_page(|it, _, cx| it.choose("general.confirmClose", "whenRunning", cx));
    assert_eq!(
        stage.said(),
        [("general.confirmClose", Some(Value::String("whenRunning".to_owned())))]
    );
}

#[gpui::test]
fn the_gallery_picks_a_theme_and_goes_back(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.show();
    stage.on_page(|it, _, cx| it.go(Section::Themes, cx));
    let page = stage.page();
    let shown = stage.cx.update(|_, cx| page.read(cx).shown_themes(cx));
    assert_eq!(shown.len(), 10, "the ten to start from: {shown:?}");
    let first = shown[0].clone();
    stage.on_page(|it, _, cx| it.pick_theme(&first, cx));
    assert_eq!(stage.said(), [("appearance.theme", Some(Value::String(first.clone())))]);
    let second = shown[1].clone();
    stage.on_page(|it, _, cx| it.pick_theme(&second, cx));
    let back = stage.cx.update(|_, cx| page.read(cx).back_to(cx));
    assert_eq!(back.as_deref(), Some(first.as_str()), "Back goes to the one before");
    stage.on_page(|it, _, cx| it.gallery.field.update(cx, |it, cx| it.set_text("zzz-none", cx)));
    assert!(stage.cx.update(|_, cx| page.read(cx).shown_themes(cx)).is_empty());
}

/// Each section drawn, every kind of row in it.
#[gpui::test]
fn every_section_is_drawn(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.show();
    for section in Section::ALL {
        stage.on_page(|it, _, cx| it.go(section, cx));
        stage.cx.update(|window, _| window.refresh());
        stage.cx.run_until_parked();
    }
    stage.on_page(|it, _, cx| it.search("theme", cx));
    stage.cx.update(|window, _| window.refresh());
    stage.cx.run_until_parked();
}

/// ⌘K's row of a setting opens the page there, shown or not.
#[gpui::test]
fn a_setting_asked_for_is_shown(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.cx.update(|window, cx| crate::open_at("editor.vimMode", window, cx));
    stage.cx.run_until_parked();
    assert_eq!(stage.update(|it, _, _| it.shown_page().map(|it| it.about().id)), Some("settings"));
    assert_eq!(stage.read(|it, _| it.section), Section::Editor);
    assert!(stage.read(|it, cx| it.shown(cx)).contains(&"editor.vimMode"));
    stage.cx.update(|window, cx| crate::open_at("general.confirmClose", window, cx));
    stage.cx.run_until_parked();
    assert_eq!(stage.update(|it, _, _| it.shown_page().map(|it| it.about().id)), Some("settings"));
    assert_eq!(stage.read(|it, _| it.section), Section::General, "shown already: it follows");
}

/// About: the app's version and its update over the two settings, opened where
/// the strip's chip and Check for Updates send the person.
#[gpui::test]
fn about_has_the_version_and_the_update(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.cx.update(crate::open_about);
    stage.cx.run_until_parked();
    assert_eq!(stage.read(|it, _| it.section), Section::About);
    let shown = stage.read(|it, cx| it.shown(cx));
    assert_eq!(shown, ["updates.checkDaily", "updates.whatsNew"]);
    stage.cx.update(|window, _| window.refresh());
    stage.cx.run_until_parked();
    let button = stage.cx.debug_bounds("about Check for Updates").expect("drawn");
    stage.cx.simulate_click(button.center(), gpui::Modifiers::none());
    assert_eq!(*stage.host.hands.0.pressed.borrow(), ["Check"]);
    stage.on_page(|it, _, cx| it.search("update", cx));
    let listed = stage.read(|it, cx| it.listed(cx));
    assert!(listed.iter().any(|it| it.0 == Section::About), "{listed:?}");
}

/// The file's lines as (key, command).
fn entries(stage: &Stage) -> Vec<(String, String)> {
    let text = stage.host.hands.0.keys.borrow().clone();
    let keys = crate::shortcuts::bindings(text);
    keys.entries().iter().map(|it| (it.key.clone(), it.command.clone())).collect()
}

fn entry(key: &str, command: &str) -> (String, String) {
    (key.to_owned(), command.to_owned())
}

/// A free key pressed in a row's recorder is written at once, before any of the
/// window's bindings hears it; Esc leaves it; ⌫ takes it away; Reset brings the
/// default back.
#[gpui::test]
fn a_key_is_recorded_with_a_press(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.show();
    stage.on_page(|it, _, cx| it.go(Section::Shortcuts, cx));
    stage.on_page(|it, window, cx| it.begin_recording("tabs.pin", window, cx));
    // The settings key would put the page away, were it heard.
    let free = "ctrl-alt-shift-y";
    stage.cx.simulate_keystrokes(free);
    stage.cx.run_until_parked();
    assert_eq!(entries(&stage), [entry("ctrl+alt+shift+y", "tabs.pin")]);
    assert!(stage.read(|it, _| it.recording.is_none()), "one press");

    // Esc: as it was.
    stage.on_page(|it, window, cx| it.begin_recording("tabs.pin", window, cx));
    stage.cx.simulate_keystrokes("escape");
    stage.cx.run_until_parked();
    assert_eq!(*stage.host.hands.0.keys_written.borrow(), 1);
    assert!(stage.read(|it, _| it.recording.is_none()));

    // A key with nothing held is no command's, and it goes on recording.
    stage.on_page(|it, window, cx| it.begin_recording("tabs.pin", window, cx));
    stage.cx.simulate_keystrokes("q");
    stage.cx.run_until_parked();
    assert!(stage.read(|it, _| it.recording.as_ref().is_some_and(|it| it.refused)));
    // ⌫: no key. tabs.pin has none by default, so its line simply goes.
    stage.cx.simulate_keystrokes("backspace");
    stage.cx.run_until_parked();
    assert_eq!(entries(&stage), []);

    // The page's own key is the recorder's too: the page stays.
    stage.on_page(|it, window, cx| it.begin_recording("tabs.pin", window, cx));
    let settings = if cfg!(target_os = "macos") { "cmd-," } else { "ctrl-," };
    stage.cx.simulate_keystrokes(settings);
    stage.cx.run_until_parked();
    assert_eq!(stage.update(|it, _, _| it.shown_page().map(|it| it.about().id)), Some("settings"));
    assert!(stage.read(|it, _| it.recording.is_none()));
    stage.on_page(|it, _, cx| it.answer_clash(crate::shortcuts::Answer::Cancel, cx));

    stage.on_page(|it, _, cx| it.record("tabs.pin", parse("ctrl+alt+shift+y"), cx));
    stage.on_page(|it, _, cx| it.reset_key("tabs.pin", cx));
    assert_eq!(entries(&stage), []);
    stage.cx.update(|window, _| window.refresh());
    stage.cx.run_until_parked();
}

fn parse(text: &str) -> overterm_settings::keys::KeyCombo {
    overterm_settings::keys::KeyCombo::parse(text).unwrap()
}

/// A command's default key, on this system.
fn default_of(id: &str) -> overterm_settings::keys::KeyCombo {
    let keys = crate::shortcuts::bindings(None);
    keys.default_key(overterm_settings::keybindings::command(id).unwrap()).unwrap()
}

/// A key another command has is asked about in the row: Cancel writes nothing,
/// Keep Both binds it beside, Reassign takes it from the other — which keeps
/// its own default otherwise.
#[gpui::test]
fn a_key_another_command_has_is_asked_about(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.show();
    stage.on_page(|it, _, cx| it.go(Section::Shortcuts, cx));
    let new_tab = default_of("tabs.new");
    stage.on_page(|it, _, cx| it.record("tabs.pin", new_tab.clone(), cx));
    let clash = stage.read(|it, _| it.clash.clone()).expect("asked");
    assert_eq!(clash.holders, ["tabs.new"]);
    assert!(entries(&stage).is_empty(), "nothing written while it asks");
    stage.cx.update(|window, _| window.refresh());
    stage.cx.run_until_parked();

    stage.on_page(|it, _, cx| it.answer_clash(crate::shortcuts::Answer::Cancel, cx));
    assert!(entries(&stage).is_empty());
    assert!(stage.read(|it, _| it.clash.is_none()));

    stage.on_page(|it, _, cx| it.record("tabs.pin", new_tab.clone(), cx));
    stage.on_page(|it, _, cx| it.answer_clash(crate::shortcuts::Answer::KeepBoth, cx));
    assert_eq!(entries(&stage), [entry(&new_tab.text(), "tabs.pin")]);
    // Both on it now: said in the row.
    let text = stage.host.hands.0.keys.borrow().clone();
    let keys = crate::shortcuts::bindings(text);
    let pin = overterm_settings::keybindings::command("tabs.pin").unwrap();
    assert_eq!(keys.conflicts(pin).iter().map(|it| it.id).collect::<Vec<_>>(), ["tabs.new"]);

    stage.on_page(|it, _, cx| it.reset_all_keys(cx));
    stage.on_page(|it, _, cx| it.record("tabs.pin", new_tab.clone(), cx));
    stage.on_page(|it, _, cx| it.answer_clash(crate::shortcuts::Answer::Reassign, cx));
    assert_eq!(
        entries(&stage),
        [entry(&new_tab.text(), "tabs.pin"), entry(&new_tab.text(), "-tabs.new")]
    );
}

#[test]
fn a_press_is_taken_as_the_recorder_takes_it() {
    use crate::shortcuts::{Pressed, pressed};
    fn of(text: &'static str) -> Pressed {
        pressed(&gpui::Keystroke::parse(text).map_err(|it| it.to_string()).unwrap())
    }
    assert_eq!(of("escape"), Pressed::Cancel);
    assert_eq!(of("backspace"), Pressed::Clear);
    assert_eq!(of("delete"), Pressed::Clear);
    assert_eq!(of("q"), Pressed::Refused);
    assert_eq!(of("shift-q"), Pressed::Refused);
    assert_eq!(of("cmd-shift-d"), Pressed::Key(parse("cmd+shift+d")));
    assert_eq!(of("ctrl-alt-left"), Pressed::Key(parse("ctrl+alt+left")));
    assert_eq!(of("f5"), Pressed::Key(parse("f5")));
    assert_eq!(of("cmd-escape"), Pressed::Key(parse("cmd+escape")));
    assert_eq!(crate::shortcuts::clash_text("⌘T", &["New Tab"]), "⌘T is already New Tab");
    assert_eq!(crate::shortcuts::clash_text("⌘T", &["A", "B", "C"]), "⌘T is already A, B and C");
}

impl Stage {
    /// The page drawn: the JSON view's draft made, or brought up to its file.
    fn draw(&mut self) {
        self.cx.update(|window, _| window.refresh());
        self.cx.run_until_parked();
    }

    fn draft_text(&mut self) -> Option<String> {
        self.read(|it, cx| it.draft.as_ref().map(|it| it.text(cx)))
    }

    fn type_into_draft(&mut self, text: &str) {
        let editor = self.read(|it, _| it.draft.as_ref().unwrap().editor.clone());
        let text = text.to_owned();
        self.cx.update(|window, cx| editor.update(cx, |it, cx| it.set_text(text, window, cx)));
        self.cx.run_until_parked();
    }

    /// Somebody else writes settings.json.
    fn file_written(&mut self, text: &str) {
        self.host.hands.0.text.replace(Some(text.to_owned()));
        self.on_page(|it, _, cx| {
            it.file_may_have_changed();
            cx.notify();
        });
        self.draw();
    }
}

/// The JSON view: the file as it is, saved with Save; untouched it follows the
/// file, edited a change under it is said and Save waits for Reload or Keep Mine.
#[gpui::test]
fn the_json_view_saves_its_draft_and_says_a_change_under_it(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.host.hands.0.text.replace(Some("{\n  // mine\n  \"editor.tabSize\": 2\n}\n".into()));
    stage.show();
    stage.on_page(|it, _, cx| it.show_json(cx));
    stage.draw();
    assert_eq!(stage.draft_text().as_deref(), Some("{\n  // mine\n  \"editor.tabSize\": 2\n}\n"));
    // Untouched, it follows the file.
    stage.file_written("{\n  \"editor.tabSize\": 3\n}\n");
    assert_eq!(stage.draft_text().as_deref(), Some("{\n  \"editor.tabSize\": 3\n}\n"));

    stage.type_into_draft("{ \"editor.tabSize\": 8, }");
    assert!(stage.read(|it, cx| it.draft.as_ref().unwrap().is_edited(cx)));
    stage.on_page(|it, _, cx| it.save_json(None, cx));
    let saved = stage.host.hands.0.text.borrow().clone();
    assert_eq!(saved.as_deref(), Some("{ \"editor.tabSize\": 8, }"), "JSON5 as typed");
    assert!(!stage.read(|it, cx| it.draft.as_ref().unwrap().is_edited(cx)), "settled");

    // Edited, and the file moves elsewhere: said, and Save waits.
    stage.type_into_draft("{ \"editor.tabSize\": 6 }");
    stage.file_written("{ \"editor.tabSize\": 5 }");
    assert_eq!(stage.draft_text().as_deref(), Some("{ \"editor.tabSize\": 6 }"), "kept");
    assert!(stage.read(|it, _| it.draft.as_ref().unwrap().conflict));
    stage.on_page(|it, _, cx| it.save_json(None, cx));
    let saved = stage.host.hands.0.text.borrow().clone();
    assert_eq!(saved.as_deref(), Some("{ \"editor.tabSize\": 5 }"), "nothing written");
    stage.on_page(|it, _, cx| it.keep_mine(cx));
    stage.on_page(|it, _, cx| it.save_json(None, cx));
    let saved = stage.host.hands.0.text.borrow().clone();
    assert_eq!(saved.as_deref(), Some("{ \"editor.tabSize\": 6 }"));
    // A text that doesn't parse is said as it is typed.
    assert!(crate::json::typing_error(File::Settings, "{ nonsense").is_some());
    assert!(crate::json::typing_error(File::Keys, "[]").is_none());
    stage.draw();
}

/// Edits are never lost unasked: the other file, or the controls, asks first.
#[gpui::test]
fn leaving_an_edited_draft_asks_first(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.show();
    stage.on_page(|it, _, cx| it.show_json(cx));
    stage.draw();
    stage.type_into_draft("{ \"editor.tabSize\": 7 }");
    stage.on_page(|it, _, cx| it.go(Section::Shortcuts, cx));
    assert_eq!(stage.read(|it, _| it.section), Section::General, "held for the question");
    assert!(stage.read(|it, _| it.asking.is_some()));
    stage.draw();
    stage.on_page(|it, _, cx| it.answer_draft(crate::json::Answer::Cancel, cx));
    assert_eq!(stage.read(|it, _| it.section), Section::General);
    assert_eq!(stage.draft_text().as_deref(), Some("{ \"editor.tabSize\": 7 }"));

    // Same file: no question.
    stage.on_page(|it, _, cx| it.go(Section::Editor, cx));
    assert_eq!(stage.read(|it, _| it.section), Section::Editor);

    stage.on_page(|it, _, cx| it.go(Section::Shortcuts, cx));
    stage.on_page(|it, _, cx| it.answer_draft(crate::json::Answer::Save, cx));
    assert_eq!(stage.read(|it, _| it.section), Section::Shortcuts, "saved, then gone");
    let saved = stage.host.hands.0.text.borrow().clone();
    assert_eq!(saved.as_deref(), Some("{ \"editor.tabSize\": 7 }"));
    stage.draw();
    assert_eq!(stage.draft_text().as_deref(), Some("[\n]\n"), "keybindings.json's now");

    stage.type_into_draft("[ oops");
    stage.on_page(|it, _, cx| it.show_controls(cx));
    assert_eq!(stage.read(|it, _| it.mode), crate::Mode::Json);
    stage.on_page(|it, _, cx| it.answer_draft(crate::json::Answer::Discard, cx));
    assert_eq!(stage.read(|it, _| it.mode), crate::Mode::Controls);
    assert_eq!(*stage.host.hands.0.keys_written.borrow(), 0, "nothing written");
}

/// "Edit in settings.json" opens the JSON view at the setting.
#[gpui::test]
fn edit_in_json_shows_the_setting(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    let text = "{\n  \"editor.tabSize\": 2,\n  \"general.confirmClose\": \"always\"\n}\n";
    stage.host.hands.0.text.replace(Some(text.into()));
    stage.show();
    stage.on_page(|it, _, cx| it.edit_in_json("general.confirmClose", cx));
    stage.draw();
    let editor = stage.read(|it, _| it.draft.as_ref().unwrap().editor.clone());
    let selected = stage.cx.update(|_, cx| editor.read(cx).selections(cx));
    let place = crate::json::place_of(text, "general.confirmClose").unwrap();
    assert_eq!(selected, [place]);
}

/// Import…, Duplicate and Edit…, Edit… and Delete…: theme files in the person's
/// folder, the one saved or imported used.
#[gpui::test]
fn themes_of_ones_own_are_imported_made_edited_and_deleted(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let folder = tempfile::tempdir().unwrap();
    let mut stage = Stage::new(cx);
    let themes = folder.path().join("themes");
    stage.host.hands.0.themes.replace(Some(themes.clone()));
    stage.show();
    stage.on_page(|it, _, cx| it.go(Section::Themes, cx));
    let settle = |stage: &mut Stage| {
        for _ in 0..50 {
            stage.cx.run_until_parked();
            let busy = stage.read(|it, _| it.gallery.entries.is_none());
            if !busy {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    };
    settle(&mut stage);

    let vscode = folder.path().join("calm.json");
    std::fs::write(
        &vscode,
        r##"{ "name": "Calm", "colors": { "editor.background": "#101820", "editor.foreground": "#f0f0f0" } }"##,
    )
    .unwrap();
    stage.on_page(|it, _, cx| it.import_themes(vec![vscode.clone()], cx));
    settle(&mut stage);
    assert!(themes.join("Calm").is_file());
    assert_eq!(
        stage.said().last(),
        Some(&("appearance.theme", Some(Value::String("Calm".into()))))
    );
    assert!(stage.read(|it, cx| it.shown_themes(cx)).contains(&"Calm".to_owned()));

    // Dropped on the gallery: imported as Import… does.
    let dropped = folder.path().join("dusk.json");
    std::fs::write(
        &dropped,
        r##"{ "name": "Dusk", "colors": { "editor.background": "#201810", "editor.foreground": "#f0e0d0" } }"##,
    )
    .unwrap();
    stage.draw();
    let grid = stage.cx.debug_bounds("themes").expect("the gallery is drawn");
    let paths = gpui::ExternalPaths(vec![dropped].into());
    // Near its top: shown, as the gallery may be longer than the window.
    let position = grid.origin + gpui::point(px(30.), px(30.));
    for event in
        [gpui::FileDropEvent::Entered { position, paths }, gpui::FileDropEvent::Submit { position }]
    {
        stage.cx.update(|window, cx| {
            window.dispatch_event(gpui::PlatformInput::FileDrop(event), cx);
        });
    }
    settle(&mut stage);
    assert!(themes.join("Dusk").is_file(), "a theme dropped on the gallery is imported");
    assert_eq!(
        stage.said().last(),
        Some(&("appearance.theme", Some(Value::String("Dusk".into()))))
    );

    // A copy of Ghostty's, its background typed.
    let ghosttys = stage.read(|it, _| {
        let entries = it.gallery.entries.as_ref().unwrap();
        entries.iter().find(|it| it.path.is_none()).unwrap().clone()
    });
    stage.on_page(|it, window, cx| it.edit_theme(ghosttys.clone(), true, window, cx));
    stage.on_page(|it, window, cx| it.type_colour("background", window, cx));
    let target = stage.read(|it, _| it.picking.as_ref().map(|it| it.target.clone()));
    assert_eq!(target, Some(Target::Well("background".into())), "a well's picker beside its line");
    stage.draw();
    stage.on_page(|it, _, cx| it.pick_swatch("palette 1", cx)).unwrap();
    let (background, red, typed) = stage.read(|it, cx| {
        let edit = it.yours.editing.as_ref().unwrap();
        let typed = edit.typing.as_ref().map(|it| it.1.read(cx).text().to_owned());
        (edit.colours.get("background").copied(), edit.colours.get("palette 1").copied(), typed)
    });
    assert_eq!(background, red, "one of the theme's sixteen, picked");
    assert_eq!(typed, red.map(|it| it.hex()), "the line follows the picker");
    stage.on_page(|it, window, cx| it.take_colour("not a colour", window, cx));
    assert!(stage.read(|it, _| it.yours.editing.as_ref().unwrap().error.is_some()));
    stage.on_page(|it, window, cx| it.take_colour("#123456", window, cx));
    stage.draw();
    stage.on_page(|it, _, cx| it.save_theme(cx));
    settle(&mut stage);
    let copy = format!("{} (mine)", ghosttys.theme.name);
    let text = std::fs::read_to_string(themes.join(&copy)).unwrap();
    assert!(text.contains("background = #123456"), "{text}");
    assert!(text.contains("palette = 15="), "every key it had: {text}");
    assert_eq!(stage.said().last(), Some(&("appearance.theme", Some(Value::String(copy.clone())))));

    // One of theirs, edited in place: its comment stays.
    std::fs::write(themes.join("Calm"), "# mine\nbackground = #101820\nforeground = #f0f0f0\n")
        .unwrap();
    stage.on_page(|it, _, cx| {
        it.gallery.entries = None;
        it.read_themes(cx);
    });
    settle(&mut stage);
    let calm = stage.read(|it, _| {
        let entries = it.gallery.entries.as_ref().unwrap();
        entries.iter().find(|it| it.theme.name == "Calm").unwrap().clone()
    });
    stage.on_page(|it, window, cx| it.edit_theme(calm.clone(), false, window, cx));
    stage.on_page(|it, window, cx| it.type_colour("foreground", window, cx));
    stage.on_page(|it, window, cx| it.take_colour("#eeeeee", window, cx));
    stage.on_page(|it, _, cx| it.save_theme(cx));
    settle(&mut stage);
    let text = std::fs::read_to_string(themes.join("Calm")).unwrap();
    assert!(text.starts_with("# mine\n") && text.contains("foreground = #eeeeee"), "{text}");

    // Delete…, asked: to the Trash.
    stage.on_page(|it, _, _| it.yours.menu = Some("Calm".into()));
    stage.draw();
    stage.on_page(|it, _, _| it.yours.deleting = Some(calm.clone()));
    stage.draw();
    stage.on_page(|it, _, cx| it.delete_theme(cx));
    settle(&mut stage);
    assert_eq!(*stage.host.hands.0.trashed.borrow(), [themes.join("Calm")]);
    assert!(!stage.read(|it, cx| it.shown_themes(cx)).contains(&"Calm".to_owned()));
}

#[gpui::test]
fn reset_section_asks_and_leaves_the_security_settings(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.show();
    let in_database = |held: bool| {
        let found = SPECS.iter().find(|it| {
            it.section == Section::Database && it.held == held && matches!(it.kind, Kind::Toggle)
        });
        found.expect("a toggle of Database").key
    };
    let (plain, held) = (in_database(false), in_database(true));
    stage.on_page(|it, _, cx| it.go(Section::Database, cx));
    let offered = stage.read(|it, cx| it.section_reset(Section::Database, cx).0.len());
    assert_eq!(offered, 0, "nothing set: nothing to take back");
    for key in [plain, held] {
        stage.host.hands.0.set.borrow_mut().insert(key, Value::Bool(true));
    }
    stage.on_page(|it, window, cx| it.ask_section_reset(window, cx));
    let asks = stage.update(|it, _, cx| it.confirmation(cx).cloned()).expect("asked first");
    assert_eq!(asks.title.as_ref(), "Reset Database to Its Defaults?");
    let lines = asks.lines.iter().map(ToString::to_string).collect::<Vec<_>>().join("\n");
    assert!(lines.contains(&format!("({plain})")), "{lines}");
    assert!(lines.contains("Left as they are") && lines.contains(&format!("({held})")), "{lines}");
    assert!(stage.host.hands.0.set.borrow().contains_key(plain), "nothing before the yes");
    stage.update(|it, window, cx| it.press_node("confirmation.yes", window, cx)).unwrap();
    stage.cx.run_until_parked();
    let set = stage.host.hands.0.set.borrow().clone();
    assert!(!set.contains_key(plain), "taken back");
    assert!(set.contains_key(held), "a security setting is left");
    stage.on_page(|it, _, cx| it.go(Section::Shortcuts, cx));
    assert!(!stage.read(|it, _| it.offers_section_reset()), "Keyboard Shortcuts has its own");
}

#[gpui::test]
fn a_colour_is_picked_beside_its_line(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    stage.show();
    let key = "appearance.cursorColor";
    stage.on_page(|it, _, cx| it.go(Section::Appearance, cx));
    stage.on_page(|it, _, cx| it.open_picker(Target::Setting(key), None, cx));
    stage.draw();
    assert!(stage.said().is_empty(), "opening it writes nothing");
    stage.on_page(|it, _, cx| it.pick_swatch("Blue", cx)).unwrap();
    assert_eq!(stage.said(), [(key, Some(Value::String("#007aff".into())))]);
    let hsv = stage.read(|it, _| it.picking.as_ref().map(|it| it.hsv.colour().hex()));
    assert_eq!(hsv.as_deref(), Some("#007aff"), "the square and the strip at it");
    assert!(stage.on_page(|it, _, cx| it.pick_swatch("Mauve", cx)).is_err());
    stage.on_page(|it, _, cx| it.open_picker(Target::Setting(key), None, cx));
    assert!(stage.read(|it, _| it.picking.is_none()), "its well again puts it away");
}
