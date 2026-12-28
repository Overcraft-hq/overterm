//! A result's rows as text to copy or save: TSV (what a spreadsheet takes from
//! the clipboard), CSV, JSON, a Markdown table, INSERT statements. Swift's
//! `ResultExport`, answer for answer.

use std::cmp::Ordering;
use std::collections::HashSet;
use std::sync::LazyLock;

use regex::Regex;
use unicode_segmentation::UnicodeSegmentation;

use crate::collation::standard_compare;
use crate::number::double;

/// A value of a row: text, or NULL.
pub type Value = Option<String>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Tsv,
    Csv,
    Json,
    Markdown,
    Insert,
}

impl Format {
    pub const ALL: [Format; 5] =
        [Format::Tsv, Format::Csv, Format::Json, Format::Markdown, Format::Insert];

    /// Its name in the files and settings: `tsv`, `csv`…
    pub fn name(self) -> &'static str {
        match self {
            Format::Tsv => "tsv",
            Format::Csv => "csv",
            Format::Json => "json",
            Format::Markdown => "markdown",
            Format::Insert => "insert",
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Format::Tsv => "Tab-Separated",
            Format::Csv => "CSV",
            Format::Json => "JSON",
            Format::Markdown => "Markdown Table",
            Format::Insert => "INSERT Statements",
        }
    }

    pub fn file_extension(self) -> &'static str {
        match self {
            Format::Tsv => "tsv",
            Format::Csv => "csv",
            Format::Json => "json",
            Format::Markdown => "md",
            Format::Insert => "sql",
        }
    }
}

/// How INSERT statements write a connection's names and values (DB-U8): its
/// own quoting, and each column's type deciding a number — never the value's
/// look ("007" is text in a text column).
pub struct InsertStyle<'a> {
    pub identifier: &'a dyn Fn(&str) -> String,
    pub literal: &'a dyn Fn(&str) -> String,
    /// Each column's type as the database names it; "" when unknown.
    pub types: Vec<String>,
}

impl InsertStyle<'_> {
    /// A table's name, each part quoted: `"shop"."orders"`.
    pub fn table(&self, name: &str) -> String {
        name.split('.')
            .filter(|it| !it.is_empty())
            .map(|it| (self.identifier)(it))
            .collect::<Vec<_>>()
            .join(".")
    }

    pub fn value(&self, value: Option<&str>, column: usize) -> String {
        let Some(value) = value else { return "NULL".into() };
        let kind = self.types.get(column).map_or("", String::as_str);
        if is_numeric(kind) && double(value).is_some() {
            return value.into();
        }
        (self.literal)(value)
    }
}

/// Foundation's `whitespaces`: Unicode's spaces and the tab, no line end.
fn is_blank(c: char) -> bool {
    matches!(
        c,
        '\t' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
    )
}

/// A column type that holds a number, as the engines name theirs: int4,
/// BIGINT, Int64, UInt8, NUMERIC(10,2), Decimal(18, 4), FLOAT64, double
/// precision, REAL.
pub fn is_numeric(kind: &str) -> bool {
    const NUMERIC: [&str; 45] = [
        "int",
        "integer",
        "int2",
        "int4",
        "int8",
        "smallint",
        "bigint",
        "tinyint",
        "mediumint",
        "serial",
        "bigserial",
        "smallserial",
        "decimal",
        "numeric",
        "number",
        "real",
        "float",
        "float4",
        "float8",
        "double",
        "double precision",
        "money",
        "int16",
        "int32",
        "int64",
        "int128",
        "int256",
        "uint8",
        "uint16",
        "uint32",
        "uint64",
        "uint128",
        "uint256",
        "float32",
        "float64",
        "decimal32",
        "decimal64",
        "decimal128",
        "decimal256",
        "bignumeric",
        "hugeint",
        "ubigint",
        "uinteger",
        "usmallint",
        "utinyint",
    ];
    let mut name = kind.to_lowercase().trim_matches(is_blank).to_string();
    // ClickHouse's wrappers: Nullable(Int32), LowCardinality(…).
    for wrapper in ["nullable(", "lowcardinality("] {
        if name.starts_with(wrapper) && name.ends_with(')') && name.len() > wrapper.len() {
            name = name[wrapper.len()..name.len() - 1].to_string();
        }
    }
    if let Some(paren) = name.find('(') {
        name = name[..paren].trim_matches(is_blank).to_string();
    }
    if let Some(stripped) = name.strip_suffix(" unsigned") {
        name = stripped.to_string();
    }
    !name.is_empty() && NUMERIC.contains(&name.as_str())
}

/// Names an object can hold together: a join's second `id` is `id_2`, or the
/// next number no column has.
pub fn distinct(names: &[String]) -> Vec<String> {
    let mut used: HashSet<String> = names.iter().cloned().collect();
    let mut seen = HashSet::new();
    names
        .iter()
        .map(|name| {
            if seen.insert(name.clone()) {
                return name.clone();
            }
            let mut number = 2;
            while used.contains(&format!("{name}_{number}")) {
                number += 1;
            }
            let made = format!("{name}_{number}");
            used.insert(made.clone());
            made
        })
        .collect()
}

