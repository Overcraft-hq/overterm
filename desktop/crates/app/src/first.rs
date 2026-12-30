//! Whether this start is the first there ever was on this computer, and what a first
//! one sets. `overterm-onboarding` decides both; here are the files it asks of. What is
//! remembered is in `onboarding.json`, by the keys the Swift app's defaults have, and
//! never in the settings: agents write those, and people carry them along.
//!
//! - **Who has anything of Overterm's isn't new**: settings, a session, or what the
//!   shipped app left and [`Taking`](crate::taking::Taking) took. Those settings are the
//!   person's.
//! - **An isolated run is never a first one**, unless a test asks.

use std::fs;
use std::io::{self, Write as _};
use std::path::PathBuf;

use gpui::{App, Entity};
use overterm_onboarding::first_run::{LAST_RUN_VERSION_KEY, LAST_UPDATE_CHECK_KEY, Launch, decide};
use overterm_onboarding::fresh_install::{
    AGENT_NOTE_FOLDERS, AGENT_NOTE_FOLDERS_DECIDED_KEY, AGENT_NOTE_FOLDERS_KEY,
    sets_agent_note_folders,
};
use overterm_platform::{Folder, Platform};
use overterm_settings::value::Value;
use serde_json::{Map, Value as Json};

use crate::kept::write;
use crate::settings::Settings;
use crate::{kept, session, settings};

pub(crate) const FILE: &str = "onboarding.json";

pub struct FirstStart {
    platform: Platform,
    launch: Launch,
    version: String,
    /// None when it couldn't be read: then it stays as it is.
    remembered: Option<Map<String, Json>>,
}

impl FirstStart {
    /// Blocks for a few small files: before anything of this start is written, but for
    /// what the shipped app had. `is_known`: it had something.
    pub fn at_start(platform: &Platform, version: &str, is_known: bool) -> Self {
        let place = |folder, name: &str| platform.folders().path(folder).join(name);
        let remembered = match fs::read(place(Folder::Support, FILE)) {
            Ok(bytes) => serde_json::from_slice(&bytes).ok(),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Some(Map::new()),
            Err(_) => None,
        };
        // One that can't be looked at is there.
        let is_there = |folder, name| {
            let looked = fs::symlink_metadata(place(folder, name));
            !matches!(looked, Err(error) if error.kind() == io::ErrorKind::NotFound)
        };
        let has_session = is_known
            || remembered.is_none()
            || is_there(Folder::Support, session::FILE)
            || is_there(Folder::Support, kept::FILE);
        let has_settings = is_there(Folder::Settings, settings::FILE)
            || is_there(Folder::Settings, settings::KEYS_FILE);
        let last = remembered.as_ref().and_then(|it| it.get(LAST_RUN_VERSION_KEY)?.as_str());
        let has_checked =
            remembered.as_ref().is_some_and(|it| it.contains_key(LAST_UPDATE_CHECK_KEY));
        let launch = decide(last, has_session, has_settings, has_checked, version);
        Self { platform: platform.clone(), launch, version: version.to_owned(), remembered }
    }

    /// Which start this is: what's new after an update is said by it.
    pub fn launch(&self) -> &Launch {
        &self.launch
    }

