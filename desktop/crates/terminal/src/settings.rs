//! How a pane looks and behaves. Defaults for now: reading the person's
//! settings, and Ghostty's own file, is a later part.

use ghostty_vt::{Colors, CursorShape, OptionAsAlt, Rgb};

#[derive(Clone, Debug, PartialEq)]
pub struct TerminalSettings {
    /// The first of these that is installed.
    pub fonts: Vec<String>,
    /// In points, as the system scales them.
    pub font_size: f32,
    /// Times the font's own line.
    pub line_height: f32,
    /// Room around the grid.
    pub padding: f32,
    pub colors: Colors,
    pub selection: Rgb,
    pub cursor: CursorShape,
    pub cursor_blinks: bool,
    pub scrollback_lines: usize,
    pub option_as_alt: OptionAsAlt,
    /// What is selected goes to the primary clipboard at once.
    pub copy_on_select: bool,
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
            font_size: 13.0,
            line_height: 1.0,
            padding: 8.0,
            colors: Self::dark(),
            selection: Rgb::new(0x2f, 0x43, 0x66),
            cursor: CursorShape::Block,
            cursor_blinks: true,
            scrollback_lines: 10_000,
            option_as_alt: OptionAsAlt::None,
            copy_on_select: true,
        }
    }
}

impl TerminalSettings {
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
}
