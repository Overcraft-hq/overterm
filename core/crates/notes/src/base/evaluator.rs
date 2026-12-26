//! A filter or a formula run on a file.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::time::SystemTime;

use jiff::{Timestamp, ZonedDateTime};
use overterm_text::{Cancel, Finder, Query, Rope};
use unicode_segmentation::UnicodeSegmentation;

use super::expression::{Expression, Operator};
use super::value::{DAY, Duration, Value, moved, number_of};
use crate::index::Index;
use crate::yaml::Value as Yaml;
use crate::{dates, names};

/// Why there is no value. A function Obsidian has and Overterm hasn't is
/// apart from a mistake, to say so.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    /// Its name: `html()`.
    Unsupported(String),
    /// For a person.
    Invalid(String),
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported(name) => write!(f, "{name} isn't supported here."),
            Self::Invalid(message) => f.write_str(message),
        }
    }
}

impl std::error::Error for Failure {}

type Result<T> = std::result::Result<T, Failure>;

fn invalid<T>(message: impl Into<String>) -> Result<T> {
    Err(Failure::Invalid(message.into()))
}

/// The file an expression is run on, and what a list's function calls each of
/// its items.
#[derive(Debug, Clone)]
pub struct Row<'a> {
    path: &'a str,
    value: Option<Value>,
    index: Option<usize>,
    acc: Option<Value>,
}

impl<'a> Row<'a> {
    pub fn new(path: &'a str) -> Self {
        Self { path, value: None, index: None, acc: None }
    }

    fn local(&self, name: &str) -> Option<Value> {
        match name {
            "value" => self.value.clone(),
            "index" => self.index.map(|index| Value::Number(index as f64)),
            "acc" => self.acc.clone(),
            _ => None,
        }
    }

    fn has(&self, name: &str) -> bool {
        match name {
            "value" => self.value.is_some(),
            "index" => self.index.is_some(),
            "acc" => self.acc.is_some(),
            _ => false,
        }
    }
}

/// How much one base may do: a formula over lists of lists could go on for
/// hours. A vault of ten thousand notes asks for a hundredth of it.
const STEPS: usize = 50_000_000;
/// How large and how deep a value may grow, in items and letters.
const LARGEST: usize = 200_000;
const DEEPEST: usize = 64;
/// Values within values, and formulas within formulas.
const DEEPEST_CALL: usize = 200;

pub struct Evaluator<'a> {
    index: &'a Index,
    this: Option<&'a str>,
    now: ZonedDateTime,
    shows: &'a dyn Fn(&str) -> bool,
    formulas: HashMap<&'a str, std::result::Result<Expression, String>>,
    /// The formulas of the file they were last run on.
    done: HashMap<&'a str, Result<Value>>,
    done_for: String,
    running: HashSet<&'a str>,
    patterns: HashMap<(String, String), Option<Finder>>,
    unsupported: BTreeSet<String>,
    depth: usize,
    steps: usize,
}

impl<'a> Evaluator<'a> {
    /// `this` is the file the base shows in, `shows` which files may be named:
    /// an agent's open folders. `now` says the person's time zone, too.
    pub fn new(
        index: &'a Index,
        this: Option<&'a str>,
        now: ZonedDateTime,
        formulas: &'a [(String, String)],
        shows: &'a dyn Fn(&str) -> bool,
    ) -> Self {
        let formulas =
            formulas.iter().map(|(name, text)| (&**name, Expression::parse(text))).collect();
        Self {
            index,
            this,
            now,
            shows,
            formulas,
            done: HashMap::new(),
            done_for: String::new(),
            running: HashSet::new(),
            patterns: HashMap::new(),
            unsupported: BTreeSet::new(),
            depth: 0,
            steps: 0,
        }
    }

