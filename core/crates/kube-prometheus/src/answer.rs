//! What Prometheus answers, and what stands between here and it says in its place.

use std::collections::BTreeMap;
use std::fmt;

use overterm_kube_rows::json::{self, Given, Key, Take};
use overterm_masking::excerpt;
use serde::de::{DeserializeSeed, MapAccess, SeqAccess};
use serde_json::value::RawValue;

use crate::service::TIMEOUT;

/// One line of an answer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Series {
    pub labels: BTreeMap<String, String>,
    /// Each with its time, in milliseconds since 1970. What was no number is left out.
    pub points: Vec<(i64, f64)>,
}

impl Series {
    /// A label's value; empty where there is no such label, as Prometheus has it.
    pub fn label(&self, name: &str) -> &str {
        self.labels.get(name).map_or("", |value| value)
    }

    /// The newest point.
    pub fn last(&self) -> Option<f64> {
        self.points.last().map(|(_, value)| *value)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Answer {
    pub series: Vec<Series>,
    /// What is to be said beside it: that it is only a part, say.
    pub notes: Vec<String>,
}

impl Answer {
    /// What a query says that is one number.
    pub fn number(&self) -> Option<f64> {
        self.series.first()?.last()
    }

    /// The series of one part of a [`union`](crate::query::union).
    pub fn part<'a>(&'a self, part: &'a str) -> impl Iterator<Item = &'a Series> {
        self.series.iter().filter(move |series| series.label(crate::query::PART) == part)
    }
}

/// Why there is no answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub kind: Failed,
    /// In a sentence.
    pub why: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failed {
    /// It took longer than it may.
    Slow,
    /// Prometheus wouldn't have the query: it is worth telling us of.
    Refused,
    /// It couldn't be worked out.
    Unworkable,
    /// It only passes on what it scrapes, and has nothing to ask.
    Agent,
    /// Something answers where it should be, and it isn't Prometheus.
    NotThere,
    /// There is no such Service, or nothing behind it.
    NoService,
    /// This person may not reach a Service through the API server, or the Service wants a
    /// sign-in of its own.
    Forbidden,
    /// Our own proxy lets through only two paths, and this was none of them.
    Filtered,
    /// It asks to be left alone for so many seconds, if it says how many.
    Busy(Option<u32>),
    Other,
}

impl fmt::Display for Failure {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        f.write_str(&self.why)
    }
}

impl std::error::Error for Failure {}

impl Failure {
    pub(crate) fn new(kind: Failed, why: impl Into<String>) -> Self {
        Self { kind, why: why.into() }
    }

    pub(crate) fn slow() -> Self {
        let why = format!("Prometheus took longer than {TIMEOUT} s. Pick a shorter range.");
        Self::new(Failed::Slow, why)
    }
}

/// How much is read of an answer: series, points of each, the newest, and bytes.
pub const SERIES: usize = 2_000;
const POINTS: usize = 2_000;
pub const LONGEST: usize = 8 << 20;
/// How many notes are kept, and the characters of one.
const NOTES: usize = 3;
const NOTE: usize = 253;
/// The longest pause that is heeded.
pub(crate) const PAUSE: u32 = 300;
/// Labels of one series, and the characters of one. Nobody has as many.
const LABELS: usize = 100;
const LABEL: usize = 4_096;

#[derive(Default)]
struct Body {
    kind: Option<String>,
    message: Option<String>,
    status: Option<String>,
    error_type: Option<String>,
    error: Option<String>,
    warnings: Vec<String>,
    infos: Vec<String>,
    data: Data,
}

#[derive(Default)]
struct Data {
    result_type: String,
    has_result: bool,
    series: Vec<Series>,
    /// Those too that aren't kept.
    count: usize,
    /// Series that have only histograms, which are no lines.
    histograms: usize,
    /// A result that is one number, before it is known to be one.
    pair: Vec<Box<RawValue>>,
}

impl<'de> Take<'de> for &mut Body {
    fn object<A: MapAccess<'de>>(self, mut object: A) -> Result<(), A::Error> {
        while let Some(Key(key)) = object.next_key()? {
            match &*key {
                "kind" => self.kind = json::owned(&mut object, 100)?,
                "message" => self.message = json::owned(&mut object, 4_096)?,
                "status" => self.status = json::owned(&mut object, 100)?,
                "errorType" => self.error_type = json::owned(&mut object, 100)?,
                "error" => self.error = json::owned(&mut object, 4_096)?,
                "warnings" => object.next_value_seed(Given(Texts(&mut self.warnings)))?,
                "infos" => object.next_value_seed(Given(Texts(&mut self.infos)))?,
                "data" => object.next_value_seed(Given(&mut self.data))?,
                _ => json::skip(&mut object)?,
            }
        }
        Ok(())
    }
}

struct Texts<'a>(&'a mut Vec<String>);

