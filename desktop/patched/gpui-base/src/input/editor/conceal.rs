//! Overterm: this file is ours. Parts of the text that aren't drawn, or are
//! drawn as something else, while the text stays what it is.

use std::{borrow::Cow, ops::Range};

use gpui::{Context, Pixels, SharedString, px};

use super::{EditorState, decorations::prefix_deltas, display_map::InlineFragment, lsp::Inlay};

/// A part of one line that is drawn as `label`, or not at all when that is
/// empty.
///
/// Only the drawing is another: the caret, the selection, a copy, a search and
/// an edit are about the text. Where the text itself is to be seen, on the
/// caret's line for one, the owner leaves it out of what it sets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conceal {
    /// In bytes, not empty and without a line break.
    pub range: Range<usize>,
    /// Drawn like an inlay hint.
    pub label: SharedString,
}

#[derive(Default)]
pub(crate) struct Conceals {
    /// In the text's order, none in another.
    list: Vec<Conceal>,
    /// Bumped whenever `list` changes.
    pub(super) version: usize,
    /// With the inlay hints among them, as they are laid out.
    drawn: Vec<Inlay>,
}

impl Conceals {
    fn set(&mut self, mut list: Vec<Conceal>) {
        list.retain(|conceal| !conceal.range.is_empty());
        list.sort_by_key(|conceal| conceal.range.start);
        list.dedup_by(|next, before| next.range.start < before.range.end);
        if list != self.list {
            self.list = list;
            self.version += 1;
        }
    }

    pub(super) fn clear(&mut self) {
        self.set(Vec::new());
    }

    /// Moves them over sorted, disjoint edits, each a range of the text before
    /// all of them and the length of what is there now. One that is changed
    /// inside is drawn as it is written until it is set again.
    pub(super) fn adjust(&mut self, edits: &[(Range<usize>, usize)]) {
        if self.list.is_empty() || edits.is_empty() {
            return;
        }
        let prefix = prefix_deltas(edits);
        self.list.retain_mut(|Conceal { range, .. }| {
            let ix = edits.partition_point(|(edit, _)| edit.end <= range.start);
            if edits
                .get(ix)
                .is_some_and(|(edit, _)| edit.start < range.end)
            {
                return false;
            }
            range.start = range.start.saturating_add_signed(prefix[ix]);
            range.end = range.end.saturating_add_signed(prefix[ix]);
            true
        });
        self.version += 1;
    }

    /// What is laid out between and in place of the text: `hints`, unless
    /// something is concealed.
    pub(super) fn inlays<'a>(&'a self, hints: &'a [Inlay]) -> &'a [Inlay] {
        if self.list.is_empty() {
            hints
        } else {
            &self.drawn
        }
    }

    /// Puts `hints` among them again, before a frame is laid out.
    pub(super) fn draw(&mut self, hints: &[Inlay]) {
        self.drawn.clear();
        if self.list.is_empty() {
            return;
        }
        let mut hints = hints.iter().peekable();
        for Conceal { range, label } in &self.list {
            while let Some(hint) = hints.next_if(|hint| hint.offset <= range.start) {
                self.drawn.push(hint.clone());
            }
            // A hint about what isn't seen isn't either.
            while hints.next_if(|hint| hint.offset < range.end).is_some() {}
            self.drawn.push(Inlay {
                offset: range.start,
                label: label.clone(),
                caret_before: true,
                conceals: range.len(),
            });
        }
        self.drawn.extend(hints.cloned());
    }
}

impl InlineFragment {
    /// These bytes of a line, in a row that begins at `row`: there, and of no
    /// width.
    pub(crate) fn concealed(bytes: Range<usize>, row: usize, x: Pixels) -> Self {
        Self {
            range: bytes.start - row..bytes.end - row,
            x,
            width: px(0.),
            text: None,
            cells: None,
            caret_before: false,
        }
    }
}

impl EditorState {
    /// Draws these parts of the text as they say, and every other as it is
    /// written. They move with the edits until they are set again.
    ///
    /// Of two that overlap, the first stays. One that goes over a line break,
    /// or is not between characters, is not kept.
    pub fn set_conceals(&mut self, conceals: Vec<Conceal>, cx: &mut Context<Self>) {
        let text = &self.text;
        let is_in_a_line = |range: &Range<usize>| {
            range.end <= text.len()
                && text.is_char_boundary(range.start)
                && text.is_char_boundary(range.end)
                && !Cow::<str>::from(text.slice(range.clone())).contains('\n')
        };
        let conceals = conceals
            .into_iter()
            .filter(|one| is_in_a_line(&one.range))
            .collect();
        let version = self.extras.conceals.version;
        self.extras.conceals.set(conceals);
        if self.extras.conceals.version != version {
            cx.notify();
        }
    }

