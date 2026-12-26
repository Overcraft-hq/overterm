//! Colours, in every way Ghostty takes one.

use crate::value::{Reason, trim};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rgb {
    pub r: u8,
    pub g: u8,
    pub b: u8,
}

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b }
    }

    /// `#rgb` to `#rrrrggggbbbb`, the first two without their `#` too, a name
    /// of X11's, `rgb:r/g/b`, `rgbi:0.1/0.2/0.3`.
    pub fn parse(text: &str) -> Option<Self> {
        let text = trim(text);
        if let Some(digits) = text.strip_prefix('#') {
            return Self::hexadecimal(digits, &[3, 6, 9, 12]);
        }
        if let Some(color) = named(text) {
            return Some(color);
        }
        if let Some(color) = Self::hexadecimal(text, &[3, 6]) {
            return Some(color);
        }
        let (kind, parts) = text.split_once(':')?;
        let mut parts = parts.split('/');
        let mut part = || -> Option<u8> {
            let text = parts.next()?;
            match kind {
                "rgb" => channel(text),
                "rgbi" => {
                    let part: f64 = text.parse().ok()?;
                    (0.0..=1.0).contains(&part).then_some((part * 255.0) as u8)
                }
                _ => None,
            }
        };
        let color = Self::new(part()?, part()?, part()?);
        parts.next().is_none().then_some(color)
    }

    fn hexadecimal(digits: &str, lengths: &[usize]) -> Option<Self> {
        if !digits.is_ascii() || !lengths.contains(&digits.len()) {
            return None;
        }
        let each = digits.len() / 3;
        let part = |at: usize| channel(&digits[at * each..(at + 1) * each]);
        Some(Self::new(part(0)?, part(1)?, part(2)?))
    }

    /// How light it is, from 0 to 1, as WCAG has it.
    pub fn luminance(self) -> f32 {
        let part = |value: u8| {
            let value = f32::from(value) / 255.0;
            if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
        };
        0.2126 * part(self.r) + 0.7152 * part(self.g) + 0.0722 * part(self.b)
    }

    /// This colour for text on `behind`, or black or white where the two are
    /// nearer than `least` to one: `minimum-contrast`.
    pub fn legible_on(self, behind: Self, least: f32) -> Self {
        const BLACK: Rgb = Rgb::new(0, 0, 0);
        const WHITE: Rgb = Rgb::new(255, 255, 255);
        let contrast = |color: Self| {
            let (one, other) = (color.luminance() + 0.05, behind.luminance() + 0.05);
            (one / other).max(other / one)
        };
        if contrast(self) >= least {
            self
        } else if contrast(WHITE) > contrast(BLACK) {
            WHITE
        } else {
            BLACK
        }
    }

    pub(crate) fn asked(text: &str) -> Result<Self, Reason> {
        Self::parse(text).ok_or_else(|| Reason::bad("not a colour"))
    }
}

/// One to four digits, all of them the brightest being 255.
fn channel(digits: &str) -> Option<u8> {
    if !(1..=4).contains(&digits.len()) || !digits.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return None;
    }
    let most = (1_u32 << (4 * digits.len())) - 1;
    let value = u32::from_str_radix(digits, 16).ok()?;
    u8::try_from(value * 255 / most).ok()
}

/// X11's, a line each: `rrggbb name`.
const NAMES: &str = include_str!("x11.txt");

fn named(name: &str) -> Option<Rgb> {
    let found = NAMES.lines().find(|line| line[7..].eq_ignore_ascii_case(name))?;
    Rgb::hexadecimal(&found[..6], &[6])
}

/// A colour, or one of the cell's own.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CellColor {
    Color(Rgb),
    Foreground,
    Background,
}

impl CellColor {
    pub(crate) fn asked(text: &str) -> Result<Self, Reason> {
        match text {
            "cell-foreground" => Ok(Self::Foreground),
            "cell-background" => Ok(Self::Background),
            _ => Rgb::asked(text).map(Self::Color),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_colour_is_written_in_many_ways() {
        let is =
            |text: &str, r, g, b| assert_eq!(Rgb::parse(text), Some(Rgb::new(r, g, b)), "{text}");
        is("#0A0B0C", 10, 11, 12);
        is("0a0b0c", 10, 11, 12);
        is("#fff", 255, 255, 255);
        is("f0a", 255, 0, 170);
        is("#fff000fff", 255, 0, 255);
        is("#ffff00007fff", 255, 0, 127);
        is(" rgb:7f/a0a0/0 ", 127, 160, 0);
        is("rgbi:1.0/0/0.5", 255, 0, 127);
        is("Medium Spring Green", 0, 250, 154);
        is("forestgreen", 34, 139, 34);
        is("red", 255, 0, 0);
    }

    #[test]
    fn anything_else_is_no_colour() {
        for wrong in [
            "",
            "#",
            "#12",
            "#12345",
            "12345",
            "#gggggg",
            "+1+1+1",
            "#ééé",
            "reddish",
            "rgb:1/2",
            "rgb:1/2/3/4",
            "rgb:12345/0/0",
            "rgbi:2/0/0",
            "rgbi:nan/0/0",
            "hsl:1/2/3",
        ] {
            assert_eq!(Rgb::parse(wrong), None, "{wrong}");
        }
    }

    #[test]
    fn every_name_has_its_colour() {
        assert_eq!(NAMES.lines().count(), 782);
        assert!(NAMES.lines().all(|line| named(&line[7..]).is_some()));
    }

    #[test]
    fn white_is_light_and_black_is_not() {
        assert!(Rgb::new(255, 255, 255).luminance() > 0.99);
        assert_eq!(Rgb::default().luminance(), 0.0);
    }

    #[test]
    fn text_too_near_what_is_behind_it_is_black_or_white() {
        let (blue, black) = (Rgb::new(0, 0, 238), Rgb::new(0, 0, 0));
        assert_eq!(blue.legible_on(black, 1.0), blue);
        assert_eq!(blue.legible_on(black, 3.0), Rgb::new(255, 255, 255));
        let yellow = Rgb::new(255, 255, 0);
        assert_eq!(yellow.legible_on(Rgb::new(255, 255, 255), 3.0), black);
    }
}