impl<'de> Take<'de> for Texts<'_> {
    fn list<A: SeqAccess<'de>>(self, mut list: A) -> Result<(), A::Error> {
        while let Some(raw) = list.next_element::<&RawValue>()? {
            if self.0.len() < NOTES {
                self.0.extend(json::text(raw).map(|text| text.into_owned()));
            }
        }
        Ok(())
    }
}

impl<'de> Take<'de> for &mut Data {
    fn object<A: MapAccess<'de>>(self, mut object: A) -> Result<(), A::Error> {
        while let Some(Key(key)) = object.next_key()? {
            match &*key {
                "resultType" => {
                    self.result_type = json::owned(&mut object, 100)?.unwrap_or_default();
                }
                "result" => object.next_value_seed(Given(Results(self)))?,
                _ => json::skip(&mut object)?,
            }
        }
        Ok(())
    }
}

struct Results<'a>(&'a mut Data);

impl<'de> Take<'de> for Results<'_> {
    fn list<A: SeqAccess<'de>>(self, mut list: A) -> Result<(), A::Error> {
        self.0.has_result = true;
        while let Some(raw) = list.next_element::<&RawValue>()? {
            if !raw.get().starts_with('{') {
                if self.0.pair.len() < 2 {
                    self.0.pair.push(raw.to_owned());
                }
                continue;
            }
            self.0.count += 1;
            let mut one = One::default();
            // It was read once, so it is read again without a fault.
            let _ = Given(&mut one).deserialize(&mut serde_json::Deserializer::from_str(raw.get()));
            if one.is_histogram && !one.has_points {
                self.0.histograms += 1;
            } else if self.0.series.len() < SERIES {
                self.0.series.push(one.series);
            }
        }
        Ok(())
    }
}

#[derive(Default)]
struct One {
    series: Series,
    has_points: bool,
    is_histogram: bool,
}

impl<'de> Take<'de> for &mut One {
    fn object<A: MapAccess<'de>>(self, mut object: A) -> Result<(), A::Error> {
        while let Some(Key(key)) = object.next_key()? {
            match &*key {
                "metric" => object.next_value_seed(Given(Labels(&mut self.series.labels)))?,
                "values" => object.next_value_seed(Given(Points(self)))?,
                "value" => {
                    let raw: &RawValue = object.next_value()?;
                    self.has_points = true;
                    self.series.points = point(raw.get()).into_iter().collect();
                }
                "histogram" | "histograms" => {
                    self.is_histogram = true;
                    json::skip(&mut object)?;
                }
                _ => json::skip(&mut object)?,
            }
        }
        Ok(())
    }
}

struct Labels<'a>(&'a mut BTreeMap<String, String>);

impl<'de> Take<'de> for Labels<'_> {
    fn object<A: MapAccess<'de>>(self, mut object: A) -> Result<(), A::Error> {
        while let Some(Key(key)) = object.next_key()? {
            let value = json::owned(&mut object, LABEL)?;
            if let Some(value) = value.filter(|_| self.0.len() < LABELS) {
                // Whoever wrote the metric may have put an address into it, with its password.
                self.0.insert(key.into_owned(), excerpt(&value, LABEL));
            }
        }
        Ok(())
    }
}

struct Points<'a>(&'a mut One);

impl<'de> Take<'de> for Points<'_> {
    fn list<A: SeqAccess<'de>>(self, mut list: A) -> Result<(), A::Error> {
        let points = &mut self.0.series.points;
        while let Some(raw) = list.next_element::<&RawValue>()? {
            self.0.has_points = true;
            points.extend(point(raw.get()));
            if points.len() >= 2 * POINTS {
                points.drain(..POINTS);
            }
        }
        points.drain(..points.len().saturating_sub(POINTS));
        Ok(())
    }
}

/// `[1800000000.123,"0.25"]`. `None` for what is no number: `NaN` and `+Inf` are none that
/// could be drawn.
fn point(raw: &str) -> Option<(i64, f64)> {
    let (at, value) = raw.trim().strip_prefix('[')?.strip_suffix(']')?.split_once(',')?;
    let at: f64 = at.trim().parse().ok()?;
    let value: f64 = value.trim().strip_prefix('"')?.strip_suffix('"')?.parse().ok()?;
    let is_one = at.is_finite() && at.abs() < 1e12 && value.is_finite();
    is_one.then(|| ((at * 1_000.0).round() as i64, value))
}

