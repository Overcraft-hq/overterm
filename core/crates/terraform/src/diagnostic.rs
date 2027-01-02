//! What Terraform finds wrong, as `validate -json` and the streams say it: what it
//! is, where it stands, and the line of code. The values that a snippet has beside
//! its code, of every variable in it, are left where they stand.

use std::ops::Range;

use serde::Deserialize;
use serde_json::value::RawValue;
use unicode_segmentation::UnicodeSegmentation;

use crate::hidden::Hidden;
use crate::json::Json;
pub use crate::read::Error;
use crate::read::{Reader, is_known_format};

/// How much is kept of a detail and of a line of code, and of a name.
const LONGEST: usize = 16 * 1024;
const LONGEST_NAME: usize = 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    /// What it says of anything that isn't a warning, a word of a later version too.
    Error,
    Warning,
}

/// Where something stands in a file, both counted from 1.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Position {
    pub line: usize,
    /// In characters as a person counts them, `é` of two parts being one: as HCL does.
    pub column: usize,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Diagnostic {
    pub severity: Severity,
    pub summary: String,
    pub detail: String,
    /// As Terraform names it: from the folder it ran in.
    pub file: Option<String>,
    pub start: Option<Position>,
    pub end: Option<Position>,
    pub code: Option<String>,
    /// The resource an apply's error is about.
    pub address: Option<String>,
    pub own: Option<Own>,
}

/// A summary of terraform's own that is the same each time, by its source (1.17.3, and
/// OpenTofu's 1.10.0). It is told before anything in it is masked: a secret may be a word of
/// it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Own {
    Locked,
    /// It has let go of the lock last, and the state was saved before that.
    NotReleased,
    /// Right after an interrupt it tries to save the state, and once more at its end.
    NotSavedAtOnce,
    /// The state isn't where it belongs, and a second one says what became of it.
    NotSaved,
    /// It was written to `errored.tfstate` in the folder where terraform ran, or was
    /// printed: this is said after either.
    NotInTheBackend,
    /// Not even that file could be written, so the state was printed.
    NotInAFile,
    /// Nor printed.
    Lost,
    Overrides,
    OfAnotherState,
    Stale,
}

impl Own {
    const ALL: [Self; 10] = [
        Self::Locked,
        Self::NotReleased,
        Self::NotSavedAtOnce,
        Self::NotSaved,
        Self::NotInTheBackend,
        Self::NotInAFile,
        Self::Lost,
        Self::Overrides,
        Self::OfAnotherState,
        Self::Stale,
    ];

    pub fn text(self) -> &'static str {
        match self {
            Self::Locked => "Error acquiring the state lock",
            Self::NotReleased => "Error releasing the state lock",
            Self::NotSavedAtOnce => "Error saving current state",
            Self::NotSaved => "Failed to save state",
            Self::NotInTheBackend => "Failed to persist state to backend",
            Self::NotInAFile => "Failed to create local state file",
            Self::Lost => "Failed to serialize state",
            Self::Overrides => "Provider development overrides are in effect",
            Self::OfAnotherState => "Saved plan does not match the given state",
            Self::Stale => "Saved plan is stale",
        }
    }

    /// Whether the state isn't where it belongs once terraform has ended.
    pub fn is_unsaved(self) -> bool {
        matches!(self, Self::NotSaved | Self::NotInTheBackend | Self::NotInAFile | Self::Lost)
    }

    fn of(summary: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|own| own.text() == summary)
    }
}

impl Diagnostic {
    pub(crate) fn of(json: &Json, reader: &Reader) -> Self {
        let text = |json: Option<&Json>, most| {
            json.and_then(Json::text).map(|text| reader.cut(text, most)).filter(|it| !it.is_empty())
        };
        let position = |json: Option<&Json>| {
            let json = json?;
            let line = json.field("line")?.count()?;
            let column = json.field("column").and_then(Json::count).unwrap_or(1);
            Some(Position { line, column })
        };
        let range = json.field("range");
        let part = |name| range.and_then(|range| range.field(name));
        let is_warning = json.field("severity").and_then(Json::text) == Some("warning");
        let own = json.field("summary").and_then(Json::text).and_then(Own::of);
        let summary = own.map(|own| own.text().to_owned());
        Self {
            severity: if is_warning { Severity::Warning } else { Severity::Error },
            summary: summary
                .or_else(|| text(json.field("summary"), LONGEST_NAME))
                .unwrap_or_default(),
            detail: text(json.field("detail"), LONGEST).unwrap_or_default(),
            file: text(part("filename"), LONGEST_NAME),
            start: position(part("start")),
            end: position(part("end")),
            code: text(json.field("snippet").and_then(|it| it.field("code")), LONGEST),
            address: text(json.field("address"), LONGEST_NAME),
            own,
        }
    }