    pub fn this(&self) -> Option<&'a str> {
        self.this
    }

    /// Functions that were asked for and aren't here.
    pub fn unsupported(&self) -> &BTreeSet<String> {
        &self.unsupported
    }

    fn spend(&mut self, steps: usize) -> Result<()> {
        self.steps = self.steps.saturating_add(steps);
        if self.steps > STEPS { invalid("The base takes too long to run.") } else { Ok(()) }
    }

    /// `value`, when it isn't too large to keep.
    fn made(&mut self, value: Value) -> Result<Value> {
        fn size(value: &Value, depth: usize, size_so_far: &mut usize) -> bool {
            let mut each = |value: &Value| size(value, depth + 1, size_so_far);
            let (is_within, own) = match value {
                Value::List(items) => (items.iter().all(&mut each), items.len()),
                Value::Map(pairs) => (pairs.iter().all(|(_, value)| each(value)), pairs.len()),
                Value::Text(text) => (true, text.len()),
                _ => (true, 1),
            };
            *size_so_far = size_so_far.saturating_add(own);
            is_within && depth <= DEEPEST && *size_so_far <= LARGEST
        }
        let mut whole = 0;
        let is_within = size(&value, 0, &mut whole);
        self.spend(whole / 16)?;
        if is_within { Ok(value) } else { invalid("The value grows too large.") }
    }

    // Properties and fields

    /// A property of a file: a wikilink as a link, a date's text as a date.
    pub fn property(&self, name: &str, path: &str) -> Value {
        let note = self.index.note(path).filter(|_| (self.shows)(path));
        note.and_then(|note| note.property(name)).map_or(Value::Null, |it| self.typed(it, path))
    }

    fn typed(&self, value: &Yaml, path: &str) -> Value {
        match value {
            Yaml::Null => Value::Null,
            Yaml::Bool(is_true) => Value::Bool(*is_true),
            Yaml::Integer(number) => Value::Number(*number as f64),
            Yaml::Number(number) => Value::Number(*number),
            Yaml::List(items) => Value::List(items.iter().map(|it| self.typed(it, path)).collect()),
            Yaml::Map(pairs) => {
                let pairs = pairs.iter().map(|(name, it)| (name.clone(), self.typed(it, path)));
                Value::Map(pairs.collect())
            }
            Yaml::Text(text) => {
                let link = unbracketed(text.trim()).filter(|_| text.trim().len() > 4);
                let link = link.filter(|link| !link.contains("[[") && !link.contains("]]"));
                match link {
                    Some(link) => self.link(link, path, None),
                    None => Value::date(text, self.now.time_zone())
                        .unwrap_or_else(|| Value::Text(text.clone())),
                }
            }
        }
    }

    /// `Target#heading|Shown`, from `path`, to the file Obsidian says.
    fn link(&self, text: &str, path: &str, shown: Option<String>) -> Value {
        let (target, alias) = text.split_once('|').map_or((text, None), |(it, to)| (it, Some(to)));
        let target = target.split('#').next().unwrap_or_default().trim();
        self.link_to(target, self.index.resolver().resolve(target, path).map(|it| &**it), {
            shown.or_else(|| alias.map(str::to_owned))
        })
    }

    fn link_to(&self, target: &str, path: Option<&str>, shown: Option<String>) -> Value {
        match path {
            // Its name would say that it is there.
            Some(path) if !(self.shows)(path) => {
                Value::Link { path: None, target: "a note not open to agents".to_owned(), shown }
            }
            _ => Value::Link { path: path.map(str::to_owned), target: target.to_owned(), shown },
        }
    }

    /// What a file says of itself, `mtime`; any other name is its property's.
    pub fn field(&self, name: &str, path: &str) -> Value {
        let text = |text: &str| Value::Text(text.to_owned());
        let time = |at: SystemTime| {
            let at = Timestamp::try_from(at).ok().filter(|at| *at != Timestamp::UNIX_EPOCH);
            at.map_or(Value::Null, |at| Value::Date {
                at: at.to_zoned_datetime(self.now.time_zone().clone()),
                has_time: true,
            })
        };
        let facts = self.index.facts(path);
        let note = self.index.note(path).filter(|_| (self.shows)(path));
        match name {
            "file" => Value::File(path.to_owned()),
            "name" => text(names::name(path)),
            "basename" => text(names::stem(path)),
            "path" => text(path),
            "folder" => match names::folder(path) {
                "" => text("/"),
                folder => text(folder),
            },
            "ext" => Value::Text(names::extension(path)),
            "size" => {
                let size = facts.and_then(|facts| facts.size);
                size.map_or(Value::Null, |size| Value::Number(size as f64))
            }
            "ctime" => facts.and_then(|facts| facts.created).map_or(Value::Null, time),
            "mtime" => facts.map_or(Value::Null, |facts| time(facts.modified)),
            "tags" => {
                let tags = note.map(|note| note.all_tags()).unwrap_or_default();
                Value::List(tags.iter().map(|tag| Value::Text(format!("#{tag}"))).collect())
            }
            "links" => Value::List(self.links(path, false)),
            "embeds" => Value::List(self.links(path, true)),
            "backlinks" => {
                let sources = self.index.linking(path).filter(|source| (self.shows)(source));
                let mut sources: Vec<&str> = sources.filter(|source| *source != path).collect();
                names::sort_paths(&mut sources);
                let sources = sources.into_iter();
                Value::List(
                    sources.map(|it| self.link_to(names::stem(it), Some(it), None)).collect(),
                )
            }
            "properties" => note.map_or(Value::Map(Vec::new()), |note| {
                let pairs = note.properties.iter();
                Value::Map(pairs.map(|(name, it)| (name.clone(), self.typed(it, path))).collect())
            }),
            _ => self.property(name, path),
        }
    }

    fn links(&self, path: &str, embeds: bool) -> Vec<Value> {
        if !(self.shows)(path) {
            return Vec::new();
        }
        let links = self.index.links(path);
        links
            .filter(|(link, _)| link.is_embed == embeds && !link.target.is_empty())
            .map(|(link, to)| self.link_to(&link.target, to, link.alias.clone()))
            .collect()
    }

    fn links_to(&self, path: &str, to: &str) -> bool {
        (self.shows)(path) && self.index.links(path).any(|(_, target)| target == Some(to))
    }

    // Expressions

    pub fn evaluate(&mut self, expression: &Expression, row: &Row<'_>) -> Result<Value> {
        self.spend(1)?;
        if self.depth == DEEPEST_CALL {
            return invalid("The expression nests too deep.");
        }
        self.depth += 1;
        let value = self.value(expression, row);
        self.depth -= 1;
        value
    }

    fn value(&mut self, expression: &Expression, row: &Row<'_>) -> Result<Value> {
        let named = |it: &Expression, name: &str| matches!(it, Expression::Name(it) if it == name && !row.has(name));
        match expression {
            Expression::Value(value) => {
                if let Value::Regex { pattern, flags } = value {
                    self.finder(pattern, flags)?;
                }
                Ok(value.clone())
            }
            Expression::List(items) => {
                let items: Result<_> = items.iter().map(|item| self.evaluate(item, row)).collect();
                self.made(Value::List(items?))
            }
            Expression::Name(name) => self.name(name, row),
            Expression::Member(of, name) if named(of, "formula") => self.formula(name, row.path),
            Expression::Member(of, name) if named(of, "note") => Ok(self.property(name, row.path)),
            Expression::Member(of, name) => {
                let of = self.evaluate(of, row)?;
                Ok(self.member(&of, name))
            }
            Expression::Index(of, place) => {
                let place = self.evaluate(place, row)?;
                if named(of, "formula") {
                    return self.formula(&place.shown(), row.path);
                }
                if named(of, "note") {
                    return Ok(self.property(&place.shown(), row.path));
                }
                let of = self.evaluate(of, row)?;
                Ok(self.at(&of, &place))
            }
            Expression::Call(of, arguments) => match &**of {
                Expression::Name(name) => self.function(name, arguments, row),
                Expression::Member(of, name) => self.method(of, name, arguments, row),
                _ => invalid("Only a function or a method can be called."),
            },
            Expression::Not(it) => Ok(Value::Bool(!self.evaluate(it, row)?.is_true())),
            Expression::Minus(it) => match self.evaluate(it, row)? {
                Value::Number(number) => Ok(Value::Number(-number)),
                Value::Duration(Duration { months, seconds }) => {
                    Ok(Value::Duration(Duration { months: -months, seconds: -seconds }))
                }
                Value::Null => Ok(Value::Null),
                other => invalid(format!("A {} can't be negative.", other.kind())),
            },
            Expression::Binary(operator, one, other) => {
                let one = self.evaluate(one, row)?;
                match operator {
                    Operator::And if !one.is_true() => return Ok(one),
                    Operator::Or if one.is_true() => return Ok(one),
                    _ => {}
                }
                let other = self.evaluate(other, row)?;
                self.binary(*operator, one, other)
            }
        }
    }

    fn name(&mut self, name: &str, row: &Row<'_>) -> Result<Value> {
        if let Some(local) = row.local(name) {
            return Ok(local);
        }
        match name {
            "file" => Ok(Value::File(row.path.to_owned())),
            "this" => Ok(self.this.map_or(Value::Null, |this| Value::File(this.to_owned()))),
            "note" => Ok(self.field("properties", row.path)),
            "formula" => {
                let mut names: Vec<&str> = self.formulas.keys().copied().collect();
                names.sort_unstable();
                let values: Result<_> = names
                    .into_iter()
                    .map(|name| Ok((name.to_owned(), self.formula(name, row.path)?)))
                    .collect();
                self.made(Value::Map(values?))
            }
            _ => Ok(self.property(name, row.path)),
        }
    }

    /// `formula.name` of a file: worked out once, and never through itself.
    pub fn formula(&mut self, name: &str, path: &str) -> Result<Value> {
        let Some((&name, expression)) = self.formulas.get_key_value(name) else {
            return invalid(format!("There's no formula “{name}”."));
        };
        let expression = match expression {
            Ok(expression) => expression.clone(),
            Err(problem) => return invalid(format!("formula.{name}: {problem}")),
        };
        if self.done_for != path {
            path.clone_into(&mut self.done_for);
            self.done.clear();
        }
        if let Some(done) = self.done.get(name) {
            return done.clone();
        }
        if !self.running.insert(name) {
            return invalid(format!("formula.{name} refers to itself."));
        }
        // It sees the file, and not a list's items around it.
        let value = self.evaluate(&expression, &Row::new(path));
        self.running.remove(name);
        self.done.insert(name, value.clone());
        value
    }

    fn member(&self, value: &Value, name: &str) -> Value {
        let number = |number: i64| Value::Number(number as f64);
        match value {
            Value::File(path) => self.field(name, path),
            Value::Map(pairs) => {
                let pair = pairs.iter().find(|(key, _)| key == name);
                pair.map_or(Value::Null, |(_, value)| value.clone())
            }
            Value::Link { path: Some(path), .. } if name == "file" => Value::File(path.clone()),
            Value::Date { at, .. } => match name {
                "year" => number(at.year().into()),
                "month" => number(at.month().into()),
                "day" => number(at.day().into()),
                "hour" => number(at.hour().into()),
                "minute" => number(at.minute().into()),
                "second" => number(at.second().into()),
                "millisecond" => number(at.millisecond().into()),
                _ => Value::Null,
            },
            Value::Text(text) if name == "length" => number(text.graphemes(true).count() as i64),
            Value::List(items) if name == "length" => number(items.len() as i64),
            _ => Value::Null,
        }
    }

    fn at(&self, value: &Value, place: &Value) -> Value {
        let at = match place {
            Value::Number(at) if at.fract() == 0.0 && *at >= 0.0 => Some(*at as usize),
            _ => None,
        };
        match value {
            Value::List(items) => at.and_then(|at| items.get(at)).cloned(),
            Value::Text(text) => at
                .and_then(|at| text.graphemes(true).nth(at))
                .map(|letter| Value::Text(letter.to_owned())),
            Value::Map(_) | Value::File(_) => Some(self.member(value, &place.shown())),
            _ => None,
        }
        .unwrap_or(Value::Null)
    }

    // Operators

    fn binary(&mut self, operator: Operator, one: Value, other: Value) -> Result<Value> {
        let order = |is: fn(std::cmp::Ordering) -> bool| {
            Ok(Value::Bool(one.compared(&other).is_some_and(is)))
        };
        match operator {
            Operator::And | Operator::Or => Ok(other),
            Operator::Equal => Ok(Value::Bool(one.equals(&other))),
            Operator::NotEqual => Ok(Value::Bool(!one.equals(&other))),
            Operator::Less => order(std::cmp::Ordering::is_lt),
            Operator::LessOrEqual => order(std::cmp::Ordering::is_le),
            Operator::Greater => order(std::cmp::Ordering::is_gt),
            Operator::GreaterOrEqual => order(std::cmp::Ordering::is_ge),
            Operator::Add => self.sum(one, other, 1.0),
            Operator::Subtract => self.sum(one, other, -1.0),
            Operator::Multiply | Operator::Divide | Operator::Remainder => match (one, other) {
                (Value::Null, _) | (_, Value::Null) => Ok(Value::Null),
                (Value::Number(one), Value::Number(other)) => Ok(match operator {
                    Operator::Multiply => Value::Number(one * other),
                    // Nothing rather than infinity.
                    _ if other == 0.0 => Value::Null,
                    Operator::Divide => Value::Number(one / other),
                    _ => Value::Number(one % other),
                }),
                (Value::Duration(Duration { months, seconds }), Value::Number(by))
                    if operator != Operator::Remainder =>
                {
                    let by = if operator == Operator::Multiply { by } else { by.recip() };
                    let months = months as f64 * by;
                    if !by.is_finite() || months.abs() >= 1e7 {
                        return Ok(Value::Null);
                    }
                    let months = months.round() as i64;
                    Ok(Value::Duration(Duration { months, seconds: seconds * by }))
                }
                (one, other) => {
                    let sign = match operator {
                        Operator::Multiply => "*",
                        Operator::Divide => "/",
                        _ => "%",
                    };
                    undefined(&one, sign, &other)
                }
            },
        }
    }

    fn sum(&mut self, one: Value, other: Value, sign: f64) -> Result<Value> {
        let is_sum = sign > 0.0;
        match (one, other) {
            (Value::Number(one), Value::Number(other)) => Ok(Value::Number(one + sign * other)),
            (Value::Date { at, has_time }, other) => {
                if !is_sum && let Some((other, _)) = other.day(at.time_zone()) {
                    let apart =
                        at.timestamp().as_millisecond() - other.timestamp().as_millisecond();
                    let seconds = apart as f64 / 1000.0;
                    return Ok(Value::Duration(Duration { months: 0, seconds }));
                }
                let by = match other.duration() {
                    Some(by) => by,
                    None if other == Value::Null => return Ok(Value::Null),
                    None => return invalid("A date takes a duration: date + \"1d\"."),
                };
                let Some(at) = moved(&at, by, sign) else {
                    return invalid("The date is out of the calendar.");
                };
                Ok(Value::Date { at, has_time: has_time || by.seconds % DAY != 0.0 })
            }
            (Value::Duration(one), other) if other.duration().is_some() => {
                let other = other.duration().unwrap_or(Duration { months: 0, seconds: 0.0 });
                let months = one.months.saturating_add(other.months.saturating_mul(sign as i64));
                let seconds = one.seconds + sign * other.seconds;
                Ok(Value::Duration(Duration { months, seconds }))
            }
            (Value::List(mut one), Value::List(other)) if is_sum => {
                one.extend(other);
                self.made(Value::List(one))
            }
            (Value::Null, Value::Text(text)) | (Value::Text(text), Value::Null) if is_sum => {
                Ok(Value::Text(text))
            }
            (Value::Null, _) | (_, Value::Null) => Ok(Value::Null),
            (one @ Value::Text(_), other) | (one, other @ Value::Text(_)) if is_sum => {
                self.made(Value::Text(one.shown() + &other.shown()))
            }
            (one, other) => undefined(&one, if is_sum { "+" } else { "-" }, &other),
        }
    }

    // Functions

    fn arguments(&mut self, arguments: &[Expression], row: &Row<'_>) -> Result<Vec<Value>> {
        arguments.iter().map(|argument| self.evaluate(argument, row)).collect()
    }

    fn not_here<T>(&mut self, name: &str) -> Result<T> {
        let name = format!("{name}()");
        self.unsupported.insert(name.clone());
        Err(Failure::Unsupported(name))
    }

    fn function(&mut self, name: &str, given: &[Expression], row: &Row<'_>) -> Result<Value> {
        if name == "if" {
            let [condition, then, rest @ ..] = given else {
                return invalid("if() takes a condition and a value.");
            };
            return if self.evaluate(condition, row)?.is_true() {
                self.evaluate(then, row)
            } else {
                rest.first().map_or(Ok(Value::Null), |other| self.evaluate(other, row))
            };
        }
        let zone = self.now.time_zone().clone();
        let mut given = self.arguments(given, row)?.into_iter();
        let first = given.next().unwrap_or(Value::Null);
        Ok(match (name, first) {
            ("now", _) => Value::Date { at: self.now.clone(), has_time: true },
            ("today", _) => day_of(&self.now)?,
            ("date", date @ Value::Date { .. }) => date,
            ("date", Value::Text(text)) if Value::date(&text, &zone).is_some() => {
                Value::date(&text, &zone).unwrap_or(Value::Null)
            }
            ("date", _) => return invalid("date() takes YYYY-MM-DD or YYYY-MM-DD HH:mm:ss."),
            ("duration", first) => match first.duration() {
                Some(duration) => Value::Duration(duration),
                None => return invalid("duration() takes \"1d\", \"2 hours\"…"),
            },
            ("number", Value::Null) => Value::Null,
            ("number", number @ Value::Number(_)) => number,
            ("number", Value::Bool(is_true)) => Value::Number(f64::from(u8::from(is_true))),
            ("number", Value::Date { at, .. }) => {
                Value::Number(at.timestamp().as_millisecond() as f64)
            }
            ("number", Value::Text(text)) => match number_of(&text) {
                Some(number) => Value::Number(number),
                None => return invalid(format!("“{text}” isn't a number.")),
            },
            ("number", other) => return invalid(format!("A {} isn't a number.", other.kind())),
            ("list", Value::Null) => Value::List(Vec::new()),
            ("list", list @ Value::List(_)) => list,
            ("list", one) => Value::List(vec![one]),
            ("link", first) => {
                let shown = given.next().map(|shown| shown.shown());
                match first {
                    Value::File(path) => Value::Link {
                        target: names::stem(&path).to_owned(),
                        path: Some(path),
                        shown,
                    },
                    Value::Link { path, target, shown: old } => {
                        Value::Link { path, target, shown: shown.or(old) }
                    }
                    Value::Text(url) if is_url(&url) => Value::Text(url),
                    Value::Text(text) => {
                        self.link(unbracketed(&text).unwrap_or(&text), row.path, shown)
                    }
                    _ => Value::Null,
                }
            }
            ("file", file @ Value::File(_)) => file,
            ("file", first) => self.file(&first, row.path).map_or(Value::Null, Value::File),
            ("max" | "min", first) => {
                let numbers = std::iter::once(first).chain(given).filter_map(|value| match value {
                    Value::Number(number) => Some(number),
                    _ => None,
                });
                let pick = if name == "max" { f64::max } else { f64::min };
                numbers.reduce(pick).map_or(Value::Null, Value::Number)
            }
            ("escapeHTML", first) => {
                let mut out = String::new();
                for char in first.shown().chars() {
                    match char {
                        '&' => out.push_str("&amp;"),
                        '<' => out.push_str("&lt;"),
                        '>' => out.push_str("&gt;"),
                        '"' => out.push_str("&quot;"),
                        '\'' => out.push_str("&#39;"),
                        char => out.push(char),
                    }
                }
                Value::Text(out)
            }
            _ => return self.not_here(name),
        })
    }

    /// The file a value names, from `path`.
    fn file(&self, value: &Value, path: &str) -> Option<String> {
        match value {
            Value::File(path) => Some(path.clone()),
            Value::Link { path, .. } => path.clone(),
            Value::Text(text) => match self.link(unbracketed(text).unwrap_or(text), path, None) {
                Value::Link { path, .. } => path,
                _ => None,
            },
            _ => None,
        }
    }

    fn method(
        &mut self,
        of: &Expression,
        name: &str,
        given: &[Expression],
        row: &Row<'_>,
    ) -> Result<Value> {
        let of = self.evaluate(of, row)?;
        let of = match (of, name) {
            (Value::List(items), "filter" | "map" | "reduce") => {
                return self.each(items, name, given, row);
            }
            (of, _) => of,
        };
        let given = self.arguments(given, row)?;
        match name {
            "isTruthy" => return Ok(Value::Bool(of.is_true())),
            "isType" => {
                let kind = given.first().map(Value::shown).unwrap_or_default();
                return Ok(Value::Bool(kind.eq_ignore_ascii_case(of.kind())));
            }
            "toString" => return Ok(Value::Text(of.shown())),
            "isEmpty" => return Ok(Value::Bool(of.is_empty())),
            _ if !METHODS.contains(&name) => return self.not_here(name),
            _ => {}
        }
        let kind = of.kind();
        let done = match of {
            Value::Null => Some(Value::Null),
            Value::Text(text) => {
                let day = matches!(name, "date" | "format" | "time" | "relative")
                    .then(|| Value::date(&text, self.now.time_zone()))
                    .flatten();
                match day {
                    Some(Value::Date { at, .. }) => self.date_method(name, &at, &given)?,
                    _ => self.text_method(name, &text, &given)?,
                }
            }
            // A link is its words to these.
            Value::Link { path, target, .. } => match name {
                "asFile" => Some(path.map_or(Value::Null, Value::File)),
                "linksTo" => {
                    let to = given.first().and_then(|to| self.file(to, row.path));
                    let is_linked =
                        path.zip(to).is_some_and(|(path, to)| self.links_to(&path, &to));
                    Some(Value::Bool(is_linked))
                }
                _ => self.text_method(name, &target, &given)?,
            },
            Value::Date { at, .. } => self.date_method(name, &at, &given)?,
            Value::Number(number) => number_method(name, number, &given)?,
            Value::List(items) => self.list_method(name, items, &given)?,
            Value::File(path) => self.file_method(name, &path, &given),
            Value::Map(pairs) => match name {
                "keys" => {
                    Some(Value::List(pairs.into_iter().map(|it| Value::Text(it.0)).collect()))
                }
                "values" => Some(Value::List(pairs.into_iter().map(|it| it.1).collect())),
                _ => None,
            },
            Value::Regex { pattern, flags } if name == "matches" => {
                let text = Rope::from(given.first().map(Value::shown).unwrap_or_default());
                self.spend(text.len() / 16)?;
                let finder = self.finder(&pattern, &flags)?;
                let is_found = finder
                    .as_ref()
                    .is_none_or(|it| it.find_next(&text, 0, &Cancel::default()).is_some());
                Some(Value::Bool(is_found))
            }
            _ => None,
        };
        done.map_or_else(|| invalid(format!("{name}() isn't a method of a {kind}.")), Ok)
    }

    /// An expression of each item: `value`, its place `index`, and what the
    /// last one gave, `acc`.
    fn each(
        &mut self,
        items: Vec<Value>,
        name: &str,
        given: &[Expression],
        row: &Row<'_>,
    ) -> Result<Value> {
        let Some(body) = given.first() else {
            return invalid(format!("{name}() takes an expression of value."));
        };
        let mut row = row.clone();
        if name == "reduce" {
            let start = given.get(1).map_or(Ok(Value::Null), |start| self.evaluate(start, &row));
            row.acc = Some(start?);
        }
        let mut out = Vec::new();
        for (at, item) in items.into_iter().enumerate() {
            row.index = Some(at);
            row.value = Some(item);
            let value = self.evaluate(body, &row)?;
            match name {
                "map" => out.push(value),
                "filter" if value.is_true() => out.extend(row.value.take()),
                "filter" => {}
                _ => row.acc = Some(value),
            }
        }
        if name == "reduce" {
            Ok(row.acc.unwrap_or(Value::Null))
        } else {
            self.made(Value::List(out))
        }
    }

    /// None for a pattern that is empty: it is found everywhere.
    fn finder(&mut self, pattern: &str, flags: &str) -> Result<Option<Finder>> {
        let key = (pattern.to_owned(), flags.to_owned());
        if !self.patterns.contains_key(&key) {
            // As JavaScript has it, and not as an editor's lines do: `^` is
            // where the text begins.
            let mut signs = String::new();
            signs.extend(['i', 's'].into_iter().filter(|flag| flags.contains(*flag)));
            let signs = signs + if flags.contains('m') { "m-R" } else { "-mR" };
            // A `/` is written `\/` between slashes.
            let query = Query {
                text: format!("(?{signs}:{})", pattern.replace("\\/", "/")),
                regex: true,
                match_case: true,
                whole_word: false,
            };
            let finder = if pattern.is_empty() { Ok(None) } else { Finder::new(&query) };
            let Ok(finder) = finder else {
                return invalid(format!("/{pattern}/ isn't a regular expression."));
            };
            self.patterns.insert(key.clone(), finder);
        }
        Ok(self.patterns.get(&key).cloned().flatten())
    }

    fn text_method(&mut self, name: &str, text: &str, given: &[Value]) -> Result<Option<Value>> {
        let words: Vec<String> = given.iter().map(Value::shown).collect();
        let first = words.first().map(String::as_str).unwrap_or_default();
        self.spend(text.len() / 16)?;
        let has = |word: &String| text.contains(&**word);
        Ok(Some(match name {
            "contains" => Value::Bool(text.contains(first)),
            "containsAll" => Value::Bool(words.iter().all(has)),
            "containsAny" => Value::Bool(words.iter().any(has)),
            "startsWith" => Value::Bool(text.starts_with(first)),
            "endsWith" => Value::Bool(text.ends_with(first)),
            "lower" => Value::Text(text.to_lowercase()),
            "title" => Value::Text(titled(text)),
            "trim" => Value::Text(text.trim().to_owned()),
            "reverse" => Value::Text(text.graphemes(true).rev().collect()),
            "repeat" => {
                let count = whole(given.first())?.unwrap_or(0);
                match usize::try_from(count) {
                    Ok(count) if count.saturating_mul(text.len().max(1)) <= LARGEST => {
                        self.spend(count)?;
                        Value::Text(text.repeat(count))
                    }
                    _ => return invalid("repeat() would make too long a text."),
                }
            }
            "slice" => {
                let letters: Vec<&str> = text.graphemes(true).collect();
                Value::Text(letters[part(letters.len(), given)?].concat())
            }
            "split" => {
                let mut parts: Vec<String> = match given.first() {
                    None => vec![text.to_owned()],
                    Some(Value::Regex { pattern, flags }) => {
                        let finder = self.finder(pattern, flags)?;
                        let rope = Rope::from(text);
                        let found = finder.map(|finder| {
                            finder.find_all(&rope, 0..text.len(), usize::MAX, &Cancel::default())
                        });
                        let mut parts = Vec::new();
                        let mut from = 0;
                        let places = found.map(|found| found.matches).unwrap_or_default();
                        for place in places.into_iter().filter(|place| !place.is_empty()) {
                            parts.push(text[from..place.start].to_owned());
                            from = place.end;
                        }
                        parts.push(text[from..].to_owned());
                        parts
                    }
                    Some(_) if first.is_empty() => {
                        text.graphemes(true).map(str::to_owned).collect()
                    }
                    Some(_) => text.split(first).map(str::to_owned).collect(),
                };
                if let Some(most) = whole(given.get(1))?.and_then(|most| usize::try_from(most).ok())
                {
                    parts.truncate(most);
                }
                let list = Value::List(parts.into_iter().map(Value::Text).collect());
                self.made(list)?
            }
            "replace" => {
                let [what, with, ..] = given else {
                    return invalid("replace() takes a pattern and its replacement.");
                };
                let with = with.shown();
                let replaced = if let Value::Regex { pattern, flags } = what {
                    let rope = Rope::from(text);
                    let cancel = Cancel::default();
                    let finder = self.finder(pattern, flags)?;
                    let mut changes = finder
                        .and_then(|it| it.replace_all(&rope, 0..text.len(), &with, &cancel))
                        .unwrap_or_default();
                    if !flags.contains('g') {
                        changes.truncate(1);
                    }
                    let mut out = String::new();
                    let mut from = 0;
                    for change in changes {
                        out.push_str(&text[from..change.range.start]);
                        out.push_str(&change.text);
                        from = change.range.end;
                    }
                    out + &text[from..]
                } else if first.is_empty() {
                    text.to_owned()
                } else {
                    let longer = with.len().saturating_mul(text.matches(first).count());
                    if longer > LARGEST {
                        return invalid("The value grows too large.");
                    }
                    text.replace(first, &with)
                };
                self.made(Value::Text(replaced))?
            }
            _ => return Ok(None),
        }))
    }

    fn date_method(
        &self,
        name: &str,
        at: &ZonedDateTime,
        given: &[Value],
    ) -> Result<Option<Value>> {
        Ok(Some(match name {
            "date" => day_of(at)?,
            "format" => {
                let format = given.first().map(Value::shown);
                Value::Text(dates::moment(at, format.as_deref().unwrap_or("YYYY-MM-DD")))
            }
            "time" => Value::Text(at.strftime("%H:%M:%S").to_string()),
            "relative" => Value::Text(from_now(at, &self.now)),
            _ => return Ok(None),
        }))
    }

    fn list_method(
        &mut self,
        name: &str,
        items: Vec<Value>,
        given: &[Value],
    ) -> Result<Option<Value>> {
        self.spend(items.len().saturating_mul(given.len().max(1)))?;
        let has = |wanted: &Value| items.iter().any(|item| item.equals(wanted));
        Ok(Some(match name {
            "contains" => Value::Bool(has(given.first().unwrap_or(&Value::Null))),
            "containsAll" => Value::Bool(given.iter().all(has)),
            "containsAny" => Value::Bool(given.iter().any(has)),
            "join" => {
                let between = given.first().map_or_else(|| ",".to_owned(), Value::shown);
                if between.len().saturating_mul(items.len()) > LARGEST {
                    return invalid("The value grows too large.");
                }
                let words: Vec<String> = items.iter().map(Value::shown).collect();
                self.made(Value::Text(words.join(&between)))?
            }
            "reverse" => Value::List(items.into_iter().rev().collect()),
            "slice" => Value::List(items[part(items.len(), given)?].to_vec()),
            "sort" => {
                let mut items = items;
                items.sort_by_cached_key(Value::place);
                Value::List(items)
            }
            "unique" => {
                let mut out: Vec<Value> = Vec::new();
                for item in items {
                    self.spend(out.len())?;
                    if !out.iter().any(|it| it.equals(&item)) {
                        out.push(item);
                    }
                }
                Value::List(out)
            }
            "flat" => {
                let flat = items.into_iter().flat_map(|item| match item {
                    Value::List(inner) => inner,
                    one => vec![one],
                });
                Value::List(flat.collect())
            }
            _ => return Ok(None),
        }))
    }

    fn file_method(&self, name: &str, path: &str, given: &[Value]) -> Option<Value> {
        let first = given.first().map(Value::shown).unwrap_or_default();
        let note = self.index.note(path).filter(|_| (self.shows)(path));
        Some(match name {
            "asLink" => {
                let shown = given.first().map(Value::shown);
                self.link_to(names::stem(path), Some(path), shown)
            }
            "hasProperty" => Value::Bool(note.is_some_and(|note| note.property(&first).is_some())),
            "hasTag" => {
                let tags = note.map(|note| note.all_tags()).unwrap_or_default();
                Value::Bool(given.iter().any(|wanted| {
                    let wanted = names::key(wanted.shown().trim_start_matches('#'));
                    let is_in = |tag: &&str| names::is_within(&names::key(tag), &wanted);
                    !wanted.is_empty() && tags.iter().any(is_in)
                }))
            }
            "inFolder" => {
                let folder = names::key(first.trim_matches('/'));
                let path = names::key(path);
                Value::Bool(
                    folder.is_empty() || (path != folder && names::is_within(&path, &folder)),
                )
            }
            "hasLink" => {
                let to = given.first().and_then(|to| self.file(to, path));
                Value::Bool(to.is_some_and(|to| self.links_to(path, &to)))
            }
            _ => return None,
        })
    }
}

