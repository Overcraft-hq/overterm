//! What a line begins with: how far in it is, and whether it is a comment or
//! marks a region. Each line is looked at by itself, so a text can be folded
//! before it is parsed, and when it is in no language that is known.

use overterm_syntax::Language;
use overterm_text::commands::CommentStyle;
use overterm_text::{Rope, position};

/// So much of a line is looked at; a longer one is code.
const LONG: usize = 10_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    Code,
    /// A comment and nothing else.
    Comment,
    /// A comment that goes on in the next line.
    Opens,
    /// `#region`, by itself or in a comment, and what ends it.
    Region,
    RegionEnd,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Head {
    pub columns: usize,
    /// The line opens with a closing bracket.
    pub closes: bool,
    pub kind: Kind,
}

/// How comments are written in a text's language.
#[derive(Clone, Copy, Default)]
pub(crate) struct Signs {
    line: Option<&'static str>,
    block: Option<(&'static str, &'static str)>,
}

impl Signs {
    pub fn of(language: Option<&Language>) -> Self {
        const STARS: Option<(&str, &str)> = Some(("/*", "*/"));
        let Some((style, id)) = language.and_then(|one| Some((one.comment?, one.id))) else {
            return Self::default();
        };
        match style {
            CommentStyle::Line("#") if id != "hcl" => Self { line: Some("#"), block: None },
            CommentStyle::Line(sign) => Self { line: Some(sign), block: STARS },
            CommentStyle::Block(open, close) => Self { line: None, block: Some((open, close)) },
        }
    }

    /// None of a line with nothing on it.
    pub fn head(&self, text: &Rope, line: usize, tab_width: usize) -> Option<Head> {
        let start = position::line_start(text, line);
        let (mut columns, mut at) = (0, start);
        for byte in text.slice(start..).bytes() {
            match byte {
                b' ' => columns += 1,
                b'\t' => columns += tab_width - columns % tab_width,
                b'\n' | b'\r' => return None,
                byte => {
                    let kind = if self.may_begin(byte) {
                        self.kind(&rest(text, at), at == 0)
                    } else {
                        Kind::Code
                    };
                    return Some(Head { columns, closes: b"}])".contains(&byte), kind });
                }
            }
            at += 1;
        }
        None
    }

    fn may_begin(&self, byte: u8) -> bool {
        let begins = |sign: &str| sign.as_bytes()[0] == byte;
        byte == b'#' || self.line.is_some_and(begins) || self.block.is_some_and(|it| begins(it.0))
    }

    fn kind(&self, rest: &[u8], is_first: bool) -> Kind {
        let of_line = self.line.and_then(|sign| rest.strip_prefix(sign.as_bytes()));
        let block = self.block.filter(|_| of_line.is_none());
        let of_block = block.and_then(|(open, _)| rest.strip_prefix(open.as_bytes()));
        // C has `#pragma region`, and C# no other sign before it.
        let bare = || {
            let word = rest.strip_prefix(b"#")?.trim_ascii_start();
            region(word.strip_prefix(b"pragma ").unwrap_or(word))
        };
        if let Some(mark) = of_line.or(of_block).and_then(region).or_else(bare) {
            return mark;
        }
        match (of_line, of_block, block) {
            // What is to run the file.
            (Some(_), ..) if is_first && rest.starts_with(b"#!") => Kind::Code,
            (Some(_), ..) => Kind::Comment,
            (_, Some(after), Some((_, close))) if rest.len() < LONG => {
                match after.trim_ascii_end().strip_suffix(close.as_bytes()) {
                    Some(_) => Kind::Comment,
                    None if has(after, close) => Kind::Code,
                    None => Kind::Opens,
                }
            }
            _ => Kind::Code,
        }
    }

    /// Whether a comment that went on until `line` ends there.
    pub fn is_closed_at(&self, text: &Rope, line: usize) -> bool {
        let rest = || rest(text, position::line_start(text, line));
        self.block.is_some_and(|(_, close)| has(&rest(), close))
    }
}

/// The line from `at` on.
fn rest(text: &Rope, at: usize) -> Vec<u8> {
    text.slice(at..).bytes().take(LONG).take_while(|byte| *byte != b'\n').collect()
}

fn has(line: &[u8], sign: &str) -> bool {
    line.windows(sign.len()).any(|here| here == sign.as_bytes())
}

/// `region` after a comment's sign, as `#region` or without the `#`.
fn region(after: &[u8]) -> Option<Kind> {
    let after = after.trim_ascii_start();
    let after = after.strip_prefix(b"#").unwrap_or(after);
    let is_word = |after: &&[u8]| {
        after.first().is_none_or(|byte| !byte.is_ascii_alphanumeric() && *byte != b'_')
    };
    let has = |word: &[u8]| after.strip_prefix(word).filter(is_word).is_some();
    if has(b"region") { Some(Kind::Region) } else { has(b"endregion").then_some(Kind::RegionEnd) }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[track_caller]
    fn is(language: Option<&str>, lines: &[(&str, Kind)]) {
        let signs = Signs::of(language.map(|id| Language::named(id).unwrap()));
        for (line, kind) in lines {
            let text = Rope::from_str(&format!("a\n  {line}\nb"));
            let head = signs.head(&text, 1, 4).unwrap();
            assert_eq!((head.columns, head.kind), (2, *kind), "{language:?}: {line}");
        }
    }

    #[test]
    fn a_line_is_known_by_how_it_begins() {
        use Kind::{Code, Comment, Opens, Region, RegionEnd};
        let either = [
            ("// a", Comment),
            ("///", Comment),
            ("/* a */", Comment),
            ("/** a", Opens),
            ("/* a */ b", Code),
            ("a // b", Code),
            ("//#region a", Region),
            ("// region", Region),
            ("/* #region */", Region),
            ("//  #endregion a", RegionEnd),
            ("// regional", Comment),
            ("// a region", Comment),
            ("#pragma region a", Region),
            ("#pragma endregion", RegionEnd),
            ("#pragma once", Code),
        ];
        is(Some("cpp"), &either);
        is(Some("typescript"), &either);
        is(
            Some("python"),
            &[("# a", Comment), ("# region a", Region), ("#endregion", RegionEnd), ("/* a", Code)],
        );
        is(Some("hcl"), &[("# a", Comment), ("/* a", Opens)]);
        is(Some("sql"), &[("-- a", Comment), ("--#region", Region), ("- a", Code)]);
        is(Some("css"), &[("/* a */", Comment), ("// a", Code)]);
        let html = [("<!-- a -->", Comment), ("<!-- #region a -->", Region), ("<!--", Opens)];
        is(Some("html"), &html);
        is(Some("markdown"), &[("# a", Code), ("<a>", Code)]);
        // C#, say.
        is(None, &[("#region a", Region), ("#endregion", RegionEnd), ("// a", Code), ("#", Code)]);
    }

    #[test]
    fn what_runs_a_file_is_no_comment() {
        let signs = Signs::of(Language::named("bash"));
        let text = Rope::from_str("#!/bin/sh\n#!a");
        let kind = |line| signs.head(&text, line, 4).unwrap().kind;
        assert_eq!([kind(0), kind(1)], [Kind::Code, Kind::Comment]);
    }

    #[test]
    fn a_long_line_is_code() {
        let signs = Signs::of(Language::named("css"));
        let text = Rope::from_str(&format!("/*{}", "a".repeat(LONG)));
        assert_eq!(signs.head(&text, 0, 4).unwrap().kind, Kind::Code);
    }
}