fn is_newline(grapheme: &str) -> bool {
    grapheme.chars().next().is_some_and(|c| {
        matches!(c, '\n' | '\u{0B}' | '\u{0C}' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
    })
}

/// A list as text (`ListExport`): the columns a page shows, in its order,
/// and the rows its filter lets through, each cell as drawn — CSV for a file,
/// TSV for a spreadsheet's paste — every cell [`inert`], since a list's text is
/// anybody's (a container's name, a CRD's printer column, an annotation).
pub fn list_text(format: Format, columns: &[String], rows: &[Vec<String>]) -> String {
    let columns: Vec<String> = columns.iter().map(|it| inert(it)).collect();
    let rows: Vec<Vec<Value>> =
        rows.iter().map(|row| row.iter().map(|it| Some(inert(it))).collect()).collect();
    text(format, &columns, &rows, "table_name", true, None)
}

/// A cell that a spreadsheet opens as text, as OWASP's advice has it: one it
/// would run as a formula — `=`, `+`, `@`, a tab or a carriage return in front;
/// `-` too, unless it is a number or `-` alone — gets a `'` before it.
pub fn inert(cell: &str) -> String {
    // By scalar: a `\r\n` in front is one grapheme, and neither of the two.
    let runs = match cell.chars().next() {
        Some('=' | '+' | '@' | '\t' | '\r') => true,
        Some('-') => cell.graphemes(true).nth(1).is_some() && double(cell).is_none(),
        _ => false,
    };
    if runs { format!("'{cell}") } else { cell.to_owned() }
}

/// `rows` as `format`, the header row first where it is asked for.
pub fn text(
    format: Format,
    columns: &[String],
    rows: &[Vec<Value>],
    table: &str,
    header: bool,
    style: Option<&InsertStyle>,
) -> String {
    match format {
        Format::Tsv => {
            // Any line break is one space: a `\r` alone starts a row in a spreadsheet too.
            let field = |value: &Value| match value {
                Some(value) if value.bytes().any(|b| matches!(b, b'\t' | b'\n' | b'\r')) => value
                    .graphemes(true)
                    .map(|g| if g == "\t" || is_newline(g) { " " } else { g })
                    .collect(),
                Some(value) => value.clone(),
                None => String::new(),
            };
            let mut lines: Vec<String> = Vec::new();
            if header {
                lines.push(columns.join("\t"));
            }
            lines.extend(
                rows.iter().map(|row| row.iter().map(field).collect::<Vec<_>>().join("\t")),
            );
            lines.join("\n")
        }
        Format::Csv => {
            let field = |value: Option<&str>| match value {
                None => String::new(),
                Some(value) if value.bytes().any(|b| matches!(b, b',' | b'"' | b'\n' | b'\r')) => {
                    format!("\"{}\"", value.replace('"', "\"\""))
                }
                Some(value) => value.to_string(),
            };
            let mut lines: Vec<String> = Vec::new();
            if header {
                lines.push(columns.iter().map(|it| field(Some(it))).collect::<Vec<_>>().join(","));
            }
            lines.extend(rows.iter().map(|row| {
                row.iter().map(|it| field(it.as_deref())).collect::<Vec<_>>().join(",")
            }));
            lines.join("\n") + "\n"
        }
        Format::Json => json(columns, rows),
        Format::Markdown => {
            // Any line break is a space: a `\r` alone ends a row here too.
            let cell = |value: Option<&str>| {
                value
                    .unwrap_or("NULL")
                    .graphemes(true)
                    .map(|g| if is_newline(g) { " " } else { g })
                    .collect::<String>()
                    .replace('|', "\\|")
            };
            let mut lines = vec![
                format!(
                    "| {} |",
                    columns.iter().map(|it| cell(Some(it))).collect::<Vec<_>>().join(" | ")
                ),
                format!("|{}", " --- |".repeat(columns.len())),
            ];
            lines.extend(rows.iter().map(|row| {
                format!(
                    "| {} |",
                    row.iter().map(|it| cell(it.as_deref())).collect::<Vec<_>>().join(" | ")
                )
            }));
            lines.join("\n")
        }
        Format::Insert => {
            if let Some(style) = style {
                let names =
                    columns.iter().map(|it| (style.identifier)(it)).collect::<Vec<_>>().join(", ");
                let into = style.table(table);
                return rows
                    .iter()
                    .map(|row| {
                        let values = row
                            .iter()
                            .enumerate()
                            .map(|(at, it)| style.value(it.as_deref(), at))
                            .collect::<Vec<_>>()
                            .join(", ");
                        format!("INSERT INTO {into} ({names}) VALUES ({values});")
                    })
                    .collect::<Vec<_>>()
                    .join("\n");
            }
            let literal = |value: &Value| match value {
                None => "NULL".to_string(),
                Some(value) if is_plain_number(value) => value.clone(),
                Some(value) => format!("'{}'", value.replace('\'', "''")),
            };
            let into = plain_name(table);
            // A column with no name gets a number, one that no other has.
            let mut used: HashSet<String> = columns.iter().cloned().collect();
            let names = columns
                .iter()
                .enumerate()
                .map(|(index, name)| {
                    if !name.is_empty() {
                        return plain_name(name);
                    }
                    let mut number = index + 1;
                    while !used.insert(number.to_string()) {
                        number += 1;
                    }
                    plain_name(&number.to_string())
                })
                .collect::<Vec<_>>()
                .join(", ");
            rows.iter()
                .map(|row| {
                    format!(
                        "INSERT INTO {into} ({names}) VALUES ({});",
                        row.iter().map(literal).collect::<Vec<_>>().join(", ")
                    )
                })
                .collect::<Vec<_>>()
                .join("\n")
        }
    }
}

/// The rows as JSON objects, as Foundation writes them pretty, keys sorted:
/// two spaces a level, ` : `, `/` as it is.
fn json(columns: &[String], rows: &[Vec<Value>]) -> String {
    let keys = distinct(columns);
    if rows.is_empty() {
        return "[\n\n]".into();
    }
    let objects: Vec<String> = rows
        .iter()
        .map(|row| {
            let mut pairs: Vec<(&String, &Value)> = keys.iter().zip(row.iter()).collect();
            pairs.sort_by(|a, b| standard_compare(a.0, b.0));
            if pairs.is_empty() {
                return "  {\n\n  }".to_string();
            }
            let fields: Vec<String> = pairs
                .iter()
                .map(|(key, value)| {
                    format!(
                        "    {} : {}",
                        quoted(key),
                        value.as_deref().map_or("null".to_string(), quoted)
                    )
                })
                .collect();
            format!("  {{\n{}\n  }}", fields.join(",\n"))
        })
        .collect();
    format!("[\n{}\n]", objects.join(",\n"))
}

/// A JSON string as Foundation writes one.
fn quoted(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0C}' => out.push_str("\\f"),
            c if u32::from(c) < 0x20 => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// Controls and format characters but the line ends and the tab (Foundation's
/// `controlCharacters` less `newlines` and `\t`).
static ODD: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"[\p{Cc}\p{Cf}--[\t\n\x0B\x0C\r\x{85}\x{2028}\x{2029}]]").expect("a pattern")
});

