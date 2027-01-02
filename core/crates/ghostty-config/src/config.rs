//! What the files say, typed. Each key is its default until a line sets it,
//! and the default is left to whoever uses it: `None` here.

use crate::color::{CellColor, Rgb};
use crate::keybind::{Binding, Keybinds, Line};
use crate::known;
use crate::theme::Theme;
use crate::value::{Reason, boolean, integer, number, trim, unquoted};
use std::collections::BTreeMap;
use std::path::PathBuf;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorStyle {
    Block,
    Bar,
    Underline,
    HollowBlock,
}

/// Which of a Mac's Option keys are Alt.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptionAsAlt {
    None,
    Both,
    Left,
    Right,
}

impl OptionAsAlt {
    /// Where nobody says: on an American keyboard Option types little that
    /// anyone wants, on the others letters and signs people need. `layout` is
    /// Apple's name of it, and other systems have no Option.
    pub fn of_layout(layout: &str) -> Self {
        match layout {
            "com.apple.keylayout.US" | "com.apple.keylayout.USInternational" => Self::Both,
            _ => Self::None,
        }
    }
}

/// Where what is selected goes at once. The primary clipboard is Linux's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CopyOnSelect {
    None,
    Primary,
    Clipboard,
    Both,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ClipboardAccess {
    Ask,
    Allow,
    Deny,
}

/// How a picture lies in a place of another shape, in its middle.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum PictureFit {
    /// All of it is seen.
    #[default]
    Contain,
    /// All of the place is covered.
    Cover,
    Stretch,
    /// A pixel of it is one of the screen's.
    None,
}

/// More, or less when negative.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Adjustment {
    /// Pixels of the screen.
    Pixels(i32),
    /// 0.1 is a tenth more.
    Part(f32),
}

impl Adjustment {
    pub fn apply(self, value: f32) -> f32 {
        match self {
            Self::Pixels(pixels) => value + pixels as f32,
            Self::Part(part) => (value * (1.0 + part)).round(),
        }
    }
}

/// `liga` off is `("liga", 0)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FontFeature {
    pub tag: String,
    pub value: u32,
}

/// What a terminal starts.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Command {
    /// As it would be typed into a shell. Whether it takes one is for whoever
    /// starts it to see.
    Line(String),
    /// `shell:`, by a shell in any case.
    Shell(String),
    /// `direct:`, a program and its arguments, never by a shell. Spaces part
    /// them, and nothing joins them again.
    Direct(Vec<String>),
}

impl Command {
    fn asked(text: &str) -> Result<Self, Reason> {
        let (kind, rest) = text.split_once(':').unwrap_or_default();
        let named = |text: &str| match trim(text) {
            "" => Err(Reason::bad("it names no program")),
            text => Ok(text.to_owned()),
        };
        match kind {
            "direct" => {
                let words = named(rest)?;
                let words = words.split(' ').filter(|word| !word.is_empty());
                Ok(Self::Direct(words.map(str::to_owned).collect()))
            }
            "shell" => named(rest).map(Self::Shell),
            _ => named(text).map(Self::Line),
        }
    }
}

/// Which shells are told to mark their prompts and commands.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ShellIntegration {
    None,
    /// By the shell's name.
    #[default]
    Detect,
    Bash,
    Fish,
    Zsh,
}

/// What a shell so told does besides marking.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ShellFeatures {
    /// The cursor is a bar at the prompt.
    pub cursor: bool,
    /// The title is the folder, and the command while one runs.
    pub title: bool,
}

impl Default for ShellFeatures {
    fn default() -> Self {
        Self { cursor: true, title: true }
    }
}

/// How many times faster than the device says.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScrollMultiplier {
    /// A trackpad.
    pub precision: f32,
    /// A wheel, each notch of which is a line.
    pub discrete: f32,
}

