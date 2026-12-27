//! The targets of a Makefile that a person would ask for. Left out: those that begin
//! with a dot, patterns (`%`), names that only make can tell (`$(BIN)`), files in
//! folders, and a name with a dot in it (`index.html`) unless `.PHONY` has it.

use std::collections::HashSet;

use crate::{Runnable, Tool};

/// Lines that begin with one of these are no rules.
const OTHERS: &[&str] = &[
    "include", "-include", "sinclude", "ifeq", "ifneq", "ifdef", "ifndef", "else", "endif",
    "export", "unexport", "override", "vpath", "undefine", "private",
];

pub(crate) fn targets(text: &str) -> Vec<Runnable> {
    let mut rules: Vec<(String, String)> = Vec::new();
    let mut seen = HashSet::new();
    let mut phony = HashSet::new();
    let mut defines = 0_usize;
    for line in lines(text) {
        // What a rule does.
        if line.starts_with('\t') {
            continue;
        }
        let line = line.trim();
        let word = line.split_whitespace().next().unwrap_or_default();
        if defines > 0 {
            match word {
                "endef" => defines -= 1,
                _ => defines += usize::from(is_define(line)),
            }
            continue;
        }
        if is_define(line) {
            defines += 1;
            continue;
        }
        if OTHERS.contains(&word) {
            continue;
        }
        let (code, comment) = without_comment(line);
        let Some((names, rest)) = rule(code) else { continue };
        if names.split_whitespace().any(|it| it == ".PHONY") {
            phony.extend(rest.split_whitespace().map(str::to_owned));
            continue;
        }
        let about = comment.strip_prefix("##").unwrap_or_default();
        // `a b &: c`: both at once.
        for name in names.trim_end().trim_end_matches('&').split_whitespace() {
            if seen.insert(name.to_owned()) {
                rules.push((name.to_owned(), about.to_owned()));
            }
        }
    }
    let is_asked_for = |name: &str| {
        let is_plain =
            !name.starts_with('.') && !name.contains(['%', '$', '/', '=', '(', ')', '*', '\\']);
        is_plain && (!name.contains('.') || phony.contains(name))
    };
    let rules = rules.iter().filter(|(name, _)| is_asked_for(name));
    rules.filter_map(|(name, about)| Runnable::new(Tool::Make, name, about)).collect()
}

/// As make has them: one that ends in a backslash goes on in the next.
fn lines(text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut begun: Option<String> = None;
    for line in text.lines() {
        let backslashes = line.len() - line.trim_end_matches('\\').len();
        let goes_on = backslashes % 2 == 1;
        let part = if goes_on { &line[..line.len() - 1] } else { line };
        let whole = match begun.take() {
            Some(before) => format!("{before} {}", part.trim()),
            None => part.to_owned(),
        };
        if goes_on {
            begun = Some(whole);
        } else {
            lines.push(whole);
        }
    }
    lines.extend(begun);
    lines
}

fn is_define(line: &str) -> bool {
    let mut words = line.split_whitespace();
    match words.next() {
        Some("define") => true,
        Some("override" | "export") => words.next() == Some("define"),
        _ => false,
    }
}

fn without_comment(line: &str) -> (&str, &str) {
    let is_one = |(at, _): &(usize, &str)| !line[..*at].ends_with('\\');
    match line.match_indices('#').find(is_one) {
        Some((at, _)) => line.split_at(at),
        None => (line, ""),
    }
}

/// The names of a rule and what is behind its colon. None for what is none: a variable
/// that is set, for all or for one target.
fn rule(code: &str) -> Option<(&str, &str)> {
    let mut depth = 0_usize;
    let colon = code.char_indices().find(|(_, c)| {
        match c {
            '(' | '{' => depth += 1,
            ')' | '}' => depth = depth.saturating_sub(1),
            _ => {}
        }
        *c == ':' && depth == 0
    })?;
    let (names, rest) = (&code[..colon.0], &code[colon.0 + 1..]);
    let rest = rest.trim_start_matches(':');
    let sets = names.contains('=') || rest.starts_with('=') || sets_for_one(rest);
    (!sets).then_some((names, rest))
}

/// `VERBOSE = 1` behind `test:`.
fn sets_for_one(rest: &str) -> bool {
    let Some((before, _)) = rest.split_once('=') else { return false };
    if before.contains(['$', ';']) {
        return false;
    }
    let words: Vec<&str> =
        before.trim_end_matches(['?', '+', ':', '!']).split_whitespace().collect();
    match words[..] {
        [_] => true,
        [how, _] => ["export", "override", "private"].contains(&how),
        _ => false,
    }
}
