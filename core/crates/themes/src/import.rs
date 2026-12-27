//! Another program's colours as a Ghostty theme file (Swift's `ThemeImport`):
//! what Import… and a drop on the gallery write into the person's folder. A
//! theme is a file, not code: an iTerm2 `.itermcolors` property list, or a
//! VS Code colour theme.

use std::collections::BTreeMap;

use serde_json::Value;

use crate::color::ThemeColor;

/// Why a file gave no theme.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// It isn't what it should be; the words say how.
    Unreadable(&'static str),
    /// Neither a background nor a foreground: nothing to draw.
    NoColours,
}

impl Failure {
    /// As the Swift app writes it in its answers.
    pub fn swift(&self) -> String {
        match self {
            Failure::Unreadable(why) => format!("unreadable({why:?})"),
            Failure::NoColours => "noColours".to_owned(),
        }
    }
}

/// A theme's colours, by Ghostty's names.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Colours {
    pub background: Option<ThemeColor>,
    pub foreground: Option<ThemeColor>,
    pub cursor: Option<ThemeColor>,
    pub cursor_text: Option<ThemeColor>,
    pub selection_background: Option<ThemeColor>,
    pub selection_foreground: Option<ThemeColor>,
    pub palette: BTreeMap<usize, ThemeColor>,
}

impl Colours {
    /// The theme file: Ghostty's keys, the sixteen as `palette = N=#…`.
    pub fn file(&self, source: &str) -> Result<String, Failure> {
        let (Some(background), Some(foreground)) = (self.background, self.foreground) else {
            return Err(Failure::NoColours);
        };
        let mut lines = vec![format!("# Imported by Overterm from {source}")];
        for (index, colour) in &self.palette {
            lines.push(format!("palette = {index}={}", colour.hex()));
        }
        lines.push(format!("background = {}", background.hex()));
        lines.push(format!("foreground = {}", foreground.hex()));
        let rest = [
            ("cursor-color", self.cursor),
            ("cursor-text", self.cursor_text),
            ("selection-background", self.selection_background),
            ("selection-foreground", self.selection_foreground),
        ];
        for (key, colour) in rest {
            if let Some(colour) = colour {
                lines.push(format!("{key} = {}", colour.hex()));
            }
        }
        Ok(lines.join("\n") + "\n")
    }
}

/// iTerm2's `.itermcolors`: a property list (XML, binary or OpenStep's text)
/// of colour dictionaries, each in its own colour space — sRGB, Display P3,
/// or the "calibrated" generic RGB of older files — converted to sRGB.
pub fn iterm(data: &[u8]) -> Result<Colours, Failure> {
    let not_one = Failure::Unreadable("not an .itermcolors property list");
    let plist =
        plist::Value::from_reader(std::io::Cursor::new(data)).map_err(|_| not_one.clone())?;
    let plist::Value::Dictionary(plist) = plist else { return Err(not_one) };
    let colour = |key: &str| {
        let entry = plist.get(key)?.as_dictionary()?;
        let component = |name: &str| number(entry.get(&format!("{name} Component"))?);
        let source = [component("Red")?, component("Green")?, component("Blue")?];
        let space = entry.get("Color Space").and_then(plist::Value::as_string);
        let [red, green, blue] = to_srgb(source, &space.unwrap_or("calibrated").to_lowercase());
        Some(ThemeColor::new(red, green, blue))
    };
    let mut colours = Colours {
        background: colour("Background Color"),
        foreground: colour("Foreground Color"),
        cursor: colour("Cursor Color"),
        cursor_text: colour("Cursor Text Color"),
        selection_background: colour("Selection Color"),
        selection_foreground: colour("Selected Text Color"),
        palette: BTreeMap::new(),
    };
    for index in 0..16 {
        if let Some(found) = colour(&format!("Ansi {index} Color")) {
            colours.palette.insert(index, found);
        }
    }
    if colours.background.is_none() && colours.foreground.is_none() {
        return Err(Failure::NoColours);
    }
    Ok(colours)
}

/// A property list's number as `NSNumber.doubleValue` reads it: a real, an
/// integer, or a boolean as 1 or 0. A string of digits is no number.
fn number(value: &plist::Value) -> Option<f64> {
    match value {
        plist::Value::Real(real) => Some(*real),
        plist::Value::Integer(integer) => integer
            .as_signed()
            .map(|it| it as f64)
            .or_else(|| integer.as_unsigned().map(|it| it as f64)),
        plist::Value::Boolean(flag) => Some(if *flag { 1.0 } else { 0.0 }),
        _ => None,
    }
}

/// One RGB's linear light in another's, row by row.
type Matrix = [[f64; 3]; 3];

/// Display P3's linear light in sRGB's: both D65, by their primaries.
const P3_TO_SRGB: Matrix = [
    [1.224_940_176_280_559_6, -0.224_940_176_280_559_8, 0.0],
    [-0.042_056_954_709_688_07, 1.042_056_954_709_687_8, 0.0],
    [-0.019_637_554_590_334_44, -0.078_636_045_550_631_79, 1.098_273_600_140_966_3],
];