/// The documented methods that are here; any other is said to be missing.
const METHODS: &[&str] = &[
    "abs",
    "asFile",
    "asLink",
    "ceil",
    "contains",
    "containsAll",
    "containsAny",
    "date",
    "endsWith",
    "filter",
    "flat",
    "floor",
    "format",
    "hasLink",
    "hasProperty",
    "hasTag",
    "inFolder",
    "join",
    "keys",
    "linksTo",
    "lower",
    "map",
    "matches",
    "reduce",
    "relative",
    "repeat",
    "replace",
    "reverse",
    "round",
    "slice",
    "sort",
    "split",
    "startsWith",
    "time",
    "title",
    "toFixed",
    "trim",
    "unique",
    "values",
];

fn undefined<T>(one: &Value, sign: &str, other: &Value) -> Result<T> {
    invalid(format!("{} {sign} {} isn't defined.", one.kind(), other.kind()))
}

fn unbracketed(text: &str) -> Option<&str> {
    text.strip_prefix("[[")?.strip_suffix("]]")
}

fn is_url(text: &str) -> bool {
    text.starts_with("http://") || text.starts_with("https://")
}

fn day_of(at: &ZonedDateTime) -> Result<Value> {
    match at.start_of_day() {
        Ok(at) => Ok(Value::Date { at, has_time: false }),
        Err(_) => invalid("The date is out of the calendar."),
    }
}

