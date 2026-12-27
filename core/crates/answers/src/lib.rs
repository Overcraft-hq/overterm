//! The answers Swift's tests wrote down, read for the Rust tests to give the
//! same (docs/rust-answers.md).
//!
//! A Swift test writes `Tests/Answers/<area>/<name>.jsonl`: a line a case,
//! `{"answer":…,"input":…}`. A Rust test loads the file and asks its own code
//! each input:
//!
//! ```no_run
//! # use serde_json::json;
//! overterm_answers::load("shell-line", "assignments").check(|input| {
//!     let word = overterm_answers::text(input, "word");
//!     json!(word.split_once('=').map(|(name, _)| name))
//! });
//! ```
//!
//! An answer meant to differ is written beside the file, in
//! `<name>.differs.jsonl`, a line a case: `{"input":…,"rust":…,"why":"…"}`.
//! One is held to what it says: Rust answering anything else fails, and so
//! does a difference that no longer is one, or that asks what Swift no
//! longer asks. When `main` comes into `rust` with a changed answer, the
//! file changes with it, and the Rust test fails until Rust answers the same.
//!
//! Readers of what comes from outside are also given the inputs garbled
//! ([`Answers::survives`]): they may answer anything but must not panic.

use std::collections::HashSet;
use std::fmt::Write as _;
use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};

use serde_json::Value;

/// One question Swift was asked, and what it answered.
#[derive(Clone, Debug, PartialEq)]
pub struct Case {
    /// Its line in the file, from 1.
    pub line: usize,
    pub input: Value,
    pub answer: Value,
}

/// An answer Rust gives on purpose that Swift doesn't, and why.
#[derive(Clone, Debug, PartialEq)]
pub struct Difference {
    /// Its line in the differences' file, from 1.
    pub line: usize,
    pub input: Value,
    pub rust: Value,
    pub why: String,
}

/// One file's cases and its differences.
#[derive(Clone, Debug)]
pub struct Answers {
    file: PathBuf,
    cases: Vec<Case>,
    differences: Vec<Difference>,
}

/// The checkout's `Tests/Answers`, from this crate's place in it.
pub fn folder() -> PathBuf {
    let crate_folder = Path::new(env!("CARGO_MANIFEST_DIR"));
    // core/crates/answers → the checkout.
    let checkout = crate_folder.ancestors().nth(3).unwrap_or(crate_folder);
    checkout.join("Tests").join("Answers")
}

/// `Tests/Answers/<area>/<name>.jsonl`. Panics, saying what is wrong, if it
/// can't be read: a missing file is a Swift test that never wrote it.
pub fn load(area: &str, name: &str) -> Answers {
    match load_from(&folder(), area, name) {
        Ok(answers) => answers,
        Err(problem) => panic!("{problem}"),
    }
}

/// [`load`], from another folder.
pub fn load_from(folder: &Path, area: &str, name: &str) -> Result<Answers, String> {
    for part in [area, name] {
        if part.is_empty()
            || !part.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        {
            return Err(format!(
                "{part:?}: an area and a name are lowercase letters, digits and dashes"
            ));
        }
    }
    let file = folder.join(area).join(format!("{name}.jsonl"));
    let text = std::fs::read_to_string(&file).map_err(|error| {
        format!(
            "{}: {error}. Its Swift test writes it, run with OVERTERM_ANSWERS=write.",
            file.display()
        )
    })?;
    let mut cases = Vec::new();
    let mut inputs = HashSet::new();
    for (line, object) in objects(&file, &text)? {
        let (Some(input), Some(answer)) = (object.get("input"), object.get("answer")) else {
            return Err(format!("{}:{line}: a case has an input and an answer", file.display()));
        };
        if !inputs.insert(input.to_string()) {
            return Err(format!("{}:{line}: {input} is asked twice", file.display()));
        }
        cases.push(Case { line, input: input.clone(), answer: answer.clone() });
    }
    let differs = folder.join(area).join(format!("{name}.differs.jsonl"));
    let mut differences = Vec::new();
    if let Ok(text) = std::fs::read_to_string(&differs) {
        let mut seen = HashSet::new();
        for (line, object) in objects(&differs, &text)? {
            let (Some(input), Some(rust), Some(why)) = (
                object.get("input"),
                object.get("rust"),
                object.get("why").and_then(Value::as_str),
            ) else {
                return Err(format!(
                    "{}:{line}: a difference has an input, Rust's answer and why",
                    differs.display()
                ));
            };
            if why.trim().is_empty() {
                return Err(format!("{}:{line}: a difference says why", differs.display()));
            }
            if !seen.insert(input.to_string()) {
                return Err(format!("{}:{line}: {input} differs twice", differs.display()));
            }
            differences.push(Difference {
                line,
                input: input.clone(),
                rust: rust.clone(),
                why: why.to_owned(),
            });
        }
    }
    Ok(Answers { file, cases, differences })
}