    /// What is said over its place.
    pub fn said(&self) -> String {
        match self.detail.is_empty() {
            true => self.summary.clone(),
            false => format!("{}: {}", self.summary, self.detail),
        }
    }

    /// Its place in `text`, in bytes and never outside of it: the file it was found
    /// in, or what became of it since. One without an end is one character long.
    pub fn range_in(&self, text: &str) -> Option<Range<usize>> {
        let start = offset(self.start?, text);
        let end = self.end.map_or(start, |end| offset(end, text));
        if end > start {
            return Some(start..end);
        }
        let one = text[start..].graphemes(true).next().unwrap_or_default();
        Some(start..start + one.len())
    }

    /// Whether the folder isn't set up, so that nothing can be said of its code: a
    /// provider or a module isn't there, no backend, another lock file.
    pub fn asks_for_init(&self) -> bool {
        const SUMMARIES: [&str; 9] = [
            "Backend initialization required",
            "Failed to load plugin schemas",
            "Inconsistent dependency lock file",
            "Missing required provider",
            "Missing required providers",
            "Module not installed",
            "Module source has changed",
            "Module version requirements have changed",
            "Required plugins are not installed",
        ];
        let is_told = ["terraform init", "tofu init"].iter().any(|it| self.detail.contains(it));
        self.severity == Severity::Error && (SUMMARIES.contains(&&*self.summary) || is_told)
    }
}

fn offset(position: Position, text: &str) -> usize {
    let Some(line) = position.line.checked_sub(1) else { return 0 };
    let start = match line {
        0 => 0,
        _ => match text.match_indices('\n').nth(line - 1) {
            Some((at, _)) => at + 1,
            None => return text.len(),
        },
    };
    let line = text[start..].split('\n').next().unwrap_or_default();
    let line = line.strip_suffix('\r').unwrap_or(line);
    let before = position.column.saturating_sub(1);
    start + line.grapheme_indices(true).nth(before).map_or(line.len(), |(at, _)| at)
}

/// What `terraform validate -json` says of a folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Validation {
    pub is_valid: bool,
    pub diagnostics: Vec<Diagnostic>,
    /// So many more are no diagnostics that this reads.
    pub unread: usize,
}

impl Validation {
    pub fn read(json: &[u8]) -> Result<Self, Error> {
        #[derive(Deserialize)]
        struct Whole<'a> {
            #[serde(borrow)]
            format_version: Option<&'a RawValue>,
            #[serde(borrow)]
            valid: Option<&'a RawValue>,
            #[serde(borrow)]
            diagnostics: Option<&'a RawValue>,
        }
        let whole: Whole = serde_json::from_slice(json)?;
        // Terraform 1.0 gave none yet.
        if whole.format_version.is_some() {
            is_known_format(whole.format_version)?;
        }
        let Ok(Json::Bool(is_valid)) = Json::of(whole.valid) else {
            return Err(Error::Part("answer, valid or not"));
        };
        let all: Vec<&RawValue> = match whole.diagnostics {
            Some(all) => Option::<Vec<&RawValue>>::deserialize(all)
                .map_err(|_| Error::Part("list of diagnostics"))?
                .unwrap_or_default(),
            None => Vec::new(),
        };
        let hidden = Hidden::default();
        let reader = Reader::new(&hidden);
        let read = |raw: &&RawValue| match Json::read(raw).ok()? {
            json @ Json::Object(_) => Some(Diagnostic::of(&json, &reader)),
            _ => None,
        };
        let diagnostics: Vec<Diagnostic> = all.iter().filter_map(read).collect();
        let unread = all.len() - diagnostics.len();
        Ok(Self { is_valid, diagnostics, unread })
    }

    pub fn count(&self, severity: Severity) -> usize {
        self.diagnostics.iter().filter(|it| it.severity == severity).count()
    }

    pub fn asks_for_init(&self) -> bool {
        self.diagnostics.iter().any(Diagnostic::asks_for_init)
    }
}