    /// What is concealed, in the text's order.
    pub fn conceals(&self) -> &[Conceal] {
        &self.extras.conceals.list
    }
}

#[cfg(test)]
mod tests {
    use gpui::{
        AppContext as _, Bounds, Entity, IntoElement, ParentElement as _, Render, Styled as _,
        TestAppContext, VisualTestContext, Window, div,
    };

    use super::*;
    use crate::input::Editor;

    fn conceal(range: Range<usize>, label: &'static str) -> Conceal {
        Conceal {
            range,
            label: label.into(),
        }
    }

    fn hint(offset: usize) -> Inlay {
        Inlay {
            offset,
            label: ": u8".into(),
            caret_before: true,
            conceals: 0,
        }
    }

    #[test]
    fn they_go_with_the_edits() {
        let ranges = |conceals: &Conceals| -> Vec<Range<usize>> {
            conceals.list.iter().map(|one| one.range.clone()).collect()
        };
        let mut conceals = Conceals::default();
        conceals.set(vec![
            conceal(8..10, ""),
            conceal(2..4, ""),
            conceal(3..9, "over the first"),
            conceal(5..5, "nothing"),
        ]);
        assert_eq!(ranges(&conceals), [2..4, 8..10]);
        // What is typed at an edge is not in it.
        conceals.adjust(&[(2..2, 1)]);
        conceals.adjust(&[(5..5, 3)]);
        assert_eq!(ranges(&conceals), [3..5, 12..14]);
        // Several at once, one of them inside the second.
        conceals.adjust(&[(0..1, 0), (6..7, 3), (13..13, 1)]);
        assert_eq!(ranges(&conceals), [2..4]);
        conceals.adjust(&[(0..3, 0)]);
        assert!(conceals.list.is_empty());
    }

    #[test]
    fn hints_are_among_them_and_not_in_them() {
        let hints = [hint(1), hint(3), hint(4), hint(9)];
        let mut conceals = Conceals::default();
        conceals.draw(&hints);
        assert_eq!(conceals.inlays(&hints), hints);
        conceals.set(vec![conceal(2..4, ""), conceal(9..10, "x")]);
        conceals.draw(&hints);
        let drawn = conceals
            .inlays(&hints)
            .iter()
            .map(|one| (one.offset, one.conceals));
        let drawn: Vec<_> = drawn.collect();
        assert_eq!(drawn, [(1, 0), (2, 2), (4, 0), (9, 0), (9, 1)]);
    }

    struct Root(Entity<EditorState>);

