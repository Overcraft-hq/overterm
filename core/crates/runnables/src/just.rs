//! The recipes of a justfile, but for its private ones, as `just --list` has them.

use std::collections::HashSet;

use crate::{Runnable, Tool};

const OTHERS: [&str; 6] = ["set", "alias", "export", "import", "mod", "unexport"];

pub(crate) fn recipes(text: &str) -> Vec<Runnable> {
    let mut runnables = Vec::new();
    let mut seen = HashSet::new();
    let (mut is_private, mut about) = (false, "");
    for line in text.lines() {
        // What a recipe does.
        if line.starts_with([' ', '\t']) {
            continue;
        }
        let line = line.trim_end();
        if let Some(comment) = line.strip_prefix('#') {
            about = if comment.starts_with('!') { "" } else { comment.trim() };
            continue;
        }
        if line.starts_with('[') {
            is_private |= attributes(line).any(|it| it == "private");
            continue;
        }
        let (hidden, about) = (std::mem::take(&mut is_private), std::mem::take(&mut about));
        let Some((name, takes)) = recipe(line) else { continue };
        if !hidden && !name.starts_with('_') && seen.insert(name) {
            let both = [takes, about].into_iter().filter(|it| !it.is_empty());
            let detail = both.collect::<Vec<_>>().join(" — ");
            runnables.extend(Runnable::new(Tool::Just, name, &detail));
        }
    }
    runnables
}

/// `private` and `group` of `[group('x'), private]`.
fn attributes(line: &str) -> impl Iterator<Item = &str> {
    let all = line.trim_matches(['[', ']', ' ']).split(',');
    all.map(|it| it.split(['(', ':']).next().unwrap_or_default().trim())
}

/// `@name takes… : after`: its name and what it takes, as they are written.
fn recipe(line: &str) -> Option<(&str, &str)> {
    let line = line.strip_prefix('@').unwrap_or(line);
    let is_in_a_name = |c: char| c.is_alphanumeric() || c == '_' || c == '-';
    let end = line.find(|c| !is_in_a_name(c))?;
    let (name, rest) = line.split_at(end);
    let begins = name.starts_with(|c: char| c.is_alphabetic() || c == '_');
    if !begins || OTHERS.contains(&name) && rest.starts_with(char::is_whitespace) {
        return None;
    }
    // Its colon isn't one in a quoted word or in brackets, nor `:=`, which sets a
    // variable.
    let (mut quote, mut depth) = (None, 0_usize);
    let colon = rest.char_indices().find(|(_, c)| {
        match (quote, c) {
            (Some(open), _) if open == *c => quote = None,
            (Some(_), _) => return false,
            (None, '\'' | '"' | '`') => quote = Some(*c),
            (None, '(') => depth += 1,
            (None, ')') => depth = depth.saturating_sub(1),
            _ => {}
        }
        *c == ':' && depth == 0
    })?;
    let (takes, after) = (rest[..colon.0].trim(), &rest[colon.0 + 1..]);
    (!after.starts_with('=') && !takes.starts_with('=')).then_some((name, takes))
}
