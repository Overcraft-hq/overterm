//! Every theme that can be shown (Swift's `ThemeCatalog`): Ghostty's own, the
//! table the program carries (`ghostty-config`), and the person's folder of
//! them, which Ghostty reads too, so a theme dropped there works without the
//! app knowing of it. The folder is the caller's: `ghostty-config`'s
//! `Places::themes`, made from what `overterm-platform` says the home is.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use crate::theme::TerminalTheme;

/// Where a theme came from, which is how the gallery groups them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Source {
    BuiltIn,
    User,
}

impl Source {
    pub fn title(self) -> &'static str {
        match self {
            Source::BuiltIn => "Built in",
            Source::User => "Yours",
        }
    }
}

/// One theme of the catalogue.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub theme: TerminalTheme,
    pub source: Source,
    /// The file it was read from; none for Ghostty's, which are no file.
    pub path: Option<PathBuf>,
}

/// The largest theme file read: Ghostty's are under 1 KB.
pub const MOST_BYTES: u64 = 64 * 1024;
/// The most files of the person's folder read.
pub const MOST_FILES: usize = 4096;

/// The person's themes, then Ghostty's, by name in any case. A name found
/// twice keeps the person's: Ghostty looks in their folder first, so what the
/// gallery draws is what the terminal takes. (The Swift app's gallery lists
/// the bundled one then, though its terminal takes the person's.)
pub fn scan(user: Option<&Path>) -> Vec<Entry> {
    let mut entries = user.map(read_folder).unwrap_or_default();
    for bundled in ghostty_config::bundled_themes() {
        if entries.iter().any(|it| it.theme.name == bundled.name) {
            continue;
        }
        if let Some(theme) = bundled_theme(bundled) {
            entries.push(Entry { theme, source: Source::BuiltIn, path: None });
        }
    }
    entries.sort_by(|a, b| by_name(&a.theme.name, &b.theme.name));
    entries
}

/// One of Ghostty's, read as its file would be.
pub fn bundled_theme(bundled: ghostty_config::BundledTheme) -> Option<TerminalTheme> {
    let text: Vec<String> =
        bundled.lines().map(|(key, value)| format!("{key} = {value}")).collect();
    TerminalTheme::parse(&text.join("\n"), bundled.name)
}

/// One theme by its name, now: the person's first, then Ghostty's. The
/// chrome asks for the one in force while a window is built.
pub fn read(name: &str, user: Option<&Path>) -> Option<TerminalTheme> {
    if is_file_name(name)
        && let Some(folder) = user
        && let Some(text) = read_bounded(&folder.join(name))
        && let Some(theme) = TerminalTheme::parse(&text, name)
    {
        return Some(theme);
    }
    ghostty_config::bundled_themes().find(|it| it.name == name).and_then(bundled_theme)
}

/// A name that is a file in the folder, and no way out of it.
fn is_file_name(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\\', '\0'])
}

fn read_folder(folder: &Path) -> Vec<Entry> {
    let Ok(listing) = fs::read_dir(folder) else { return Vec::new() };
    let mut names: Vec<String> = listing
        .filter_map(Result::ok)
        .take(MOST_FILES)
        .filter_map(|it| it.file_name().into_string().ok())
        .collect();
    names.sort();
    let mut entries: Vec<Entry> = Vec::new();
    for name in names {
        // The fetched folder carries its licence and a note.
        if name.starts_with('.') || name == "LICENSE" || name == "README.md" {
            continue;
        }
        if entries.iter().any(|it| it.theme.name == name) {
            continue;
        }
        let path = folder.join(&name);
        let Some(text) = read_bounded(&path) else { continue };
        let Some(theme) = TerminalTheme::parse(&text, &name) else { continue };
        entries.push(Entry { theme, source: Source::User, path: Some(path) });
    }
    entries
}

/// A file's text, if it is one, is text, and isn't larger than a theme is.
pub(crate) fn read_bounded(path: &Path) -> Option<String> {
    let file = fs::File::open(path).ok()?;
    let meta = file.metadata().ok()?;
    if !meta.is_file() || meta.len() > MOST_BYTES {
        return None;
    }
    let mut text = String::new();
    file.take(MOST_BYTES).read_to_string(&mut text).ok()?;
    Some(text)
}

/// Names in any case, as a person reads a list; the same apart by their case.
fn by_name(a: &str, b: &str) -> std::cmp::Ordering {
    a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| a.cmp(b))
}

/// The ten to open on: Ghostty's catalogue is hundreds deep, a wall, not a
/// choice. These are the ones people name, a light one for every two dark,
/// in the order shown.
pub const POPULAR: [&str; 10] = [
    "Catppuccin Mocha",
    "TokyoNight Night",
    "Dracula",
    "Gruvbox Dark",
    "Nord",
    "Rose Pine",
    "Everforest Dark Hard",
    "Claude Dark",
    "Catppuccin Latte",
    "One Half Light",
];

/// Which themes the gallery shows: the ten to start from, or the whole
/// catalogue, dark, light or both.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Showing {
    Popular,
    Dark,
    Light,
    All,
}

impl Showing {
    pub const ALL: [Showing; 4] = [Showing::Popular, Showing::Dark, Showing::Light, Showing::All];

    /// Its name in the Swift app, and in a test's answers.
    pub fn id(self) -> &'static str {
        match self {
            Showing::Popular => "popular",
            Showing::Dark => "dark",
            Showing::Light => "light",
            Showing::All => "all",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Showing::Popular => "Popular",
            Showing::Dark => "Dark",
            Showing::Light => "Light",
            Showing::All => "All",
        }
    }

    pub fn accepts(self, theme: &TerminalTheme) -> bool {
        match self {
            Showing::Popular => POPULAR.contains(&theme.name.as_str()),
            Showing::Dark => theme.is_dark(),
            Showing::Light => !theme.is_dark(),
            Showing::All => true,
        }
    }
}

/// What the gallery shows: themes whose name holds `search`, of the kind
/// asked for. The ten in their own order, not the alphabet's: the first card
/// is the one most people would have picked.
pub fn filter<'a>(entries: &'a [Entry], search: &str, showing: Showing) -> Vec<&'a Entry> {
    let query = crate::trim_spaces(search).to_lowercase();
    let mut found: Vec<&Entry> = entries
        .iter()
        .filter(|it| showing.accepts(&it.theme))
        .filter(|it| query.is_empty() || it.theme.name.to_lowercase().contains(&query))
        .collect();
    if showing == Showing::Popular {
        let place =
            |entry: &Entry| POPULAR.iter().position(|it| *it == entry.theme.name).unwrap_or(0);
        found.sort_by_key(|it| place(it));
    }
    found
}
