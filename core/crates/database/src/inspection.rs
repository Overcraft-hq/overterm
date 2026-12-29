//! A result looked into (DB-G6): its fetched rows searched — the database
//! isn't asked —, a selection counted and its numbers summed, one value laid
//! out, Load More's next limit, and where a browsed statement goes back into
//! the console's text. Swift's `ResultSearch`, `ResultSelection`,
//! `ValueInspector`, `SQLConsole.nextLimit` and `SQLConsole.place`.

use std::ops::Range;

use serde_json::Value;

use crate::json;

/// The most rows a cut read is run again for.
pub const ALL_ROWS_CAP: usize = 1_000_000;

/// Whether `text` holds `word`, case ignored.
fn holds(text: &str, word: &str) -> bool {
    text.to_lowercase().contains(&word.to_lowercase())
}

/// The rows any of whose cells holds every word of `text`, case ignored —
/// all of them for no text. `columns`: those shown; `None` for all.
pub fn matching(rows: &[Vec<Option<String>>], text: &str, columns: Option<&[usize]>) -> Vec<usize> {
    let words: Vec<&str> = text.split_whitespace().collect();
    if words.is_empty() {
        return (0..rows.len()).collect();
    }
    (0..rows.len())
        .filter(|&index| {
            let row = &rows[index];
            let cells: Vec<Option<&str>> = match columns {
                Some(columns) => {
                    columns.iter().map(|it| row.get(*it).and_then(|cell| cell.as_deref())).collect()
                }
                None => row.iter().map(|it| it.as_deref()).collect(),
            };
            words.iter().all(|word| cells.iter().any(|cell| cell.is_some_and(|it| holds(it, word))))
        })
        .collect()
}

/// Foundation's `whitespaces`: the spaces and the tab, not the line ends.
fn trim_spaces(text: &str) -> &str {
    text.trim_matches(|c: char| {
        c == '\t'
            || (c.is_whitespace()
                && !matches!(
                    c,
                    '\n' | '\r' | '\u{0B}' | '\u{0C}' | '\u{85}' | '\u{2028}' | '\u{2029}'
                ))
    })
}

/// The status bar's words for a selection: how many rows, and — when the
/// clicked column's values in them are all numbers — their sum and mean,
/// NULLs left out. `None` with nothing selected.
pub fn summary(
    columns: &[String],
    rows: &[Vec<Option<String>>],
    column: Option<usize>,
) -> Option<String> {
    if rows.is_empty() {
        return None;
    }
    let mut parts =
        vec![format!("{} row{} selected", rows.len(), if rows.len() == 1 { "" } else { "s" })];
    if rows.len() > 1
        && let Some(column) = column
        && let Some(name) = columns.get(column)
    {
        let values: Vec<&str> = rows
            .iter()
            .filter_map(|row| row.get(column).and_then(|it| it.as_deref()))
            .map(trim_spaces)
            .collect();
        let numbers: Vec<f64> = values.iter().filter_map(|it| crate::number::double(it)).collect();
        if !numbers.is_empty() && numbers.len() == values.len() {
            let sum: f64 = numbers.iter().sum();
            parts.push(format!(
                "{name}: Σ {} · mean {}",
                number(sum),
                number(sum / numbers.len() as f64)
            ));
        }
    }
    Some(parts.join(" · "))
}

/// A number as the status bar says it: whole without a point, else four
/// places at most; never a locale's separators.
pub fn number(value: f64) -> String {
    if value == value.round() && value.abs() < 1e15 {
        return (value as i64).to_string();
    }
    let mut text = format!("{value:.4}");
    while text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    text
}

/// One value as the record shows it: a JSON object or array laid out, keys
/// sorted; anything else as it is.
pub fn pretty(value: &str) -> String {
    let trimmed = value.trim();
    if !(trimmed.starts_with('{') || trimmed.starts_with('[')) {
        return value.to_owned();
    }
    match serde_json::from_str::<Value>(trimmed) {
        Ok(object @ (Value::Object(_) | Value::Array(_))) => {
            json::serialization_pretty_unescaped(&object)
        }
        _ => value.to_owned(),
    }
}

/// Whether it is laid out as JSON.
pub fn is_json(value: &str) -> bool {
    pretty(value) != value
}

/// The rows a cut read is run again for: another row limit's worth, up to
/// [`ALL_ROWS_CAP`].
pub fn next_limit(limit: Option<usize>, step: usize) -> usize {
    (limit.unwrap_or(step) + step).min(ALL_ROWS_CAP)
}

/// Where a rewritten statement goes in `text`: the statement it was — or one
/// of its earlier forms — the nearest to the caret. `None` when none is
/// there: it was changed by hand, and that is never written over.
/// `statements` and `caret` in UTF-16 units, as the console's statements are.
pub fn place(
    forms: &[String],
    text: &str,
    statements: &[Range<usize>],
    caret: usize,
) -> Option<Range<usize>> {
    let distance = |range: &Range<usize>| {
        if caret < range.start { range.start - caret } else { caret.saturating_sub(range.end) }
    };
    for form in forms {
        let wanted = form.trim();
        let length = wanted.encode_utf16().count();
        let nearest = statements
            .iter()
            .filter(|range| range.len() == length && crate::sql::substring(text, range) == wanted)
            .min_by_key(|range| distance(range));
        if let Some(found) = nearest {
            return Some(found.clone());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_word_in_any_cell() {
        let rows = vec![
            vec![Some("1".to_owned()), Some("Ada Quokka".to_owned()), None],
            vec![Some("2".to_owned()), Some("ada".to_owned()), Some("admin".to_owned())],
        ];
        assert_eq!(matching(&rows, "ADA", None), [0, 1]);
        assert_eq!(matching(&rows, "ada admin", None), [1]);
        assert_eq!(matching(&rows, "admin", Some(&[1])), Vec::<usize>::new());
    }
}
