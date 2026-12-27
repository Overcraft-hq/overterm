//! A text as UTF-16 code units, the way the Swift side reads SQL: places are
//! counted in units, and a piece cut between two halves of a surrogate pair
//! reads as U+FFFD, as an `NSString`'s does once it is a Swift `String`.

pub(crate) fn of(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

/// `units[start..end]` as text, a lone surrogate U+FFFD.
pub(crate) fn text(units: &[u16], start: usize, end: usize) -> String {
    String::from_utf16_lossy(
        &units[start.min(units.len())..end.min(units.len()).max(start.min(units.len()))],
    )
}

/// Where `needle` next starts at or after `from`.
pub(crate) fn find(units: &[u16], from: usize, needle: &[u16]) -> Option<usize> {
    if needle.is_empty() || from >= units.len() {
        return None;
    }
    units[from..].windows(needle.len()).position(|it| it == needle).map(|at| from + at)
}

/// Foundation's `whitespacesAndNewlines`, for one unit: Unicode's spaces
/// (Zs), the tab, the line ends. A surrogate is neither.
pub(crate) fn is_space(unit: u16) -> bool {
    matches!(unit, 0x09..=0x0D | 0x20 | 0x85 | 0xA0 | 0x1680 | 0x2000..=0x200A | 0x2028 | 0x2029 | 0x202F | 0x205F | 0x3000)
}

/// The same for a character.
pub(crate) fn is_space_char(c: char) -> bool {
    u16::try_from(u32::from(c)).is_ok_and(is_space)
}

/// `text` with Foundation's whitespace and line ends taken off both ends.
pub(crate) fn trim_space(text: &str) -> &str {
    text.trim_matches(is_space_char)
}