    impl Render for Root {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            div().size_full().child(Editor::new(&self.0))
        }
    }

    fn editor<'a>(
        cx: &'a mut TestAppContext,
        text: &str,
        width: f32,
    ) -> (Entity<EditorState>, &'a mut VisualTestContext) {
        cx.update(crate::init);
        let text = text.to_owned();
        let (root, cx) = cx.add_window_view(|window, cx| {
            Root(cx.new(|cx| {
                EditorState::new(window, cx)
                    .line_number(false)
                    .soft_wrap(true)
                    .default_value(text)
            }))
        });
        cx.simulate_resize(gpui::size(px(width), px(4000.)));
        let state = root.read_with(cx, |root, _| root.0.clone());
        draw(cx);
        (state, cx)
    }

    fn draw(cx: &mut VisualTestContext) {
        cx.run_until_parked();
        cx.update(|window, cx| window.draw(cx).clear(cx));
    }

    fn set(state: &Entity<EditorState>, conceals: Vec<Conceal>, cx: &mut VisualTestContext) {
        state.update(cx, |state, cx| state.set_conceals(conceals, cx));
        draw(cx);
    }

    fn at(
        state: &Entity<EditorState>,
        range: Range<usize>,
        cx: &VisualTestContext,
    ) -> Bounds<Pixels> {
        state.read_with(cx, |state, _| state.range_to_bounds(&range).expect("drawn"))
    }

    /// Every `**` of a text.
    fn stars(text: &str) -> Vec<Conceal> {
        text.match_indices("**")
            .map(|(at, stars)| conceal(at..at + stars.len(), ""))
            .collect()
    }

    #[gpui::test]
    fn the_text_around_closes_up(cx: &mut TestAppContext) {
        let (state, cx) = editor(cx, "a **bold** b\na bold b", 800.);
        set(&state, stars("a **bold** b"), cx);
        // "bold", and " b": as in the line that has no markup.
        for (one, other) in [(4..8, 15..19), (10..12, 19..21)] {
            let (one, other) = (at(&state, one, cx), at(&state, other, cx));
            assert_eq!(one.left().round(), other.left().round());
            assert_eq!(one.size.width.round(), other.size.width.round());
        }
        assert_eq!(at(&state, 2..4, cx).size.width, px(0.));
        // Said to nobody else: the text is what it was.
        state.update(cx, |state, cx| state.set_selected_range(0..12, cx));
        state.read_with(cx, |state, _| {
            assert_eq!(state.selected_text().to_string(), "a **bold** b");
            assert_eq!(state.text().to_string(), "a **bold** b\na bold b");
        });
        // Shown again, all in the next frame.
        let plain = at(&state, 4..8, cx).left();
        set(&state, Vec::new(), cx);
        assert!(at(&state, 4..8, cx).left() > plain);
    }

    #[gpui::test]
    fn another_text_is_in_its_place(cx: &mut TestAppContext) {
        let (state, cx) = editor(cx, "- [x] done\n--done", 800.);
        set(&state, vec![conceal(0..6, "--")], cx);
        assert_eq!(at(&state, 6..10, cx).left(), at(&state, 13..17, cx).left());
        // A press on it is at its beginning.
        let line = at(&state, 6..10, cx);
        let index = state.read_with(cx, |state, _| {
            state
                .index_for_mouse_position(gpui::point(line.left() - px(2.), line.center().y))
                .0
        });
        assert_eq!(index, 0);
    }

    #[gpui::test]
    fn a_line_breaks_where_what_is_seen_does(cx: &mut TestAppContext) {
        let words = "one **two** three **four five** six seven **eight** nine ten".repeat(4);
        let plain = words.replace("**", "");
        let text = format!("{words}\n{plain}");
        let (state, cx) = editor(cx, &text, 800.);
        for width in [90., 137., 210., 333., 500.] {
            cx.simulate_resize(gpui::size(px(width), px(4000.)));
            set(&state, stars(&words), cx);
            let (top, second) = (
                at(&state, 0..1, cx),
                at(&state, words.len() + 1..words.len() + 2, cx),
            );
            let mut other = words.len() + 1;
            let mut skipped = 0;
            for (index, _) in words.char_indices() {
                if words[index..].starts_with("**")
                    || (skipped == 1 && words[index..].starts_with('*'))
                {
                    skipped = (skipped + 1) % 2;
                    continue;
                }
                skipped = 0;
                let one = at(&state, index..index + 1, cx);
                let two = at(&state, other..other + 1, cx);
                assert_eq!(
                    (one.left().round(), (one.top() - top.top()).round()),
                    (two.left().round(), (two.top() - second.top()).round()),
                    "{width}: {index}"
                );
                other += 1;
            }
        }
    }

    #[gpui::test]
    fn a_long_one_can_go_over_rows(cx: &mut TestAppContext) {
        let link = format!(
            "see [the page](https://example.com/{}) and more",
            "a/b ".repeat(80)
        );
        let end = link.find(") ").unwrap() + 1;
        let (state, cx) = editor(cx, &link, 200.);
        let rows = |cx: &VisualTestContext| at(&state, link.len() - 1..link.len(), cx).top();
        let before = rows(cx);
        set(&state, vec![conceal(4..5, ""), conceal(13..end, "")], cx);
        assert!(rows(cx) < before);
        let shown = "see the page and more";
        let (other, cx) = editor(cx, shown, 200.);
        let last = at(&other, shown.len() - 1..shown.len(), cx);
        let bounds = at(&state, link.len() - 1..link.len(), cx);
        assert_eq!(bounds.top(), last.top());
    }

    #[gpui::test]
    fn what_cannot_be_is_not_kept(cx: &mut TestAppContext) {
        let (state, cx) = editor(cx, "é\nab", 200.);
        let odd = [0..1, 1..3, 4..9, 2..2]
            .map(|range| conceal(range, ""))
            .to_vec();
        set(&state, [odd, vec![conceal(3..4, "")]].concat(), cx);
        state.read_with(cx, |state, _| {
            assert_eq!(state.conceals(), [conceal(3..4, "")])
        });
        state.update_in(cx, |state, window, cx| state.set_value("xy", window, cx));
        state.read_with(cx, |state, _| assert!(state.conceals().is_empty()));
    }
}