macro_rules! config {
    ($($(#[$doc:meta])* $field:ident : $kind:ty = $key:literal,)*) => {
        #[derive(Clone, Debug, Default, PartialEq)]
        pub struct Config {
            $($(#[$doc])* pub $field: $kind,)*
        }

        impl Config {
            /// The keys whose values differ, by Ghostty's names.
            pub fn differences(&self, other: &Self) -> Vec<&'static str> {
                let mut keys = Vec::new();
                $(if self.$field != other.$field { keys.push($key); })*
                keys
            }
        }
    };
}

config! {
    font_family: Vec<String> = "font-family",
    font_family_bold: Vec<String> = "font-family-bold",
    font_family_italic: Vec<String> = "font-family-italic",
    font_family_bold_italic: Vec<String> = "font-family-bold-italic",
    font_features: Vec<FontFeature> = "font-feature",
    /// In points: 72 to the inch.
    font_size: Option<f32> = "font-size",
    /// Whether letters are drawn a little bolder, where the system can.
    font_thicken: Option<bool> = "font-thicken",
    cell_height: Option<Adjustment> = "adjust-cell-height",
    cursor_thickness: Option<Adjustment> = "adjust-cursor-thickness",
    theme: Option<Theme> = "theme",
    foreground: Option<Rgb> = "foreground",
    background: Option<Rgb> = "background",
    /// The picture behind the text: a full path, and none for an empty one.
    background_image: Option<PathBuf> = "background-image",
    /// 0 for nothing of it, 1 for all.
    background_image_opacity: Option<f32> = "background-image-opacity",
    background_image_fit: Option<PictureFit> = "background-image-fit",
    /// Only the colours that were set.
    palette: BTreeMap<u8, Rgb> = "palette",
    selection_foreground: Option<Rgb> = "selection-foreground",
    selection_background: Option<Rgb> = "selection-background",
    /// What a search found, and the one of it that is chosen.
    search_foreground: Option<CellColor> = "search-foreground",
    search_background: Option<CellColor> = "search-background",
    search_selected_foreground: Option<CellColor> = "search-selected-foreground",
    search_selected_background: Option<CellColor> = "search-selected-background",
    cursor_color: Option<CellColor> = "cursor-color",
    cursor_text: Option<CellColor> = "cursor-text",
    cursor_style: Option<CursorStyle> = "cursor-style",
    cursor_blinks: Option<bool> = "cursor-style-blink",
    /// From 1, for none, to 21.
    minimum_contrast: Option<f32> = "minimum-contrast",
    /// Left and right, in points.
    padding_x: Option<(u32, u32)> = "window-padding-x",
    /// Top and bottom.
    padding_y: Option<(u32, u32)> = "window-padding-y",
    /// `u64::MAX` for no limit.
    scrollback_bytes: Option<u64> = "scrollback-limit-bytes",
    scrollback_lines: Option<u64> = "scrollback-limit-lines",
    /// For the images of each of the two screens; 0 for none.
    image_bytes: Option<u32> = "image-storage-limit",
    option_as_alt: Option<OptionAsAlt> = "macos-option-as-alt",
    copy_on_select: Option<CopyOnSelect> = "copy-on-select",
    clipboard_read: Option<ClipboardAccess> = "clipboard-read",
    clipboard_write: Option<ClipboardAccess> = "clipboard-write",
    paste_protection: Option<bool> = "clipboard-paste-protection",
    paste_bracketed_safe: Option<bool> = "clipboard-paste-bracketed-safe",
    hide_mouse_while_typing: Option<bool> = "mouse-hide-while-typing",
    scroll_multiplier: Option<ScrollMultiplier> = "mouse-scroll-multiplier",
    /// Whether a click at the prompt moves the cursor there.
    click_to_move: Option<bool> = "cursor-click-to-move",
    /// Whether an address written as plain text is a link.
    link_url: Option<bool> = "link-url",
    /// Whether the keyboard is kept from other programs at a password.
    auto_secure_input: Option<bool> = "macos-auto-secure-input",
    /// In place of the person's shell.
    command: Option<Command> = "command",
    /// The same, for the first terminal of an app that was started.
    initial_command: Option<Command> = "initial-command",
    shell_integration: Option<ShellIntegration> = "shell-integration",
    shell_features: Option<ShellFeatures> = "shell-integration-features",
    /// The app's own, as the files changed them.
    keybinds: Keybinds = "keybind",
}

/// What setting keys needs besides the configuration.
pub(crate) struct Setting<'a> {
    pub config: Config,
    /// What `keybind =` goes back to.
    pub keybinds: &'a Keybinds,
    /// Whether the app does all of a binding.
    pub performs: &'a dyn Fn(&Binding) -> bool,
    /// Whether `chain` has a binding to go on from: `None` before the first,
    /// false after one that was not applied.
    pub chains: Option<bool>,
}

impl Setting<'_> {
    /// One line. `None` is a key with no `=`; an empty value, a reset.
    pub fn set(&mut self, key: &str, value: Option<&str>) -> Result<(), Reason> {
        // What there is to take back has never been applied.
        let reset = value == Some("");
        let config = &mut self.config;
        match key {
            "font-family" => families(&mut config.font_family, value),
            "font-family-bold" => families(&mut config.font_family_bold, value),
            "font-family-italic" => families(&mut config.font_family_italic, value),
            "font-family-bold-italic" => families(&mut config.font_family_bold_italic, value),
            "font-feature" => features(&mut config.font_features, value),
            "font-size" => one(&mut config.font_size, value, |text| {
                let size = number(text).ok_or_else(|| Reason::bad("not a number"))? as f32;
                Ok(size.clamp(1.0, 255.0))
            }),
            "font-thicken" => switch(&mut config.font_thicken, value),
            "adjust-cell-height" => one(&mut config.cell_height, value, adjustment),
            "adjust-cursor-thickness" => one(&mut config.cursor_thickness, value, adjustment),
            // Read before all others, since it goes under them.
            "theme" | "config-file" => Ok(()),
            "foreground" => one(&mut config.foreground, value, Rgb::asked),
            "background" => one(&mut config.background, value, Rgb::asked),
            "background-image" => one(&mut config.background_image, value, |path| {
                let path = PathBuf::from(path);
                // What is beside a file was found by whoever read the file.
                if path.is_absolute() { Ok(path) } else { Err(Reason::bad("not a full path")) }
            }),
            "background-image-opacity" => {
                one(&mut config.background_image_opacity, value, |text| {
                    let part = number(text).ok_or_else(|| Reason::bad("not a number"))?;
                    Ok(part.clamp(0.0, 1.0) as f32)
                })
            }
            "background-image-fit" => one(&mut config.background_image_fit, value, |text| {
                word(
                    text,
                    &[
                        ("contain", PictureFit::Contain),
                        ("cover", PictureFit::Cover),
                        ("stretch", PictureFit::Stretch),
                        ("none", PictureFit::None),
                    ],
                )
            }),
            "palette" => palette(&mut config.palette, value),
            "selection-foreground" => one(&mut config.selection_foreground, value, selection),
            "selection-background" => one(&mut config.selection_background, value, selection),
            "search-foreground" => one(&mut config.search_foreground, value, CellColor::asked),
            "search-background" => one(&mut config.search_background, value, CellColor::asked),
            "search-selected-foreground" => {
                one(&mut config.search_selected_foreground, value, CellColor::asked)
            }
            "search-selected-background" => {
                one(&mut config.search_selected_background, value, CellColor::asked)
            }
            "cursor-color" => one(&mut config.cursor_color, value, CellColor::asked),
            "cursor-text" => one(&mut config.cursor_text, value, CellColor::asked),
            "cursor-invert-fg-bg" => {
                if flag(value.filter(|text| !text.is_empty()))? {
                    config.cursor_color = Some(CellColor::Foreground);
                    config.cursor_text = Some(CellColor::Background);
                }
                Ok(())
            }
            "cursor-style" => one(&mut config.cursor_style, value, |text| {
                word(
                    text,
                    &[
                        ("block", CursorStyle::Block),
                        ("bar", CursorStyle::Bar),
                        ("underline", CursorStyle::Underline),
                        ("block_hollow", CursorStyle::HollowBlock),
                    ],
                )
            }),
            "cursor-style-blink" => switch(&mut config.cursor_blinks, value),
            "minimum-contrast" => one(&mut config.minimum_contrast, value, |text| {
                let ratio = number(text).ok_or_else(|| Reason::bad("not a number"))?;
                Ok(ratio.clamp(1.0, 21.0) as f32)
            }),
            "window-padding-x" => one(&mut config.padding_x, value, sides),
            "window-padding-y" => one(&mut config.padding_y, value, sides),
            "scrollback-limit" | "scrollback-limit-bytes" => {
                one(&mut config.scrollback_bytes, value, limit)
            }
            "scrollback-limit-lines" => one(&mut config.scrollback_lines, value, limit),
            "image-storage-limit" => one(&mut config.image_bytes, value, |text| {
                let bytes = integer(text, true).and_then(|bytes| u32::try_from(bytes).ok());
                bytes.ok_or_else(|| Reason::bad("not a number of bytes, 4294967295 at most"))
            }),
            "macos-option-as-alt" => one(&mut config.option_as_alt, value, |text| {
                word(
                    text,
                    &[
                        ("false", OptionAsAlt::None),
                        ("true", OptionAsAlt::Both),
                        ("left", OptionAsAlt::Left),
                        ("right", OptionAsAlt::Right),
                    ],
                )
            }),
            "copy-on-select" => one(&mut config.copy_on_select, value.or(Some("true")), |text| {
                let primary = cfg!(any(target_os = "linux", target_os = "freebsd"));
                match boolean(text) {
                    Some(false) => Ok(CopyOnSelect::None),
                    Some(true) if primary => Ok(CopyOnSelect::Primary),
                    Some(true) => Ok(CopyOnSelect::Clipboard),
                    None => word(
                        text,
                        &[
                            ("none", CopyOnSelect::None),
                            ("primary", CopyOnSelect::Primary),
                            ("clipboard", CopyOnSelect::Clipboard),
                            ("both", CopyOnSelect::Both),
                        ],
                    ),
                }
            }),
            "clipboard-read" => one(&mut config.clipboard_read, value, access),
            "clipboard-write" => one(&mut config.clipboard_write, value, access),
            "clipboard-paste-protection" => switch(&mut config.paste_protection, value),
            "clipboard-paste-bracketed-safe" => switch(&mut config.paste_bracketed_safe, value),
            "mouse-hide-while-typing" => switch(&mut config.hide_mouse_while_typing, value),
            "cursor-click-to-move" => switch(&mut config.click_to_move, value),
            "link-url" => switch(&mut config.link_url, value),
            "macos-auto-secure-input" => switch(&mut config.auto_secure_input, value),
            "mouse-scroll-multiplier" => {
                let now = config
                    .scroll_multiplier
                    .unwrap_or(ScrollMultiplier { precision: 1.0, discrete: 3.0 });
                one(&mut config.scroll_multiplier, value, |text| multiplier(now, text))
            }
            "command" => one(&mut config.command, value, Command::asked),
            "initial-command" => one(&mut config.initial_command, value, Command::asked),
            "shell-integration" => one(&mut config.shell_integration, value, |text| match text {
                "elvish" | "nushell" => {
                    Err(Reason::unsupported(format!("Overterm has none for {text} yet")))
                }
                text => word(
                    text,
                    &[
                        ("none", ShellIntegration::None),
                        ("detect", ShellIntegration::Detect),
                        ("bash", ShellIntegration::Bash),
                        ("fish", ShellIntegration::Fish),
                        ("zsh", ShellIntegration::Zsh),
                    ],
                ),
            }),
            "shell-integration-features" => shell_features(&mut config.shell_features, value),
            "keybind" => self.keybind(value),
            _ if !known::is_known(key) => Err(Reason::UnknownKey),
            _ if reset => Ok(()),
            _ => Err(Reason::unsupported("Overterm doesn't have this setting")),
        }
    }

    fn keybind(&mut self, value: Option<&str>) -> Result<(), Reason> {
        let line = needed(value)?;
        if line.is_empty() {
            self.config.keybinds = self.keybinds.clone();
            self.chains = None;
            return Ok(());
        }
        let line = Line::parse(line);
        if !matches!(line, Ok(Line::Chain(_))) {
            // Until it is applied.
            self.chains = Some(false);
        }
        match line? {
            Line::Clear => {
                self.config.keybinds = Keybinds::new();
                self.chains = None;
            }
            Line::Unbind(trigger) => {
                self.config.keybinds.unbind(&trigger);
                self.chains = None;
            }
            Line::Bind(binding) => {
                self.performed(&binding)?;
                self.config.keybinds.bind(binding);
                self.chains = Some(true);
            }
            Line::Chain(action) => match self.chains {
                None => return Err(Reason::bad("no keybind before it to go on from")),
                Some(false) => {
                    return Err(Reason::unsupported("the keybind it goes on from has no effect"));
                }
                Some(true) => {
                    let Some(last) = self.config.keybinds.iter().last() else { return Ok(()) };
                    self.performed(&Binding { actions: vec![action.clone()], ..last.clone() })?;
                    self.config.keybinds.chain(action);
                }
            },
        }
        Ok(())
    }

    fn performed(&self, binding: &Binding) -> Result<(), Reason> {
        if (self.performs)(binding) {
            return Ok(());
        }
        let name = binding.actions.first().map_or("", |action| action.name());
        Err(Reason::unsupported(format!("Overterm can't do {name} yet")))
    }
}

fn needed(value: Option<&str>) -> Result<&str, Reason> {
    value.ok_or_else(|| Reason::bad("it needs a value"))
}

fn one<T>(
    place: &mut Option<T>,
    value: Option<&str>,
    read: impl FnOnce(&str) -> Result<T, Reason>,
) -> Result<(), Reason> {
    let value = needed(value)?;
    *place = if value.is_empty() { None } else { Some(read(value)?) };
    Ok(())
}

/// With no `=` it is true.
fn flag(value: Option<&str>) -> Result<bool, Reason> {
    boolean(value.unwrap_or("true")).ok_or_else(|| Reason::bad("neither true nor false"))
}

fn switch(place: &mut Option<bool>, value: Option<&str>) -> Result<(), Reason> {
    one(place, value.or(Some("true")), |text| flag(Some(text)))
}

fn word<T: Copy>(text: &str, words: &[(&str, T)]) -> Result<T, Reason> {
    words.iter().find(|(word, _)| *word == text).map(|(_, value)| *value).ok_or_else(|| {
        let all: Vec<&str> = words.iter().map(|(word, _)| *word).collect();
        Reason::bad(format!("not one of {}", all.join(", ")))
    })
}

fn access(text: &str) -> Result<ClipboardAccess, Reason> {
    word(
        text,
        &[
            ("ask", ClipboardAccess::Ask),
            ("allow", ClipboardAccess::Allow),
            ("deny", ClipboardAccess::Deny),
        ],
    )
}

fn families(list: &mut Vec<String>, value: Option<&str>) -> Result<(), Reason> {
    match needed(value)? {
        "" => list.clear(),
        name => list.push(name.to_owned()),
    }
    Ok(())
}

/// Each line begins from the defaults again. A wrong word undoes the line, as
/// in Ghostty; one Overterm doesn't have leaves the others.
fn shell_features(place: &mut Option<ShellFeatures>, value: Option<&str>) -> Result<(), Reason> {
    let value = needed(value)?;
    if value.is_empty() {
        *place = None;
        return Ok(());
    }
    if let Some(all) = boolean(value) {
        *place = Some(ShellFeatures { cursor: all, title: all });
        return if all { Err(lacks("sudo, ssh-env, ssh-terminfo")) } else { Ok(()) };
    }
    let mut features = ShellFeatures::default();
    let mut lacking = Vec::new();
    for word in value.split(',').map(trim) {
        let (name, on) = word.strip_prefix("no-").map_or((word, true), |name| (name, false));
        match name {
            "cursor" => features.cursor = on,
            "title" => features.title = on,
            // There is no program of ours to find.
            "path" => {}
            "sudo" | "ssh-env" | "ssh-terminfo" => {
                if on {
                    lacking.push(name);
                }
            }
            _ => return Err(Reason::bad(format!("{word} is no feature of it"))),
        }
    }
    *place = Some(features);
    if lacking.is_empty() { Ok(()) } else { Err(lacks(&lacking.join(", "))) }
}

fn lacks(features: &str) -> Reason {
    Reason::unsupported(format!("Overterm doesn't have {features} yet"))
}

/// One or more, parted by commas. Those that are right are kept.
fn features(list: &mut Vec<FontFeature>, value: Option<&str>) -> Result<(), Reason> {
    let value = needed(value)?;
    if value.is_empty() {
        list.clear();
        return Ok(());
    }
    let mut wrong = None;
    for text in value.split(',').filter(|text| !trim(text).is_empty()) {
        match feature(text) {
            Some(feature) => list.push(feature),
            None => {
                wrong.get_or_insert_with(|| {
                    Reason::bad(format!("{} is no font feature", trim(text)))
                });
            }
        }
    }
    wrong.map_or(Ok(()), Err)
}

/// `liga`, `+liga`, `-liga`, `liga on`, `liga=0`, `"liga" 2`.
fn feature(text: &str) -> Option<FontFeature> {
    let text = trim(text);
    let (sign, text) = match text.as_bytes().first()? {
        b'+' => (Some(1), &text[1..]),
        b'-' => (Some(0), &text[1..]),
        _ => (None, text),
    };
    let text: String = text.chars().filter(|char| !matches!(char, '"' | '\'')).collect();
    let tag = text.get(..4).filter(|tag| tag.bytes().all(|byte| (b' '..=b'~').contains(&byte)))?;
    let rest = trim(&text[4..]);
    let value = match (sign, rest) {
        (Some(value), "") => value,
        (Some(_), _) => return None,
        (None, "") => 1,
        (None, rest) => {
            let rest = rest.strip_prefix('=').map_or(rest, trim);
            match rest.to_ascii_lowercase().as_str() {
                "on" => 1,
                "off" => 0,
                digits if digits.bytes().all(|byte| byte.is_ascii_digit()) => {
                    digits.parse().ok()?
                }
                _ => return None,
            }
        }
    };
    Some(FontFeature { tag: tag.to_owned(), value })
}

fn adjustment(text: &str) -> Result<Adjustment, Reason> {
    let wrong = || Reason::bad("neither whole pixels nor a percentage");
    if let Some(percent) = text.strip_suffix('%') {
        let part = number(percent).ok_or_else(wrong)? / 100.0;
        return Ok(Adjustment::Part(part.max(-1.0) as f32));
    }
    let pixels = integer(text, false).and_then(|pixels| i32::try_from(pixels).ok());
    pixels.map(Adjustment::Pixels).ok_or_else(wrong)
}

fn palette(colors: &mut BTreeMap<u8, Rgb>, value: Option<&str>) -> Result<(), Reason> {
    let value = needed(value)?;
    if value.is_empty() {
        colors.clear();
        return Ok(());
    }
    let (at, color) = value.split_once('=').ok_or_else(|| Reason::bad("written N=colour"))?;
    let at = integer(trim(at), true).and_then(|at| u8::try_from(at).ok());
    let at = at.ok_or_else(|| Reason::bad("the palette's colours are 0 to 255"))?;
    colors.insert(at, Rgb::asked(color)?);
    Ok(())
}

fn selection(text: &str) -> Result<Rgb, Reason> {
    match CellColor::asked(text)? {
        CellColor::Color(color) => Ok(color),
        _ => Err(Reason::unsupported("a selection in the cells' own colours is not supported")),
    }
}

/// `N`, or two for the two sides.
fn sides(text: &str) -> Result<(u32, u32), Reason> {
    let side = |text| {
        let side = integer(trim(text), false).and_then(|side| u32::try_from(side).ok());
        side.ok_or_else(|| Reason::bad("neither a whole number nor two with a comma"))
    };
    match text.split_once(',') {
        Some((one, other)) => Ok((side(one)?, side(other)?)),
        None => side(text).map(|side| (side, side)),
    }
}

fn limit(text: &str) -> Result<u64, Reason> {
    if text == "unlimited" {
        return Ok(u64::MAX);
    }
    let limit = integer(text, true).and_then(|limit| u64::try_from(limit).ok());
    limit.ok_or_else(|| Reason::bad("neither a whole number nor unlimited"))
}

/// `N` for both, or `precision:N,discrete:N`, either of them.
fn multiplier(now: ScrollMultiplier, text: &str) -> Result<ScrollMultiplier, Reason> {
    let wrong = || Reason::bad("written N, or precision:N,discrete:N");
    let read = |text| -> Result<f32, Reason> {
        Ok(number(trim(text)).ok_or_else(wrong)?.clamp(0.01, 10_000.0) as f32)
    };
    if !text.contains(':') {
        let both = read(text)?;
        return Ok(ScrollMultiplier { precision: both, discrete: both });
    }
    let mut multiplier = now;
    for part in text.split(',') {
        let (device, value) = part.split_once(':').ok_or_else(wrong)?;
        let value = read(unquoted(trim(value)))?;
        match trim(device) {
            "precision" => multiplier.precision = value,
            "discrete" => multiplier.discrete = value,
            _ => return Err(wrong()),
        }
    }
    Ok(multiplier)
}
