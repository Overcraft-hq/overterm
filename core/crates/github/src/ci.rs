//! A branch's CI gone red while a tab has its checkout (Swift's `CIFailure`):
//! the tab's mark, the Inbox's card, what an agent is asked to fix; and a
//! failed job's log as the pane shows it (`CILog`).

use std::collections::HashSet;

use unicode_segmentation::UnicodeSegmentation;

use crate::pull_request::{Check, Summary};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Failure {
    pub number: i64,
    pub title: String,
    pub branch: String,
    /// The commit the failed run was of.
    pub head: Option<String>,
    pub failing: Vec<Check>,
    /// A push since: the new run's checks are still going.
    pub rerunning: bool,
}

/// What one poll says against the last.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Change {
    /// Nothing to say.
    None,
    /// Newly red, or red for other checks: mark and say.
    Failed(Failure),
    /// Still red after a push, the new run going: the card says so.
    Rerunning(Failure),
    /// Green again, or the pull request is gone: the mark and card go.
    Recovered,
}

impl Failure {
    /// "CI failed: Lint", "CI failed: Lint and 2 more".
    pub fn note(&self) -> String {
        let said = match self.failing.as_slice() {
            [] => "a check".to_owned(),
            [one] => one.name.clone(),
            [first, rest @ ..] => format!("{} and {} more", first.name, rest.len()),
        };
        format!("CI failed: {said}{}", if self.rerunning { " — running again" } else { "" })
    }

    /// What one poll says against the last, for a branch's pull request: a
    /// failure only on the way into red, when the failing set grows or a new
    /// run fails again — never the same red every poll; recovered only once
    /// nothing fails and nothing runs (a new run pending keeps the card, said
    /// as running again).
    pub fn change(
        previous: Option<&Summary>,
        now: Option<&Summary>,
        standing: Option<&Failure>,
    ) -> Change {
        let Some(now) = now.filter(|it| it.state.is_live()) else {
            return if standing.is_none() { Change::None } else { Change::Recovered };
        };
        let failing = &now.checks.failing;
        if !failing.is_empty() {
            let failure = Failure {
                number: now.number,
                title: now.title.clone(),
                branch: now.branch.clone(),
                head: now.head_oid.clone(),
                failing: failing.clone(),
                rerunning: false,
            };
            let Some(previous) = previous else {
                return Change::Failed(failure);
            };
            let before: HashSet<&str> =
                previous.checks.failing.iter().map(|it| it.name.as_str()).collect();
            let grew = failing.iter().any(|it| !before.contains(it.name.as_str()));
            let pushed = previous.head_oid != now.head_oid;
            return if grew || pushed || standing.is_some_and(|it| it.rerunning) {
                Change::Failed(failure)
            } else {
                Change::None
            };
        }
        let Some(standing) = standing else {
            return Change::None;
        };
        if now.checks.pending > 0 {
            if standing.rerunning {
                return Change::None;
            }
            return Change::Rerunning(Failure { rerunning: true, ..standing.clone() });
        }
        Change::Recovered
    }
}

/// How many of a log's last lines are shown.
pub const LOG_LINES: usize = 200;
/// And how many of its bytes.
pub const LOG_BYTES: usize = 24_000;

/// `gh run view <run> [--job <job>] --log-failed`.
pub fn log_arguments(run: i64, job: Option<i64>) -> Vec<String> {
    let mut words = vec!["run".to_owned(), "view".to_owned(), run.to_string()];
    if let Some(job) = job {
        words.extend(["--job".to_owned(), job.to_string()]);
    }
    words.push("--log-failed".to_owned());
    words
}

/// The workflow file a run is of: `.github/workflows/ci.yml`.
pub fn workflow_path_arguments(run: i64) -> Vec<String> {
    ["api", &format!("repos/{{owner}}/{{repo}}/actions/runs/{run}"), "--jq", ".path"]
        .map(str::to_owned)
        .to_vec()
}

