//! `terraform test -json`'s own lines: its files, their runs and how each ended. The
//! plans and states that `-verbose` puts among them are left out by their kind.

use super::{LONGEST_NAME, Read, diagnosed};
use crate::diagnostic::Diagnostic;
use crate::json::Json;

/// How many files, and runs in one, are listed.
const MOST: usize = 2_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Pending,
    Pass,
    Fail,
    /// It couldn't be tried. Any word that this doesn't know is one of these.
    Error,
    Skip,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TestMessage {
    /// Every file and its runs, before any of them starts.
    Found(Vec<(String, Vec<String>)>),
    /// `progress` is Terraform's word: `starting`, `teardown`, `complete`.
    File {
        path: String,
        progress: String,
        status: Option<Status>,
    },
    Run {
        path: String,
        run: String,
        progress: String,
        status: Option<Status>,
    },
    Summary {
        status: Status,
        passed: usize,
        failed: usize,
        errored: usize,
        skipped: usize,
    },
    /// Of a file, or of one run in it.
    Diagnostic {
        path: Option<String>,
        run: Option<String>,
        diagnostic: Diagnostic,
    },
    /// Another kind, by its name alone.
    Other(String),
}

impl TestMessage {
    pub(super) fn of(kind: &str, line: Read) -> Self {
        let body = line.at(kind);
        match kind {
            "test_abstract" => Self::Found(found(body)),
            "test_file" => Self::File {
                path: body.name("path"),
                progress: body.name("progress"),
                status: Status::of(body),
            },
            "test_run" => Self::Run {
                path: body.name("path"),
                run: body.name("run"),
                progress: body.name("progress"),
                status: Status::of(body),
            },
            "test_summary" => Self::Summary {
                status: Status::of(body).unwrap_or(Status::Error),
                passed: body.count("passed"),
                failed: body.count("failed"),
                errored: body.count("errored"),
                skipped: body.count("skipped"),
            },
            "diagnostic" => Self::Diagnostic {
                path: line.text("@testfile", LONGEST_NAME),
                run: line.text("@testrun", LONGEST_NAME),
                diagnostic: line.diagnostic(),
            },
            _ => Self::Other(line.reader.cut(kind, LONGEST_NAME)),
        }
    }

    pub(super) fn said(&self) -> String {
        let of = |progress: &str, status: &Option<Status>| match status {
            Some(status) => status.said().to_owned(),
            None => progress.to_owned(),
        };
        match self {
            Self::Found(files) => {
                let runs: usize = files.iter().map(|(_, runs)| runs.len()).sum();
                let many = |count| if count == 1 { "" } else { "s" };
                let (some, more) = (many(files.len()), many(runs));
                format!("Found {} file{some} and {runs} run block{more}", files.len())
            }
            Self::File { path, progress, status } => format!("{path}… {}", of(progress, status)),
            Self::Run { path, run, progress, status } => {
                format!("{path}: run \"{run}\"… {}", of(progress, status))
            }
            Self::Summary { status, passed, failed, errored, skipped } => {
                let ended = if *status == Status::Pass { "Success" } else { "Failure" };
                let more = |count, what| match count {
                    0 => String::new(),
                    count => format!(", {count} {what}"),
                };
                let (errored, skipped) = (more(*errored, "errored"), more(*skipped, "skipped"));
                format!("{ended}! {passed} passed, {failed} failed{errored}{skipped}.")
            }
            Self::Diagnostic { path, run, diagnostic } => {
                let run = run.as_ref().map(|run| format!("run \"{run}\""));
                let place: Vec<&str> = path.iter().chain(&run).map(String::as_str).collect();
                match place.is_empty() {
                    true => diagnosed(diagnostic),
                    false => format!("{} ({})", diagnosed(diagnostic), place.join(" ")),
                }
            }
            Self::Other(kind) => kind.clone(),
        }
    }
}

impl Status {
    fn of(body: Read) -> Option<Self> {
        let status = body.json.field("status")?.text()?;
        Some(match status {
            "pending" => Self::Pending,
            "pass" => Self::Pass,
            "fail" => Self::Fail,
            "skip" => Self::Skip,
            _ => Self::Error,
        })
    }

    fn said(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Pass => "pass",
            Self::Fail => "fail",
            Self::Error => "error",
            Self::Skip => "skip",
        }
    }
}

fn found(body: Read) -> Vec<(String, Vec<String>)> {
    let Json::Object(files) = body.json else { return Vec::new() };
    let name = |text: &str| body.reader.cut(text, LONGEST_NAME);
    let runs = |runs: &Json| match runs {
        Json::List(runs) => runs.iter().take(MOST).filter_map(Json::text).map(name).collect(),
        _ => Vec::new(),
    };
    files.iter().take(MOST).map(|(path, list)| (name(&path.0), runs(list))).collect()
}
