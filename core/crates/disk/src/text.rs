//! Sizes and paths in words, the same in every country.

use std::fmt::Write;
use std::path::Path;

/// As the Finder says it: thousands, not 1,024s; whole kilobytes, one digit
/// after the point for megabytes, two from there on, and no zero at the end.
/// `9.1 GB`, `512 bytes`, `Zero KB`.
pub fn size(bytes: u64) -> String {
    const UNITS: [(u128, &str, u32); 6] = [
        (1_000, "KB", 0),
        (1_000_000, "MB", 1),
        (1_000_000_000, "GB", 2),
        (1_000_000_000_000, "TB", 2),
        (1_000_000_000_000_000, "PB", 2),
        (1_000_000_000_000_000_000, "EB", 2),
    ];
    match bytes {
        0 => return "Zero KB".to_owned(),
        1 => return "1 byte".to_owned(),
        2..1_000 => return format!("{bytes} bytes"),
        _ => {}
    }
    let bytes = u128::from(bytes);
    let last = UNITS.len() - 1;
    for (at, (unit, name, digits)) in UNITS.into_iter().enumerate() {
        let parts = 10_u128.pow(digits);
        // Halves go up, and what rounds to a thousand is one of the next.
        let amount = (bytes * parts * 2 + unit) / (unit * 2);
        if amount < 1_000 * parts || at == last {
            return format!("{} {name}", with_digits(amount, digits));
        }
    }
    unreachable!("the last unit takes what is left")
}

/// The shorter one that agents read: one digit after the point from
/// megabytes on, none when it is a zero. `6.1 GB`, `600 MB`.
pub fn short_size(bytes: u64) -> String {
    const UNITS: [(u128, &str, u32); 4] = [
        (1_000, "KB", 0),
        (1_000_000, "MB", 1),
        (1_000_000_000, "GB", 1),
        (1_000_000_000_000, "TB", 1),
    ];
    if bytes < 1_000 {
        return format!("{bytes} bytes");
    }
    let bytes = u128::from(bytes);
    let (unit, name, digits) =
        UNITS.into_iter().rev().find(|(unit, ..)| bytes >= *unit).unwrap_or(UNITS[0]);
    let parts = 10_u128.pow(digits);
    format!("{} {name}", with_digits((bytes * parts * 2 + unit) / (unit * 2), digits))
}

fn with_digits(amount: u128, digits: u32) -> String {
    let parts = 10_u128.pow(digits);
    let (whole, rest) = (amount / parts, amount % parts);
    if rest == 0 {
        return whole.to_string();
    }
    let rest = format!("{rest:0width$}", width = digits as usize);
    format!("{whole}.{}", rest.trim_end_matches('0'))
}

/// A change: `+1.2 GB`, `−300 MB`.
pub fn change(bytes: i64) -> String {
    format!("{}{}", if bytes < 0 { "−" } else { "+" }, size(bytes.unsigned_abs()))
}

/// `≥ 4.9 GB` where that is only what was seen.
pub fn at_least(bytes: u64, is_at_least: bool) -> String {
    if is_at_least { format!("≥ {}", size(bytes)) } else { size(bytes) }
}

/// `frees about 4.9 GB`, only where it is more than a twentieth from the size.
/// `None` too when it isn't known.
pub fn frees(frees: Option<u64>, of: u64) -> Option<String> {
    let frees = frees?;
    let less = of.saturating_sub(frees);
    (u128::from(less) * 20 > u128::from(of)).then(|| format!("frees about {}", size(frees)))
}

/// `path` with the home folder as `~`, and nothing in it out of sight.
pub fn path(path: &Path, home: &Path) -> String {
    match path.strip_prefix(home) {
        Ok(rest) if rest.as_os_str().is_empty() => "~".to_owned(),
        Ok(rest) => format!("~{}{}", std::path::MAIN_SEPARATOR, shown(&rest.to_string_lossy())),
        Err(_) => shown(&path.to_string_lossy()),
    }
}

/// `path` from `top` on, with `/` on every system, as Git and agents have it.
pub fn inside(path: &Path, top: &Path) -> String {
    let inside = path.strip_prefix(top).unwrap_or(path);
    let names: Vec<_> = inside.iter().map(|name| name.to_string_lossy()).collect();
    shown(&names.join("/"))
}

/// The last part of a path as a person reads it, or all of it when it has
/// none.
pub fn name(path: &Path) -> String {
    shown(&path.file_name().map_or_else(|| path.to_string_lossy(), |name| name.to_string_lossy()))
}