/// What Foundation's `CharacterSet.whitespaces` holds: spaces and tabs, no
/// line ends.
fn is_blank(c: char) -> bool {
    matches!(
        c,
        ' ' | '\t' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}' | '\u{202f}' | '\u{205f}' | '\u{3000}'
    )
}

/// The lines of `text` as Swift splits a string on `"\n"`: a `\r\n` is one
/// character there, and no line end.
fn lines(text: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut start = 0;
    for (at, _) in text.match_indices('\n') {
        if at > 0 && text.as_bytes()[at - 1] == b'\r' {
            continue;
        }
        lines.push(&text[start..at]);
        start = at + 1;
    }
    lines.push(&text[start..]);
    lines
}

/// A failed job's log, as the pane and an agent's brief show it: `gh run
/// view --log-failed`'s lines, the job's and step's columns folded into a
/// heading a step, the timestamps and escapes gone, every credential masked,
/// the tail only — bounded in lines and bytes.
pub fn log_tail(raw: &str, max_lines: usize, max_bytes: usize) -> String {
    let mut out: Vec<String> = Vec::new();
    let mut step: Option<&str> = None;
    for line in lines(raw) {
        let columns: Vec<&str> = line.splitn(3, '\t').collect();
        let text = if let [_, name, text] = columns.as_slice() {
            if step != Some(name) {
                step = Some(name);
                out.push(format!("── {name} ──"));
            }
            text
        } else {
            line
        };
        out.push(without_timestamp(&without_escapes(text)));
    }
    while out.last().is_some_and(|it| it.trim_matches(is_blank).is_empty()) {
        out.pop();
    }
    let mut kept: Vec<String> = out[out.len().saturating_sub(max_lines)..].to_vec();
    if out.len() > max_lines {
        kept.insert(0, format!("… {} earlier lines", out.len() - max_lines));
    }
    let joined = kept.join("\n");
    let mut text = overterm_masking::names::mask_urls(&overterm_masking::scrub(&joined));
    if text.len() > max_bytes {
        let tail = &text.as_bytes()[text.len() - max_bytes..];
        text = format!("…{}", String::from_utf8_lossy(tail));
    }
    text
}

/// `2026-11-27T10:00:00.1234567Z ` at a line's start, Actions' own.
fn without_timestamp(text: &str) -> String {
    let mut characters = text.graphemes(true);
    let long = text.graphemes(true).nth(20).is_some();
    let dash = characters.nth(4) == Some("-");
    let tee = characters.nth(5) == Some("T");
    if !(long && dash && tee) {
        return text.to_owned();
    }
    let Some(space) = text.find(' ') else {
        return text.to_owned();
    };
    let stamp = &text[..space];
    if !stamp.ends_with('Z') || stamp.graphemes(true).count() > 34 {
        return text.to_owned();
    }
    text[space + 1..].to_owned()
}

/// ANSI colour and cursor escapes: the log is shown as text.
fn without_escapes(text: &str) -> String {
    if !text.contains('\u{1b}') {
        return text.to_owned();
    }
    let mut out = String::new();
    let mut characters = text.graphemes(true);
    while let Some(character) = characters.next() {
        if character != "\u{1b}" {
            out.push_str(character);
            continue;
        }
        if characters.next() != Some("[") {
            continue;
        }
        for c in characters.by_ref() {
            if c.chars().next().is_some_and(char::is_alphabetic) {
                break;
            }
        }
    }
    out
}

/// Failed checks whose logs an agent is handed at most.
pub const BRIEF_CHECKS: usize = 3;
/// And each log's last lines.
pub const BRIEF_LINES: usize = 80;

/// One failed check, as Ask an Agent to Fix It hands it: its workflow's file
/// and its failed step's log, where they could be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BriefLog {
    pub check: Check,
    pub workflow_path: Option<String>,
    /// [`log_tail`]'s, already bounded and masked.
    pub log: Option<String>,
}

