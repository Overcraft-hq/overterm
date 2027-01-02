//! Many lines of text in one width of letter, of which only those in sight are drawn.

use std::ops::Range;
use std::rc::Rc;

use gpui::{
    AnyElement, HighlightStyle, Hsla, ListHorizontalSizingBehavior, SharedString, StyledText,
    UniformListScrollHandle, div, prelude::*, px, uniform_list,
};
use overterm_window::ChromeTheme;

/// A text, and what it was made of.
#[derive(Clone)]
pub struct Text {
    pub of: u32,
    pub lines: Rc<Vec<SharedString>>,
    pub widest: usize,
}

impl Text {
    pub fn new(of: u32, text: &str) -> Self {
        let lines: Vec<SharedString> = text.lines().map(|it| it.to_owned().into()).collect();
        let widest = widest(lines.iter().map(|it| it.len()));
        Self { of, lines: Rc::new(lines), widest }
    }

    pub fn whole(&self) -> String {
        self.lines.join("\n")
    }
}

/// Where the longest is.
pub fn widest(lengths: impl Iterator<Item = usize>) -> usize {
    lengths.enumerate().max_by_key(|it| it.1).map_or(0, |it| it.0)
}

/// How many bytes in front of a line of YAML are its key, and where the key begins.
pub fn key(line: &str) -> Option<Range<usize>> {
    let mut rest = line.trim_start_matches(' ');
    rest = rest.strip_prefix("- ").unwrap_or(rest);
    let start = line.len() - rest.len();
    let ends = |after: &str| after.is_empty() || after.starts_with(' ');
    let end = if let Some(quoted) = rest.strip_prefix('"') {
        let close = quoted.find('"')? + 2;
        rest[close..].strip_prefix(':').filter(|it| ends(it))?;
        close
    } else {
        if rest.starts_with(['\'', '#', ':']) {
            return None;
        }
        rest.match_indices(':').map(|it| it.0).find(|at| ends(&rest[at + 1..]))?
    };
    Some(start..start + end)
}

/// The lines of a text of YAML, which go sideways where they are long.
pub fn yaml(text: &Text, scroll: &UniformListScrollHandle, theme: &ChromeTheme) -> AnyElement {
    let (lines, theme) = (text.lines.clone(), *theme);
    let draw = move |range: Range<usize>, _: &mut gpui::Window, _: &mut gpui::App| {
        let line = |at: usize| {
            let line = lines[at].clone();
            let marks = key(&line).map(|it| (it, inked(theme.text)));
            row().text_color(theme.text2).child(StyledText::new(line).with_highlights(marks))
        };
        range.map(line).collect::<Vec<_>>()
    };
    uniform_list("yaml", text.lines.len(), draw)
        .with_width_from_item(Some(text.widest))
        .with_horizontal_sizing_behavior(ListHorizontalSizingBehavior::Unconstrained)
        .track_scroll(scroll)
        .size_full()
        .into_any_element()
}

pub fn inked(ink: Hsla) -> HighlightStyle {
    HighlightStyle { color: Some(ink), ..HighlightStyle::default() }
}

pub fn row() -> gpui::Div {
    div()
        .h(px(17.0))
        .px(px(12.0))
        .font_family(overterm_fonts::TEXT)
        .text_size(px(11.5))
        .line_height(px(17.0))
        .whitespace_nowrap()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_key_of_yaml() {
        let of = |line: &'static str| key(line).map(|it| &line[it]);
        assert_eq!(of("  - name: web"), Some("name"));
        assert_eq!(of("spec:"), Some("spec"));
        assert_eq!(of("\"a: b\": 1"), Some("\"a: b\""));
        assert_eq!(of("image: acme/web:1"), Some("image"));
        assert_eq!(of("- http://shop.acme.example"), None);
        assert_eq!(of("- 'a: b'"), None);
        assert_eq!(of("# a: b"), None);
        assert_eq!(of(""), None);
        assert_eq!(of("\"a"), None);
    }
}
