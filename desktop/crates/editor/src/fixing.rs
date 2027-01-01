//! Ask an Agent to Fix These…: the problems of the open files as an agent
//! reads them, `path:line:column: severity: message (source)`, a paragraph a
//! file. The errors and warnings only where there are any, at most [`MOST`],
//! the worst kept; every line through the mask, for a server quotes the text it
//! complains about, and that text may be a token. The app shows it in the Ask
//! an Agent sheet before anything is sent (`EditorEvent::FixProblems`). As the
//! Swift app's `EditorProblemsBrief`.

use overterm_lsp::Severity;

use crate::problems::on_a_line;

/// The most problems a brief lists; the rest are counted.
pub const MOST: usize = 50;
/// The most of one message: a server's can run to a page.
const MESSAGE: usize = 400;

/// One problem, where it is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    /// The file as the list names it: from its checkout's top.
    pub path: String,
    /// From 1.
    pub line: usize,
    pub column: usize,
    pub severity: Severity,
    pub message: String,
    pub source: Option<String>,
}

/// What the Ask an Agent sheet is given.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FixBrief {
    pub text: String,
    /// For the person: `2 errors, 1 warning in 2 open files`.
    pub subject: String,
    /// Typed for them already.
    pub question: String,
}

fn name(severity: Severity) -> &'static str {
    match severity {
        Severity::Error => "error",
        Severity::Warning => "warning",
        Severity::Information => "info",
        Severity::Hint => "hint",
    }
}

fn several(count: usize, one: &str) -> Option<String> {
    match count {
        0 => None,
        1 => Some(format!("1 {one}")),
        _ => Some(format!("{count} {one}s")),
    }
}

/// `src/main.rs:12:5: error: cannot find value `b` (rust-analyzer)`.
pub fn line(problem: &Problem) -> String {
    let mut message = on_a_line(&problem.message);
    if let Some((cut, _)) = message.char_indices().nth(MESSAGE) {
        message.truncate(cut);
        message.push('…');
    }
    let source = problem.source.as_deref().filter(|it| !it.is_empty());
    let source = source.map(|it| format!(" ({})", on_a_line(it))).unwrap_or_default();
    let said = format!(
        "{}:{}:{}: {}: {message}{source}",
        problem.path,
        problem.line,
        problem.column,
        name(problem.severity)
    );
    overterm_masking::scrub(&overterm_masking::names::mask_urls(&said)).into_owned()
}