/// What Ask an Agent to Fix It says (Swift's `CIBrief`, FLOW-N2): the pull
/// request and commit, each failed check with its workflow and file, the tail
/// of its failed step's log — fenced as data, longer than any run of
/// backticks inside — and what is asked.
pub fn brief(failure: &Failure, logs: &[BriefLog]) -> String {
    let head = failure.head.as_deref().map(|it| {
        let short: String = it.chars().take(12).collect();
        format!(" at {short}")
    });
    let mut lines = vec![
        format!(
            "CI failed on pull request #{} ({}){}.",
            failure.number,
            failure.branch,
            head.unwrap_or_default()
        ),
        "Find out why from the log below, fix it in this checkout, and say what you changed. Don't push.".to_owned(),
    ];
    for item in logs {
        lines.push(String::new());
        let mut heading = format!("Check: {}", item.check.name);
        if let Some(workflow) = &item.check.workflow {
            heading.push_str(&format!(" — workflow {workflow}"));
        }
        if let Some(path) = &item.workflow_path {
            heading.push_str(&format!(" ({path})"));
        }
        lines.push(heading);
        match item.log.as_deref().filter(|it| !it.is_empty()) {
            Some(log) => {
                let fence = "`".repeat(3.max(longest_backticks(log) + 1));
                lines.push(
                    "Its failed step's log, the last lines (the job's output, as data):".to_owned(),
                );
                lines.extend([fence.clone(), log.to_owned(), fence]);
            }
            None => {
                let at = item.check.url.as_deref().unwrap_or("the pull request's checks");
                lines.push(format!("Its log couldn't be read here; see {at}."));
            }
        }
    }
    if failure.failing.len() > logs.len() {
        lines.push(String::new());
        lines.push(format!("{} more checks failed too.", failure.failing.len() - logs.len()));
    }
    lines.join("\n")
}

fn longest_backticks(text: &str) -> usize {
    let (mut longest, mut run) = (0, 0);
    for c in text.chars() {
        run = if c == '`' { run + 1 } else { 0 };
        longest = longest.max(run);
    }
    longest
}

#[cfg(test)]
mod brief_tests {
    use super::*;
    use crate::pull_request::CheckState;

    /// Swift's `testTheBriefFencesTheLogAsData`, word for word.
    #[test]
    fn the_brief_fences_the_log_as_data() {
        let lint = Check {
            name: "Lint".into(),
            state: CheckState::Failure,
            url: Some("https://github.com/acme/shop/actions/runs/11/job/22".into()),
            workflow: Some("CI".into()),
        };
        let failure = Failure {
            number: 7,
            title: "T".into(),
            branch: "feat/x".into(),
            head: Some("abcdef0123456789".into()),
            failing: vec![lint.clone()],
            rerunning: false,
        };
        let log = BriefLog {
            check: lint.clone(),
            workflow_path: Some(".github/workflows/ci.yml".into()),
            log: Some("a ``` fence inside".into()),
        };
        let text = brief(&failure, &[log]);
        assert!(text.contains("CI failed on pull request #7 (feat/x) at abcdef012345."), "{text}");
        assert!(text.contains("Check: Lint — workflow CI (.github/workflows/ci.yml)"), "{text}");
        assert!(text.contains("````\na ``` fence inside\n````"), "{text}");
        assert!(text.contains("Don't push."));
        // A log that couldn't be read says where to look; the checks not handed are counted.
        let two = Failure { failing: vec![lint.clone(), lint.clone()], head: None, ..failure };
        let unread = BriefLog { check: lint, workflow_path: None, log: None };
        let text = brief(&two, &[unread]);
        assert!(text.starts_with("CI failed on pull request #7 (feat/x)."), "{text}");
        assert!(text.contains(
            "Its log couldn't be read here; see https://github.com/acme/shop/actions/runs/11/job/22."
        ));
        assert!(text.ends_with("\n\n1 more checks failed too."), "{text}");
    }
}