/// A name as SQL takes it where no connection says how: a file's header row
/// holds anything, and what is copied goes into a console — nothing in a name
/// may be read as more than the name.
pub fn plain_name(text: &str) -> String {
    let letter = |c: char| c == '_' || c.is_ascii_alphabetic();
    let mut chars = text.chars();
    if chars.next().is_some_and(letter) && chars.all(|c| letter(c) || c.is_ascii_digit()) {
        return text.to_string();
    }
    format!("\"{}\"", ODD.replace_all(text, " ").replace('"', "\"\""))
}

/// Whether a value of no known type goes without quotes: digits as SQL writes
/// them. A leading zero would be lost, and `nan` or `0x10` read as something
/// else.
pub fn is_plain_number(value: &str) -> bool {
    let digits = value.strip_prefix('-').unwrap_or(value);
    let bytes = digits.as_bytes();
    let digit = |b: Option<&u8>| b.is_some_and(u8::is_ascii_digit);
    if !digit(bytes.first())
        || !digit(bytes.last())
        || digits.to_lowercase().starts_with("0x")
        || double(value).is_none()
    {
        return false;
    }
    !digits.starts_with('0') || digits == "0" || digits.starts_with("0.")
}

/// Rows sorted by a column: numbers as numbers, NULLs last.
pub fn sorted(rows: &[Vec<Value>], column: usize, ascending: bool) -> Vec<Vec<Value>> {
    sorted_indexes(rows, column, ascending).into_iter().map(|at| rows[at].clone()).collect()
}

/// The rows' indexes in that order — the grid keeps where each row came from,
/// so an edit lands on the row it was made on.
pub fn sorted_indexes(rows: &[Vec<Value>], column: usize, ascending: bool) -> Vec<usize> {
    let before = |i: usize, j: usize| -> bool {
        let x = rows[i].get(column).and_then(Option::as_deref);
        let y = rows[j].get(column).and_then(Option::as_deref);
        match (x, y) {
            (None, _) => false,
            (_, None) => true,
            (Some(x), Some(y)) => {
                if let (Some(p), Some(q)) = (double(x), double(y)) {
                    return if ascending { p < q } else { p > q };
                }
                let order = standard_compare(x, y);
                if ascending { order == Ordering::Less } else { order == Ordering::Greater }
            }
        }
    };
    let mut indexes: Vec<usize> = (0..rows.len()).collect();
    indexes.sort_by(|&i, &j| {
        if before(i, j) {
            Ordering::Less
        } else if before(j, i) {
            Ordering::Greater
        } else {
            Ordering::Equal
        }
    });
    indexes
}
