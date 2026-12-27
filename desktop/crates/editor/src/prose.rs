//! What servers write about the code, which is Markdown: code as it is, the
//! rest in paragraphs without its signs. Lightly, for it is a note at the
//! text's side; a page of it is another part's.

use std::ops::Range;

use gpui::{
    AnyElement, FontWeight, HighlightStyle, IntoElement as _, ParentElement as _, SharedString,
    Styled as _, StyledText, div, px,
};

use crate::look::Look;

/// More of it nobody reads there.
const MOST: usize = 20_000;
/// So many letters are a few lines.
const SHORT: usize = 240;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Block {
    Code(String),
    Prose(Prose),
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub(crate) struct Prose {
    pub text: String,
    code: Vec<Range<usize>>,
    strong: Vec<Range<usize>>,
}

impl Block {
    pub fn text(&self) -> &str {
        match self {
            Self::Code(text) => text,
            Self::Prose(prose) => &prose.text,
        }
    }
}

/// The first thing it says that isn't code, in a few lines.
pub(crate) fn in_short(markdown: &str) -> Option<Block> {
    let mut prose = blocks(markdown).into_iter().find_map(|block| match block {
        Block::Prose(prose) => Some(prose),
        Block::Code(_) => None,
    })?;
    if let Some((end, _)) = prose.text.char_indices().nth(SHORT) {
        prose.text.truncate(end);
        prose.text.push('…');
        let is_whole = |range: &Range<usize>| range.end <= end;
        prose.code.retain(is_whole);
        prose.strong.retain(is_whole);
    }
    Some(Block::Prose(prose))
}

/// The blocks of a text.
pub(crate) fn blocks(markdown: &str) -> Vec<Block> {
    let end = markdown.floor_char_boundary(MOST);
    let mut blocks = Vec::new();
    let mut prose = String::new();
    let mut fence: Option<(&str, String)> = None;
    let finish = |prose: &mut String, blocks: &mut Vec<Block>| {
        let of = inline(prose.trim());
        if !of.text.is_empty() {
            blocks.push(Block::Prose(of));
        }
        prose.clear();
    };
    for line in markdown[..end].lines() {
        let start = line.trim_start();
        if let Some((sign, code)) = &mut fence {
            if start.starts_with(&**sign) {
                blocks.push(Block::Code(code.trim_end().to_owned()));
                fence = None;
            } else {
                code.push_str(line);
                code.push('\n');
            }
            continue;
        }
        if let Some(sign) = ["```", "~~~"].into_iter().find(|sign| start.starts_with(*sign)) {
            finish(&mut prose, &mut blocks);
            fence = Some((sign, String::new()));
            continue;
        }
        let is_rule = start.len() >= 3 && start.trim_end().chars().all(|char| char == '-');
        let is_item = start.starts_with(['-', '*', '+', '>', '|']) && start[1..].starts_with(' ')
            || start.split_once(". ").is_some_and(|(number, _)| {
                !number.is_empty() && number.bytes().all(|byte| byte.is_ascii_digit())
            });
        let heading = start.trim_start_matches('#');
        let is_heading = heading.len() < start.len() && heading.starts_with(' ');
        if start.is_empty() || is_rule || is_item || is_heading {
            finish(&mut prose, &mut blocks);
        }
        if is_rule {
            continue;
        }
        if is_heading {
            prose = format!("**{}**", heading.trim());
            finish(&mut prose, &mut blocks);
            continue;
        }
        // Two spaces at its end are a line's own end.
        let ends = line.ends_with("  ");
        prose.push_str(start.trim_end());
        prose.push(if ends { '\n' } else { ' ' });
    }
    if let Some((_, code)) = fence {
        blocks.push(Block::Code(code.trim_end().to_owned()));
    }
    finish(&mut prose, &mut blocks);
    if end < markdown.len() {
        blocks.push(Block::Prose(Prose { text: "…".into(), ..Prose::default() }));
    }
    blocks
}

/// A paragraph without its signs, and where they were.
fn inline(text: &str) -> Prose {
    let mut prose = Prose::default();
    let mut strong = None;
    let mut rest = text;
    while let Some(char) = rest.chars().next() {
        let after = &rest[char.len_utf8()..];
        if char == '`' {
            let count = rest.len() - rest.trim_start_matches('`').len();
            let (sign, code) = rest.split_at(count);
            if let Some((code, left)) = code.split_once(sign) {
                let start = prose.text.len();
                prose.text.push_str(code.trim());
                prose.code.push(start..prose.text.len());
                rest = left;
                continue;
            }
        }
        if let Some(left) = rest.strip_prefix("**") {
            match strong.take() {
                Some(start) => prose.strong.push(start..prose.text.len()),
                None => strong = Some(prose.text.len()),
            }
            rest = left;
            continue;
        }
        if char == '\\' && after.starts_with(|next: char| next.is_ascii_punctuation()) {
            prose.text.push_str(&after[..1]);
            rest = &after[1..];
            continue;
        }
        // A link is its words.
        if char == '['
            && let Some((words, left)) = after.split_once("](")
            && !words.contains('[')
            && let Some((_, left)) = left.split_once(')')
        {
            let of = inline(words);
            let start = prose.text.len();
            let moved = |range: Range<usize>| range.start + start..range.end + start;
            prose.text.push_str(&of.text);
            prose.code.extend(of.code.into_iter().map(moved));
            rest = left;
            continue;
        }
        let entities =
            [("&nbsp;", ' '), ("&lt;", '<'), ("&gt;", '>'), ("&amp;", '&'), ("&quot;", '"')];
        if let Some((name, char)) = entities.into_iter().find(|(name, _)| rest.starts_with(name)) {
            prose.text.push(char);
            rest = &rest[name.len()..];
            continue;
        }
        prose.text.push(char);
        rest = after;
    }
    prose
}

/// The blocks, one under another.
pub(crate) fn drawn(blocks: &[Block], look: &Look) -> AnyElement {
    let code = look.syntax.get("markup.raw").unwrap_or_default();
    let bold = HighlightStyle { font_weight: Some(FontWeight::BOLD), ..Default::default() };
    let quiet = look.raised.blend(look.text.opacity(0.8));
    let of = |block: &Block| match block {
        Block::Code(text) => div().text_color(look.text).child(SharedString::from(text.clone())),
        Block::Prose(prose) => {
            let mut marks: Vec<_> = prose.code.iter().map(|range| (range.clone(), code)).collect();
            // Two over one another aren't taken; code in what is bold is code.
            let is_free = |range: &&Range<usize>| {
                prose.code.iter().all(|code| code.end <= range.start || range.end <= code.start)
            };
            marks.extend(prose.strong.iter().filter(is_free).map(|range| (range.clone(), bold)));
            marks.sort_by_key(|(range, _)| range.start);
            let text = StyledText::new(prose.text.clone()).with_highlights(marks);
            div().text_color(quiet).child(text)
        }
    };
    div().flex().flex_col().gap(px(6.)).children(blocks.iter().map(of)).into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(markdown: &str) -> Vec<String> {
        let of = |block: Block| match block {
            Block::Code(text) => format!("[{text}]"),
            Block::Prose(prose) => prose.text,
        };
        blocks(markdown).into_iter().map(of).collect()
    }

    #[test]
    fn code_is_kept_and_prose_flows() {
        let gopls = "```go\nfunc Println(a ...any) (n int, err error)\n```\n\n---\n\nPrintln formats using\nthe default formats.\n\n[`fmt.Println` on pkg.go.dev](https://pkg.go.dev/fmt#Println)";
        assert_eq!(
            said(gopls),
            [
                "[func Println(a ...any) (n int, err error)]",
                "Println formats using the default formats.",
                "fmt.Println on pkg.go.dev",
            ]
        );
        assert_eq!(said("```\n  a\n\n  b\n"), ["[  a\n\n  b]"]);
        assert_eq!(
            said("# Panics\nWhen\\_it *does*  \nso.\n- one\n- two"),
            ["Panics", "When_it *does*\nso.", "- one", "- two"]
        );
        assert_eq!(said(""), [""; 0]);
        assert_eq!(said("a &lt;b&gt; `` ` `` c`"), ["a <b> ` c`"]);
        assert_eq!(said(&"ş".repeat(MOST)).len(), 2);
    }

    #[test]
    fn what_was_marked_is_known() {
        let prose = inline("the `one` and **two** and [`three`](x)");
        assert_eq!(prose.text, "the one and two and three");
        let words = |ranges: &[Range<usize>]| {
            ranges.iter().map(|range| prose.text[range.clone()].to_owned()).collect::<Vec<_>>()
        };
        assert_eq!(
            (words(&prose.code), words(&prose.strong)),
            (vec!["one".into(), "three".into()], vec!["two".to_owned()])
        );
    }
}
