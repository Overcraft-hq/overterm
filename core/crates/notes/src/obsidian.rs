//! What Obsidian says about a vault: its settings, read from `.obsidian/`
//! and never written, and the vaults it knows.

use std::fs;
use std::path::{Path, PathBuf};

use overterm_platform::{Folder, Platform};
use serde_json::Value as Json;

/// Where things go in a vault shared with Obsidian. Without `.obsidian/`,
/// Obsidian's own defaults.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// `/` the vault, `./` beside the note, `./x` a folder beside it, `x` a
    /// folder of the vault.
    pub attachment_folder: String,
    pub new_note_place: NewNotePlace,
    pub new_note_folder: String,
    /// `[text](path.md)` rather than `[[wikilinks]]`.
    pub markdown_links: bool,
    pub link_format: LinkFormat,
    /// "Excluded files": folders, files, or an expression between slashes.
    pub excluded: Vec<String>,
    /// Off, a single newline breaks the line in the reading view.
    pub strict_line_breaks: bool,
    pub daily_folder: String,
    pub daily_format: String,
    pub daily_template: String,
    pub templates_folder: String,
    pub template_date_format: String,
    pub template_time_format: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NewNotePlace {
    Root,
    /// The folder of the note that is open.
    Current,
    /// [`Settings::new_note_folder`].
    Folder,
}

/// How a new link names its note.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkFormat {
    /// The name alone, when no other file has it.
    Shortest,
    Relative,
    Absolute,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            attachment_folder: "/".to_owned(),
            new_note_place: NewNotePlace::Root,
            new_note_folder: String::new(),
            markdown_links: false,
            link_format: LinkFormat::Shortest,
            excluded: Vec::new(),
            strict_line_breaks: false,
            daily_folder: String::new(),
            daily_format: "YYYY-MM-DD".to_owned(),
            daily_template: String::new(),
            templates_folder: String::new(),
            template_date_format: "YYYY-MM-DD".to_owned(),
            template_time_format: "HH:mm".to_owned(),
        }
    }
}

impl Settings {
    /// Of the vault at `root`. A file that isn't there, or isn't JSON, says
    /// nothing.
    pub fn read(root: &Path) -> Self {
        let mut settings = Self::default();
        let json = |name: &str| {
            let text = fs::read_to_string(root.join(".obsidian").join(name)).unwrap_or_default();
            serde_json::from_str(&text).unwrap_or(Json::Null)
        };
        let text = |json: &Json, key: &str, to: &mut String| {
            if let Some(text) = json[key].as_str() {
                text.clone_into(to);
            }
        };
        let format = |json: &Json, key: &str, to: &mut String| {
            if let Some(text) = json[key].as_str().filter(|text| !text.is_empty()) {
                text.clone_into(to);
            }
        };
        let app = json("app.json");
        text(&app, "attachmentFolderPath", &mut settings.attachment_folder);
        text(&app, "newFileFolderPath", &mut settings.new_note_folder);
        match app["newFileLocation"].as_str() {
            Some("current") => settings.new_note_place = NewNotePlace::Current,
            Some("folder") => settings.new_note_place = NewNotePlace::Folder,
            _ => {}
        }
        match app["newLinkFormat"].as_str() {
            Some("relative") => settings.link_format = LinkFormat::Relative,
            Some("absolute") => settings.link_format = LinkFormat::Absolute,
            _ => {}
        }
        settings.markdown_links = app["useMarkdownLinks"].as_bool().unwrap_or(false);
        settings.strict_line_breaks = app["strictLineBreaks"].as_bool().unwrap_or(false);
        let excluded = app["userIgnoreFilters"].as_array().into_iter().flatten();
        settings.excluded = excluded.filter_map(Json::as_str).map(str::to_owned).collect();
        let daily = json("daily-notes.json");
        text(&daily, "folder", &mut settings.daily_folder);
        format(&daily, "format", &mut settings.daily_format);
        text(&daily, "template", &mut settings.daily_template);
        let templates = json("templates.json");
        text(&templates, "folder", &mut settings.templates_folder);
        format(&templates, "dateFormat", &mut settings.template_date_format);
        format(&templates, "timeFormat", &mut settings.template_time_format);
        settings
    }
}

/// Obsidian's own list of its vaults; none in an isolated run.
pub fn vault_list(platform: &Platform) -> Option<PathBuf> {
    if platform.is_isolated() {
        return None;
    }
    let home = platform.folders().path(Folder::Home);
    let folder = if cfg!(target_os = "macos") {
        home.join("Library/Application Support")
    } else if cfg!(windows) {
        home.join("AppData").join("Roaming")
    } else {
        home.join(".config")
    };
    Some(folder.join("obsidian").join("obsidian.json"))
}

/// The vaults in Obsidian's list that are still there, the last used first.
pub fn known_vaults(list: &Path) -> Vec<PathBuf> {
    let text = fs::read_to_string(list).unwrap_or_default();
    let json: Json = serde_json::from_str(&text).unwrap_or(Json::Null);
    let mut vaults: Vec<(f64, PathBuf)> = json["vaults"]
        .as_object()
        .into_iter()
        .flat_map(serde_json::Map::values)
        .filter_map(|vault| {
            Some((vault["ts"].as_f64().unwrap_or(0.0), PathBuf::from(vault["path"].as_str()?)))
        })
        .filter(|(_, path)| path.is_dir())
        .collect();
    vaults.sort_by(|a, b| b.0.total_cmp(&a.0));
    vaults.into_iter().map(|(_, path)| path).collect()
}

/// The folder that notes are in on every device of a person who has no vault
/// yet: Overterm's own in iCloud Drive. Only its path, with nothing looked at;
/// None where there is no iCloud Drive.
pub fn in_icloud(platform: &Platform) -> Option<PathBuf> {
    let home = platform.folders().path(Folder::Home);
    let drive = home.join("Library/Mobile Documents/com~apple~CloudDocs");
    cfg!(target_os = "macos").then(|| drive.join("Overterm Notes"))
}

/// That folder, made unless it is there: once the person asks for it. What is
/// wrong otherwise, in words for them.
pub fn make_in_icloud(platform: &Platform) -> Result<PathBuf, String> {
    let folder = in_icloud(platform).ok_or("There is no iCloud Drive here.")?;
    if !folder.parent().is_some_and(Path::is_dir) {
        return Err("iCloud Drive isn’t on for this Mac: turn it on in System Settings, or \
                    choose a folder."
            .to_owned());
    }
    match fs::create_dir(&folder) {
        Err(_) if folder.is_dir() => {}
        made => made.map_err(|why| format!("“Overterm Notes” couldn’t be made: {why}"))?,
    }
    Ok(folder)
}

/// The folder the settings name, `~` being the person's. None is chosen by an
/// empty setting, and none is looked for.
pub fn root(platform: &Platform, setting: &str) -> Option<PathBuf> {
    let setting = setting.trim();
    let home = platform.folders().path(Folder::Home);
    if setting.is_empty() {
        return None;
    }
    Some(match setting.strip_prefix('~') {
        Some("") => home.to_owned(),
        Some(rest) if rest.starts_with(['/', std::path::MAIN_SEPARATOR]) => home.join(&rest[1..]),
        _ => PathBuf::from(setting),
    })
}
