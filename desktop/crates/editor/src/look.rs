//! How the editor looks: one small table, for the look the whole app will
//! share to be put in its place.

use std::collections::BTreeMap;
use std::sync::Arc;

use gpui::{Font, FontStyle, FontWeight, HighlightStyle, Hsla, UnderlineStyle, font, px, rgb};

#[derive(Clone, Debug, PartialEq)]
pub struct Look {
    pub font: Font,
    /// In the pixels of the window.
    pub font_size: f32,
    /// Times the letters' size.
    pub line_height: f32,
    pub background: Hsla,
    pub text: Hsla,
    /// Line numbers, and what is said beside the text.
    pub dim: Hsla,
    /// Behind the line the caret is on.
    pub line: Hsla,
    pub selection: Hsla,
    pub caret: Hsla,
    pub border: Hsla,
    /// What lies over the text: the find bar.
    pub raised: Hsla,
    /// Behind what a search found, and behind the one that is chosen.
    pub found: Hsla,
    pub chosen: Hsla,
    /// A bar that asks something.
    pub warning: Hsla,
    /// Under what a language server calls an error, a warning, and what is
    /// only to be known.
    pub error: Hsla,
    pub caution: Hsla,
    pub note: Hsla,
    /// Beside lines that weren't in the last commit, that were others, and
    /// where some were.
    pub added: Hsla,
    pub changed: Hsla,
    pub removed: Hsla,
    pub syntax: SyntaxColors,
}

/// By Helix's names for what a text is made of.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SyntaxColors(Arc<BTreeMap<&'static str, HighlightStyle>>);

impl SyntaxColors {
    pub fn new(styles: impl IntoIterator<Item = (&'static str, HighlightStyle)>) -> Self {
        Self(Arc::new(styles.into_iter().collect()))
    }

    /// The name's, or the nearest above it: `keyword.control` for
    /// `keyword.control.return`, then `keyword`.
    pub fn get(&self, name: &str) -> Option<HighlightStyle> {
        let mut name = name;
        loop {
            if let Some(style) = self.0.get(name) {
                return Some(*style);
            }
            name = &name[..name.rfind('.')?];
        }
    }
}

impl Look {
    /// From a terminal's colours, so that both are of one piece: its
    /// background, its text's, and its first eight.
    pub fn of_terminal(background: Hsla, text: Hsla, palette: [Hsla; 8]) -> Self {
        let [_, red, green, yellow, blue, magenta, cyan, _] = palette;
        let over = |opacity| background.blend(text.opacity(opacity));
        let dim = over(0.5);
        let of = |color| HighlightStyle { color: Some(color), ..Default::default() };
        let bold = |color| HighlightStyle { font_weight: Some(FontWeight::BOLD), ..of(color) };
        let syntax = SyntaxColors::new([
            ("attribute", of(yellow)),
            ("comment", HighlightStyle { font_style: Some(FontStyle::Italic), ..of(dim) }),
            ("constant", of(yellow)),
            ("constant.character.escape", of(cyan)),
            ("constructor", of(yellow)),
            ("diff.delta", of(yellow)),
            ("diff.minus", of(red)),
            ("diff.plus", of(green)),
            ("function", of(blue)),
            ("keyword", of(magenta)),
            ("label", of(cyan)),
            ("markup.bold", bold(text)),
            ("markup.heading", bold(red)),
            ("markup.italic", HighlightStyle { font_style: Some(FontStyle::Italic), ..of(text) }),
            (
                "markup.link.url",
                HighlightStyle {
                    underline: Some(UnderlineStyle { thickness: px(1.0), ..Default::default() }),
                    ..of(cyan)
                },
            ),
            ("markup.link", of(blue)),
            ("markup.list", of(red)),
            ("markup.quote", of(dim)),
            ("markup.raw", of(green)),
            ("module", of(yellow)),
            ("namespace", of(yellow)),
            ("operator", of(cyan)),
            ("punctuation", of(over(0.8))),
            ("special", of(cyan)),
            ("string", of(green)),
            ("string.regexp", of(cyan)),
            ("string.special", of(cyan)),
            ("tag", of(red)),
            ("type", of(yellow)),
            ("variable", of(text)),
            ("variable.builtin", of(red)),
            ("variable.other.member", of(red)),
        ]);
        Self {
            font: font(overterm_fonts::TEXT),
            font_size: 13.0,
            line_height: 1.618,
            background,
            text,
            dim,
            line: over(0.05),
            selection: blue.opacity(0.3),
            caret: text,
            border: over(0.16),
            raised: over(0.08),
            found: yellow.opacity(0.28),
            chosen: yellow.opacity(0.6),
            warning: background.blend(yellow.opacity(0.22)),
            error: red,
            caution: yellow,
            note: blue,
            added: green,
            changed: yellow,
            removed: red,
            syntax,
        }
    }
}

impl Default for Look {
    /// The terminal's own when nobody chose any: One Dark's.
    fn default() -> Self {
        let palette = [
            0x28_2c34, 0xe0_6c75, 0x98_c379, 0xe5_c07b, 0x61_afef, 0xc6_78dd, 0x56_b6c2, 0xdc_dfe4,
        ];
        let color = |hex| Hsla::from(rgb(hex));
        Self::of_terminal(color(0x28_2c34), color(0xdc_dfe4), palette.map(color))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_name_nobody_coloured_takes_the_nearest() {
        let look = Look::default();
        let color = |name| look.syntax.get(name).and_then(|style| style.color);
        assert_eq!(color("keyword.control.return"), color("keyword"));
        assert_ne!(color("constant.character.escape"), color("constant"));
        assert_eq!(color("embedded"), None);
    }
}
