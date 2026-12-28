//! Text as the Swift app reads and writes it, where Rust's own way differs:
//! one copy for every crate that must say what it says.

use unicode_segmentation::UnicodeSegmentation;

pub mod number;

/// A cell that a spreadsheet opens as text (`ListExport.inert`), as OWASP's
/// advice has it: one it would run as a formula — `=`, `+`, `@`, a tab or a
/// carriage return in front; `-` too, unless it is a number or `-` alone —
/// gets a `'` before it. Every list written for a spreadsheet goes through it:
/// a database's, a cluster's, Activity's.
pub fn inert(cell: &str) -> String {
    // By scalar: a `\r\n` in front is one grapheme, and neither of the two.
    let runs = match cell.chars().next() {
        Some('=' | '+' | '@' | '\t' | '\r') => true,
        Some('-') => cell.graphemes(true).nth(1).is_some() && number::double(cell).is_none(),
        _ => false,
    };
    if runs { format!("'{cell}") } else { cell.to_owned() }
}
