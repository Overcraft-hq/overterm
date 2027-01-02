//! Going to a place of the text while the view doesn't know how high the text
//! is. When its width has changed it wraps the lines on the screen at once and
//! the others for some milliseconds a frame, and guesses their rows until
//! then: a scroll it is given in pixels is right only if the lines above kept
//! theirs in the frame that goes there. And it goes no further than the text
//! went in its last frame, whatever was put in since. So after each frame it
//! is looked at where the place is, and the view is told again, until a frame
//! has changed nothing.

use gpui::{App, Context};

use crate::pane::EditorPane;

#[derive(Clone, Copy, Debug)]
pub(crate) struct Aim {
    at: usize,
    /// From the top of its row to the top of the screen, in pixels; None where
    /// it is only to be seen, the find bar not being over it.
    past: Option<f64>,
    /// How many rows the text had when that was last looked at.
    rows: usize,
    /// It was told again when it knew all: it can go no further.
    is_last: bool,
    /// Where the caret was then.
    head: usize,
}

impl EditorPane {
    /// Where the active selection's caret is in the view.
    pub(crate) fn head(&self, cx: &App) -> usize {
        let (place, reversed) = self.view.read(cx).selections().swap_remove(0);
        if reversed { place.start } else { place.end }
    }

    /// How high the text over a place is, and a row of it.
    pub(crate) fn height_above(&self, at: usize, cx: &App) -> Option<(f64, f64)> {
        let view = self.view.read(cx);
        let height = f64::from(f32::from(view.line_height()?));
        let row = view.display_map().offset_to_display_row(at.min(view.text().len()), false);
        (height > 0.).then_some((row as f64 * height, height))
    }

    fn sets_aim(&self, at: usize, past: Option<f64>, cx: &App) {
        let rows = self.view.read(cx).display_map().display_row_count();
        self.aim.set(Some(Aim { at, past, rows, is_last: false, head: self.head(cx) }));
    }

    /// The view was just told to show its caret.
    pub(crate) fn aim_at_caret(&self, cx: &App) {
        self.sets_aim(self.head(cx), None, cx);
    }

    /// Scrolls until `above` pixels of the text are over the screen, which is
    /// meant as so far from the row of `at`.
    pub(crate) fn scroll_to(&mut self, above: f64, at: usize, cx: &mut Context<Self>) {
        let Some((row, _)) = self.height_above(at, cx) else { return };
        self.sets_aim(at, Some(above - row), cx);
        self.vim_scrolls(above);
        self.view.update(cx, |view, cx| view.set_scroll_y_f64(-above, cx));
    }

    /// Where the view is going, or what it shows now: for whoever does
    /// something to it that isn't to move it.
    pub(crate) fn aim(&self, cx: &App) -> Option<Aim> {
        self.aim.get().or_else(|| {
            let (view, (_, height)) = (self.view.read(cx), self.height_above(0, cx)?);
            let above = -view.scroll_y_f64();
            let map = view.display_map();
            let at = map.display_row_column_to_offset((above / height) as usize, 0);
            let past = above - self.height_above(at, cx)?.0;
            Some(Aim { at, past: Some(past), rows: 0, is_last: false, head: self.head(cx) })
        })
    }

    /// Where a place is on the screen, for whoever changes how high the text
    /// over it is.
    pub(crate) fn aim_beside(&self, at: usize, cx: &App) -> Option<Aim> {
        let past = -self.view.read(cx).scroll_y_f64() - self.height_above(at, cx)?.0;
        Some(Aim { at, past: Some(past), rows: 0, is_last: false, head: self.head(cx) })
    }

    /// Has the row of `at` be the first on the screen, once it is known where that
    /// is.
    pub(crate) fn aim_at_top(&self, at: usize, cx: &App) {
        self.sets_aim(at, Some(0.), cx);
    }

    /// Where the first row on the screen begins, or the one that is to be it. None
    /// before anything was drawn.
    pub(crate) fn first_on_screen(&self, cx: &App) -> Option<usize> {
        let aim = self.aim.get().filter(|it| it.past.is_some());
        let Some((_, height)) = self.height_above(0, cx) else { return aim.map(|it| it.at) };
        let view = self.view.read(cx);
        let above = match aim {
            Some(aim) => self.height_above(aim.at, cx)?.0 + aim.past.unwrap_or_default(),
            None => -view.scroll_y_f64(),
        };
        // A row of which more than half is gone isn't it.
        let row = (above / height).round().max(0.) as usize;
        Some(view.display_map().display_row_column_to_offset(row, 0))
    }

    /// Tells the view once more, now that it knows more.
    pub(crate) fn aim_again(&mut self, aim: Aim, cx: &mut Context<Self>) {
        match aim.past {
            Some(past) => {
                let Some((row, _)) = self.height_above(aim.at, cx) else { return };
                self.scroll_to((row + past).max(0.), aim.at, cx);
            }
            None => {
                let places = self.view.read(cx).selections();
                self.view.update(cx, |view, cx| view.set_selections(places, cx));
                self.aim_at_caret(cx);
            }
        }
        let told = self.aim.get();
        self.aim.set(told.map(|told| Aim { is_last: aim.is_last, ..told }));
    }

    /// After a frame: where it was to go, if it didn't get there.
    pub(crate) fn missed(&self, cx: &App) -> Option<Aim> {
        let Some(aim) = self.aim.take() else {
            self.aim.set(self.holds(cx));
            return None;
        };
        let view = self.view.read(cx);
        let rows = view.display_map().display_row_count();
        let is_settled = rows == aim.rows;
        let aim = Aim { rows, ..aim };
        let ((row, height), above) = (self.height_above(aim.at, cx)?, -view.scroll_y_f64());
        let seen = f64::from(f32::from(view.input_bounds().size.height));
        let is_there = match aim.past {
            Some(past) => (above - (row + past).max(0.)).abs() < 1.,
            None => above - 1. < row && row + height < above + seen + 1.,
        };
        if is_there {
            if let Some((at, past)) = self.under_bar(cx).filter(|_| aim.past.is_none()) {
                return Some(Aim { at, past: Some(past), rows, is_last: false, head: aim.head });
            }
            // A line on the screen may still take more rows.
            self.aim.set(if is_settled { self.holds(cx) } else { Some(aim) });
            return None;
        }
        (!(is_settled && aim.is_last)).then_some(Aim { is_last: is_settled, ..aim })
    }

    /// Where it is, if that is over the first line: whenever the view wraps
    /// lines it keeps the text at the screen's top there, and takes a row
    /// without any for one of the first line.
    fn holds(&self, cx: &App) -> Option<Aim> {
        self.height_above(0, cx).filter(|(room, _)| *room > -self.view.read(cx).scroll_y_f64())?;
        self.aim(cx)
    }

    /// The person went somewhere else.
    pub(crate) fn aim_ends(&self) {
        self.aim.set(None);
    }

    /// The caret may be somewhere else: then the person moved it.
    pub(crate) fn aim_looks(&self, cx: &App) {
        if self.aim.get().is_some_and(|aim| aim.head != self.head(cx)) {
            self.aim_ends();
        }
    }
}
