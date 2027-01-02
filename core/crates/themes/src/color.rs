//! A colour as a theme file writes it (Swift's `ThemeColor`).

/// Red, green and blue, 0 to 1 each.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ThemeColor {
    pub red: f64,
    pub green: f64,
    pub blue: f64,
}

impl ThemeColor {
    pub const fn new(red: f64, green: f64, blue: f64) -> ThemeColor {
        ThemeColor { red, green, blue }
    }

    /// `#rrggbb`, `#rgb`, a bare `rrggbb`, or `rgb:rr/gg/bb`: the forms the
    /// theme files use. Anything else (a colour's name, a palette's number)
    /// is none: the theme still loads, that one line is passed over.
    pub fn parse(text: &str) -> Option<ThemeColor> {
        let mut hex = crate::trim_spaces(text).to_lowercase();
        if let Some(rest) = hex.strip_prefix("rgb:") {
            let parts: Vec<&str> = rest.split('/').filter(|it| !it.is_empty()).collect();
            if parts.len() != 3 {
                return None;
            }
            hex = parts
                .iter()
                .map(|part| {
                    let chars: Vec<char> = part.chars().collect();
                    if chars.len() == 1 {
                        format!("{0}{0}", chars[0])
                    } else {
                        chars[chars.len() - 2..].iter().collect()
                    }
                })
                .collect();
        }
        if let Some(rest) = hex.strip_prefix('#') {
            hex = rest.to_owned();
        }
        if hex.chars().count() == 3 {
            hex = hex.chars().flat_map(|c| [c, c]).collect();
        }
        if hex.chars().count() != 6 {
            return None;
        }
        let value = parse_hex(&hex)?;
        let part = |shift: u32| f64::from((value >> shift) & 0xFF) / 255.0;
        Some(ThemeColor { red: part(16), green: part(8), blue: part(0) })
    }

    /// HSB's brightness: the same measure the chrome reads off the terminal's
    /// background, so a theme the gallery calls dark is dressed as dark.
    pub fn brightness(&self) -> f64 {
        self.red.max(self.green).max(self.blue)
    }

    /// `#rrggbb`, each part rounded half away from nought.
    pub fn hex(&self) -> String {
        let byte = |value: f64| (value.clamp(0.0, 1.0) * 255.0).round() as u8;
        format!("#{:02x}{:02x}{:02x}", byte(self.red), byte(self.green), byte(self.blue))
    }
}

/// As Swift's `UInt32(_:radix: 16)`: a `+` before it is taken, a `-` only
/// before nought.
fn parse_hex(text: &str) -> Option<u32> {
    if let Some(rest) = text.strip_prefix('-') {
        let zero = !rest.is_empty() && rest.chars().all(|c| c == '0');
        return zero.then_some(0);
    }
    let digits = text.strip_prefix('+').unwrap_or(text);
    if digits.is_empty() || !digits.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(digits, 16).ok()
}