/// A line of a file: its number and its object.
type Line = (usize, serde_json::Map<String, Value>);

/// Each non-empty line of `text` as a JSON object, with its line number.
fn objects(file: &Path, text: &str) -> Result<Vec<Line>, String> {
    let mut out = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if line.trim().is_empty() {
            continue;
        }
        match serde_json::from_str::<Value>(line) {
            Ok(Value::Object(object)) => out.push((index + 1, object)),
            Ok(_) => return Err(format!("{}:{}: not an object", file.display(), index + 1)),
            Err(error) => return Err(format!("{}:{}: {error}", file.display(), index + 1)),
        }
    }
    Ok(out)
}

impl Answers {
    /// Swift's cases, in the file's order.
    pub fn cases(&self) -> &[Case] {
        &self.cases
    }

    /// The differences meant.
    pub fn differences(&self) -> &[Difference] {
        &self.differences
    }

    /// The cases alone, every written difference left out: for a second
    /// implementation held to Swift exactly, where the one the differences
    /// were written for isn't.
    pub fn exactly(&self) -> Answers {
        Answers { file: self.file.clone(), cases: self.cases.clone(), differences: Vec::new() }
    }

    /// Asks `answer` every case, and panics with every answer that isn't
    /// Swift's or a difference written down.
    pub fn check(&self, answer: impl Fn(&Value) -> Value) {
        if let Err(report) = self.compare(answer) {
            panic!("{report}");
        }
    }

    /// [`Answers::check`], with the parts of an answer that can't be the same
    /// on both sides (a system's own error text) taken out of Swift's answer
    /// and Rust's alike by `normalize`. Say at the call what it takes out and why.
    pub fn check_normalized(
        &self,
        normalize: impl Fn(Value) -> Value,
        answer: impl Fn(&Value) -> Value,
    ) {
        let normalized = Answers {
            file: self.file.clone(),
            cases: self
                .cases
                .iter()
                .map(|case| Case {
                    line: case.line,
                    input: case.input.clone(),
                    answer: normalize(case.answer.clone()),
                })
                .collect(),
            differences: self.differences.clone(),
        };
        normalized.check(|input| normalize(answer(input)));
    }

    /// [`Answers::check`]'s judgement: how many cases answered as a written
    /// difference says, or the report.
    pub fn compare(&self, answer: impl Fn(&Value) -> Value) -> Result<usize, String> {
        let mut wrong = Vec::new();
        let mut used = 0;
        let mut asked = HashSet::new();
        for case in &self.cases {
            asked.insert(case.input.to_string());
            let rust = answer(&case.input);
            let meant = self.differences.iter().find(|it| it.input == case.input);
            match meant {
                Some(difference) if rust == case.answer => wrong.push(format!(
                    "line {}: Rust now answers as Swift; the difference at line {} of the .differs file can go\n  input: {}",
                    case.line, difference.line, case.input
                )),
                Some(difference) if rust == difference.rust => used += 1,
                Some(difference) => wrong.push(format!(
                    "line {}: neither Swift's answer nor the difference's (line {})\n  input: {}\n  swift: {}\n  meant: {}\n  rust:  {}",
                    case.line, difference.line, case.input, case.answer, difference.rust, rust
                )),
                None if rust == case.answer => {}
                None => wrong.push(format!(
                    "line {}\n  input: {}\n  swift: {}\n  rust:  {}",
                    case.line, case.input, case.answer, rust
                )),
            }
        }
        for difference in &self.differences {
            if !asked.contains(&difference.input.to_string()) {
                wrong.push(format!(
                    "the difference at line {} asks what Swift no longer asks: {}",
                    difference.line, difference.input
                ));
            }
        }
        if wrong.is_empty() {
            return Ok(used);
        }
        let mut report = format!(
            "{}: {} of {} cases don't answer as Swift does\n",
            self.file.display(),
            wrong.len(),
            self.cases.len()
        );
        // Twelve, or every one with OVERTERM_ANSWERS_ALL set.
        let shown =
            if std::env::var_os("OVERTERM_ANSWERS_ALL").is_some() { usize::MAX } else { 12 };
        for item in wrong.iter().take(shown) {
            let _ = writeln!(report, "{item}");
        }
        if wrong.len() > shown {
            let _ = writeln!(
                report,
                "…and {} more (OVERTERM_ANSWERS_ALL=1 shows them all)",
                wrong.len() - shown
            );
        }
        report.push_str(
            "If Rust is meant to answer otherwise, write the case to the .differs.jsonl file beside it with why (docs/rust-answers.md).",
        );
        Err(report)
    }

