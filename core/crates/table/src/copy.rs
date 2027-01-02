//! Rows as text to be pasted elsewhere.

use std::collections::HashSet;

use crate::read::Row;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    /// What a sheet takes from the clipboard. A tab or a line break in a cell
    /// is a space.
    Tabs,
    Commas,
    Json,
    Markdown,
    /// SQL that puts the rows into a table.
    Insert,
}

impl Format {
    pub const ALL: [Self; 5] = [Self::Tabs, Self::Commas, Self::Json, Self::Markdown, Self::Insert];

    pub fn title(self) -> &'static str {
        match self {
            Self::Tabs => "Tab-Separated",
            Self::Commas => "CSV",
            Self::Json => "JSON",
            Self::Markdown => "Markdown Table",
            Self::Insert => "INSERT Statements",
        }
    }
}

/// A text being written, a row at a time.
pub(crate) struct Copy {
    format: Format,
    titles: Vec<String>,
    /// What an INSERT begins with: where the rows go.
    insert: String,
    pub text: String,
    rows: usize,
}

impl Copy {
    pub fn new(format: Format, titles: &[String], table: &str, has_titles: bool) -> Self {
        let titles = match format {
            Format::Json => distinct(titles),
            _ => titles.to_vec(),
        };
        let insert = if format == Format::Insert { insert(table, &titles) } else { String::new() };
        let mut copy = Self { format, titles, insert, text: String::new(), rows: 0 };
        let titles = || copy.titles.iter().map(|title| Some(&**title));
        let head = match format {
            Format::Tabs if has_titles => tabs(titles()),
            Format::Commas if has_titles => commas(titles()),
            Format::Markdown => {
                format!("{}\n|{}", markdown(titles()), " --- |".repeat(copy.titles.len()))
            }
            Format::Json => "[".to_owned(),
            _ => return copy,
        };
        copy.text = head;
        copy
    }

    pub fn row(&mut self, row: &Row) {
        let cells = || (0..self.titles.len()).map(|column| row.cell(column));
        let line = match self.format {
            Format::Tabs => tabs(cells()),
            Format::Commas => commas(cells()),
            Format::Markdown => markdown(cells()),
            Format::Json => {
                let pairs = self.titles.iter().zip(cells());
                let pairs =
                    pairs.map(|(title, cell)| format!("{}: {}", json(title), of_json(cell)));
                format!("  {{{}}}", pairs.collect::<Vec<_>>().join(", "))
            }
            Format::Insert => {
                let values = cells().map(sql).collect::<Vec<_>>().join(", ");
                format!("{} VALUES ({values});", self.insert)
            }
        };
        let between = match self.format {
            Format::Json if self.rows > 0 => ",\n",
            _ if self.text.is_empty() => "",
            _ => "\n",
        };
        self.text.push_str(between);
        self.text.push_str(&line);
        self.rows += 1;
    }

    pub fn done(mut self) -> String {
        match self.format {
            Format::Json if self.rows == 0 => self.text.push(']'),
            Format::Json => self.text.push_str("\n]"),
            Format::Commas => self.text.push('\n'),
            _ => {}
        }
        self.text
    }
}

fn joined<'a>(
    cells: impl Iterator<Item = Option<&'a str>>,
    between: &str,
    one: impl Fn(&str) -> String,
) -> String {
    cells.map(|cell| one(cell.unwrap_or_default())).collect::<Vec<_>>().join(between)
}

fn tabs<'a>(cells: impl Iterator<Item = Option<&'a str>>) -> String {
    joined(cells, "\t", |cell| cell.replace(['\t', '\n', '\r'], " "))
}

fn commas<'a>(cells: impl Iterator<Item = Option<&'a str>>) -> String {
    joined(cells, ",", |cell| match cell.contains([',', '"', '\n', '\r']) {
        true => format!("\"{}\"", cell.replace('"', "\"\"")),
        false => cell.to_owned(),
    })
}

fn markdown<'a>(cells: impl Iterator<Item = Option<&'a str>>) -> String {
    let line = joined(cells, " | ", |cell| {
        cell.replace('\\', "\\\\").replace('|', "\\|").replace(['\n', '\r'], " ")
    });
    format!("| {line} |")
}

fn json(text: &str) -> String {
    serde_json::Value::from(text).to_string()
}