    /// Sets what a first start does, once and never over the person's own, and remembers
    /// that this version ran. Before anything goes by the settings.
    pub fn settles(self, settings: &Entity<Settings>, cx: &mut App) {
        let Some(before) = self.remembered else { return };
        let mut remembered = before.clone();
        if self.launch == Launch::Fresh && !before.contains_key(AGENT_NOTE_FOLDERS_DECIDED_KEY) {
            let folders = AGENT_NOTE_FOLDERS.map(str::to_owned).to_vec();
            let is_set = settings.read(cx).is_set(AGENT_NOTE_FOLDERS_KEY);
            let is_decided = !sets_agent_note_folders(is_set)
                || settings.update(cx, |it, cx| {
                    it.set_at_start(AGENT_NOTE_FOLDERS_KEY, Value::List(folders), cx)
                });
            if !is_decided {
                // Nothing is remembered: the next start is a first one again.
                eprintln!("overterm: {AGENT_NOTE_FOLDERS_KEY} couldn't be set");
                return;
            }
            remembered.insert(AGENT_NOTE_FOLDERS_DECIDED_KEY.to_owned(), true.into());
        }
        remembered.insert(LAST_RUN_VERSION_KEY.to_owned(), self.version.into());
        if remembered == before {
            return;
        }
        let file: io::Result<PathBuf> =
            self.platform.folders().make(Folder::Support).map(|it| it.join(FILE));
        let written = file.and_then(|file| {
            let text = serde_json::to_string_pretty(&remembered)? + "\n";
            write(&file, |new| new.write_all(text.as_bytes()))
        });
        if let Err(error) = written {
            eprintln!("overterm: {FILE} couldn't be written: {error}");
        }
    }
}

/// The welcome sheet over the first window of a fresh install's first start, once: shown
/// only after it is remembered, so a file that can't be written never shows it twice.
pub fn welcome(
    editing: &crate::editing::Editing,
    workspace: &mut overterm_window::Workspace,
    window: &mut gpui::Window,
    cx: &mut gpui::Context<overterm_window::Workspace>,
) {
    use overterm_onboarding::welcome::SHOWN_KEY;
    let platform = &editing.launch.platform;
    if recall(platform, SHOWN_KEY).is_some()
        || remember(platform, SHOWN_KEY, Some(true.into())).is_err()
    {
        return;
    }
    let (read, write) = (editing.settings.clone(), editing.settings.clone());
    let choices = overterm_onboarding_view::Choices {
        read: std::rc::Rc::new(move |key, cx| read.read(cx).value(key)),
        write: std::rc::Rc::new(move |key, value, cx| {
            write.update(cx, |it, cx| it.set(key, value, cx));
        }),
        not_found: std::rc::Rc::new(crate::learning::not_found),
        more_themes: std::rc::Rc::new(|window, cx| {
            overterm_settings_page::open_at("appearance.theme", window, cx);
        }),
        check_setup: Some({
            let editing = editing.clone();
            std::rc::Rc::new(move |window, cx| crate::learning::show_setup(&editing, window, cx))
        }),
    };
    overterm_onboarding_view::show(workspace, choices, window, cx);
}

/// What `onboarding.json` holds under `key`; none when it can't be read.
pub fn recall(platform: &Platform, key: &str) -> Option<Json> {
    let bytes = fs::read(platform.folders().path(Folder::Support).join(FILE)).ok()?;
    let all: Map<String, Json> = serde_json::from_slice(&bytes).ok()?;
    all.get(key).cloned()
}

/// `value` kept under `key` in `onboarding.json`, the rest as it was; none takes it
/// out. A file that can't be read is left alone.
pub fn remember(platform: &Platform, key: &str, value: Option<Json>) -> io::Result<()> {
    remember_all(platform, vec![(key, value)])
}

/// Several at once, in one write.
pub fn remember_all(platform: &Platform, writes: Vec<(&str, Option<Json>)>) -> io::Result<()> {
    let file = platform.folders().make(Folder::Support)?.join(FILE);
    let mut all: Map<String, Json> = match fs::read(&file) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(io::Error::other)?,
        Err(error) if error.kind() == io::ErrorKind::NotFound => Map::new(),
        Err(error) => return Err(error),
    };
    let before = all.clone();
    for (key, value) in writes {
        match value {
            Some(value) => all.insert(key.to_owned(), value),
            None => all.remove(key),
        };
    }
    if all == before {
        return Ok(());
    }
    let text = serde_json::to_string_pretty(&all)? + "\n";
    write(&file, |new| new.write_all(text.as_bytes()))
}

#[cfg(test)]
mod tests {
    use gpui::TestAppContext;

    use super::*;
    use crate::taking::Taking;

