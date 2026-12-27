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

/// A line end as Foundation counts one.
pub(crate) fn is_line_end(unit: u16) -> bool {
    matches!(unit, 0x0A | 0x0D | 0x85 | 0x2028 | 0x2029)
}

/// Foundation's `lineRange(for:)` at `at`: the line's start, and its end past
/// its line end (`\r\n` one).
pub(crate) fn line_range(units: &[u16], at: usize) -> std::ops::Range<usize> {
    let mut start = at.min(units.len());
    if start > 0 && start < units.len() && units[start] == 0x0A && units[start - 1] == 0x0D {
        start -= 1;
    }
    while start > 0 && !is_line_end(units[start - 1]) {
        start -= 1;
    }
    let mut end = at.min(units.len());
    while end < units.len() && !is_line_end(units[end]) {
        end += 1;
    }
    if end < units.len() {
        end += if units[end] == 0x0D && end + 1 < units.len() && units[end + 1] == 0x0A {
            2
        } else {
            1
        };
    }
    start..end
}
