//! A chart's colours. Ten for the lines, each apart from the next and read on the cards of
//! either kind of theme; what a line is held against has the colour of its meaning.

use gpui::{Hsla, rgb};
use overterm_chart::strip::Heat;
use overterm_chart::{Level, Role, Tone};

const DARK: [u32; 10] = [
    0x5AA3FF, 0xFF9A4D, 0x3DD6C3, 0xFF79C1, 0xA893FF, 0xD9A066, 0xB8CC4A, 0x4FC7EE, 0xFF7A8A,
    0xA3B1C7,
];
const LIGHT: [u32; 10] = [
    0x2167C9, 0xC2570C, 0x0E8A7E, 0xB8327A, 0x6B4FD0, 0x8C5A2B, 0x6F7F12, 0x0F7FA8, 0xC23B4E,
    0x59657A,
];

fn either(is_dark: bool, dark: u32, light: u32) -> Hsla {
    rgb(if is_dark { dark } else { light }).into()
}

/// Of the line that has this place in the legend.
pub fn line(place: usize, is_dark: bool) -> Hsla {
    let place = place % DARK.len();
    either(is_dark, DARK[place], LIGHT[place])
}

/// Of what the lines are held against.
pub fn beside(role: Role, is_dark: bool) -> Hsla {
    match role {
        Role::Level(Level::Wanted) => either(is_dark, 0x4CC774, 0x1C7F3C),
        Role::Level(Level::Limit) => either(is_dark, 0xFF6B6B, 0xC62828),
        Role::Level(Level::Quota) => either(is_dark, 0xC08CFF, 0x7B3FC4),
        Role::Level(Level::Guide) => either(is_dark, 0xFFB347, 0xA35A00),
        Role::Projection => either(is_dark, 0x5AA3FF, 0x2167C9),
        _ => either(is_dark, 0x9AA0A6, 0x6B7075),
    }
}

pub fn marker(tone: Tone, is_dark: bool) -> Hsla {
    match tone {
        Tone::Change => either(is_dark, 0x5AA3FF, 0x2167C9),
        Tone::Quiet => either(is_dark, 0x9AA0A6, 0x6B7075),
        Tone::Warning => either(is_dark, 0xF2C94C, 0x9A7400),
        Tone::Trouble => either(is_dark, 0xFF9A4D, 0xC2570C),
        Tone::Failure => either(is_dark, 0xFF6B6B, 0xC62828),
    }
}

/// Of a cell in a row of them.
pub fn heat(heat: Heat, is_dark: bool) -> Hsla {
    match heat {
        Heat::Low => either(is_dark, 0x3DD6C3, 0x0E8A7E),
        Heat::Middle => either(is_dark, 0x5AA3FF, 0x2167C9),
        Heat::High => either(is_dark, 0xFF9A4D, 0xC2570C),
        Heat::Over => beside(Role::Level(Level::Limit), is_dark),
    }
}
