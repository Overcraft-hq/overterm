//! A list as a file, or as text to be pasted into a sheet.
//!
//! A cell is anybody's text, and a sheet runs one that begins like a formula:
//! such a cell gets a `'` before it, which sheets take off and read as text
//! ([`inert`], every list's, as the Swift app's `ListExport.inert`).

use std::borrow::Cow;

use overterm_swift_text::inert;

use crate::kind::Kind;
use crate::row::Id;
use crate::rows::{Listed, Rows};
use crate::scope::Scope;
use crate::shown::{ColumnId, Shown, Used};
use crate::view::View;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    /// RFC 4180, for a file.
    Commas,
    /// For the clipboard: tabs and line breaks in a cell are spaces.
    Tabs,
}

impl Format {
    /// The titles of `columns`, then the rows of `view` at `places`, each cell
    /// as it is drawn at `now`. `used`: what is said of what one uses, which isn't in `rows`.
    pub fn write(
        self,
        rows: &Rows,
        view: &View,
        places: impl IntoIterator<Item = usize>,
        columns: &[Shown],
        now: i64,
        used: &dyn Fn(Id, Used) -> String,
    ) -> String {
        let text = |row: Listed<'_>, id| match id {
            ColumnId::Used(of) => used(row.id(), of).into(),
            _ => row.text(id, now).into_owned().into(),
        };
        let mut out = String::new();
        self.line(columns.iter().map(|column| (&*column.title).into()), &mut out);
        for row in places.into_iter().filter_map(|place| view.row(rows, place)) {
            self.line(columns.iter().map(|column| text(row, column.id)), &mut out);
        }
        if self == Self::Tabs {
            out.pop();
        }
        out
    }

    fn line<'a>(self, cells: impl Iterator<Item = Cow<'a, str>>, out: &mut String) {
        for (at, cell) in cells.enumerate() {
            let cell = inert(&cell);
            match self {
                Self::Commas => {
                    out.push_str(if at == 0 { "" } else { "," });
                    let quoted = cell.contains([',', '"', '\n', '\r']);
                    let quote = if quoted { "\"" } else { "" };
                    out.extend([quote, &cell.replace('"', "\"\""), quote]);
                }
                Self::Tabs => {
                    out.push_str(if at == 0 { "" } else { "\t" });
                    out.push_str(&cell.replace(['\t', '\n', '\r'], " "));
                }
            }
        }
        out.push('\n');
    }
}

/// What a file of the list is called: `dev-shop-deployments.csv`.
pub fn file_name(context: &str, kind: &Kind, scope: &Scope) -> String {
    let names: Vec<&str> = scope.names().collect();
    let place = match names.len() {
        _ if !kind.namespaced => String::new(),
        0 => "-all".into(),
        1..=3 => format!("-{}", names.join("-")),
        count => format!("-{count}-namespaces"),
    };
    let name = format!("{context}{place}-{}", kind.resource);
    let safe: String = name
        .chars()
        .map(|c| if c.is_alphanumeric() || "-_.".contains(c) { c } else { '_' })
        .collect();
    // No name of a disk is longer than 255 bytes.
    let safe = safe.trim_matches('.');
    format!("{}.csv", &safe[..safe.floor_char_boundary(200)])
}
