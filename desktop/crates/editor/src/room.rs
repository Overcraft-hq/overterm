//! What lies under the find bar. The bar is over the text's corner, and nobody
//! finds what it hides: a place one goes to is scrolled out from under it. The
//! first lines could not be scrolled that far, so while the bar is there the
//! text has some rows with nothing in them over its first line. They are over
//! the screen's top when the bar comes: what is seen stays where it is.
//!
//! A change's old lines (`change.rs`) are in such rows too, and the view asks
//! one for all of them.

use std::cell::Cell;
use std::ops::Range;
use std::rc::Rc;

use gpui::{AnyElement, App, Bounds, Context, Pixels, canvas, prelude::*, px};
use gpui_base::input::{Spacer, SpacerProvider};
use overterm_text::Selection;

use crate::pane::EditorPane;

/// Between the bar and what is under it.
const GAP: Pixels = px(4.);

#[derive(Default)]
pub(crate) struct Room {
    /// Where the bar was drawn last.
    bar: Cell<Option<Bounds<Pixels>>>,
    /// How many rows there are over the first line.
    pub rows: usize,
}

/// In this order where two are over the first line.
struct Rows(Vec<Spacer>);

impl SpacerProvider for Rows {
    fn spacers(&self, lines: Range<usize>, _: &App) -> Vec<Spacer> {
        self.0.iter().filter(|one| lines.contains(&one.line())).cloned().collect()
    }
}

impl EditorPane {
    /// Tells the view of the rows that are to be free by now.
    pub(crate) fn set_spacers(&self, cx: &mut Context<Self>) {
        let rows = self.room.rows;
        let over = (rows > 0).then(|| Spacer::above(0, rows));
        let all: Vec<_> = over.into_iter().chain(self.change_spacer()).collect();
        let provider = (!all.is_empty()).then(|| Rc::new(Rows(all)) as Rc<dyn SpacerProvider>);
        self.view.update(cx, |view, cx| view.set_spacer_provider(provider, cx));
    }

    /// Has it known where the bar is; a part of it that isn't seen.
    pub(crate) fn bar_place(&self, cx: &Context<Self>) -> AnyElement {
        let pane = cx.entity();
        canvas(move |bounds, _, cx| pane.read(cx).room.bar.set(Some(bounds)), |_, (), _, _| ())
            .absolute()
            .inset_0()
            .into_any_element()
    }

    /// Where the bar is, and how much of the text's top is above its lower
    /// edge.
    fn drawn_bar(&self, cx: &App) -> Option<(Bounds<Pixels>, Pixels)> {
        let bar = self.room.bar.get().filter(|_| self.search.is_some())?;
        Some((bar, bar.bottom() + GAP - self.view.read(cx).input_bounds().top()))
    }

    /// Where somebody types, in the window: the caret's row, and the find bar.
    /// For whoever lays something over it.
    pub fn typing_places(&self, cx: &App) -> Vec<Bounds<Pixels>> {
        let view = self.view.read(cx);
        let text = view.input_bounds();
        let row = view.range_to_bounds(&(self.head(cx)..self.head(cx)));
        let row = row.map(|it| Bounds {
            origin: gpui::point(text.left(), it.top()),
            size: gpui::size(text.size.width, it.size.height),
        });
        let bar = self.room.bar.get().filter(|_| self.search.is_some());
        row.filter(|it| it.intersects(&text)).into_iter().chain(bar).collect()
    }

    /// How many rows are wanted over the first line, if others than there are.
    pub(crate) fn lacks_room(&self, cx: &App) -> Option<usize> {
        let rows = if self.search.is_some() {
            let (height, (_, covered)) = (self.view.read(cx).line_height()?, self.drawn_bar(cx)?);
            (covered / height).ceil().max(0.) as usize
        } else {
            0
        };
        (rows != self.room.rows).then_some(rows)
    }

    pub(crate) fn make_room(&mut self, rows: usize, cx: &mut Context<Self>) {
        let Some(height) = self.view.read(cx).line_height() else { return };
        // The match one is at goes along when the bar grows over it.
        let is_at_match = self.match_in_sight(cx).is_some();
        let aim = self.aim(cx);
        let by = (rows as f64 - self.room.rows as f64) * f64::from(f32::from(height));
        let above = (by - self.view.read(cx).scroll_y_f64()).max(0.);
        self.room.rows = rows;
        self.vim_scrolls(above);
        self.set_spacers(cx);
        self.view.update(cx, |view, cx| view.set_scroll_y_f64(-above, cx));
        self.aim.set(aim);
        if is_at_match {
            self.aim_at_caret(cx);
        }
    }

    /// The match that is selected, if it is on the screen.
    fn match_in_sight(&self, cx: &App) -> Option<Selection> {
        let chosen = self.search.as_ref()?.chosen.clone()?;
        let view = self.view.read(cx);
        let is_there = view.selections().swap_remove(0).0 == chosen
            && view.range_to_bounds(&chosen)?.intersects(&view.input_bounds());
        is_there.then_some(chosen)
    }

    /// What is selected, when it is under the bar, and how far from its row the
    /// screen's top is to be for it not to be.
    pub(crate) fn under_bar(&self, cx: &App) -> Option<(usize, f64)> {
        let (bar, covered) = self.drawn_bar(cx)?;
        let view = self.view.read(cx);
        let place = view.selections().swap_remove(0).0;
        let is_hidden = view.range_to_bounds(&place)?.intersects(&bar);
        // In a window as low as that it would be under the lower edge.
        let has_place = covered + view.line_height()? <= view.input_bounds().size.height;
        (is_hidden && has_place).then(|| (place.start, -f64::from(f32::from(covered))))
    }
}
