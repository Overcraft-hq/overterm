//! How a pane looks and behaves: Ghostty's defaults, as in the app people have
//! now, and over them what the person's Ghostty configuration says.

use crate::behind::Behind;
use crate::pane::performs;
use ghostty_config::{
    Action, Adjustment, CellColor, ClipboardAccess, Command, Config, CopyOnSelect, CursorStyle,
    Keybinds, OptionAsAlt as Alt, ScrollMultiplier, ShellFeatures, ShellIntegration,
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
    /// The picture behind the text.
    pub behind: Option<Behind>,
    /// The text's colour when none, and the background's for the text in it.
    pub selection: Option<Rgb>,
    pub selection_text: Option<Rgb>,
    /// Behind what a search found, and of the text in it.
    pub found: (CellColor, CellColor),
    /// The same of the one that is chosen.
    pub chosen: (CellColor, CellColor),
    /// Where no program and not `colors` says it: the text's when none.
    pub cursor_color: Option<CellColor>,
    /// The background's when none.
    pub cursor_text: Option<CellColor>,
    pub cursor: CursorShape,
    pub cursor_blinks: bool,
    /// Of a cursor that isn't a block, from one pixel of the screen.
    pub cursor_thickness: Option<Adjustment>,
    /// 1 changes nothing.
    pub minimum_contrast: f32,
    /// This and the next are for a terminal that is made after.
    pub scrollback_lines: usize,
    pub scrollback_bytes: usize,
    /// For images, on each of the two screens; 0 for none.
    pub image_bytes: u32,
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
    /// Whether a click at the prompt moves the cursor there.
    pub click_to_move: bool,
    /// Whether an address written as plain text is opened. A program's own
    /// links are in any case.
    pub plain_links: bool,
    /// Whether what is typed at a password prompt is kept from other programs,
    /// where the system can.
    pub auto_secure_input: bool,
    /// Kept from other programs whatever runs, while the pane has the keyboard: the app's
    /// own setting, which Ghostty's files don't have.
    pub secure_input: bool,
    /// The chrome around the terminal drawn at high contrast, and its status dots with
    /// shapes: the app's accessibility settings, the system's answer folded in — never
    /// Ghostty's, whose files don't have them. The terminal's own text doesn't go by them.
    pub high_contrast: bool,
    pub status_shapes: bool,
    /// These four are for the next shell started.
    pub command: Option<Command>,
    /// The same for an app's first pane.
    pub initial_command: Option<Command>,
    pub shell_integration: ShellIntegration,
    pub shell_features: ShellFeatures,
    pub keybinds: Keybinds,
}

impl Default for TerminalSettings {
    fn default() -> Self {
        // The first is inside the app; the others are for a system that
        // refused it.
        let fonts: &[&str] = if cfg!(target_os = "macos") {
            &[overterm_fonts::TEXT, "Menlo"]
        } else if cfg!(windows) {
            &[overterm_fonts::TEXT, "Cascadia Mono", "Consolas"]
        } else {
            &[
                overterm_fonts::TEXT,
                "Adwaita Mono",
                "Ubuntu Mono",
                "DejaVu Sans Mono",
                "Noto Sans Mono",
                "Liberation Mono",
            ]
        };
        let hex = |r, g, b| CellColor::Color(ghostty_config::Rgb::new(r, g, b));
        let room = 2.0 * POINT;
        let mut keybinds = Self::keys();
        keybinds.retain(performs);
        Self {
            fonts: fonts.iter().map(|&name| name.to_owned()).collect(),
            fallbacks: vec![overterm_fonts::TEXT.to_owned()],
            bold: Vec::new(),
            italic: Vec::new(),
            bold_italic: Vec::new(),
            font_features: Vec::new(),
            font_size: if cfg!(target_os = "macos") { 13.0 } else { 12.0 } * POINT,
            line_height: 1.0,
            cell_height: None,
            padding: Padding { left: room, right: room, top: room, bottom: room },
            colors: Colors {
                foreground: Rgb::new(0xff, 0xff, 0xff),
                background: Rgb::new(0x28, 0x2c, 0x34),
                ..Colors::default()
            },
            behind: None,
            selection: None,
            selection_text: None,
            found: (hex(0xff, 0xe0, 0x82), hex(0, 0, 0)),
            chosen: (hex(0xf2, 0xa5, 0x7e), hex(0, 0, 0)),
            cursor_color: None,
            cursor_text: None,
            cursor: CursorShape::Block,
            cursor_blinks: true,
            cursor_thickness: None,
            minimum_contrast: 1.0,
            scrollback_lines: usize::MAX,
            scrollback_bytes: 50_000_000,
            image_bytes: 320_000_000,
            option_as_alt: OptionAsAlt::None,
            copy_on_select: if cfg!(target_os = "linux") {
                CopyOnSelect::Primary
            } else {
                CopyOnSelect::None
            },
            clipboard_read: ClipboardAccess::Ask,
            clipboard_write: ClipboardAccess::Allow,
            paste_protection: true,
            paste_bracketed_safe: true,
            scroll: ScrollMultiplier { precision: 1.0, discrete: 3.0 },
            click_to_move: true,
            plain_links: true,
            auto_secure_input: true,
            secure_input: false,
            high_contrast: false,
            status_shapes: false,
            command: None,
            initial_command: None,
            shell_integration: ShellIntegration::default(),
            shell_features: ShellFeatures::default(),
            keybinds,
        }
    }
}

