use std::path::PathBuf;

use overterm_platform::{Folder, Folders};
use overterm_settings::held::{Held, banner_lines};
use overterm_settings::value::Value;
use overterm_settings::{read, schema};

/// A file that is taken: only what this app can read already. Another joins with
/// what shows it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum What {
    Settings,
    Keys,
    Snippets,
    Layouts,
    Presets,
    Setups,
    Connections,
}

impl What {
    pub const ALL: [Self; 7] = [
        Self::Settings,
        Self::Keys,
        Self::Snippets,
        Self::Layouts,
        Self::Presets,
        Self::Setups,
        Self::Connections,
    ];

    /// As it is called on the disk, in either app's folder.
    pub fn name(self) -> &'static str {
        match self {
            Self::Settings => "settings.json",
            Self::Keys => "keybindings.json",
            Self::Snippets => "snippets.json",
            Self::Layouts => "layouts.json",
            Self::Presets => "task-presets.json",
            Self::Setups => "task-setups.json",
            Self::Connections => "Database/connections.json",
        }
    }

    pub fn path(self, folders: &Folders) -> PathBuf {
        let folder = match self {
            Self::Settings | Self::Keys => Folder::Settings,
            _ => Folder::Support,
        };
        // Its own separators, on every system.
        self.name().split('/').fold(folders.path(folder).to_owned(), |path, it| path.join(it))
    }

    /// How many there are in it. None when it isn't what it should be: then it is
    /// left where it is.
    pub fn count(self, bytes: &[u8]) -> Option<usize> {
        let text = std::str::from_utf8(bytes).ok()?;
        match self {
            Self::Settings => read::object(text).ok().map(|it| it.len()),
            Self::Keys => read::array(text).ok().map(|it| it.len()),
            Self::Snippets => {
                let all = overterm_snippets::decode(bytes)?;
                Some(overterm_snippets::without_planted(all).len())
            }
            Self::Layouts => overterm_saved_layouts::decode(text).ok().map(|it| it.len()),
            // Both by repository: a list of them, and one.
            Self::Presets => {
                let all: serde_json::Value = serde_json::from_str(text).ok()?;
                let lists = all.as_object()?.values();
                Some(lists.filter_map(|it| it.as_array()).map(Vec::len).sum())
            }
            Self::Setups => {
                let all: serde_json::Value = serde_json::from_str(text).ok()?;
                all.as_object().map(serde_json::Map::len)
            }
            Self::Connections => {
                let all: serde_json::Value = serde_json::from_str(text).ok()?;
                all.get("connections")?.as_array().map(Vec::len)
            }
        }
    }
}

/// What the settings say of agents and of production, where that isn't what the
/// app has by itself.
pub fn guards(settings: &[u8]) -> Vec<String> {
    let settings = std::str::from_utf8(settings).ok().and_then(|it| read::object(it).ok());
    let settings = settings.unwrap_or_default();
    let changed = schema::held_keys().filter_map(|key| {
        let (spec, written) = (schema::spec(key)?, Value::from_json(settings.get(key)?)?);
        // One that it can't be leaves the setting as the app has it.
        let proposed = spec.problem(&written).is_none().then(|| spec.fitted(written.clone()).0)?;
        let is_other = spec.default_value().as_ref() != Some(&proposed);
        is_other.then(|| Held {
            key: key.to_owned(),
            current: None,
            proposed: Some(proposed),
            before: None,
            written: Some(written),
        })
    });
    banner_lines(&changed.collect::<Vec<_>>())
}