/// The brief of `problems`, in the list's order (each file's together); `left`
/// is how many the list itself had no room for. None with nothing to fix.
pub fn brief(problems: &[Problem], left: usize, most: usize) -> Option<FixBrief> {
    if problems.is_empty() {
        return None;
    }
    let is_serious = |one: &&Problem| one.severity <= Severity::Warning;
    let serious: Vec<&Problem> = problems.iter().filter(is_serious).collect();
    let hints_alone = serious.is_empty();
    let chosen: Vec<&Problem> = if hints_alone { problems.iter().collect() } else { serious };
    // The worst when not all fit, wherever they are; then in the list's order.
    let mut kept: Vec<(usize, &Problem)> = chosen.iter().copied().enumerate().collect();
    kept.sort_by_key(|(at, one)| (one.severity, *at));
    kept.truncate(most.max(1));
    kept.sort_by_key(|(at, _)| *at);

    let mut paragraphs: Vec<Vec<String>> = Vec::new();
    let mut files: Vec<&str> = Vec::new();
    for (_, one) in &kept {
        if files.last() != Some(&one.path.as_str()) {
            files.push(&one.path);
            paragraphs.push(Vec::new());
        }
        if let Some(paragraph) = paragraphs.last_mut() {
            paragraph.push(line(one));
        }
    }
    let of = |severity| kept.iter().filter(|(_, one)| one.severity == severity).count();
    let (errors, warnings) = (of(Severity::Error), of(Severity::Warning));
    let notes = kept.len() - errors - warnings;
    let counts = [(errors, "error"), (warnings, "warning"), (notes, "note")];
    let counts: Vec<_> =
        counts.into_iter().filter_map(|(count, one)| several(count, one)).collect();
    files.sort_unstable();
    files.dedup();
    let in_files = match files.len() {
        1 => "1 open file".to_owned(),
        count => format!("{count} open files"),
    };
    let subject = format!("{} in {in_files}", counts.join(", "));
    let mut text = format!("Problems the editor shows — {subject}:\n\n");
    let paragraphs: Vec<String> = paragraphs.iter().map(|lines| lines.join("\n")).collect();
    text += &paragraphs.join("\n\n");
    let mut notes = Vec::new();
    let unlisted = chosen.len() - kept.len() + if hints_alone { left } else { 0 };
    if unlisted > 0 {
        notes.push(format!("{unlisted} more not listed: the worst {} are.", kept.len()));
    }
    let lesser = problems.len() - chosen.len() + if hints_alone { 0 } else { left };
    if lesser > 0 {
        let what = if lesser == 1 { "hint or note" } else { "hints and notes" };
        notes.push(format!("{lesser} {what} left out."));
    }
    if !notes.is_empty() {
        text += "\n\n";
        text += &notes.join(" ");
    }
    let question = if kept.len() == 1 { "Fix this problem." } else { "Fix these problems." };
    Some(FixBrief { text, subject, question: question.to_owned() })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn problem(path: &str, line: usize, severity: Severity, message: &str) -> Problem {
        Problem {
            path: path.into(),
            line,
            column: 1,
            severity,
            message: message.into(),
            source: Some("gopls".into()),
        }
    }

    fn from(path: &str, line: usize, severity: Severity, message: &str, source: &str) -> Problem {
        Problem { source: Some(source.into()), ..problem(path, line, severity, message) }
    }

    /// As the list has them: the file with errors first, then by path; in each
    /// the worst first.
    fn listed() -> Vec<Problem> {
        vec![
            Problem {
                column: 3,
                ..from("infra/main.tf", 4, Severity::Error, "unsupported block", "terraform")
            },
            from("infra/main.tf", 12, Severity::Error, "missing required argument", "terraform"),
            from("infra/main.tf", 30, Severity::Warning, "deprecated argument", "terraform"),
            problem("a/also.go", 1, Severity::Warning, "shadowed"),
            problem("b/warn.go", 9, Severity::Warning, "unused variable"),
            problem("b/warn.go", 2, Severity::Hint, "could be shorter"),
        ]
    }

    #[test]
    fn it_lists_errors_and_warnings_by_file_with_place_and_source() {
        let brief = brief(&listed(), 0, MOST).unwrap();
        assert_eq!(
            brief.text,
            "Problems the editor shows — 2 errors, 3 warnings in 3 open files:\n\n\
             infra/main.tf:4:3: error: unsupported block (terraform)\n\
             infra/main.tf:12:1: error: missing required argument (terraform)\n\
             infra/main.tf:30:1: warning: deprecated argument (terraform)\n\n\
             a/also.go:1:1: warning: shadowed (gopls)\n\n\
             b/warn.go:9:1: warning: unused variable (gopls)\n\n\
             1 hint or note left out."
        );
        assert_eq!(brief.subject, "2 errors, 3 warnings in 3 open files");
        assert_eq!(brief.question, "Fix these problems.");
        assert_eq!(super::brief(&[], 0, MOST), None, "nothing to fix, nothing to ask");
    }

    #[test]
    fn it_is_cut_worst_first_and_says_what_it_left_out() {
        let brief = brief(&listed(), 0, 3).unwrap();
        let text = &brief.text;
        assert!(
            text.starts_with("Problems the editor shows — 2 errors, 1 warning in 1 open file:")
        );
        assert!(text.contains("infra/main.tf:30:1: warning: deprecated argument"), "{text}");
        assert!(!text.contains("unused variable") && !text.contains("shadowed"), "{text}");
        assert!(text.ends_with("2 more not listed: the worst 3 are. 1 hint or note left out."));
        // What the list itself left out is of the least: hints and notes.
        let brief = super::brief(&listed(), 4, MOST).unwrap();
        assert!(brief.text.ends_with("5 hints and notes left out."), "{}", brief.text);
    }

    #[test]
    fn hints_alone_are_listed_when_that_is_all_there_is() {
        let only =
            [Problem { source: None, ..problem("a.go", 3, Severity::Hint, "could be a const") }];
        let brief = brief(&only, 0, MOST).unwrap();
        assert_eq!(
            brief.text,
            "Problems the editor shows — 1 note in 1 open file:\n\na.go:3:1: hint: could be a const"
        );
        assert_eq!(brief.question, "Fix this problem.");
    }

    #[test]
    fn nothing_secret_reaches_it() {
        let jwt = "eyJhbGciOiJIUzI1NiIsInR5cCI6IkpXVCJ9.eyJzdWIiOiIxMjM0NTY3ODkwIn0.dozjgNryP4J3jVmNHl0w5N_XgL0n3I9PlFUP0THsR8U";
        let leaky = [
            from(
                "config/app.yaml",
                2,
                Severity::Error,
                "invalid value: password=hunter2-Quokka",
                "yaml",
            ),
            from(
                "config/app.yaml",
                3,
                Severity::Warning,
                "unreachable postgres://app:s3cr3t-Wombat@db.internal:5432/app",
                "yaml",
            ),
            from(
                "config/app.yaml",
                4,
                Severity::Error,
                &format!("bad token\n  Authorization: Bearer {jwt}"),
                "yaml",
            ),
        ];
        let text = brief(&leaky, 0, MOST).unwrap().text;
        for secret in ["hunter2-Quokka", "s3cr3t-Wombat", jwt] {
            assert!(!text.contains(secret), "{secret} in {text}");
        }
        assert!(text.contains("config/app.yaml:2:1: error: invalid value: password="), "{text}");
        assert!(text.contains("postgres://app:"), "{text}");
        assert!(text.contains("@db.internal:5432/app"), "{text}");
        assert!(text.contains("config/app.yaml:4:1: error: bad token Authorization:"), "{text}");
    }

    #[test]
    fn a_long_message_is_cut_and_a_path_left_alone() {
        let long = "word ".repeat(200);
        let path = "Sources/Overterm/Editor/EditorViewController+Problems.swift";
        let said = line(&Problem { source: None, ..problem(path, 120, Severity::Warning, &long) });
        assert!(said.starts_with(&format!("{path}:120:1: warning: word word")), "{said}");
        assert!(said.ends_with('…'));
        assert!(said.chars().count() < 500);
    }
}
