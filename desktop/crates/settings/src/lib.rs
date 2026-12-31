//! Settings as a page of the window (⌘,; Ctrl+, elsewhere), over the same
//! `settings.json` the Swift app writes (docs/rust.md, The settings page).
//! What each setting may be is `overterm-settings`' schema; the store, the
//! file and what is held back are the app's, reached through [`Hands`].
//!
//! - **Every setting by its section**, under its group, with what it does;
//!   a toggle, a choice, a number, a text or a colour (typed, or picked) is set
//!   in place, anything larger is said and opened in `settings.json`. A setting the person set has
//!   Reset beside it, which takes it back to its default.
//! - **The search** is the Swift app's (`SearchIndex`): the sections that
//!   have something are listed with how many, every match shown under its
//!   section's header.
//! - **Themes** has the gallery: every theme drawn in its own colours,
//!   filtered, picked with a press, Back to the one before. Import… writes an
//!   iTerm2 or VS Code theme into the person's folder as a Ghostty theme file;
//!   a card's ⋯ duplicates and edits any theme, and edits or deletes one of
//!   theirs — a file, never a palette in code. The catalogue is
//!   read only while the section is on screen, beside the interface.
//! - **Keyboard Shortcuts** lists every command with its key on this system;
//!   a press on a key records the next one, a key another command has asked
//!   about first, and `keybindings.json` written as the Swift app writes it.
//! - **The JSON view** shows the section's file — settings.json, or
//!   keybindings.json for Keyboard Shortcuts — in the app's editor: checked as
//!   it is typed, saved with ⌘S or Save; untouched it follows the file, edited
//!   a change under it is said, and leaving it asks about what is unsaved.
//! - **A font** is typed, or picked from the installed fixed-pitch families
//!   listed under its line and searched as it is typed; a family that isn't
//!   installed is refused in words.
//! - **Accessibility's rows that follow the system** name its setting as this
//!   system calls it, and say under them what it says now and what holds.
//! - **Agents** has the table of what each agent gets: the line a start types,
//!   Overterm's tools, how it says it waits, the Inbox, the guards, isolation and
//!   its permission mode — made from the starts themselves.
//! - **General** ends with the security settings' history: every change to
//!   one, kept or reverted or made here and where, newest first, read from
//!   its file only while it is on screen.
//! - The page reads nothing while it is not on screen.

mod agent_table;
mod described;
mod fonts;
mod gallery;
mod history;
mod json;
mod page;
mod picker;
mod rows;
mod section_reset;
mod shortcuts;
mod theme_editor;

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::{
    AnyView, App, AppContext as _, Context, Entity, FocusHandle, Focusable as _, Global,
    Subscription, Task, Window,
};
use overterm_settings::value::Value;
use overterm_window::{About, ChromeTheme, Front, Icon, Panel, ShowPanel, Stands, Workspace};

pub use json::Mode;
pub use page::SettingsPage;

pub static SETTINGS: About = About {
    id: "settings",
    name: "Settings",
    icon: Icon::SETTINGS,
    key: Some(("cmd-,", "ctrl-,")),
    stands: Stands::Over,
    commands: &[],
};

/// The two files the page opens in a tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum File {
    Settings,
    Keys,
}

/// Settings ▸ About's part that is the app's own: its version, and its update.
pub struct AboutPart {
    /// `Overterm Preview 3.0.0-preview.1 (7e68283)`.
    pub version: String,
    /// Where an update is.
    pub said: String,
    pub buttons: Vec<AboutButton>,
    /// What's new: each version's lines, newest first.
    pub changes: Vec<(String, Vec<String>)>,
}

/// A button of it.
pub struct AboutButton {
    pub words: &'static str,
    pub press: overterm_window::Press,
}

/// One agent's row of Settings ▸ Agents' table (Swift's `AgentCapabilities`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentRow {
    /// Its command: `claude`.
    pub id: &'static str,
    pub name: &'static str,
    /// What a start types, the person's arguments in it.
    pub line: String,
    /// Each fact by its label, in order.
    pub facts: Vec<(&'static str, String)>,
}

