//! A terminal's text on its way off the pane, every token of a known shape
//! masked whole (Swift's `Secrets.maskTokens`, `tokenShapes`): a JWT,
//! GitHub's, OpenAI's, Anthropic's and Stripe's keys, AWS access keys,
//! Slack's and GitLab's tokens, a private key's block, its armour kept.
//! Styled text's escapes part words as a space does. Each shape starts where
//! a word does; what stands before (and, for an AWS key, after) is looked at
//! by hand: the patterns' look-arounds, which this engine hasn't.

use std::sync::LazyLock;

use regex::Regex;

use crate::MASK;

struct Shape {
    pattern: Regex,
    /// What may not stand right before it.
    not_after: fn(char) -> bool,
    /// What may not stand right after it.
    not_before: Option<fn(char) -> bool>,
    /// What its run must hold (a bare `sk-` key's digit, capital and small letter).
    holds: Option<fn(&str) -> bool>,
    /// Needles, case and all: a shape is looked for only where one is.
    needles: &'static [&'static str],
}

fn word_or_dash(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '-'
}

fn alphanumeric(c: char) -> bool {
    c.is_ascii_alphanumeric()
}

fn nothing(_: char) -> bool {
    false
}

fn mixed(run: &str) -> bool {
    let key = &run[3..];
    key.bytes().any(|b| b.is_ascii_digit())
        && key.bytes().any(|b| b.is_ascii_uppercase())
        && key.bytes().any(|b| b.is_ascii_lowercase())
}

static SHAPES: LazyLock<Vec<Shape>> = LazyLock::new(|| {
    let shape =
        |pattern: &str, not_after: fn(char) -> bool, needles: &'static [&'static str]| Shape {
            pattern: Regex::new(pattern).expect("a pattern"),
            not_after,
            not_before: None,
            holds: None,
            needles,
        };
    vec![
        shape(r"eyJ[A-Za-z0-9_-]{6,}\.[A-Za-z0-9_-]{6,}\.[A-Za-z0-9_-]+", word_or_dash, &["eyJ"]),
        shape(
            r"gh[pousr]_[A-Za-z0-9]{20,}",
            word_or_dash,
            &["ghp_", "gho_", "ghu_", "ghs_", "ghr_"],
        ),
        shape(r"github_pat_[A-Za-z0-9_]{20,}", word_or_dash, &["github_pat_"]),
        shape(
            r"(?:sk-(?:proj|ant|svcacct|admin|or)-|sk_(?:live|test)_)[A-Za-z0-9_-]{20,}",
            word_or_dash,
            &["sk-", "sk_"],
        ),
        Shape { holds: Some(mixed), ..shape(r"sk-[A-Za-z0-9_-]{20,}", word_or_dash, &["sk-"]) },
        Shape {
            not_before: Some(alphanumeric),
            ..shape(
                r"(?:AKIA|ASIA|AGPA|AIDA|AROA|ANPA)[A-Z0-9]{16}",
                alphanumeric,
                &["AKIA", "ASIA", "AGPA", "AIDA", "AROA", "ANPA"],
            )
        },
        shape(r"xox[abeprs]-[A-Za-z0-9-]{10,}", word_or_dash, &["xox"]),
        shape(r"glpat-[A-Za-z0-9_-]{20,}", word_or_dash, &["glpat-"]),
        shape(
            r"(?s)-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----(?:.*?-----END [A-Z0-9 ]*PRIVATE KEY-----|.*)",
            nothing,
            &["-----BEGIN "],
        ),
    ]
});

/// Every token-shaped stretch of `text`, as byte ranges, in order and apart:
/// those that touch or overlap are joined.
pub fn token_ranges(text: &str) -> Vec<(usize, usize)> {
    let mut found = Vec::new();
    for shape in
        SHAPES.iter().filter(|shape| shape.needles.iter().any(|needle| text.contains(needle)))
    {
        let mut from = 0;
        while let Some(hit) = shape.pattern.find_at(text, from) {
            let before = text[..hit.start()].chars().next_back();
            let after = text[hit.end()..].chars().next();
            let fits = !before.is_some_and(shape.not_after)
                && !shape.not_before.is_some_and(|not| after.is_some_and(not))
                && shape.holds.is_none_or(|holds| holds(hit.as_str()));
            if fits {
                found.push((hit.start(), hit.end()));
                from = hit.end().max(hit.start() + 1);
            } else {
                // Tried again a character on, as a look-around would be.
                from = hit.start() + text[hit.start()..].chars().next().map_or(1, char::len_utf8);
            }
            if from >= text.len() {
                break;
            }
        }
    }
    joined(found)
}

/// `ranges` sorted, those that touch or overlap made one.
pub fn joined(mut ranges: Vec<(usize, usize)>) -> Vec<(usize, usize)> {
    ranges.retain(|(start, end)| end > start);
    ranges.sort_by_key(|range| range.0);
    let mut out: Vec<(usize, usize)> = Vec::new();
    for (start, end) in ranges {
        match out.last_mut() {
            Some(last) if start <= last.1 => last.1 = last.1.max(end),
            _ => out.push((start, end)),
        }
    }
    out
}

static ESCAPES: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"\x1B\[[0-?]*[ -/]*[@-~]|\x1B\]8;[^;\x07\x1B]*;|\x1B\\|\x1B|\x07")
        .expect("a pattern")
});
static ARMOUR_BEGIN: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^-----BEGIN [A-Z0-9 ]*PRIVATE KEY-----").expect("a pattern"));
static ARMOUR_END: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"-----END [A-Z0-9 ]*PRIVATE KEY-----$").expect("a pattern"));

/// `text` with every token of a known shape masked, and how many were.
pub fn mask_tokens(text: &str) -> (String, usize) {
    if text.is_empty() {
        return (String::new(), 0);
    }
    // Escapes as spaces of their length: where tokens are looked for, never what is written.
    let probe = match text.contains(['\x1B', '\x07']) {
        true => ESCAPES
            .replace_all(text, |it: &regex::Captures<'_>| " ".repeat(it[0].len()))
            .into_owned(),
        false => text.to_owned(),
    };
    let mut out = String::with_capacity(text.len());
    let (mut cursor, mut count) = (0, 0);
    for (start, end) in token_ranges(&probe) {
        let found = &text[start..end];
        let masked = masked_token(found);
        if masked != found {
            out.push_str(&text[cursor..start]);
            out.push_str(&masked);
            cursor = end;
            count += 1;
        }
    }
    if count == 0 {
        return (text.to_owned(), 0);
    }
    out.push_str(&text[cursor..]);
    (out, count)
}

/// A token's mask, or a private key's armour around it.
fn masked_token(token: &str) -> String {
    let Some(begin) = token.starts_with("-----BEGIN ").then(|| ARMOUR_BEGIN.find(token)).flatten()
    else {
        return crate::names::mask(token);
    };
    match ARMOUR_END.find(token) {
        Some(end) => format!("{} {MASK} {}", begin.as_str(), end.as_str()),
        None => format!("{} {MASK}", begin.as_str()),
    }
}
