//! Another program's colours as a Ghostty theme file (Swift's `ThemeImport`):
//! what Import… and a drop on the gallery write into the person's folder. A
//! theme is a file, not code. Here a VS Code colour theme; iTerm2's
//! `.itermcolors` is still to come.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::color::ThemeColor;

/// Why a file gave no theme.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// It isn't what it should be; the words say how.
    Unreadable(&'static str),
    /// Neither a background nor a foreground: nothing to draw.
    NoColours,
}

impl Failure {
    /// As the Swift app writes it in its answers.
    pub fn swift(&self) -> String {
        match self {
            Failure::Unreadable(why) => format!("unreadable({why:?})"),
            Failure::NoColours => "noColours".to_owned(),
        }
    }
}

/// A theme's colours, by Ghostty's names.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Colours {
    pub background: Option<ThemeColor>,
    pub foreground: Option<ThemeColor>,
    pub cursor: Option<ThemeColor>,
    pub cursor_text: Option<ThemeColor>,
    pub selection_background: Option<ThemeColor>,
    pub selection_foreground: Option<ThemeColor>,
    pub palette: BTreeMap<usize, ThemeColor>,
}

impl Colours {
    /// The theme file: Ghostty's keys, the sixteen as `palette = N=#…`.
    pub fn file(&self, source: &str) -> Result<String, Failure> {
        let (Some(background), Some(foreground)) = (self.background, self.foreground) else {
            return Err(Failure::NoColours);
        };
        let mut lines = vec![format!("# Imported by Overterm from {source}")];
        for (index, colour) in &self.palette {
            lines.push(format!("palette = {index}={}", colour.hex()));
        }
        lines.push(format!("background = {}", background.hex()));
        lines.push(format!("foreground = {}", foreground.hex()));
        let rest = [
            ("cursor-color", self.cursor),
            ("cursor-text", self.cursor_text),
            ("selection-background", self.selection_background),
            ("selection-foreground", self.selection_foreground),
        ];
        for (key, colour) in rest {
            if let Some(colour) = colour {
                lines.push(format!("{key} = {}", colour.hex()));
            }
        }
        Ok(lines.join("\n") + "\n")
    }
}

/// VS Code's terminal colours, in ANSI's order.
pub const VSCODE_ANSI: [&str; 16] = [
    "Black",
    "Red",
    "Green",
    "Yellow",
    "Blue",
    "Magenta",
    "Cyan",
    "White",
    "BrightBlack",
    "BrightRed",
    "BrightGreen",
    "BrightYellow",
    "BrightBlue",
    "BrightMagenta",
    "BrightCyan",
    "BrightWhite",
];

/// A VS Code colour theme: JSON with comments, `colors` → `terminal.ansiRed`
/// and the like, the editor's ground and text for one that names no
/// terminal's. Its name, if it has one, and its colours.
pub fn vscode(text: &str) -> Result<(Option<String>, Colours), Failure> {
    let object = overterm_settings::read::object(text)
        .map_err(|_| Failure::Unreadable("not a VS Code colour theme (JSON)"))?;
    let Some(Value::Object(map)) = object.get("colors") else {
        return Err(Failure::Unreadable("no \"colors\" in it"));
    };
    let colour = |keys: &[&str]| {
        keys.iter().find_map(|key| {
            // #rrggbbaa: VS Code's alpha is over the editor; the colour is kept.
            let value = map.get(*key)?.as_str()?;
            ThemeColor::parse(&value.chars().take(7).collect::<String>())
        })
    };
    let mut colours = Colours {
        background: colour(&["terminal.background", "editor.background"]),
        foreground: colour(&["terminal.foreground", "editor.foreground"]),
        cursor: colour(&["terminalCursor.foreground", "editorCursor.foreground"]),
        cursor_text: colour(&["terminalCursor.background"]),
        selection_background: colour(&[
            "terminal.selectionBackground",
            "editor.selectionBackground",
        ]),
        selection_foreground: colour(&["terminal.selectionForeground"]),
        palette: BTreeMap::new(),
    };
    for (index, name) in VSCODE_ANSI.iter().enumerate() {
        if let Some(found) = colour(&[&format!("terminal.ansi{name}")]) {
            colours.palette.insert(index, found);
        }
    }
    if colours.background.is_none() && colours.foreground.is_none() {
        return Err(Failure::NoColours);
    }
    let name = object.get("name").and_then(Value::as_str).map(str::to_owned);
    Ok((name, colours))
}

/// The name a theme is saved under in a folder: `name`, a file's name (no
/// folders in it), or "name 2", "name 3"… beside one of that name there.
/// `taken` says whether a name is.
pub fn free_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let base = crate::trim_spaces(&name.replace('/', "-")).to_owned();
    let mut chosen = if base.is_empty() { "Imported".to_owned() } else { base.clone() };
    let mut number = 2;
    while taken(&chosen) {
        // As the Swift app: an empty name's second is " 2".
        chosen = format!("{base} {number}");
        number += 1;
    }
    chosen
}