    /// Gives `read` each case's `field`, garbled `rounds` times, and panics
    /// with the first inputs it panicked on. What it answers doesn't matter:
    /// a reader of what comes from outside must answer, never fall over.
    ///
    /// The garbling is the same every run; `OVERTERM_GARBLE_SEED` changes it.
    pub fn survives<T>(&self, field: &str, rounds: usize, read: impl Fn(&str) -> T) {
        let base = std::env::var("OVERTERM_GARBLE_SEED")
            .ok()
            .and_then(|it| it.parse::<u64>().ok())
            .unwrap_or(0x0a5e);
        let mut fallen = Vec::new();
        for case in &self.cases {
            let Some(text) = case.input.get(field).and_then(Value::as_str) else { continue };
            for round in 0..rounds {
                let seed = base ^ ((case.line as u64) << 32) ^ round as u64;
                let garbled = garble(text, seed);
                if panic::catch_unwind(AssertUnwindSafe(|| read(&garbled))).is_err() {
                    fallen.push(format!(
                        "line {} round {round} (seed {seed}): {garbled:?}",
                        case.line
                    ));
                }
            }
        }
        if !fallen.is_empty() {
            panic!(
                "{}: {} garbled inputs made the reader panic\n{}",
                self.file.display(),
                fallen.len(),
                fallen.iter().take(8).cloned().collect::<Vec<_>>().join("\n")
            );
        }
    }
}

/// `input[field]` as text. Panics, naming the field, if it isn't one.
pub fn text<'a>(input: &'a Value, field: &str) -> &'a str {
    input
        .get(field)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("no text {field:?} in {input}"))
}

/// `input[field]` as a list of texts. Panics, naming the field, if it isn't one.
pub fn texts(input: &Value, field: &str) -> Vec<String> {
    let Some(items) = input.get(field).and_then(Value::as_array) else {
        panic!("no list {field:?} in {input}")
    };
    items
        .iter()
        .map(|it| it.as_str().unwrap_or_else(|| panic!("{it} in {field:?} isn't text")).to_owned())
        .collect()
}

/// What a reader of others' text trips on: quotes, escapes, separators,
/// what is never valid, and the starts of what masking looks for.
const PIECES: &[&str] = &[
    "'",
    "\"",
    "\\",
    "\0",
    "\n",
    "\r\n",
    "\t",
    " ",
    "\u{FFFD}",
    "é",
    "🙂",
    "\u{202E}",
    "://",
    "@",
    ":",
    "=",
    "/",
    "?",
    "#",
    "%",
    "$",
    "${",
    "`",
    "|",
    "&&",
    ";",
    "(",
    ")",
    "{",
    "}",
    "[",
    "]",
    "-",
    "--",
    "\x1b[",
    "-----BEGIN ",
    "@@ ",
    "\0\0",
    "0",
    "-1",
    "99999999999999999999",
];

/// `text` changed at a few places, the same way for the same seed: a piece
/// cut, doubled or swapped, something of [`PIECES`] put in, or the end cut.
/// Always text: it is changed a character at a time.
pub fn garble(text: &str, seed: u64) -> String {
    let mut random = Random(seed);
    let mut chars: Vec<char> = text.chars().collect();
    let changes = 1 + random.below(4);
    for _ in 0..changes {
        let len = chars.len();
        let at = random.below(len + 1);
        match random.below(6) {
            0 if len > 0 => {
                let end = (at + 1 + random.below(8)).min(len);
                let _ = chars.drain(at.min(len)..end);
            }
            1 if len > 0 => {
                let start = at.min(len - 1);
                let end = (start + 1 + random.below(16)).min(len);
                let piece: Vec<char> = chars[start..end].to_vec();
                let _ = chars.splice(end..end, piece);
            }
            2 if len > 1 => {
                let other = random.below(len);
                chars.swap(at.min(len - 1), other);
            }
            3 => chars.truncate(at),
            _ => {
                let piece = PIECES[random.below(PIECES.len())];
                let _ = chars.splice(at..at, piece.chars());
            }
        }
    }
    chars.into_iter().collect()
}

/// SplitMix64: small, and the same everywhere.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// A number below `n`, or 0 when `n` is 0.
    fn below(&mut self, n: usize) -> usize {
        match n {
            0 => 0,
            n => (self.next() % n as u64) as usize,
        }
    }
}

#[cfg(test)]
mod tests;
