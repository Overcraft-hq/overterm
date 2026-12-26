//! How a pane looks and behaves: Overterm's own defaults, and over them what
//! the person's Ghostty configuration says.

use ghostty_config::{
    Adjustment, CellColor, ClipboardAccess, Config, CopyOnSelect, CursorStyle, Keybinds,
    ScrollMultiplier,
};
use ghostty_vt::{Colors, CursorShape, OptionAsAlt, Rgb};
use gpui::{Pixels, Point, point, px};

/// Room around the grid, in the pixels of the window.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Padding {
    pub left: f32,
    pub right: f32,
    pub top: f32,
    pub bottom: f32,
}

impl Padding {
    /// Where the grid of a pane begins, on a pixel of the screen.
    pub(crate) fn corner(&self, pane: Point<Pixels>, scale: f32) -> Point<Pixels> {
        let whole = |at: Pixels, room: f32| px(((f32::from(at) + room) * scale).round() / scale);
        point(whole(pane.x, self.left), whole(pane.y, self.top))
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TerminalSettings {
    /// The first of these that is installed.
    pub fonts: Vec<String>,
    /// For characters that one doesn't have, before the system's own choice.
    pub fallbacks: Vec<String>,
    /// Families of their own for these; the plain one where none is installed.
    pub bold: Vec<String>,
    pub italic: Vec<String>,
    pub bold_italic: Vec<String>,
    /// By their four letters; 0 turns one off.
    pub font_features: Vec<(String, u32)>,
    /// In the pixels of the window, as the system scales them.
    pub font_size: f32,
    /// Times the font's own line.
    pub line_height: f32,
    pub cell_height: Option<Adjustment>,
    pub padding: Padding,
    pub colors: Colors,
    pub selection: Rgb,
    /// None keeps the text's own colours.
    pub selection_text: Option<Rgb>,
    /// Where no program and not `colors` says it: the text's when none.
    pub cursor_color: Option<CellColor>,
    /// The background's when none.
    pub cursor_text: Option<CellColor>,
    pub cursor: CursorShape,
    pub cursor_blinks: bool,
    /// 1 changes nothing.
    pub minimum_contrast: f32,
    /// This and the next are for a terminal that is made after.
    pub scrollback_lines: usize,
    pub scrollback_bytes: usize,
    pub option_as_alt: OptionAsAlt,
    pub copy_on_select: CopyOnSelect,
    /// A program's reading of the clipboard, and its writing to it.
    pub clipboard_read: ClipboardAccess,
    pub clipboard_write: ClipboardAccess,
    /// Whether a paste that could run something is asked about.
    pub paste_protection: bool,
    /// Whether one is safe in a program that takes pastes whole.
    pub paste_bracketed_safe: bool,
    pub scroll: ScrollMultiplier,
    pub keybinds: Keybinds,
}

impl Default for TerminalSettings {
    fn default() -> Self {
        let fonts: &[&str] = if cfg!(target_os = "macos") {
            &["JetBrains Mono", "JetBrainsMono Nerd Font", "Menlo"]
        } else if cfg!(windows) {
            &["JetBrains Mono", "JetBrainsMono Nerd Font", "Cascadia Mono", "Consolas"]
        } else {
            &[
                "JetBrains Mono",
                "JetBrainsMono Nerd Font",
                "Adwaita Mono",
                "Ubuntu Mono",
                "DejaVu Sans Mono",
                "Noto Sans Mono",
                "Liberation Mono",
            ]
        };
        Self {
            fonts: fonts.iter().map(|&name| name.to_owned()).collect(),
            fallbacks: Vec::new(),
            bold: Vec::new(),
            italic: Vec::new(),
            bold_italic: Vec::new(),
            font_features: Vec::new(),
            font_size: 13.0,
            line_height: 1.0,
            cell_height: None,
            padding: Padding { left: 8.0, right: 8.0, top: 8.0, bottom: 8.0 },
            colors: Self::dark(),
            selection: Rgb::new(0x2f, 0x43, 0x66),
            selection_text: None,
            cursor_color: None,
            cursor_text: None,
            cursor: CursorShape::Block,
            cursor_blinks: true,
            minimum_contrast: 1.0,
            scrollback_lines: 10_000,
            scrollback_bytes: 50 << 20,
            option_as_alt: OptionAsAlt::None,
            copy_on_select: CopyOnSelect::Primary,
            clipboard_read: ClipboardAccess::Ask,
            clipboard_write: ClipboardAccess::Allow,
            paste_protection: true,
            paste_bracketed_safe: true,
            scroll: ScrollMultiplier { precision: 1.0, discrete: 3.0 },
            keybinds: Self::keys(),
        }
    }
}

impl TerminalSettings {
    /// The pane's own keys. On a Mac they are Command's; elsewhere Control
    /// alone is the program's, so they take Shift too.
    pub fn keys() -> Keybinds {
        Keybinds::of(if cfg!(target_os = "macos") {
            &["cmd+c=copy_to_clipboard", "cmd+v=paste_from_clipboard", "cmd+a=select_all"]
        } else {
            &[
                "ctrl+shift+c=copy_to_clipboard",
                "ctrl+shift+v=paste_from_clipboard",
                "ctrl+shift+a=select_all",
            ]
        })
    }

    /// Overterm's window colour behind light text.
    pub fn dark() -> Colors {
        Colors {
            foreground: Rgb::new(0xd8, 0xda, 0xe0),
            background: Rgb::new(0x0e, 0x0f, 0x12),
            ..Colors::default()
        }
    }

    pub fn light() -> Self {
        let mut colors = Colors {
            foreground: Rgb::new(0x24, 0x27, 0x2e),
            background: Rgb::new(0xfb, 0xfb, 0xfc),
            ..Colors::default()
        };
        // Readable on white, where a dark screen's are not.
        let named = [
            0x24272e, 0xb42318, 0x2f7d32, 0x8a6100, 0x1f5fbf, 0x8e3a9d, 0x0f7480, 0x8b909a, //
            0x5b606b, 0xd1372b, 0x3c943f, 0xa67500, 0x2f74dd, 0xa94bb9, 0x158a98, 0xb9bdc6,
        ];
        for (color, value) in colors.palette.iter_mut().zip(named) {
            let [_, r, g, b] = u32::to_be_bytes(value);
            *color = Rgb::new(r, g, b);
        }
        Self { colors, selection: Rgb::new(0xc4, 0xd9, 0xf8), ..Self::default() }
    }

    /// What the configuration says, and our own where it says nothing: on a
    /// light background, those for a light one. `config.keybinds` are all the
    /// keys there are, ours having gone into it before the files.
    pub fn of(config: &Config) -> Self {
        // Black is the more readable on it.
        let light = config.background.is_some_and(|color| color.luminance() > 0.179);
        let mut settings = if light { Self::light() } else { Self::default() };
        let set = |place: &mut Rgb, color: Option<ghostty_config::Rgb>| {
            if let Some(color) = color {
                *place = rgb(color);
            }
        };
        set(&mut settings.colors.foreground, config.foreground);
        set(&mut settings.colors.background, config.background);
        for (at, color) in &config.palette {
            settings.colors.palette[usize::from(*at)] = rgb(*color);
        }
        set(&mut settings.selection, config.selection_background);
        settings.selection_text = config.selection_foreground.map(rgb);
        match config.cursor_color {
            // The terminal's to know: programs ask for it, and change it.
            Some(CellColor::Color(color)) => settings.colors.cursor = Some(rgb(color)),
            color => settings.cursor_color = color,
        }
        settings.cursor_text = config.cursor_text;

        if !config.font_family.is_empty() {
            settings.fallbacks.clone_from(&config.font_family);
            settings.fonts.splice(0..0, config.font_family.iter().cloned());
        }
        settings.bold.clone_from(&config.font_family_bold);
        settings.italic.clone_from(&config.font_family_italic);
        settings.bold_italic.clone_from(&config.font_family_bold_italic);
        for feature in &config.font_features {
            settings.font_features.retain(|(tag, _)| *tag != feature.tag);
            settings.font_features.push((feature.tag.clone(), feature.value));
        }
        set_to(&mut settings.font_size, config.font_size.map(|points| points * POINT));
        settings.cell_height = config.cell_height;
        if let Some((left, right)) = config.padding_x {
            settings.padding.left = left as f32 * POINT;
            settings.padding.right = right as f32 * POINT;
        }
        if let Some((top, bottom)) = config.padding_y {
            settings.padding.top = top as f32 * POINT;
            settings.padding.bottom = bottom as f32 * POINT;
        }

        let shape = config.cursor_style.map(|style| match style {
            CursorStyle::Block => CursorShape::Block,
            CursorStyle::Bar => CursorShape::Bar,
            CursorStyle::Underline => CursorShape::Underline,
            CursorStyle::HollowBlock => CursorShape::Hollow,
        });
        set_to(&mut settings.cursor, shape);
        set_to(&mut settings.cursor_blinks, config.cursor_blinks);
        set_to(&mut settings.minimum_contrast, config.minimum_contrast);

        // Of the two limits Ghostty has, the one that is set is the only one.
        let most = |limit: u64| usize::try_from(limit).unwrap_or(usize::MAX);
        match (config.scrollback_bytes, config.scrollback_lines) {
            (None, None) => {}
            (bytes, lines) => {
                settings.scrollback_bytes = most(bytes.unwrap_or(50_000_000));
                settings.scrollback_lines = most(lines.unwrap_or(u64::MAX));
            }
        }
        let alt = config.option_as_alt.map(|option| match option {
            ghostty_config::OptionAsAlt::None => OptionAsAlt::None,
            ghostty_config::OptionAsAlt::Both => OptionAsAlt::Both,
            ghostty_config::OptionAsAlt::Left => OptionAsAlt::Left,
            ghostty_config::OptionAsAlt::Right => OptionAsAlt::Right,
        });
        set_to(&mut settings.option_as_alt, alt);
        set_to(&mut settings.copy_on_select, config.copy_on_select);
        set_to(&mut settings.clipboard_read, config.clipboard_read);
        set_to(&mut settings.clipboard_write, config.clipboard_write);
        set_to(&mut settings.paste_protection, config.paste_protection);
        set_to(&mut settings.paste_bracketed_safe, config.paste_bracketed_safe);
        set_to(&mut settings.scroll, config.scroll_multiplier);
        settings.keybinds.clone_from(&config.keybinds);
        settings
    }
}

/// A point, in the pixels of a window: they are one on a Mac, and 96 to the
/// inch elsewhere.
pub(crate) const POINT: f32 = if cfg!(target_os = "macos") { 1.0 } else { 96.0 / 72.0 };

fn set_to<T>(place: &mut T, value: Option<T>) {
    if let Some(value) = value {
        *place = value;
    }
}

pub(crate) fn rgb(color: ghostty_config::Rgb) -> Rgb {
    Rgb::new(color.r, color.g, color.b)
}

pub(crate) fn config_color(color: Rgb) -> ghostty_config::Rgb {
    ghostty_config::Rgb::new(color.r, color.g, color.b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_configuration_that_says_nothing_changes_nothing() {
        let config = Config { keybinds: TerminalSettings::keys(), ..Config::default() };
        assert_eq!(TerminalSettings::of(&config), TerminalSettings::default());
    }

    #[test]
    fn what_is_said_goes_over_our_own() {
        let config = Config {
            background: Some(ghostty_config::Rgb::new(255, 255, 255)),
            cursor_color: Some(CellColor::Color(ghostty_config::Rgb::new(1, 2, 3))),
            font_family: vec!["Own".into(), "Second".into()],
            font_size: Some(12.0),
            padding_x: Some((1, 3)),
            scrollback_bytes: Some(1000),
            ..Config::default()
        };
        let settings = TerminalSettings::of(&config);
        let light = TerminalSettings::light();
        // Text that was for a dark one would not be seen.
        assert_eq!(settings.colors.foreground, light.colors.foreground);
        assert_eq!(settings.selection, light.selection);
        assert_eq!(settings.colors.background, Rgb::new(255, 255, 255));
        assert_eq!(settings.colors.cursor, Some(Rgb::new(1, 2, 3)));
        assert_eq!(settings.fonts[..2], ["Own", "Second"]);
        assert!(settings.fonts.len() > 2, "ours, if neither is installed");
        assert_eq!(settings.font_size, 12.0 * POINT);
        let Padding { left, right, top, .. } = settings.padding;
        assert_eq!((left, right, top), (POINT, 3.0 * POINT, 8.0));
        assert_eq!((settings.scrollback_bytes, settings.scrollback_lines), (1000, usize::MAX));
        assert_eq!(settings.keybinds, Keybinds::new());
    }
}