fn number_method(name: &str, number: f64, given: &[Value]) -> Result<Option<Value>> {
    let digits = |most: i64| whole(given.first()).map(|it| it.unwrap_or(0).clamp(0, most) as usize);
    Ok(Some(match name {
        "abs" => Value::Number(number.abs()),
        "ceil" => Value::Number(number.ceil()),
        "floor" => Value::Number(number.floor()),
        "round" => {
            let scale = 10f64.powi(digits(15)? as i32);
            Value::Number((number * scale).round() / scale)
        }
        "toFixed" => Value::Text(format!("{number:.*}", digits(20)?)),
        _ => return Ok(None),
    }))
}

fn whole(value: Option<&Value>) -> Result<Option<i64>> {
    match value {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Number(number)) if number.abs() < 1e9 => Ok(Some(*number as i64)),
        Some(other) => invalid(format!("A whole number is wanted, not {}.", other.shown())),
    }
}

/// The places `slice(from, to)` means of `count`: below nothing they count
/// from the end.
fn part(count: usize, given: &[Value]) -> Result<std::ops::Range<usize>> {
    let place = |at: i64| match usize::try_from(at) {
        Ok(at) => at.min(count),
        Err(_) => count.saturating_sub(at.unsigned_abs() as usize),
    };
    let from = whole(given.first())?.map_or(0, place);
    let to = whole(given.get(1))?.map_or(count, place);
    Ok(from.min(to)..to)
}

/// Each word with a capital.
fn titled(text: &str) -> String {
    let words = text.split_word_bounds();
    words.map(|word| super::file::capitalized(&word.to_lowercase())).collect()
}

/// `3 days ago`, `in 2 hours`.
fn from_now(at: &ZonedDateTime, now: &ZonedDateTime) -> String {
    let apart =
        (at.timestamp().as_millisecond() - now.timestamp().as_millisecond()) as f64 / 1000.0;
    let units = [
        ("year", 365.25 * DAY),
        ("month", 30.4375 * DAY),
        ("week", 7.0 * DAY),
        ("day", DAY),
        ("hour", 3600.0),
        ("minute", 60.0),
        ("second", 1.0),
    ];
    let unit = units.into_iter().find(|(_, size)| apart.abs() >= *size).unwrap_or(units[6]);
    let count = (apart.abs() / unit.1).trunc();
    let plural = if count == 1.0 { "" } else { "s" };
    if apart > 0.0 {
        format!("in {count} {}{plural}", unit.0)
    } else {
        format!("{count} {}{plural} ago", unit.0)
    }
}
