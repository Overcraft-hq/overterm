//! What a clipboard item is, by what was copied — Signalbox's kinds.

use std::sync::LazyLock;

use regex::Regex;
use unicode_segmentation::UnicodeSegmentation;

/// A link, a colour, a file's name, an image, or text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ClipKind {
    Text,
    Link,
    Color,
    File,
    Image,
}

/// A colour's components, 0…1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rgba {
    pub red: f64,
    pub green: f64,
    pub blue: f64,
    pub alpha: f64,
}

static HEX: LazyLock<Regex> =
    LazyLock::new(|| Regex::new("^#([0-9a-f]{3}|[0-9a-f]{6}|[0-9a-f]{8})$").expect("a pattern"));
static RGB: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^rgba?\([0-9]{1,3},\s*[0-9]{1,3},\s*[0-9]{1,3}(,\s*[0-9.]+)?\)$")
        .expect("a pattern")
});

/// `trimmingCharacters(in: .whitespaces)`: a tab and the space separators.
fn trim_spaces(text: &str) -> &str {
    text.trim_matches(|c: char| {
        c.is_whitespace() && !matches!(c, '\n'..='\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
    })
}

impl ClipKind {
    pub const ALL: [ClipKind; 5] =
        [ClipKind::Text, ClipKind::Link, ClipKind::Color, ClipKind::File, ClipKind::Image];

    /// A copied string's kind: a file when the pasteboard holds a file's
    /// address too, a link by its scheme, a colour by its form.
    pub fn detect(text: &str, is_file_url: bool) -> ClipKind {
        if is_file_url {
            return ClipKind::File;
        }
        let trimmed = text.trim();
        let lower = trimmed.to_lowercase();
        if !trimmed.contains(char::is_whitespace)
            && ["http://", "https://", "mailto:"].iter().any(|scheme| lower.starts_with(scheme))
        {
            return ClipKind::Link;
        }
        if Self::is_color_string(trimmed) {
            return ClipKind::Color;
        }
        ClipKind::Text
    }

    /// `#rgb`, `#rrggbb`, `#rrggbbaa`, `rgb(…)` or `rgba(…)`.
    pub fn is_color_string(text: &str) -> bool {
        let value = trim_spaces(text).to_lowercase();
        HEX.is_match(&value) || RGB.is_match(&value)
    }

    /// A colour string's components; none for what [`Self::is_color_string`]
    /// refuses.
    pub fn components(text: &str) -> Option<Rgba> {
        let value = trim_spaces(text).to_lowercase();
        if !Self::is_color_string(&value) {
            return None;
        }
        if let Some(hex) = value.strip_prefix('#') {
            let hex: Vec<&str> = hex.graphemes(true).collect();
            let part = |start: usize, length: usize| -> Option<f64> {
                if hex.len() < start + length {
                    return None;
                }
                let digits = hex[start..start + length].concat();
                let digits = if length == 1 { digits.repeat(2) } else { digits };
                u8::from_str_radix(&digits, 16).ok().map(|it| f64::from(it) / 255.0)
            };
            let size = if hex.len() == 3 { 1 } else { 2 };
            let (red, green, blue) = (part(0, size)?, part(size, size)?, part(2 * size, size)?);
            let alpha = if hex.len() == 8 { part(6, 2).unwrap_or(1.0) } else { 1.0 };
            return Some(Rgba { red, green, blue, alpha });
        }
        let inside = value.split_once('(').map_or("", |(_, rest)| rest);
        let inside = inside.split(')').next().unwrap_or("");
        let numbers: Vec<Option<f64>> = inside
            .split(',')
            .filter(|it| !it.is_empty())
            .map(|it| number(trim_spaces(it)))
            .collect();
        if numbers.len() < 3 {
            return None;
        }
        let (red, green, blue) = (numbers[0]?, numbers[1]?, numbers[2]?);
        let alpha = if numbers.len() > 3 { numbers[3].unwrap_or(1.0).min(1.0) } else { 1.0 };
        Some(Rgba {
            red: red.min(255.0) / 255.0,
            green: green.min(255.0) / 255.0,
            blue: blue.min(255.0) / 255.0,
            alpha,
        })
    }

    /// The SF Symbol its row shows on the Mac.
    pub fn symbol(self) -> &'static str {
        match self {
            ClipKind::Text => "text.alignleft",
            ClipKind::Link => "link",
            ClipKind::Color => "paintpalette",
            ClipKind::File => "doc",
            ClipKind::Image => "photo",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            ClipKind::Text => "Text",
            ClipKind::Link => "Link",
            ClipKind::Color => "Colour",
            ClipKind::File => "File",
            ClipKind::Image => "Image",
        }
    }

    /// Its name as the store keeps it.
    pub fn name(self) -> &'static str {
        match self {
            ClipKind::Text => "text",
            ClipKind::Link => "link",
            ClipKind::Color => "color",
            ClipKind::File => "file",
            ClipKind::Image => "image",
        }
    }

    pub fn from_name(name: &str) -> Option<ClipKind> {
        Self::ALL.into_iter().find(|kind| kind.name() == name)
    }
}

/// Swift's `Double(String)` over what the pattern let through: digits and
/// points.
fn number(text: &str) -> Option<f64> {
    if text.is_empty() || !text.bytes().all(|byte| byte.is_ascii_digit() || byte == b'.') {
        return None;
    }
    text.parse().ok()
}