/// A cell of a separated text is text, be it a number or not: "007" is one.
fn of_json(cell: Option<&str>) -> String {
    cell.map_or("null".to_owned(), json)
}

fn insert(table: &str, columns: &[String]) -> String {
    let columns = columns.iter().enumerate().map(|(at, column)| match column.is_empty() {
        // As it is called where it is seen.
        true => name(&(at + 1).to_string()),
        false => name(column),
    });
    let columns = columns.collect::<Vec<_>>().join(", ");
    format!("INSERT INTO {} ({columns})", name(table))
}

/// As SQL takes a name. A file from anybody has any in it, and what is copied
/// goes into a console: nothing in a name may be read as more than the name.
fn name(text: &str) -> String {
    let is_letter = |letter: char| letter == '_' || letter.is_ascii_alphabetic();
    let is_plain = text.starts_with(is_letter)
        && text.chars().all(|letter| is_letter(letter) || letter.is_ascii_digit());
    if is_plain {
        return text.to_owned();
    }
    let line = text.replace(char::is_control, " ").replace(['\u{2028}', '\u{2029}'], " ");
    format!("\"{}\"", line.replace('"', "\"\""))
}

/// A number without quotes, unless it begins with a zero that would be lost. A
/// text is quoted as standard SQL has it: MySQL reads a `\` in it as more than
/// itself, but a file knows no database, and doubled it would be another value
/// everywhere else.
fn sql(cell: Option<&str>) -> String {
    let Some(cell) = cell else { return "NULL".to_owned() };
    let digits = cell.strip_prefix('-').unwrap_or(cell);
    let is_number = digits.starts_with(|first: char| first.is_ascii_digit())
        && digits.ends_with(|last: char| last.is_ascii_digit())
        && (!digits.starts_with('0') || digits == "0" || digits.starts_with("0."))
        && cell.parse::<f64>().is_ok();
    if is_number { cell.to_owned() } else { format!("'{}'", cell.replace('\'', "''")) }
}

/// Names that an object can have together: a second `id` is `id_2`, or the
/// next that nobody has.
fn distinct(names: &[String]) -> Vec<String> {
    let mut used: HashSet<String> = names.iter().cloned().collect();
    let mut seen = HashSet::new();
    let one = |name: &String| {
        if seen.insert(name.clone()) {
            return name.clone();
        }
        let free = (2..).map(|at| format!("{name}_{at}")).find(|name| !used.contains(name));
        let free = free.unwrap_or_default();
        used.insert(free.clone());
        free
    };
    names.iter().map(one).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_that_is_there_twice_gets_a_number() {
        let names = ["id", "id", "id_2", "id", ""].map(str::to_owned);
        assert_eq!(distinct(&names), ["id", "id_3", "id_2", "id_4", ""]);
    }

    #[test]
    fn a_name_is_never_more_than_a_name() {
        for plain in ["id", "_x9", "Paid_At"] {
            assert_eq!(name(plain), plain);
        }
        for (text, quoted) in [
            ("paid at", "\"paid at\""),
            ("9th", "\"9th\""),
            ("a-b", "\"a-b\""),
            ("ağırlık", "\"ağırlık\""),
            ("say \"x\"", "\"say \"\"x\"\"\""),
            ("a\r\nb\0c\u{2028}d", "\"a  b c d\""),
            ("id) VALUES (1); DROP TABLE x; --", "\"id) VALUES (1); DROP TABLE x; --\""),
            ("id\") VALUES (1); --", "\"id\"\") VALUES (1); --\""),
        ] {
            assert_eq!(name(text), quoted);
        }
        let columns = ["id", "", "paid at"].map(str::to_owned);
        let expected = "INSERT INTO \"of 2026\" (id, \"2\", \"paid at\")";
        assert_eq!(insert("of 2026", &columns), expected);
    }

    #[test]
    fn a_number_is_one_only_as_it_would_be_written() {
        let all = ["1", "-2.5", "0", "0.5", "007", "1.", "1e3", "nan", "it's", ""];
        let written = all.map(|cell| sql(Some(cell)));
        let expected = ["1", "-2.5", "0", "0.5", "'007'", "'1.'", "1e3", "'nan'", "'it''s'", "''"];
        assert_eq!(written, expected);
        assert_eq!(sql(None), "NULL");
    }
}