/// macOS's Generic RGB (`NSColor(calibratedRed:…)`) in sRGB's linear light:
/// the two system profiles' colorants, `Generic RGB Profile.icc` and
/// `sRGB Profile.icc`, through their D50 connection space.
const GENERIC_TO_SRGB: Matrix = [
    [1.025_252_119_206_547_8, -0.026_561_770_636_452_986, 0.001_300_628_813_780_402_3],
    [0.019_407_870_427_636_306, 0.948_042_884_640_737_6, 0.032_593_300_513_153_11],
    [-0.001_762_918_104_596_122_2, -0.001_436_451_575_117_57, 1.003_214_924_435_504],
];

/// A colour's components in `space` (lowercased) as sRGB's, each clamped to
/// 0…1 — what `NSColor.usingColorSpace(.sRGB)` answers, but in doubles
/// where ColorSync works in floats: a part that lands within a hair of a
/// byte's half may round the other way (`iterm-colour.differs.jsonl`).
fn to_srgb(source: [f64; 3], space: &str) -> [f64; 3] {
    let (matrix, decode): (&Matrix, fn(f64) -> f64) = match space {
        "srgb" => return source.map(|it| it.clamp(0.0, 1.0)),
        "p3" => (&P3_TO_SRGB, srgb_decode),
        // "Calibrated" (and "Device", older still, or anything else): generic
        // RGB, a plain gamma of 1.8.
        _ => (&GENERIC_TO_SRGB, |it| it.signum() * it.abs().powf(1.8)),
    };
    let linear = source.map(decode);
    // Through a float, as ColorSync answers: a grey's 0.5 stays 0.5, not a
    // hair under it.
    matrix.map(|row| {
        f64::from(srgb_encode(row[0] * linear[0] + row[1] * linear[1] + row[2] * linear[2]) as f32)
    })
}

/// sRGB's curve, from its encoding to linear light; extended past 0…1 as
/// its mirror.
fn srgb_decode(value: f64) -> f64 {
    let magnitude = value.abs();
    let linear = if magnitude <= 0.040_45 {
        magnitude / 12.92
    } else {
        ((magnitude + 0.055) / 1.055).powf(2.4)
    };
    linear.copysign(value)
}

/// Linear light to sRGB's encoding, clamped to 0…1 first: what falls outside
/// sRGB's gamut is clipped, as ColorSync clips it.
fn srgb_encode(linear: f64) -> f64 {
    let linear = linear.clamp(0.0, 1.0);
    if linear <= 0.003_130_8 { linear * 12.92 } else { 1.055 * linear.powf(1.0 / 2.4) - 0.055 }
}

/// VS Code's terminal colours, in ANSI's order.
pub const VSCODE_ANSI: [&str; 16] = [
    "Black",
    "Red",
    "Green",
    "Yellow",
    "Blue",
    "Magenta",
    "Cyan",
    "White",
    "BrightBlack",
    "BrightRed",
    "BrightGreen",
    "BrightYellow",
    "BrightBlue",
    "BrightMagenta",
    "BrightCyan",
    "BrightWhite",
];

/// A VS Code colour theme: JSON with comments, `colors` → `terminal.ansiRed`
/// and the like, the editor's ground and text for one that names no
/// terminal's. Its name, if it has one, and its colours.
pub fn vscode(text: &str) -> Result<(Option<String>, Colours), Failure> {
    let object = overterm_settings::read::object(text)
        .map_err(|_| Failure::Unreadable("not a VS Code colour theme (JSON)"))?;
    let Some(Value::Object(map)) = object.get("colors") else {
        return Err(Failure::Unreadable("no \"colors\" in it"));
    };
    let colour = |keys: &[&str]| {
        keys.iter().find_map(|key| {
            // #rrggbbaa: VS Code's alpha is over the editor; the colour is kept.
            let value = map.get(*key)?.as_str()?;
            ThemeColor::parse(&value.chars().take(7).collect::<String>())
        })
    };
    let mut colours = Colours {
        background: colour(&["terminal.background", "editor.background"]),
        foreground: colour(&["terminal.foreground", "editor.foreground"]),
        cursor: colour(&["terminalCursor.foreground", "editorCursor.foreground"]),
        cursor_text: colour(&["terminalCursor.background"]),
        selection_background: colour(&[
            "terminal.selectionBackground",
            "editor.selectionBackground",
        ]),
        selection_foreground: colour(&["terminal.selectionForeground"]),
        palette: BTreeMap::new(),
    };
    for (index, name) in VSCODE_ANSI.iter().enumerate() {
        if let Some(found) = colour(&[&format!("terminal.ansi{name}")]) {
            colours.palette.insert(index, found);
        }
    }
    if colours.background.is_none() && colours.foreground.is_none() {
        return Err(Failure::NoColours);
    }
    let name = object.get("name").and_then(Value::as_str).map(str::to_owned);
    Ok((name, colours))
}

/// The name a theme is saved under in a folder: `name`, a file's name (no
/// folders in it), or "name 2", "name 3"… beside one of that name there.
/// `taken` says whether a name is.
pub fn free_name(name: &str, taken: impl Fn(&str) -> bool) -> String {
    let base = crate::trim_spaces(&name.replace('/', "-")).to_owned();
    let mut chosen = if base.is_empty() { "Imported".to_owned() } else { base.clone() };
    let mut number = 2;
    while taken(&chosen) {
        // As the Swift app: an empty name's second is " 2".
        chosen = format!("{base} {number}");
        number += 1;
    }
    chosen
}
