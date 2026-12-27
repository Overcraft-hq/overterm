//! What a fresh install sets once, before the person has chosen anything
//! (Swift's `FreshInstall`): the optional panels whose tool isn't on the
//! computer start hidden, and the terminal follows the system between a light
//! and a dark theme. Only on a fresh launch, each decision written once,
//! never over a setting the person already has, remembered as made.

use std::path::{Component, Path, PathBuf};

use crate::Panel;

/// The panels' decision was made: never again.
pub const PANELS_DECIDED_KEY: &str = "onboarding.panelsDecided";
/// The panels it hid, by name.
pub const PANELS_HIDDEN_KEY: &str = "onboarding.panelsHidden";
/// The theme's decision was made: never again.
pub const THEME_DECIDED_KEY: &str = "onboarding.themeDecided";
/// The agents' notes folders were decided: never again.
pub const AGENT_NOTE_FOLDERS_DECIDED_KEY: &str = "onboarding.agentNoteFoldersDecided";

/// What a look at the computer found: each panel's tool there or not, by
/// existence only — no tool run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Tools {
    /// The login shell said its PATH; without it nothing is hidden.
    pub path_known: bool,
    pub docker: bool,
    pub kubectl: bool,
    /// `terraform` or `tofu`.
    pub terraform: bool,
}

/// The panels a fresh install may start hidden, each by its own tool.
pub const TOOL_PANELS: [Panel; 3] = [Panel::Docker, Panel::Kubernetes, Panel::Terraform];

/// The panels to hide: those whose tool wasn't found — none while the PATH
/// is unknown — but any whose switch the person set already (`is_set`).
pub fn panels_to_hide(tools: Tools, is_set: impl Fn(&str) -> bool) -> Vec<Panel> {
    if !tools.path_known {
        return Vec::new();
    }
    TOOL_PANELS
        .into_iter()
        .filter(|panel| {
            let Some(key) = panel.toggle_key() else { return false };
            if is_set(key) {
                return false;
            }
            match panel {
                Panel::Docker => !tools.docker,
                Panel::Kubernetes => !tools.kubectl,
                Panel::Terraform => !tools.terraform,
                _ => false,
            }
        })
        .collect()
}

/// The panels it hid, as the key keeps them: a name this build doesn't know,
/// or a panel that isn't one of [`TOOL_PANELS`], passed over.
pub fn hidden(stored: &[String]) -> Vec<Panel> {
    let panels: Vec<Panel> = stored.iter().filter_map(|it| Panel::from_name(it)).collect();
    TOOL_PANELS.into_iter().filter(|it| panels.contains(it)).collect()
}

/// The card's line: "Docker, Kubernetes hidden — not found on this Mac".
pub fn hidden_line(panels: &[Panel]) -> Option<String> {
    if panels.is_empty() {
        return None;
    }
    let names: Vec<String> = panels.iter().map(|it| it.title()).collect();
    Some(format!("{} hidden — not found on this Mac", names.join(", ")))
}

/// The card's button beside it.
pub const SHOW: &str = "Show";

/// The pair a fresh install follows the system with.
pub const DARK_THEME: &str = "Catppuccin Mocha";
pub const LIGHT_THEME: &str = "Catppuccin Latte";

/// The settings a theme is chosen by: any of them set is the person's choice.
pub const THEME_KEYS: [&str; 3] =
    ["appearance.theme", "appearance.themeLight", "appearance.followSystemAppearance"];

/// Whether a fresh install sets the pair.
pub fn chooses_theme(
    ghostty_sets_theme: bool,
    settings_has_theme: bool,
    themes_available: bool,
) -> bool {
    !ghostty_sets_theme && !settings_has_theme && themes_available
}

/// Foundation's `CharacterSet.whitespaces`.
fn is_space(c: char) -> bool {
    c.is_whitespace() && !matches!(c, '\n'..='\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// What a Ghostty config file says of the theme, read as Ghostty reads its
/// lines: its last `theme = …`, none when it has none, and the files it
/// includes (`config-file = …`, `?` for an optional one).
pub fn ghostty_config(text: &str) -> (Option<String>, Vec<String>) {
    let mut theme = None;
    let mut includes = Vec::new();
    for raw in text.split(['\n', '\r', '\u{0B}', '\u{0C}', '\u{85}', '\u{2028}', '\u{2029}']) {
        let line = raw.trim_matches(is_space);
        if line.starts_with('#') {
            continue;
        }
        let Some(equals) = line.find('=') else { continue };
        let key = line[..equals].trim_matches(is_space);
        let mut value = line[equals + 1..].trim_matches(is_space).to_string();
        if value.chars().count() >= 2 && value.starts_with('"') && value.ends_with('"') {
            value = value[1..value.len() - 1].to_string();
        }
        match key {
            "theme" => theme = Some(value),
            "config-file" => {
                if let Some(rest) = value.strip_prefix('?') {
                    value = rest.to_string();
                }
                if !value.is_empty() {
                    includes.push(value);
                }
            }
            _ => {}
        }
    }
    (theme, includes)
}

/// The most config files [`ghostty_sets_theme`] reads.
pub const GHOSTTY_FILES_LIMIT: usize = 16;
/// The most paths it looks for, there or not.
pub const GHOSTTY_LOOKUPS_LIMIT: usize = 64;

/// `path` without `.` and with `..` taken back, as a file URL standardizes it.
fn standardized(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// Whether the Ghostty config the app loads names a theme, in the order
/// Ghostty loads it: `files`, then what they include, each after the files
/// before it, relative to the including file's folder (`~` is `home`). The
/// last `theme` line decides; a search the limits cut short says yes.
/// `read`: a file's text, none when it isn't there.
pub fn ghostty_sets_theme(
    files: &[PathBuf],
    home: &Path,
    read: impl Fn(&Path) -> Option<String>,
) -> bool {
    let mut list: Vec<PathBuf> = files.to_vec();
    let mut next = 0;
    let mut seen: Vec<PathBuf> = Vec::new();
    let mut read_count = 0;
    let mut theme: Option<String> = None;
    while next < list.len() && next < GHOSTTY_LOOKUPS_LIMIT && read_count < GHOSTTY_FILES_LIMIT {
        let file = list[next].clone();
        next += 1;
        let key = standardized(&file);
        if seen.contains(&key) {
            continue;
        }
        seen.push(key);
        let Some(text) = read(&file) else { continue };
        read_count += 1;
        let (said, includes) = ghostty_config(&text);
        if said.is_some() {
            theme = said;
        }
        let folder = file.parent().map(Path::to_path_buf).unwrap_or_default();
        for include in includes {
            let expanded = match include.strip_prefix('~') {
                Some(rest) if rest.is_empty() || rest.starts_with('/') => {
                    home.join(rest.trim_start_matches('/'))
                }
                _ => PathBuf::from(&include),
            };
            list.push(if expanded.is_absolute() { expanded } else { folder.join(expanded) });
        }
    }
    if next < list.len() {
        return true;
    }
    theme.is_some_and(|it| !it.is_empty())
}

/// The vault's folders agents' notes tools reach on a new install.
pub const AGENT_NOTE_FOLDERS: [&str; 1] = ["Branches"];
/// The setting they are written to.
pub const AGENT_NOTE_FOLDERS_KEY: &str = "notes.agentFolders";

/// Whether a fresh install writes them: not over the person's own.
pub fn sets_agent_note_folders(is_set: bool) -> bool {
    !is_set
}
