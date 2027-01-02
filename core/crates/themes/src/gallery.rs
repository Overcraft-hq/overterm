//! The gallery's grid, its words, Back, and what the editor starts from
//! (Swift's `ThemeGallery`, `ThemeHistory`, `ThemeSlot`, `ThemeEditorView`'s
//! start).

use std::collections::BTreeMap;

use crate::color::ThemeColor;
use crate::theme::TerminalTheme;

/// A card's narrowest, and the gap between cards, as the grid lays them.
pub const CARD_WIDTH: f64 = 208.0;
pub const CARD_GAP: f64 = 14.0;

/// How many cards a row holds at `width`: as many of the narrowest as fit
/// with their gaps; one at least.
pub fn columns(width: f64) -> usize {
    if width <= 0.0 {
        return 1;
    }
    (((width + CARD_GAP) / (CARD_WIDTH + CARD_GAP)).floor() as usize).max(1)
}

/// An arrow key in the grid.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Move {
    Left,
    Right,
    Up,
    Down,
}

/// The card an arrow goes to from `index` among `count`, `columns` a row:
/// none at an edge, where it stays. No card yet, or one not there: the first.
pub fn target(from: Option<i64>, move_: Move, columns: i64, count: i64) -> Option<i64> {
    if count <= 0 {
        return None;
    }
    let Some(index) = from.filter(|it| (0..count).contains(it)) else { return Some(0) };
    let row = columns.max(1);
    let next = match move_ {
        Move::Left if index % row == 0 => -1,
        Move::Left => index - 1,
        Move::Right if (index + 1) % row == 0 => -1,
        Move::Right => index + 1,
        Move::Up => index - row,
        Move::Down => index + row,
    };
    (0..count).contains(&next).then_some(next)
}

/// What a screen reader says of a card: "Dracula, dark, selected".
pub fn spoken_label(name: &str, is_dark: bool, is_selected: bool, is_yours: bool) -> String {
    let mut words = vec![name, if is_dark { "dark" } else { "light" }];
    if is_yours {
        words.push("yours");
    }
    if is_selected {
        words.push("selected");
    }
    words.join(", ")
}

/// Which theme a pick sets: the one theme, or, when the terminal follows the
/// system, its dark or its light half.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum ThemeSlot {
    Dark,
    Light,
}

impl ThemeSlot {
    pub const ALL: [ThemeSlot; 2] = [ThemeSlot::Dark, ThemeSlot::Light];

    pub fn id(self) -> &'static str {
        match self {
            ThemeSlot::Dark => "dark",
            ThemeSlot::Light => "light",
        }
    }

    /// The setting it writes. The one theme and the dark one are the same
    /// key: following the system turned off leaves the theme there was.
    pub fn key(self) -> &'static str {
        match self {
            ThemeSlot::Dark => "appearance.theme",
            ThemeSlot::Light => "appearance.themeLight",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            ThemeSlot::Dark => "Dark",
            ThemeSlot::Light => "Light",
        }
    }
}

/// The theme each slot had before its last pick, this session only: where
/// Back goes. Going back is a pick too, so a second Back goes forward again.
/// "" is the person's Ghostty configuration's theme.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ThemeHistory {
    before: BTreeMap<ThemeSlot, String>,
}

impl ThemeHistory {
    /// `new` picked over `old`; the same again changes nothing.
    pub fn picked(&mut self, new: &str, old: &str, slot: ThemeSlot) {
        if new != old {
            self.before.insert(slot, old.to_owned());
        }
    }

    /// Where Back goes; none before a pick there.
    pub fn previous(&self, slot: ThemeSlot) -> Option<&str> {
        self.before.get(&slot).map(String::as_str)
    }

    /// The button's words.
    pub fn back_title(previous: &str) -> String {
        if previous.is_empty() {
            "Back to your Ghostty config's theme".to_owned()
        } else {
            format!("Back to {previous}")
        }
    }
}

/// What the theme editor opens with: the name (a copy is "<name> (mine)"),
/// and a colour for each well, by the theme file's key (`palette 3`).
pub fn editor_start(
    theme: &TerminalTheme,
    duplicate: bool,
) -> (String, BTreeMap<String, ThemeColor>) {
    let name = if duplicate { format!("{} (mine)", theme.name) } else { theme.name.clone() };
    let mut colours = BTreeMap::from([
        ("background".to_owned(), theme.background),
        ("foreground".to_owned(), theme.foreground),
        ("cursor-color".to_owned(), theme.cursor.unwrap_or(theme.foreground)),
        ("selection-background".to_owned(), theme.selection.unwrap_or_else(|| theme.ansi(8))),
    ]);
    for index in 0..16 {
        colours.insert(format!("palette {index}"), theme.ansi(index));
    }
    (name, colours)
}

/// The theme as the editor's wells now have it, for the preview.
pub fn edited(theme: &TerminalTheme, colours: &BTreeMap<String, ThemeColor>) -> TerminalTheme {
    let colour = |key: &str| colours.get(key).copied();
    TerminalTheme {
        name: theme.name.clone(),
        background: colour("background").unwrap_or(theme.background),
        foreground: colour("foreground").unwrap_or(theme.foreground),
        cursor: colour("cursor-color").or(theme.cursor),
        selection: colour("selection-background").or(theme.selection),
        palette: (0..16)
            .map(|it| colour(&format!("palette {it}")).unwrap_or(theme.ansi(it)))
            .collect(),
    }
}