/// The text with nothing in it out of sight or on another line: a control
/// character or a change of direction as its code. A file may be called
/// anything, and a question lists files.
pub fn shown(text: &str) -> String {
    if !text.contains(is_hidden) {
        return text.to_owned();
    }
    let mut out = String::with_capacity(text.len());
    for character in text.chars() {
        if is_hidden(character) {
            let _ = write!(out, "\\u{{{:X}}}", u32::from(character));
        } else {
            out.push(character);
        }
    }
    out
}

/// A control character or one that only formats (Unicode's `Cc`, `Cf`, and
/// the two that end lines).
pub fn is_hidden(character: char) -> bool {
    character.is_control()
        || matches!(u32::from(character),
            0xAD | 0x600..=0x605 | 0x61C | 0x6DD | 0x70F | 0x890..=0x891 | 0x8E2 | 0x180E
            | 0x200B..=0x200F | 0x2028..=0x202E | 0x2060..=0x2064 | 0x2066..=0x206F | 0xFEFF
            | 0xFFF9..=0xFFFB | 0x110BD | 0x110CD | 0x13430..=0x1343F | 0x1BCA0..=0x1BCA3
            | 0x1D173..=0x1D17A | 0xE0001 | 0xE0020..=0xE007F)
}

/// `1 folder`, `81,400 files`.
pub fn count(number: u64, one: &str, more: &str) -> String {
    format!("{} {}", grouped(number), if number == 1 { one } else { more })
}

/// `81,400`.
pub fn grouped(number: u64) -> String {
    let digits = number.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// At most `most` characters, the last of them `…` where some are missing.
pub fn cut(text: String, most: usize) -> String {
    if text.chars().nth(most).is_none() {
        return text;
    }
    text.chars().take(most.saturating_sub(1)).chain(['…']).collect()
}

/// Paths with `/` in a text of any system, for a test to compare.
#[cfg(test)]
pub(crate) fn slashed(text: &str) -> String {
    if cfg!(windows) { text.replace('\\', "/") } else { text.to_owned() }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The numbers and the words of macOS' own `ByteCountFormatter`.
    #[test]
    fn a_size_is_said_as_the_finder_says_it() {
        for line in include_str!("../tests/data/sizes.txt").lines() {
            let Some((bytes, words)) = line.split_once('\t') else { continue };
            assert_eq!(size(bytes.parse().unwrap()), words, "{bytes}");
        }
        assert_eq!(size(u64::MAX), "18.45 EB");
    }

    #[test]
    fn agents_read_shorter_ones() {
        for (bytes, words) in [
            (999, "999 bytes"),
            (180_000_000, "180 MB"),
            (494_000_000_000, "494 GB"),
            (1_400_000_000, "1.4 GB"),
            (3_000_000_000, "3 GB"),
        ] {
            assert_eq!(short_size(bytes), words);
        }
    }

    #[test]
    fn a_change_has_its_sign_and_frees_is_said_only_where_it_differs() {
        assert_eq!(change(9_100_000_000), "+9.1 GB");
        assert_eq!(change(-2_000_000_000), "−2 GB");
        assert_eq!(change(i64::MIN), "−9.22 EB");
        assert_eq!(frees(Some(500), 1_000).unwrap(), "frees about 500 bytes");
        assert_eq!(frees(Some(950), 1_000), None);
        assert_eq!(frees(None, 1_000), None);
        assert_eq!(frees(Some(0), 0), None);
    }

    #[test]
    fn nothing_in_a_name_is_out_of_sight() {
        assert_eq!(shown("a\nb"), "a\\u{A}b");
        assert_eq!(shown("a\u{202E}b"), "a\\u{202E}b");
        assert_eq!(shown("café/ünï"), "café/ünï");
        assert_eq!(grouped(81_400), "81,400");
        assert_eq!(grouped(1_234_567), "1,234,567");
        assert_eq!(count(1, "file", "files"), "1 file");
        assert_eq!(cut("abcdef".to_owned(), 4), "abc…");
    }

    #[cfg(unix)]
    #[test]
    fn the_home_folder_is_a_tilde() {
        let home = Path::new("/home/ann");
        assert_eq!(path(Path::new("/home/ann/work"), home), "~/work");
        assert_eq!(path(home, home), "~");
        assert_eq!(path(Path::new("/home/ann2/work"), home), "/home/ann2/work");
        assert_eq!(name(Path::new("/home/ann/work")), "work");
    }
}
