//! Themes: files of colours, the person's own and those Ghostty ships.
//!
//! Ghostty's are in the program itself, as a table of their colours, so that
//! a name finds the same theme on every system and from a build folder too.
//! The table is written by this crate's example `themes`, from the folder the
//! pinned Ghostty ships.

use crate::color::Rgb;
use crate::value::{Reason, trim, unquoted};

/// Whether the system is dark, for a theme that has one of each.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Appearance {
    Light,
    #[default]
    Dark,
}

/// What `theme` names. A name, or the full path of a file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Theme {
    One(String),
    /// By the system's appearance.
    Two {
        light: String,
        dark: String,
    },
}

impl Theme {
    pub fn name(&self, appearance: Appearance) -> &str {
        match (self, appearance) {
            (Self::One(name), _)
            | (Self::Two { light: name, .. }, Appearance::Light)
            | (Self::Two { dark: name, .. }, Appearance::Dark) => name,
        }
    }

    pub(crate) fn parse(text: &str) -> Result<Self, Reason> {
        // `C:\…`, a full path on Windows: that colon parts nothing.
        let drive = matches!(text.as_bytes(), [letter, b':', b'\\' | b'/', ..] if letter.is_ascii_alphabetic());
        let rest = if drive { &text[2..] } else { text };
        if !rest.contains([',', '=', ':']) {
            return Ok(Self::One(text.to_owned()));
        }
        let wrong = || Reason::bad("written as one name, or light:NAME,dark:NAME");
        let (mut light, mut dark) = (None, None);
        for part in text.split(',') {
            let (when, name) = part.split_once(':').ok_or_else(wrong)?;
            let name = trim(unquoted(trim(name)));
            if name.is_empty() {
                return Err(wrong());
            }
            match trim(when) {
                "light" => light = Some(name.to_owned()),
                "dark" => dark = Some(name.to_owned()),
                _ => return Err(wrong()),
            }
        }
        let (light, dark) = light.zip(dark).ok_or_else(wrong)?;
        Ok(Self::Two { light, dark })
    }
}

/// A line each, after one that says where they are from: the name, a tab, and
/// its colours in the order of [`KEYS`], then of the palette.
const BUNDLED: &str = include_str!("themes.txt");
/// The keys a line of the table begins with.
pub const KEYS: [&str; 6] = [
    "background",
    "foreground",
    "cursor-color",
    "cursor-text",
    "selection-background",
    "selection-foreground",
];

/// One of Ghostty's themes.
#[derive(Clone, Copy, Debug)]
pub struct BundledTheme {
    pub name: &'static str,
    colors: &'static str,
}

impl BundledTheme {
    /// Each line the theme's file has: key and value.
    pub fn lines(self) -> impl Iterator<Item = (&'static str, String)> {
        self.colors.split(' ').enumerate().map(|(at, color)| match KEYS.get(at) {
            Some(key) => (*key, color.to_owned()),
            None => ("palette", format!("{}={color}", at - KEYS.len())),
        })
    }

    /// For a list of themes to show it as it looks.
    pub fn colors(self) -> Vec<Rgb> {
        self.colors.split(' ').filter_map(Rgb::parse).collect()
    }
}

/// Every theme Ghostty ships, by name.
pub fn bundled_themes() -> impl Iterator<Item = BundledTheme> {
    let lines = BUNDLED.lines().skip(1);
    lines
        .filter_map(|line| line.split_once('\t'))
        .map(|(name, colors)| BundledTheme { name, colors })
}

/// In any case, as a Mac's disk finds the file.
pub fn bundled_theme(name: &str) -> Option<BundledTheme> {
    let exact = bundled_themes().find(|theme| theme.name == name);
    exact.or_else(|| bundled_themes().find(|theme| theme.name.eq_ignore_ascii_case(name)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_theme_is_one_or_one_of_each() {
        assert_eq!(Theme::parse("Nord Light"), Ok(Theme::One("Nord Light".into())));
        let two = Theme::parse("dark: \"Rose Pine\" , light:Rose Pine Dawn").unwrap();
        assert_eq!(two.name(Appearance::Light), "Rose Pine Dawn");
        assert_eq!(two.name(Appearance::Dark), "Rose Pine");
        for path in [r"C:\themes\Mine", "c:/themes/Mine"] {
            assert_eq!(Theme::parse(path), Ok(Theme::One(path.into())));
        }
        let two = Theme::parse(r"light:C:\a,dark:D:\b").unwrap();
        assert_eq!((two.name(Appearance::Light), two.name(Appearance::Dark)), (r"C:\a", r"D:\b"));
        for wrong in [r"C:\a,b", "light:a", "light:a,dark:", "light:a,dark:b,dusk:c", "a,b", "a=b"]
        {
            assert!(Theme::parse(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn every_bundled_theme_has_all_its_colours() {
        assert_eq!(bundled_themes().count(), 819);
        for theme in bundled_themes() {
            assert_eq!(theme.colors().len(), KEYS.len() + 16, "{}", theme.name);
        }
        let dracula = bundled_theme("dracula").unwrap();
        assert_eq!(dracula.name, "Dracula");
        let lines: Vec<_> = dracula.lines().collect();
        assert_eq!(lines[0], ("background", "282a36".into()));
        assert_eq!(lines[7], ("palette", "1=ff5555".into()));
        assert!(bundled_theme("No Such Theme").is_none());
    }

    #[test]
    fn they_are_the_pinned_ghosttys() {
        let pin = include_str!("../../ghostty-vt-sys/ghostty/build.zig.zon");
        let said = BUNDLED.lines().next().unwrap();
        let version = said.split_whitespace().find_map(|word| word.strip_prefix("ghostty-"));
        let version = version.expect("the version they are from");
        assert!(pin.contains(&format!("ghostty-{version}-")), "write themes.txt again: {said}");
    }
}