    /// The start of the app, as far as it is about this.
    fn starts(platform: &Platform, version: &str, cx: &mut TestAppContext) -> Entity<Settings> {
        cx.executor().allow_parking();
        let taking = Taking::at_start(platform);
        let first = FirstStart::at_start(platform, version, taking.has_found());
        cx.update(|cx| {
            let settings = Settings::open(platform, cx);
            first.settles(&settings, cx);
            settings
        })
    }

    fn folders(settings: &Entity<Settings>, cx: &mut TestAppContext) -> (Vec<String>, bool) {
        settings.read_with(cx, |it, _| {
            let Some(Value::List(all)) = it.value(AGENT_NOTE_FOLDERS_KEY) else { panic!() };
            (all, it.is_set(AGENT_NOTE_FOLDERS_KEY))
        })
    }

    fn put(platform: &Platform, folder: Folder, name: &str, text: &str) {
        fs::write(platform.folders().make(folder).unwrap().join(name), text).unwrap();
    }

    fn isolated() -> Platform {
        Platform::isolated(crate::APP).unwrap()
    }

    fn all() -> (Vec<String>, bool) {
        (vec!["*".to_owned()], false)
    }

    fn branches() -> (Vec<String>, bool) {
        (vec!["Branches".to_owned()], true)
    }

    #[gpui::test]
    fn a_new_install_opens_the_branches_notes_alone(cx: &mut TestAppContext) {
        let platform = isolated();
        let settings = starts(&platform, "2.0.0", cx);
        assert_eq!(folders(&settings, cx), branches());
        // The file has it, as the app's own: nobody is asked about it.
        let settings = starts(&platform, "2.0.0", cx);
        assert_eq!(folders(&settings, cx), branches());
        settings.read_with(cx, |it, _| assert!(!it.asks_about(AGENT_NOTE_FOLDERS_KEY)));
        // With the file gone it is no first start, of no version: what was confirmed holds,
        // and the person is asked.
        fs::remove_file(platform.folders().path(Folder::Settings).join("settings.json")).unwrap();
        for version in ["2.0.0", "2.0.1"] {
            let first = FirstStart::at_start(&platform, version, false);
            assert_ne!(first.launch, Launch::Fresh);
            assert_eq!(folders(&starts(&platform, version, cx), cx).0, ["Branches"]);
        }
    }

    #[gpui::test]
    fn who_was_here_before_keeps_what_agents_had(cx: &mut TestAppContext) {
        let here = [
            (Folder::Settings, "settings.json", "{ \"editor.tabSize\": 3 }"),
            (Folder::Settings, "keybindings.json", "[]"),
            (Folder::Support, "session.json", "{}"),
            (Folder::Support, "window.json", "{}"),
            // Nobody knows what it said.
            (Folder::Support, "onboarding.json", "half"),
        ];
        for (folder, name, text) in here {
            let platform = isolated();
            put(&platform, folder, name, text);
            assert_eq!(folders(&starts(&platform, "2.0.0", cx), cx), all(), "{name}");
        }
    }

    /// What it had is the person's, whatever it says of this.
    #[gpui::test]
    fn who_comes_from_the_shipped_app_isnt_new(cx: &mut TestAppContext) {
        let shipped = |folder, name: &str, text: &str| {
            let platform = isolated();
            let of = platform.folders_of(overterm_platform::App::OVERTERM).unwrap();
            let folder = of.path(folder).to_owned();
            fs::create_dir_all(&folder).unwrap();
            fs::write(folder.join(name), text).unwrap();
            platform
        };
        let named = "{ \"notes.agentFolders\": [\"Work\"] }";
        let platform = shipped(Folder::Settings, "settings.json", named);
        assert_eq!(folders(&starts(&platform, "2.0.0", cx), cx), (vec!["Work".into()], true));
        for (folder, name, text) in [
            (Folder::Settings, "settings.json", "{ \"editor.tabSize\": 3 }"),
            (Folder::Support, "layouts.json", "[]"),
            (Folder::Settings, "settings.json", "nothing that can be read"),
        ] {
            let platform = shipped(folder, name, text);
            assert_eq!(folders(&starts(&platform, "2.0.0", cx), cx), all(), "{name}: {text}");
        }
    }
}
