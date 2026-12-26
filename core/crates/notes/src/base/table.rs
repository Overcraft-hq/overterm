//! A view of a base, run.

use std::collections::BTreeMap;
use std::ops::Range;

use jiff::ZonedDateTime;

use super::evaluator::{Evaluator, Failure, Row};
use super::file::{Base, Filter, View, capitalized};
use super::value::{Duration, Value, number_text};
use crate::canvas::Color;
use crate::index::Index;
use crate::names;
use crate::vault::Kind;

/// The most rows a view shows, whatever its limit.
pub const MOST_ROWS: usize = 1000;

/// What a base is run over, and for whom. The index is read, not the disk:
/// it takes moments.
pub struct Run<'a> {
    pub index: &'a Index,
    /// The file the base shows in: itself, or the note it is embedded in.
    pub this: Option<&'a str>,
    /// With the person's time zone.
    pub now: ZonedDateTime,
    /// Which files may be rows, or be named: an agent's open folders.
    pub shows: &'a dyn Fn(&str) -> bool,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Table {
    pub name: String,
    /// As it is written, `kanban`, and what it is drawn as.
    pub kind: String,
    pub drawn: Drawn,
    pub columns: Vec<Column>,
    pub rows: Vec<TableRow>,
    /// None when the view isn't grouped.
    pub groups: Option<Vec<Group>>,
    /// Under the columns; none at all when the view asks for none.
    pub summaries: Vec<Option<String>>,
    /// The files the filters kept, before any limit.
    pub matched: usize,
    /// Why there are no rows: a filter that can't be read or run.
    pub error: Option<String>,
    /// What wasn't run or drawn as it is written, each once.
    pub notices: Vec<String>,
    pub card_size: Option<f64>,
    pub image_fit: Option<String>,
    pub image_ratio: Option<f64>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Drawn {
    #[default]
    Table,
    Cards,
    List,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Column {
    pub id: String,
    pub title: String,
}

#[derive(Debug, Clone, PartialEq)]
pub struct TableRow {
    pub path: String,
    pub cells: Vec<Cell>,
    pub cover: Option<Cover>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    /// Empty for the rows that have no value.
    pub title: String,
    /// Its rows, in the table's.
    pub rows: Range<usize>,
}

#[derive(Debug, Clone, Default, PartialEq)]
pub struct Cell {
    /// A list has several.
    pub parts: Vec<Part>,
    pub state: State,
    /// For a column sorted by a press: a number, or the words.
    pub number: Option<f64>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub text: String,
    /// The file it opens.
    pub path: Option<String>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum State {
    #[default]
    Value,
    Error,
    Unsupported,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Cover {
    /// A picture of the vault, by its path.
    Image(String),
    Color(Color),
    /// An address: named, never loaded.
    Remote(String),
}

const SUMMARIES: &[&str] = &[
    "Average",
    "Checked",
    "Earliest",
    "Empty",
    "Filled",
    "Latest",
    "Max",
    "Median",
    "Min",
    "Range",
    "Stddev",
    "Sum",
    "Unchecked",
    "Unique",
];

impl Cell {
    pub fn text(&self) -> String {
        self.parts.iter().map(|part| &*part.text).collect::<Vec<_>>().join(", ")
    }

    fn of(value: Result<Value, Failure>) -> Self {
        let failed = |text: String, state| Self {
            parts: vec![Part { text, path: None }],
            state,
            number: None,
        };
        match value {
            Ok(value) => Self {
                number: match &value {
                    Value::Number(number) => Some(*number),
                    Value::Bool(is_true) => Some(f64::from(u8::from(*is_true))),
                    Value::Date { at, .. } => Some(at.timestamp().as_millisecond() as f64 / 1000.0),
                    Value::Duration(duration) => Some(duration.length()),
                    _ => None,
                },
                parts: parts(&value),
                state: State::Value,
            },
            Err(Failure::Unsupported(name)) => {
                failed(format!("not supported here: {name}"), State::Unsupported)
            }
            Err(Failure::Invalid(message)) => failed(format!("Error: {message}"), State::Error),
        }
    }
}

fn parts(value: &Value) -> Vec<Part> {
    let path = match value {
        Value::Null => return Vec::new(),
        Value::List(items) => return items.iter().flat_map(parts).collect(),
        Value::Link { path, .. } => path.clone(),
        Value::File(path) => Some(path.clone()),
        _ => None,
    };
    vec![Part { text: value.shown(), path }]
}

impl Run<'_> {
    /// `text` as a base, every view of it run, and which of them is shown
    /// first: the one `![[x.base#View]]` names.
    pub fn all(&self, text: &str, view: Option<&str>) -> Result<(Vec<Table>, usize), String> {
        let base = Base::parse(text)?;
        let mut tables: Vec<Table> = base.views.iter().map(|view| self.view(&base, view)).collect();
        let Some(name) = view.filter(|name| !name.is_empty()) else { return Ok((tables, 0)) };
        let selected = base.view_named(name);
        if selected.is_none() {
            let notice = format!("The base has no view “{name}”: its first is shown.");
            tables[0].notices.insert(0, notice);
        }
        Ok((tables, selected.unwrap_or(0)))
    }

    pub fn view(&self, base: &Base, view: &View) -> Table {
        self.view_of(base, view, MOST_ROWS)
    }

    /// The same, of `most` rows.
    pub fn view_of(&self, base: &Base, view: &View, most: usize) -> Table {
        let mut table = Table {
            name: view.name.clone(),
            kind: view.kind.clone(),
            drawn: match &*view.kind {
                "cards" => Drawn::Cards,
                "list" => Drawn::List,
                _ => Drawn::Table,
            },
            card_size: view.card_size,
            image_fit: view.image_fit.clone(),
            image_ratio: view.image_ratio,
            ..Table::default()
        };
        if !matches!(&*view.kind, "table" | "cards" | "list") {
            let kind = capitalized(&view.kind);
            let notice = format!("{kind} views aren't drawn here: its rows are shown as a table.");
            table.notices.push(notice);
        }
        let only_names = ["file.name".to_owned()];
        let order = if view.order.is_empty() { &only_names[..] } else { &view.order };
        let column = |id: &String| Column { id: id.clone(), title: base.title(id).to_owned() };
        table.columns = order.iter().map(column).collect();

        let filters: Vec<&Filter> = base.filters.iter().chain(&view.filters).collect();
        // Nothing, rather than every file.
        table.error = filters.iter().find_map(|filter| filter.problem());
        if table.error.is_some() {
            return table;
        }
        let mut evaluator =
            Evaluator::new(self.index, self.this, self.now.clone(), &base.formulas, self.shows);
        let mut kept = match self.kept(&filters, &mut evaluator, &mut table.notices) {
            Ok(kept) => kept,
            Err(error) => {
                table.error = Some(error);
                return table;
            }
        };
        table.matched = kept.len();
        if !view.sort.is_empty() {
            kept.sort_by_cached_key(|path| {
                let keys = view.sort.iter().map(|sort| {
                    let value = value_or_null(&mut evaluator, &sort.property, path);
                    value.place().directed(sort.is_descending)
                });
                keys.collect::<Vec<_>>()
            });
        }
        if kept.len() > most && view.limit.is_none_or(|limit| limit > most) {
            table.notices.push(format!("The first {most} of {} are shown.", kept.len()));
        }
        kept.truncate(view.limit.unwrap_or(most).min(most));
        if let Some(group) = &view.group_by {
            // Within a group they keep the view's order.
            let value = |path: &&str| value_or_null(&mut evaluator, &group.property, path);
            let values: Vec<Value> = kept.iter().map(value).collect();
            let mut rows: Vec<(&str, Value)> = kept.into_iter().zip(values).collect();
            rows.sort_by_cached_key(|(_, value)| value.place().directed(group.is_descending));
            let mut groups: Vec<Group> = Vec::new();
            for (at, (_, value)) in rows.iter().enumerate() {
                let title = value.shown();
                match groups.last_mut() {
                    Some(last) if last.title == title => last.rows.end = at + 1,
                    _ => groups.push(Group { title, rows: at..at + 1 }),
                }
            }
            table.groups = Some(groups);
            kept = rows.into_iter().map(|(path, _)| path).collect();
        }
        for path in &kept {
            let cells = table.columns.iter().map(|column| {
                let mut cell = Cell::of(value(&mut evaluator, &column.id, path));
                if matches!(&*column.id, "file.name" | "file.basename" | "file.path") {
                    cell.parts.iter_mut().for_each(|part| part.path = Some((*path).to_owned()));
                }
                cell
            });
            let cells = cells.collect();
            let image = view.image.as_ref().filter(|_| table.drawn == Drawn::Cards);
            let cover = image
                .and_then(|image| self.cover(&value_or_null(&mut evaluator, image, path), path));
            table.rows.push(TableRow { path: (*path).to_owned(), cells, cover });
        }
        if !view.summaries.is_empty() {
            let mut summaries = Vec::new();
            for column in &table.columns {
                let id = Base::canonical(&column.id);
                let asked = view.summaries.iter().find(|(of, _)| Base::canonical(of) == id);
                summaries.push(asked.map(|(_, name)| {
                    if !SUMMARIES.contains(&&**name) {
                        let notice = format!("The summary “{name}” isn't supported here.");
                        table.notices.push(notice);
                        return "not supported here".to_owned();
                    }
                    let values = kept.iter();
                    let values = values.map(|path| value_or_null(&mut evaluator, &column.id, path));
                    summary(name, &values.collect::<Vec<_>>())
                }));
            }
            table.summaries = summaries;
        }
        if !evaluator.unsupported().is_empty() {
            let names: Vec<&str> = evaluator.unsupported().iter().map(String::as_str).collect();
            let notice = "the cells that use it say so.";
            table.notices.push(format!("Not supported here: {} — {notice}", names.join(", ")));
        }
        table
    }

    /// The files the filters keep, in the Finder's order; the error when they
    /// can't be run at all.
    fn kept(
        &self,
        filters: &[&Filter],
        evaluator: &mut Evaluator<'_>,
        notices: &mut Vec<String>,
    ) -> Result<Vec<&str>, String> {
        let files = self.index.files().map(|(path, _)| path).filter(|path| (self.shows)(path));
        let mut kept = Vec::new();
        let mut errors: BTreeMap<String, usize> = BTreeMap::new();
        for path in files {
            let mut is_kept = Ok(true);
            for filter in filters {
                is_kept = matches(filter, evaluator, path);
                if is_kept != Ok(true) {
                    break;
                }
            }
            match is_kept {
                Ok(true) => kept.push(path),
                Ok(false) => {}
                Err(Failure::Unsupported(name)) => {
                    return Err(format!(
                        "This view's filter uses {name}, which isn't supported here — no rows are \
                         shown rather than wrong ones."
                    ));
                }
                Err(Failure::Invalid(message)) => *errors.entry(message).or_default() += 1,
            }
        }
        for (message, count) in errors {
            let files = if count == 1 { "file" } else { "files" };
            notices.push(format!(
                "The filter couldn't be run on {count} {files}, left out: {message}"
            ));
        }
        names::sort_paths(&mut kept);
        Ok(kept)
    }

    /// A card's picture, or colour. An address isn't loaded: opening a note
    /// tells no one.
    fn cover(&self, value: &Value, path: &str) -> Option<Cover> {
        let image = |path: &str| {
            let is_shown = (self.shows)(path) && Kind::of(path) == Kind::Image;
            is_shown.then(|| Cover::Image(path.to_owned()))
        };
        match value {
            Value::Link { path, .. } => image(path.as_deref()?),
            Value::File(path) => image(path),
            Value::List(items) => self.cover(items.first()?, path),
            Value::Text(text) => {
                let text = text.trim();
                if let Some(color @ Color::Hex(_)) = Color::parse(text) {
                    return Some(Cover::Color(color));
                }
                let lower = text.to_lowercase();
                if lower.starts_with("http://") || lower.starts_with("https://") {
                    return Some(Cover::Remote(text.to_owned()));
                }
                let link = text.strip_prefix('!').unwrap_or(text);
                let link = link.strip_prefix("[[").and_then(|it| it.strip_suffix("]]"));
                let link = link.unwrap_or(text).split('|').next().unwrap_or_default();
                image(self.index.resolver().resolve(link, path)?)
            }
            _ => None,
        }
    }
}

fn matches(filter: &Filter, evaluator: &mut Evaluator<'_>, path: &str) -> Result<bool, Failure> {
    // Up to the first that decides.
    let mut is_any = |filters: &[Filter], wanted: bool| {
        for filter in filters {
            if matches(filter, evaluator, path)? == wanted {
                return Ok(true);
            }
        }
        Ok(false)
    };
    match filter {
        Filter::Is(expression) => Ok(evaluator.evaluate(expression, &Row::new(path))?.is_true()),
        Filter::Invalid { problem, .. } => Err(Failure::Invalid(problem.clone())),
        Filter::All(filters) => is_any(filters, false).map(|is_any| !is_any),
        Filter::Any(filters) => is_any(filters, true),
        Filter::Not(filters) => is_any(filters, true).map(|is_any| !is_any),
    }
}

/// A column's value: `file.x`, `formula.x`, `note.x` or `x`.
fn value(evaluator: &mut Evaluator<'_>, id: &str, path: &str) -> Result<Value, Failure> {
    match id.split_once('.') {
        Some(("file", name)) => Ok(evaluator.field(name, path)),
        Some(("formula", name)) => evaluator.formula(name, path),
        Some(("note", name)) => Ok(evaluator.property(name, path)),
        Some(("this", name)) if evaluator.this().is_some() => {
            Ok(evaluator.this().map_or(Value::Null, |this| evaluator.field(name, this)))
        }
        _ => Ok(evaluator.property(id, path)),
    }
}

fn value_or_null(evaluator: &mut Evaluator<'_>, id: &str, path: &str) -> Value {
    value(evaluator, id, path).unwrap_or(Value::Null)
}

fn summary(name: &str, values: &[Value]) -> String {
    let count = |is: &dyn Fn(&Value) -> bool| values.iter().filter(|it| is(it)).count().to_string();
    let mut dates: Vec<&ZonedDateTime> = values
        .iter()
        .filter_map(|value| if let Value::Date { at, .. } = value { Some(at) } else { None })
        .collect();
    dates.sort_by_key(|at| at.timestamp());
    let day = |at: Option<&&ZonedDateTime>| {
        at.map(|at| Value::Date { at: (*at).clone(), has_time: true }.shown()).unwrap_or_default()
    };
    let mut numbers: Vec<f64> = values
        .iter()
        .filter_map(|value| if let Value::Number(it) = value { Some(*it) } else { None })
        .filter(|number| !number.is_nan())
        .collect();
    numbers.sort_by(f64::total_cmp);
    match name {
        "Earliest" => return day(dates.first()),
        "Latest" => return day(dates.last()),
        "Checked" => return count(&|value| *value == Value::Bool(true)),
        "Unchecked" => return count(&|value| *value == Value::Bool(false)),
        "Empty" => return count(&Value::is_empty),
        "Filled" => return count(&|value| !value.is_empty()),
        "Unique" => {
            let mut unique: Vec<&Value> = Vec::new();
            for value in values.iter().filter(|value| !value.is_empty()) {
                if !unique.iter().any(|it| it.equals(value)) {
                    unique.push(value);
                }
            }
            return unique.len().to_string();
        }
        "Range" if let ([first, ..], [.., last]) = (&*dates, &*dates) => {
            let apart = last.timestamp().as_millisecond() - first.timestamp().as_millisecond();
            let apart = Duration { months: 0, seconds: apart as f64 / 1000.0 };
            return Value::Duration(apart).shown();
        }
        _ => {}
    }
    let (Some(first), Some(last)) = (numbers.first(), numbers.last()) else {
        return String::new();
    };
    let all = numbers.len() as f64;
    let sum: f64 = numbers.iter().sum();
    let rounded = |number: f64| (number * 1000.0).round() / 1000.0;
    let middle = numbers.len() / 2;
    number_text(match name {
        "Sum" => sum,
        "Average" => rounded(sum / all),
        "Min" => *first,
        "Max" => *last,
        "Range" => last - first,
        "Median" if numbers.len() % 2 == 1 => numbers[middle],
        "Median" => f64::midpoint(numbers[middle - 1], numbers[middle]),
        // Stddev, which one number has none of.
        _ if numbers.len() == 1 => return String::new(),
        _ => {
            let apart = numbers.iter().map(|number| (number - sum / all).powi(2));
            rounded((apart.sum::<f64>() / all).sqrt())
        }
    })
}

impl Table {
    /// As an agent reads it: a line a row. `masked` takes the secrets out of
    /// what the notes say.
    pub fn text(&self, path: &str, masked: &dyn Fn(&str) -> String) -> String {
        use std::fmt::Write as _;
        let mut out = format!("# {path} — {} ({})\n", self.name, self.kind);
        if let Some(error) = &self.error {
            return out + "\n" + error;
        }
        let titles: Vec<&str> = self.columns.iter().map(|column| &*column.title).collect();
        let _ = writeln!(
            out,
            "{} of {} {} shown. Columns: {}",
            self.rows.len(),
            self.matched,
            if self.matched == 1 { "file" } else { "files" },
            titles.join(", ")
        );
        for notice in &self.notices {
            let _ = writeln!(out, "Note: {notice}");
        }
        for (at, row) in self.rows.iter().enumerate() {
            let group = self.groups.iter().flatten().find(|group| group.rows.start == at);
            if let Some(Group { title, .. }) = group {
                let title = if title.is_empty() { "(none)" } else { title };
                let _ = writeln!(out, "\n## {}", masked(title));
            }
            let cells = titles.iter().zip(&row.cells);
            let cells = cells.map(|(title, cell)| format!("{title}: {}", cell.text()));
            let cells = cells.collect::<Vec<_>>().join(" | ");
            let _ = writeln!(out, "- {} | {}", row.path, masked(&cells));
        }
        out
    }
}
