//! One terminal theme: a Ghostty theme file, read for showing it (Swift's
//! `TerminalTheme`). Ghostty finds a theme itself by its name
//! (`ghostty-config`); the gallery draws a window in each one's colours,
//! which takes reading the files here.

use crate::color::ThemeColor;

/// A theme's colours, by the file's name, which is what `theme =` takes.
#[derive(Clone, Debug, PartialEq)]
pub struct TerminalTheme {
    pub name: String,
    pub background: ThemeColor,
    pub foreground: ThemeColor,
    pub cursor: Option<ThemeColor>,
    pub selection: Option<ThemeColor>,
    /// The sixteen ANSI colours, 0 to 15; fewer only for a file that leaves
    /// some out, up to the first it leaves out.
    pub palette: Vec<ThemeColor>,
}

impl TerminalTheme {
    /// Whether the chrome around it is dark (the chrome's rule).
    pub fn is_dark(&self) -> bool {
        self.background.brightness() < 0.5
    }

    /// The ANSI colour, or the foreground where the file left it out.
    pub fn ansi(&self, index: usize) -> ThemeColor {
        self.palette.get(index).copied().unwrap_or(self.foreground)
    }

    /// A theme file: `key = value` lines, `palette = 0=#rrggbb` for the
    /// sixteen. None without a background and a foreground: there is nothing
    /// to draw from. A line ends at `\n`, and a `\r` before it is dropped
    /// (the Swift app reads a Windows file as one line, and so as no theme).
    pub fn parse(text: &str, name: &str) -> Option<TerminalTheme> {
        let mut background = None;
        let mut foreground = None;
        let mut cursor = None;
        let mut selection = None;
        let mut palette: [Option<ThemeColor>; 16] = [None; 16];
        for line in text.split('\n') {
            let line = crate::trim_spaces(line.strip_suffix('\r').unwrap_or(line));
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let Some((key, value)) = line.split_once('=') else { continue };
            let key = crate::trim_spaces(key).to_lowercase();
            let value = crate::trim_spaces(value);
            match key.as_str() {
                "background" => background = ThemeColor::parse(value),
                "foreground" => foreground = ThemeColor::parse(value),
                "cursor-color" => cursor = ThemeColor::parse(value),
                "selection-background" => selection = ThemeColor::parse(value),
                "palette" => {
                    // The value is itself `<index>=<colour>`.
                    let Some((index, colour)) = value.split_once('=') else { continue };
                    let Some(index) = swift_int(crate::trim_spaces(index)) else { continue };
                    let Some(slot) = usize::try_from(index).ok().and_then(|it| palette.get_mut(it))
                    else {
                        continue;
                    };
                    let Some(colour) = ThemeColor::parse(colour) else { continue };
                    *slot = Some(colour);
                }
                _ => {}
            }
        }
        let (background, foreground) = (background?, foreground?);
        // Up to the first gap: past a missing one each would be the wrong
        // colour, and `ansi` falls back for the rest.
        let palette = palette.iter().map_while(|it| *it).collect();
        Some(TerminalTheme {
            name: name.to_owned(),
            background,
            foreground,
            cursor,
            selection,
            palette,
        })
    }
}

/// As Swift's `Int(_:)`: digits, a sign before them.
fn swift_int(text: &str) -> Option<i64> {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}