impl Answer {
    /// Reads an HTTP answer: its code, its `Retry-After`, its body.
    pub fn read(code: u16, retry_after: Option<&str>, body: &[u8]) -> Result<Self, Failure> {
        // A date, a fraction or a number out of this world is as good as none.
        let pause = retry_after.and_then(|text| text.trim().parse::<u32>().ok());
        let pause = pause.map(|pause| pause.min(PAUSE));
        // A 503 that asks for no pause is a server that is down.
        let is_busy = code == 429 || code == 503 && pause.is_some();
        let kind = match code {
            _ if is_busy => Failed::Busy(pause),
            404 => Failed::NotThere,
            422 => Failed::Unworkable,
            _ => Failed::Other,
        };
        let busy = || {
            let when = match pause {
                Some(pause) => format!("asked again in {pause} s"),
                None => "asked again at the next refresh".into(),
            };
            Failure::new(kind, format!("Prometheus is busy (HTTP {code}); {when}."))
        };
        if body.len() > LONGEST {
            let (is, most) = (body.len() >> 20, LONGEST >> 20);
            let why = format!("Prometheus' answer is too long: {is} MB, and {most} are read.");
            return Err(Failure::new(Failed::Other, why));
        }
        let mut read = Body::default();
        let is_json = {
            let mut from = serde_json::Deserializer::from_slice(body);
            body.trim_ascii_start().starts_with(b"{")
                && Given(&mut read).deserialize(&mut from).is_ok()
        };
        if is_busy {
            return Err(busy());
        }
        if code == 401 && read.kind.as_deref() != Some("Status") {
            let why = "This Prometheus wants a sign-in of its own (401), and Overterm has none \
                       for it.";
            return Err(Failure::new(Failed::Forbidden, why));
        }
        if !is_json {
            let text = excerpt(&String::from_utf8_lossy(&body[..body.len().min(1_024)]), 160);
            // `kubectl proxy` says so of a path that it doesn't let through.
            if code == 403 && text.trim() == "Forbidden" {
                let why = "Overterm's own proxy refused this path.";
                return Err(Failure::new(Failed::Filtered, why));
            }
            let why = match (code, &*text) {
                (200, _) => "Prometheus' answer isn't JSON.".into(),
                (_, "") => format!("Prometheus answered {code}."),
                _ => format!("Prometheus answered {code}: {text}"),
            };
            return Err(Failure::new(kind, why));
        }
        if read.kind.as_deref() == Some("Status") {
            // The API server's own: there is no such Service, or it may not be reached.
            let kind = match code {
                401 | 403 => Failed::Forbidden,
                404 => Failed::NoService,
                _ => kind,
            };
            let said = read.message.map(|said| excerpt(&said, NOTE));
            let said = said.unwrap_or_else(|| "no reason given".into());
            let why = format!("The API server answered {code} for the Service: {said}");
            return Err(Failure::new(kind, why));
        }
        if read.status.as_deref() != Some("success") {
            return Err(read.failed(code, kind));
        }
        read.data.answer(read.warnings, read.infos)
    }
}

impl Body {
    fn failed(self, code: u16, kind: Failed) -> Failure {
        let of = self.error_type.unwrap_or_default();
        let said = self.error.map(|error| excerpt(error.trim(), NOTE));
        let said = said.unwrap_or_else(|| format!("HTTP {code}"));
        let is_agents = said.to_ascii_lowercase().contains("agent");
        match &*of {
            "timeout" => Failure::slow(),
            "bad_data" => {
                let end = if said.ends_with('.') { "" } else { "." };
                let why = format!("Prometheus refused the query: {said}{end}");
                Failure::new(Failed::Refused, why)
            }
            // `unavailable with Prometheus Agent`.
            of if is_agents && (of == "unavailable" || code == 422) => {
                Failure::new(Failed::Agent, format!("Prometheus: {said}"))
            }
            "" => Failure::new(kind, format!("Prometheus: {said}")),
            of => Failure::new(kind, format!("Prometheus: {}: {said}", excerpt(of, 40))),
        }
    }
}

impl Data {
    fn answer(self, warnings: Vec<String>, infos: Vec<String>) -> Result<Answer, Failure> {
        if !self.has_result {
            let why = "Prometheus' answer has no result.";
            return Err(Failure::new(Failed::Other, why));
        }
        let mut notes: Vec<_> =
            warnings.into_iter().map(|warning| format!("Partial answer: {warning}")).collect();
        notes.extend(infos.into_iter().map(|info| format!("Prometheus notes: {info}")));
        let series = match &*self.result_type {
            "scalar" => {
                let raw: Vec<_> = self.pair.iter().map(|raw| raw.get()).collect();
                let points = point(&format!("[{}]", raw.join(","))).into_iter().collect();
                vec![Series { labels: BTreeMap::new(), points }]
            }
            "string" => Vec::new(),
            _ => self.series,
        };
        if self.histograms > 0 {
            let count = self.histograms;
            notes.push(format!("{count} native histograms left out: only numbers are drawn."));
        }
        let count = self.count - self.histograms;
        if count > SERIES {
            notes.push(format!("Prometheus answered {count} series; the first {SERIES} are read."));
        }
        notes.truncate(NOTES);
        let notes = notes.iter().map(|note| excerpt(note, NOTE)).collect();
        Ok(Answer { series, notes })
    }
}

#[cfg(test)]
mod tests;
