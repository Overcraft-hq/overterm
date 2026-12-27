//! A theme file edited in place (Swift's `ThemeFile`): the lines of the keys
//! that change are written again, or added, and every other line (comments,
//! keys nothing here reads) is kept as it was. The theme editor writes
//! through it, so a theme copied from Ghostty's keeps all that made it.

use std::collections::BTreeMap;

use crate::color::ThemeColor;

/// A line's key: `palette` is one an index (`palette 3`), as written.
fn slot(line: &str) -> Option<String> {
    let trimmed = crate::trim_spaces(line);
    if trimmed.starts_with('#') {
        return None;
    }
    let (key, value) = trimmed.split_once('=')?;
    let key = crate::trim_spaces(key).to_lowercase();
    if key != "palette" {
        return Some(key);
    }
    let (index, _) = value.split_once('=')?;
    Some(format!("palette {}", crate::trim_spaces(index)))
}

/// `text` with `changes`, by key (`background`, `palette 3`).
pub fn set(changes: &BTreeMap<String, ThemeColor>, text: &str) -> String {
    let mut remaining = changes.clone();
    let mut lines: Vec<String> = text.split('\n').map(str::to_owned).collect();
    if lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    for line in &mut lines {
        let Some(slot) = slot(line) else { continue };
        let Some(colour) = remaining.remove(&slot) else { continue };
        *line = render(&slot, colour);
    }
    // New keys after the rest, the palette in its order.
    let mut added: Vec<(&String, &ThemeColor)> = remaining.iter().collect();
    added.sort_by(|(a, _), (b, _)| order(a, b));
    lines.extend(added.into_iter().map(|(slot, colour)| render(slot, *colour)));
    lines.join("\n") + "\n"
}

fn render(slot: &str, colour: ThemeColor) -> String {
    match slot.strip_prefix("palette ") {
        Some(index) => format!("palette = {index}={}", colour.hex()),
        None => format!("{slot} = {}", colour.hex()),
    }
}

fn order(a: &str, b: &str) -> std::cmp::Ordering {
    let number = |slot: &str| match slot.strip_prefix("palette ") {
        Some(index) => index.parse::<i64>().unwrap_or(99),
        None => -1,
    };
    number(a).cmp(&number(b)).then_with(|| a.cmp(b))
}