impl TerminalSettings {
    /// Every key there is before the person's files change them: Ghostty's,
    /// and over them what Overterm has otherwise. Four of those keys are
    /// other things in Overterm's menus (the palette, a closed tab opened
    /// again, a group in focus, the tab that needs you), and what they did in
    /// the terminal goes.
    pub fn keys() -> Keybinds {
        let own: &[&str] = if cfg!(target_os = "macos") {
            &[
                "cmd+k=unbind",
                "cmd+shift+k=clear_screen",
                "cmd+shift+t=unbind",
                "ctrl+cmd+f=unbind",
                "alt+cmd+down=unbind",
            ]
        } else {
            &[]
        };
        Keybinds::ghostty().with(own)
    }

    /// What the configuration says, and Ghostty's defaults where it says
    /// nothing. `config.keybinds` are all the keys there are, [`Self::keys`]
    /// having gone into it before the files; of them the pane gets those for
    /// what `performs` says is done, and leaves the others to the program.
    /// `layout` is the keyboard's name, for whether Option is Alt.
    pub fn of(config: &Config, layout: &str, performs: impl Fn(&Action) -> bool) -> Self {
        let mut settings = Self::default();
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
        settings.behind = config.background_image.clone().map(|file| Behind {
            file,
            opacity: config.background_image_opacity.unwrap_or(1.0),
            fit: config.background_image_fit.unwrap_or_default(),
        });
        settings.selection = config.selection_background.map(rgb);
        settings.selection_text = config.selection_foreground.map(rgb);
        set_to(&mut settings.found.0, config.search_background);
        set_to(&mut settings.found.1, config.search_foreground);
        set_to(&mut settings.chosen.0, config.search_selected_background);
        set_to(&mut settings.chosen.1, config.search_selected_foreground);
        match config.cursor_color {
            // The terminal's to know: programs ask for it, and change it.
            Some(CellColor::Color(color)) => settings.colors.cursor = Some(rgb(color)),
            color => settings.cursor_color = color,
        }
        settings.cursor_text = config.cursor_text;

        if !config.font_family.is_empty() {
            settings.fallbacks.splice(0..0, config.font_family.iter().cloned());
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
        settings.cursor_thickness = config.cursor_thickness;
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

        let most = |limit: u64| usize::try_from(limit).unwrap_or(usize::MAX);
        set_to(&mut settings.scrollback_bytes, config.scrollback_bytes.map(most));
        set_to(&mut settings.scrollback_lines, config.scrollback_lines.map(most));
        set_to(&mut settings.image_bytes, config.image_bytes);
        let alt = config.option_as_alt.unwrap_or_else(|| Alt::of_layout(layout));
        settings.option_as_alt = match alt {
            Alt::None => OptionAsAlt::None,
            Alt::Both => OptionAsAlt::Both,
            Alt::Left => OptionAsAlt::Left,
            Alt::Right => OptionAsAlt::Right,
        };
        set_to(&mut settings.copy_on_select, config.copy_on_select);
        set_to(&mut settings.clipboard_read, config.clipboard_read);
        set_to(&mut settings.clipboard_write, config.clipboard_write);
        set_to(&mut settings.paste_protection, config.paste_protection);
        set_to(&mut settings.paste_bracketed_safe, config.paste_bracketed_safe);
        set_to(&mut settings.scroll, config.scroll_multiplier);
        set_to(&mut settings.click_to_move, config.click_to_move);
        set_to(&mut settings.plain_links, config.link_url);
        set_to(&mut settings.auto_secure_input, config.auto_secure_input);
        settings.command.clone_from(&config.command);
        settings.initial_command.clone_from(&config.initial_command);
        set_to(&mut settings.shell_integration, config.shell_integration);
        set_to(&mut settings.shell_features, config.shell_features);
        settings.keybinds.clone_from(&config.keybinds);
        settings.keybinds.retain(performs);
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

    fn of(config: &Config) -> TerminalSettings {
        TerminalSettings::of(config, "", performs)
    }

    #[test]
    fn a_configuration_that_says_nothing_leaves_ghosttys_defaults() {
        let config = Config { keybinds: TerminalSettings::keys(), ..Config::default() };
        let settings = of(&config);
        assert_eq!(settings, TerminalSettings::default());
        let mac = cfg!(target_os = "macos");
        assert_eq!(settings.font_size, if mac { 13.0 } else { 16.0 });
        assert_eq!(settings.padding.left, 2.0 * POINT);
        assert_eq!(settings.colors.background, Rgb::new(0x28, 0x2c, 0x34));
        assert_eq!(settings.colors.foreground, Rgb::new(255, 255, 255));
        assert_eq!(settings.colors.palette[1], Rgb::new(0xcc, 0x66, 0x66));
        assert_eq!((settings.selection, settings.selection_text), (None, None));
        assert_eq!(settings.cursor, CursorShape::Block);
        assert_eq!(
            (settings.scrollback_bytes, settings.scrollback_lines),
            (50_000_000, usize::MAX)
        );
        let selects =
            if cfg!(target_os = "linux") { CopyOnSelect::Primary } else { CopyOnSelect::None };
        assert_eq!(settings.copy_on_select, selects);
    }

    #[test]
    fn what_is_said_goes_over_the_defaults() {
        let config = Config {
            background: Some(ghostty_config::Rgb::new(255, 255, 255)),
            cursor_color: Some(CellColor::Color(ghostty_config::Rgb::new(1, 2, 3))),
            font_family: vec!["Own".into(), "Second".into()],
            font_size: Some(12.0),
            padding_x: Some((1, 3)),
            scrollback_bytes: Some(1000),
            search_background: Some(CellColor::Foreground),
            search_selected_foreground: Some(CellColor::Background),
            link_url: Some(false),
            click_to_move: Some(false),
            image_bytes: Some(0),
            auto_secure_input: Some(false),
            ..Config::default()
        };
        let settings = of(&config);
        assert_eq!(settings.colors.background, Rgb::new(255, 255, 255));
        assert_eq!(settings.colors.foreground, TerminalSettings::default().colors.foreground);
        assert_eq!(settings.colors.cursor, Some(Rgb::new(1, 2, 3)));
        assert_eq!(settings.fonts[..2], ["Own", "Second"]);
        assert!(settings.fonts.len() > 2, "the defaults, if neither is installed");
        assert_eq!(settings.font_size, 12.0 * POINT);
        let Padding { left, right, top, .. } = settings.padding;
        assert_eq!((left, right, top), (POINT, 3.0 * POINT, 2.0 * POINT));
        assert_eq!((settings.scrollback_bytes, settings.scrollback_lines), (1000, usize::MAX));
        assert_eq!(settings.keybinds, Keybinds::new());
        let default = TerminalSettings::default();
        assert_eq!(settings.found, (CellColor::Foreground, default.found.1));
        assert_eq!(settings.chosen, (default.chosen.0, CellColor::Background));
        assert!(default.plain_links && !settings.plain_links);
        assert!(default.click_to_move && !settings.click_to_move);
        assert_eq!((default.image_bytes, settings.image_bytes), (320_000_000, 0));
        assert!(default.auto_secure_input && !settings.auto_secure_input);
    }

    #[test]
    fn option_is_alt_by_the_keyboard_until_somebody_says() {
        let alt = |said, layout: &str| {
            let config = Config { option_as_alt: said, ..Config::default() };
            TerminalSettings::of(&config, layout, performs).option_as_alt
        };
        let (american, turkish) =
            ("com.apple.keylayout.US", "com.apple.keylayout.Turkish-QWERTY-PC");
        assert_eq!(alt(None, american), OptionAsAlt::Both);
        assert_eq!(alt(None, "com.apple.keylayout.USInternational"), OptionAsAlt::Both);
        assert_eq!(alt(None, turkish), OptionAsAlt::None);
        assert_eq!(alt(None, ""), OptionAsAlt::None);
        assert_eq!(alt(Some(Alt::None), american), OptionAsAlt::None);
        assert_eq!(alt(Some(Alt::Left), turkish), OptionAsAlt::Left);
    }

    /// Those stay in the configuration, for the day the app does them.
    #[test]
    fn a_default_nobody_does_is_not_the_panes() {
        let all = TerminalSettings::keys();
        let has = |keys: &Keybinds, name: &str| {
            keys.iter().any(|binding| binding.actions[0].name() == name)
        };
        assert!(has(&all, "new_split") && has(&all, "clear_screen") == cfg!(target_os = "macos"));
        let pane = TerminalSettings::default().keybinds;
        assert!(has(&pane, "select_all") && !has(&pane, "new_split") && !has(&pane, "quit"));
        let config = Config { keybinds: all, ..Config::default() };
        let quits = |action: &Action| matches!(action, Action::Quit);
        let app = TerminalSettings::of(&config, "", quits).keybinds;
        assert_eq!(app.iter().count(), 1);
    }
}