/// What the page asks of the app, which has the settings.
pub trait Hands: 'static {
    /// What holds now: the file's, else the default.
    fn value(&self, key: &str, cx: &App) -> Option<Value>;
    /// Whether the person set it.
    fn is_set(&self, key: &str, cx: &App) -> bool;
    /// The page's own edit, written in place; None takes it back to its default.
    fn set(&self, key: &'static str, value: Option<Value>, cx: &mut App);
    /// Whether an outside change of this security setting waits for the person.
    fn is_held(&self, _key: &str, _: &App) -> bool {
        false
    }
    /// Every one back to its default in one write: Reset Section….
    fn reset(&self, keys: Vec<&'static str>, cx: &mut App) {
        for key in keys {
            self.set(key, None, cx);
        }
    }
    fn file(&self, which: File, cx: &App) -> PathBuf;
    /// The file's text as it was last read, a fresh one where there is none.
    fn text(&self, which: File, cx: &App) -> String;
    /// The file written whole — the JSON view's Save, a key recorded —, then
    /// read again as any change to it is; whether it was written comes back.
    fn save(&self, which: File, text: String, cx: &mut App) -> Task<bool>;
    /// The file to the Trash: one of the person's themes, asked first. What went
    /// wrong, in words.
    fn trash(&self, path: &Path, cx: &App) -> Result<(), String>;
    /// The person's folder of themes, Ghostty's.
    fn themes_folder(&self, cx: &App) -> Option<PathBuf>;
    /// `changed` whenever another value holds, or About's part changes, for as long
    /// as what comes back lives.
    fn follow(&self, changed: Box<dyn Fn(&mut App)>, cx: &mut App) -> Subscription;
    /// About's part, read as it is drawn.
    fn about(&self, _: &App) -> Option<AboutPart> {
        None
    }
    /// Settings ▸ Agents' table: what a start of each agent would get now, made from
    /// the starts themselves. Asked as the section is drawn.
    fn agents(&self, _: &App) -> Vec<AgentRow> {
        Vec::new()
    }
    /// The security settings' history as it is now, read beside the interface.
    fn history(&self, _: &App) -> Task<overterm_settings::history::Reading> {
        Task::ready(overterm_settings::history::Reading::default())
    }
    /// What the system says now of a setting that follows it with `system`
    /// (`overterm_settings::follow::KEYS`); None where that isn't known.
    fn follows(&self, _key: &str, _: &App) -> Option<bool> {
        None
    }
    /// The installed font families, read beside the interface: a font row's list.
    fn fonts(&self, cx: &App) -> Task<overterm_typefaces::Families> {
        cx.background_spawn(async { overterm_typefaces::families() })
    }
    /// A feature's own part of a section, under its settings: the browser's
    /// Site Permissions in Browser.
    fn part(&self, _: overterm_settings::schema::Section, _: &App) -> Option<gpui::AnyView> {
        None
    }
}

/// The setting a page is to show when it is next on screen, or now.
#[derive(Default)]
pub(crate) struct Asked(pub Option<Ask>);

/// What is asked to be shown.
#[derive(Clone, Copy)]
pub(crate) enum Ask {
    /// A setting, found by its title.
    Setting(&'static str),
    /// A section as it is, nothing looked for: About, from the strip's chip.
    Section(overterm_settings::schema::Section),
}

impl Global for Asked {}

/// The window's page shown at a setting: its section, the setting found.
pub fn open_at(key: &'static str, window: &mut Window, cx: &mut App) {
    ask(Ask::Setting(key), window, cx);
}

/// The window's page shown at About: the app's version and its update.
pub fn open_about(window: &mut Window, cx: &mut App) {
    ask(Ask::Section(overterm_settings::schema::Section::About), window, cx);
}

fn ask(asked: Ask, window: &mut Window, cx: &mut App) {
    cx.set_global(Asked(Some(asked)));
    let workspace = window.root::<Workspace>().flatten();
    let shown = workspace
        .is_some_and(|it| it.read(cx).shown_page().is_some_and(|it| it.about().id == SETTINGS.id));
    // A page on screen hears it as it changes; another takes it as it shows.
    if !shown {
        window.dispatch_action(Box::new(ShowPanel(SETTINGS.id)), cx);
    }
}

/// The page as the window has it.
pub struct Settings(pub(crate) Entity<SettingsPage>);

impl Settings {
    pub fn new(hands: impl Hands, window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let workspace = cx.weak_entity();
        let hands: Rc<dyn Hands> = Rc::new(hands);
        Self(cx.new(|cx| SettingsPage::new(hands, workspace, window, cx)))
    }

    pub fn page(&self) -> &Entity<SettingsPage> {
        &self.0
    }
}

impl Panel for Settings {
    fn about(&self) -> &'static About {
        &SETTINGS
    }

    fn view(&self) -> AnyView {
        self.0.clone().into()
    }

    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.0.read(cx).focus_handle(cx)
    }

    fn set_shown(&self, shown: bool, window: &mut Window, cx: &mut App) {
        self.0.update(cx, |it, cx| it.set_shown(shown, window, cx));
    }

    fn look_at(&self, _: &Front, _: &mut Window, _: &mut App) {}

    fn apply(&self, theme: &ChromeTheme, cx: &mut App) {
        self.0.update(cx, |it, cx| it.apply(theme, cx));
    }

    fn nodes(&self, cx: &App) -> Vec<overterm_window::Node> {
        self.0.read(cx).nodes(cx)
    }

    /// `settings.section.<id>` a section listed; `about.<its words>` one of
    /// About's buttons. As a press on it.
    fn press(&self, id: &str, window: &mut Window, cx: &mut App) -> Option<Result<(), String>> {
        if let Some(section) = id.strip_prefix("settings.section.") {
            let all = overterm_settings::schema::Section::ALL;
            let Some(section) = all.into_iter().find(|it| it.id() == section) else {
                return Some(Err(format!("no section is {section}")));
            };
            self.0.update(cx, |it, cx| it.go(section, cx));
            return Some(Ok(()));
        }
        let pressed = self.0.update(cx, |it, cx| it.press_described(id, window, cx));
        if pressed.is_some() {
            return pressed;
        }
        let words = id.strip_prefix("about.")?;
        let hands = self.0.read(cx).hands.clone();
        let button = hands.about(cx)?.buttons.into_iter().find(|it| it.words == words)?;
        (button.press)(window, cx);
        Some(Ok(()))
    }
}
