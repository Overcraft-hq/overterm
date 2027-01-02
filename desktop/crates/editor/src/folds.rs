//! What is folded. The pane keeps that itself: the view opens a fold when
//! anything is typed on its first line, and knows of none until it is told.
//! Beside the lines that can be folded there are arrows while the pointer is
//! over there, and always beside those that are.

use std::cell::RefCell;
use std::ops::Range;
use std::rc::Rc;

use gpui::{
    AnyElement, App, Context, Div, MouseButton, Pixels, Point, Stateful, TransformationMatrix,
    Window, canvas, div, prelude::*, px,
};
use gpui_base::input::{EditorState, FoldRange, GutterColumn, InputHitArea};
use overterm_notes::{parser, sections};
use overterm_text::{Line, Rope, Selection, Splice, position};
use overterm_vim::Fold;

use crate::bridge::{self, Place};
use crate::folding::{self, Lines, Sections};
use crate::keys;
use crate::live::LONGEST;
use crate::pane::EditorPane;
use crate::signs::Signs;

/// So many are told to the view one by one; more at once, and all again.
const FEW: usize = 16;

const SHUT: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m9 18 6-6-6-6"/></svg>"#;
const OPEN: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="m6 9 6 6 6-6"/></svg>"#;

#[derive(Default)]
pub(crate) struct Folds {
    /// In the text's order, no two with one first line.
    folded: Vec<FoldRange>,
    /// The pointer is beside the text.
    is_beside: bool,
    /// The lines there are arrows for, and in which version of the text.
    arrows: Option<(u64, Range<usize>)>,
    /// A note's, and in which version of the text.
    sections: RefCell<Option<(u64, Sections)>>,
    /// The view is another one, which forgets with its first frame what it was
    /// told before.
    is_untold: bool,
}

/// Whether `line` is one of those `fold` hides: its first stays, and the one
/// after the last.
fn hides(fold: &FoldRange, line: usize) -> bool {
    (fold.start_line + 1..fold.end_line).contains(&line)
}

/// The lines the ends of `place` are in, as one who goes there wants to see
/// them. A selection that ends where a line begins, or with the text, has
/// nothing there to be seen.
fn ends(text: &Rope, place: &Selection) -> [usize; 2] {
    let first = position::line(text, place.start);
    if place.is_empty() || place.end == text.len() {
        return [first; 2];
    }
    let last = position::line(text, place.end);
    [
        first,
        if last > first && position::line_start(text, last) == place.end { last - 1 } else { last },
    ]
}

/// The folds where their lines went. One is gone when something it hides was
/// changed or its first line broken in two, not when that was typed in.
fn follow(folded: &mut Vec<FoldRange>, splices: &[Splice]) {
    let added = |one: &Splice| one.new_end_point.line as isize - one.old_end_point.line as isize;
    // They are told from the last to the first.
    let mut splices = splices.iter().rev().peekable();
    let mut by = 0;
    folded.retain_mut(|fold| {
        while let Some(over) = splices.next_if(|one| one.old_end_point.line < fold.start_line) {
            by += added(over);
        }
        let mut own = by;
        for splice in splices.clone() {
            let start = splice.start_point;
            if start.line >= fold.end_line {
                break;
            }
            let moves_it = start.line < fold.start_line || start.column == 0;
            let is_on_first = splice.old_end_point.line == fold.start_line;
            if !is_on_first || !(moves_it || added(splice) == 0) {
                return false;
            }
            own += added(splice);
        }
        fold.start_line = fold.start_line.saturating_add_signed(own);
        fold.end_line = fold.end_line.saturating_add_signed(own);
        true
    });
}

impl Folds {
    pub fn is_empty(&self) -> bool {
        self.folded.is_empty()
    }

    #[cfg(test)]
    pub fn folded(&self) -> &[FoldRange] {
        &self.folded
    }

    /// Where the fold is that begins with `line`.
    fn at(&self, line: usize) -> Option<usize> {
        self.folded.binary_search_by_key(&line, |one| one.start_line).ok()
    }

    /// The outermost of those that hide `line`.
    fn over(&self, line: usize) -> Option<&FoldRange> {
        self.folded.iter().take_while(|one| one.start_line < line).find(|one| hides(one, line))
    }

    /// `lines` without those that are hidden.
    fn seen(&self, lines: Range<usize>) -> Vec<usize> {
        let mut folded = self.folded.iter().peekable();
        let (mut line, mut seen) = (lines.start, Vec::new());
        while line < lines.end {
            match folded.next_if(|one| one.start_line < line) {
                Some(over) => line = line.max(over.end_line),
                None => {
                    seen.push(line);
                    line += 1;
                }
            }
        }
        seen
    }
}

/// Has `view` hide what is folded and nothing else. `arrows`: whether what
/// else can be folded keeps its arrow.
fn show(view: &mut EditorState, folded: &[FoldRange], arrows: bool, cx: &mut Context<EditorState>) {
    let shown = view.display_map().folded_ranges().to_vec();
    if shown == folded {
        return;
    }
    let less = |these: &[FoldRange], those: &[FoldRange]| -> Vec<usize> {
        let is_there = |one: &&FoldRange| {
            let at = those.binary_search_by_key(&one.start_line, |other| other.start_line);
            at.is_ok_and(|at| those[at] == **one)
        };
        these.iter().filter(|one| !is_there(one)).map(|one| one.start_line).collect()
    };
    let (gone, new) = (less(&shown, folded), less(folded, &shown));
    if gone.len() + new.len() > FEW {
        // Those left out would be let go, but what they hide stay hidden.
        view.unfold_all(cx);
        view.apply_highlighter_fold_candidates(folded.to_vec(), cx);
        view.fold_all(cx);
        return;
    }
    for line in gone {
        view.set_folded(line, false, cx);
    }
    let others = if arrows { view.fold_candidates().to_vec() } else { Vec::new() };
    offer(view, folded, others, cx);
    for line in new {
        view.set_folded(line, true, cx);
    }
}

/// What the view can fold is what it has an arrow for.
fn offer(
    view: &mut EditorState,
    folded: &[FoldRange],
    mut others: Vec<FoldRange>,
    cx: &mut Context<EditorState>,
) {
    others.retain(|one| {
        folded.binary_search_by_key(&one.start_line, |other| other.start_line).is_err()
    });
    others.extend_from_slice(folded);
    view.apply_highlighter_fold_candidates(others, cx);
}

impl EditorPane {
    // What is folded

    /// The lines the carets are in, once each.
    fn caret_lines(&self, cx: &App) -> Vec<usize> {
        let line = |at| position::line(self.text(), at);
        if self.vim.is_some() {
            return vec![line(self.cursor(cx))];
        }
        let mut lines: Vec<_> =
            self.standing(cx).iter().map(|(place, _)| line(place.start)).collect();
        lines.sort_unstable();
        lines.dedup();
        lines
    }

    /// The lines of a note's headings, each with where what is under it ends.
    fn sections(&self) -> Sections {
        let text = self.text();
        if !self.is_note() || text.len() > LONGEST {
            return Rc::default();
        }
        let version = self.document.buffer().version();
        let mut known = self.folds.sections.borrow_mut();
        if known.as_ref().is_none_or(|it| it.0 != version) {
            let said = text.to_string();
            let sections = sections::sections(&parser::parse(&said), said.len());
            let lines = sections.iter().map(|it| {
                // Its last line may have no ending.
                let is_at_end = it.body.end == said.len() && !said.ends_with('\n');
                let end = position::line(text, it.body.end) + usize::from(is_at_end);
                (position::line(text, it.heading.start), end)
            });
            *known = Some((version, lines.collect()));
        }
        known.as_ref().map(|it| it.1.clone()).unwrap_or_default()
    }

    fn foldable(&self) -> Lines<'_> {
        let signs = Signs::of(self.language());
        let sections = self.sections();
        Lines { text: self.text(), tab_width: self.options.tab_width, signs, sections }
    }

    /// Folds and opens what is at the carets, or all there is; or says why
    /// nothing is.
    pub(crate) fn fold(
        &mut self,
        what: Fold,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        if what == Fold::OpenAll {
            self.folds.folded.clear();
            self.show_folds(cx);
            return Ok(());
        }
        self.fill_whole(window, cx);
        if what == Fold::CloseAll {
            return self.fold_those(|_, _| true, cx);
        }
        let lines = self.caret_lines(cx);
        let before = self.folds.folded.len();
        if what != Fold::Close {
            self.folds.folded.retain(|one| lines.binary_search(&one.start_line).is_err());
            if self.folds.folded.len() < before {
                self.show_folds(cx);
                return Ok(());
            }
        }
        let mut new = Vec::new();
        if what != Fold::Open {
            let is_open = |line| self.folds.at(line).is_none();
            let all = self.foldable();
            new.extend(lines.iter().filter_map(|line| all.around(*line, is_open)));
        }
        if new.is_empty() {
            return Err("No fold here");
        }
        self.shut(new, cx);
        Ok(())
    }

    fn fold_those(
        &mut self,
        which: impl Fn(&FoldRange, usize) -> bool,
        cx: &mut Context<Self>,
    ) -> Result<(), &'static str> {
        if position::lines(self.text()) > folding::FAR {
            return Err("This text is too long to fold all of it");
        }
        let mut found = self.foldable().all();
        let mut depths = folding::depths(&found).into_iter();
        found.retain(|one| depths.next().is_some_and(|depth| which(one, depth)));
        if found.is_empty() {
            return Err("Nothing to fold here");
        }
        self.shut(found, cx);
        Ok(())
    }

    /// What is folded, and `new` besides. A caret in it goes to the line that
    /// stays.
    fn shut(&mut self, new: Vec<FoldRange>, cx: &mut Context<Self>) {
        let folded = &mut self.folds.folded;
        folded.extend(new);
        folded.sort_by_key(|one| one.start_line);
        folded.dedup_by_key(|one| one.start_line);
        folding::keep_most(folded);
        let (mut places, mut is_moved) = (self.standing(cx), false);
        let text = self.text();
        for (place, reversed) in &mut places {
            let over = ends(text, place).into_iter().filter_map(|line| self.folds.over(line));
            let Some(over) = over.min_by_key(|one| one.start_line) else { continue };
            let start = position::line_start(text, over.start_line);
            // Vim's cursor is on a letter; another's caret where one goes on.
            let is_vims = self.vim.is_some();
            let at = if is_vims { start } else { Line::at(text, start).text_end };
            (*place, *reversed, is_moved) = (at..at, false, true);
        }
        let places = bridge::apart(places, text);
        self.show_folds(cx);
        if is_moved {
            self.go(places, cx);
        }
    }

    /// Opens what hides an end of `places`: whoever goes there wants to see it.
    pub(crate) fn reveal(&mut self, places: &[Place], cx: &mut Context<Self>) -> bool {
        if self.folds.is_empty() {
            return false;
        }
        let text = self.document.buffer().text();
        let mut lines: Vec<_> = places.iter().flat_map(|(place, _)| ends(text, place)).collect();
        lines.sort_unstable();
        let before = self.folds.folded.len();
        self.folds.folded.retain(|one| {
            let after = lines.partition_point(|line| *line <= one.start_line);
            lines.get(after).is_none_or(|line| *line >= one.end_line)
        });
        let opened = self.folds.folded.len() < before;
        if opened {
            self.show_folds(cx);
        }
        opened
    }

    /// The text is another, and what is folded with it. The view opened what
    /// it was changed at.
    pub(crate) fn folds_follow(&mut self, splices: &[Splice], cx: &mut Context<Self>) {
        if self.folds.is_empty() {
            return;
        }
        if self.filling.is_some() {
            // The view hasn't the lines.
            self.folds.folded.clear();
        }
        follow(&mut self.folds.folded, splices);
        let places = self.places(cx);
        if !self.reveal(&places, cx) {
            self.show_folds(cx);
        }
    }

    /// Another text: nothing in it is folded.
    pub(crate) fn forget_folds(&mut self) {
        self.folds = Folds { is_beside: self.folds.is_beside, ..Folds::default() };
    }

    /// Another view: it knows of none.
    pub(crate) fn folds_enter(&mut self, cx: &mut Context<Self>) {
        (self.folds.arrows, self.folds.is_beside) = (None, false);
        self.folds.is_untold = !self.folds.is_empty();
        if self.folds.is_untold {
            self.show_folds(cx);
        }
    }

    pub(crate) fn lacks_folds(&self) -> bool {
        self.folds.is_untold
    }

    pub(crate) fn tell_folds(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.folds.is_untold) {
            self.show_folds(cx);
        }
    }

    fn show_folds(&mut self, cx: &mut Context<Self>) {
        let (folded, is_beside) = (&self.folds.folded, self.folds.is_beside);
        self.view.update(cx, |view, cx| show(view, folded, is_beside, cx));
        if is_beside {
            // Other lines are seen now.
            self.folds.arrows = None;
        }
        cx.notify();
    }

    // Beside the text

    /// Whether the pointer is over what is beside the text.
    pub(crate) fn pointer_is_at(&mut self, at: Option<Point<Pixels>>, cx: &mut Context<Self>) {
        let view = self.view.read(cx);
        let is_beside = at.is_some_and(|at| {
            // What it calls the text's bounds has what is beside it in them.
            let left = view.text_bounds().zip(view.text_origin_offset());
            view.input_bounds().contains(&at)
                && left.is_some_and(|(text, beside)| at.x < text.left() + beside)
        });
        if is_beside != self.folds.is_beside {
            self.folds.is_beside = is_beside;
            cx.notify();
        }
    }

    /// As if the pointer were there.
    #[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
    pub(crate) fn point_beside(&mut self) {
        self.folds.is_beside = true;
    }

    /// Whether what is seen lacks its arrows, or has some still.
    pub(crate) fn lacks_arrows(&self, seen: &Range<usize>) -> bool {
        let version = self.document.buffer().version();
        let has = self.folds.arrows.as_ref();
        if self.folds.is_beside && !self.is_line() {
            has.is_none_or(|(of, lines)| (*of, lines) != (version, seen))
        } else {
            has.is_some()
        }
    }

    /// The lines that are seen and begin something. Where one ends is looked for
    /// when it is folded.
    pub(crate) fn look_for_arrows(&self, seen: &Range<usize>) -> Vec<FoldRange> {
        let text = self.text();
        let lines = position::line(text, seen.start)..position::line(text, seen.end) + 1;
        let first_ones = self.foldable().first_ones(&self.folds.seen(lines));
        first_ones.into_iter().map(|line| FoldRange::new(line, line + 2)).collect()
    }

    pub(crate) fn draw_arrows(&mut self, seen: &Range<usize>, cx: &mut Context<Self>) {
        if !self.lacks_arrows(seen) {
            return;
        }
        let is_beside = self.folds.is_beside;
        let arrows = if is_beside { self.look_for_arrows(seen) } else { Vec::new() };
        self.folds.arrows = is_beside.then(|| (self.document.buffer().version(), seen.clone()));
        let folded = &self.folds.folded;
        self.view.update(cx, |view, cx| offer(view, folded, arrows, cx));
    }

    /// A press at an arrow, before the view hears of it.
    pub(crate) fn presses_arrow(
        &mut self,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let hit = self.view.read(cx).hit_test(at).filter(|hit| !hit.spacer);
        let Some((InputHitArea::Gutter { column, .. }, Some(line))) =
            hit.map(|hit| (hit.area, hit.row))
        else {
            return false;
        };
        if column != Some(GutterColumn::FoldIcons) {
            return false;
        }
        if self.open_fold(line, cx) {
            return true;
        }
        self.fill_whole(window, cx);
        let block = self.foldable().block(line);
        let is_one = block.is_some();
        if let Some(block) = block {
            self.shut(vec![block], cx);
        }
        is_one
    }

    /// The fold that begins with `line`, if there is one.
    fn open_fold(&mut self, line: usize, cx: &mut Context<Self>) -> bool {
        let own = self.folds.at(line);
        if let Some(own) = own {
            self.folds.folded.remove(own);
            self.show_folds(cx);
        }
        own.is_some()
    }

    /// What stands for the lines of a fold: a press on it opens it, and the
    /// caret goes where it was.
    pub(crate) fn stand_in(&self, cx: &Context<Self>) -> Rc<dyn Fn(usize) -> AnyElement> {
        let (pane, look) = (cx.weak_entity(), self.look.clone());
        Rc::new(move |line| {
            let pane = pane.clone();
            div()
                .flex()
                .items_center()
                .h(px(look.font_size * 1.1))
                .ml(px(4.))
                .px(px(5.))
                .rounded(px(4.))
                .bg(look.border)
                .text_color(look.dim)
                .child("⋯")
                .on_mouse_down(MouseButton::Left, move |_, window, cx| {
                    // Not as the view does it, which would be this one's parent.
                    cx.stop_propagation();
                    let _ = pane.update(cx, |pane, cx| {
                        if pane.open_fold(line, cx) {
                            pane.take_keyboard(window, cx);
                            let text = pane.text();
                            let end = Line::at(text, position::line_start(text, line)).text_end;
                            pane.go(vec![(end..end, false)], cx);
                        }
                    });
                })
                .into_any_element()
        })
    }

    pub(crate) fn arrow(&self) -> Rc<dyn Fn(usize, bool) -> AnyElement> {
        let (shut, open) = (self.look.text, self.look.dim);
        Rc::new(move |_, is_folded| {
            let (name, svg, color) =
                if is_folded { ("fold-shut", SHUT, shut) } else { ("fold-open", OPEN, open) };
            canvas(
                |_, _, _| (),
                move |bounds, (), window, cx| {
                    let as_it_is = TransformationMatrix::default();
                    // It can only not be drawn.
                    let _ = window.paint_svg(bounds, name.into(), Some(svg), as_it_is, color, cx);
                },
            )
            .size_full()
            .into_any_element()
        })
    }

    // Each key's

    /// Those that can be done now: the rest are nobody's, and grey in a menu.
    pub(crate) fn fold_keys(&self, area: Stateful<Div>, cx: &mut Context<Self>) -> Stateful<Div> {
        area.on_action(cx.listener(|pane, _: &keys::Fold, window, cx| {
            pane.fold_by_key(Fold::Close, window, cx);
        }))
        .on_action(cx.listener(|pane, _: &keys::ToggleFold, window, cx| {
            pane.fold_by_key(Fold::Toggle, window, cx);
        }))
        .on_action(cx.listener(|pane, _: &keys::FoldAll, window, cx| {
            pane.fold_by_key(Fold::CloseAll, window, cx);
        }))
        .on_action(cx.listener(|pane, _: &keys::FoldLevel1, window, cx| {
            pane.fold_level(1, window, cx);
        }))
        .on_action(cx.listener(|pane, _: &keys::FoldLevel2, window, cx| {
            pane.fold_level(2, window, cx);
        }))
        .on_action(cx.listener(|pane, _: &keys::FoldLevel3, window, cx| {
            pane.fold_level(3, window, cx);
        }))
        .when(self.is_at_fold(cx), |area| {
            area.on_action(cx.listener(|pane, _: &keys::Unfold, window, cx| {
                pane.fold_by_key(Fold::Open, window, cx);
            }))
        })
        .when(self.has_folds(cx), |area| {
            area.on_action(cx.listener(|pane, _: &keys::UnfoldAll, window, cx| {
                pane.fold_by_key(Fold::OpenAll, window, cx);
            }))
        })
    }

    fn fold_by_key(&mut self, what: Fold, window: &mut Window, cx: &mut Context<Self>) {
        let done = self.fold(what, window, cx);
        self.folded(done, cx);
    }

    fn folded(&mut self, done: Result<(), &'static str>, cx: &mut Context<Self>) {
        match done {
            Ok(()) => self.said = None,
            Err(why) => self.say(why, cx),
        }
    }

    /// Folds what is in `level` less one others, but for what a caret is in.
    fn fold_level(&mut self, level: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.fill_whole(window, cx);
        let lines = self.caret_lines(cx);
        let has_caret = move |one: &FoldRange| {
            let after = lines.partition_point(|line| *line < one.start_line);
            lines.get(after).is_some_and(|line| *line < one.end_line)
        };
        let done = self.fold_those(|one, depth| depth == level && !has_caret(one), cx);
        self.folded(done, cx);
    }

    // What the menu asks

    pub(crate) fn has_folds(&self, _: &App) -> bool {
        !self.folds.is_empty()
    }

    pub(crate) fn is_at_fold(&self, cx: &App) -> bool {
        self.has_folds(cx) && self.caret_lines(cx).iter().any(|line| self.folds.at(*line).is_some())
    }
}

#[cfg(test)]
mod tests {
    use overterm_text::{Buffer, Change, Edit, Kind};
    use proptest::prelude::*;
    use proptest::sample::Index;

    use super::*;

    fn text() -> impl Strategy<Value = String> {
        proptest::collection::vec("[abş]{0,3}", 1..14).prop_map(|lines| lines.join("\n"))
    }

    /// The changes of one edit are told from the last to the first.
    #[test]
    fn two_changes_at_once() {
        let mut buffer = Buffer::new("\n\na\nş");
        let changes = vec![Change::new(0..0, "\n"), Change::new(4..4, "a")];
        let edit = Edit::carrying(changes, std::slice::from_ref(&(0..0)));
        let splices = buffer.edit(edit, Kind::Command, &[]).unwrap().splices;
        let mut folded = vec![FoldRange::new(0, 2)];
        follow(&mut folded, &splices);
        assert_eq!(folded, [FoldRange::new(1, 3)]);
    }

    proptest! {
        /// Whatever is done around them, those that are left hide what they
        /// hid, and those that nothing was done to are left.
        #[test]
        fn they_hide_what_they_hid(
            before in text(),
            folds in proptest::collection::vec((any::<Index>(), any::<Index>()), 0..6),
            changes in proptest::collection::vec(
                (any::<Index>(), any::<Index>(), "[a\n]{0,3}"),
                1..5,
            ),
        ) {
            let rope = Rope::from_str(&before);
            let lines = position::lines(&rope);
            let mut folded: Vec<_> = folds
                .iter()
                .map(|(first, count)| {
                    let first = first.index(lines);
                    FoldRange::new(first, first + 2 + count.index(4))
                })
                .filter(|one| one.end_line <= lines)
                .collect();
            folded.sort_by_key(|one| one.start_line);
            folded.dedup_by_key(|one| one.start_line);

            let place = |index: &Index| position::clamp(&rope, index.index(rope.len() + 1));
            let mut places: Vec<_> = changes
                .iter()
                .map(|(one, other, with)| {
                    let (one, other) = (place(one), place(other));
                    (one.min(other)..one.max(other), with.as_str())
                })
                .collect();
            places.sort_by_key(|(place, _)| (place.start, place.end));
            let mut end = None;
            places.retain(|(place, _)| {
                let is_apart = end.is_none_or(|end| place.start > end);
                if is_apart {
                    end = Some(place.end);
                }
                is_apart
            });
            let changes = places.iter().map(|(place, with)| Change::new(place.clone(), *with));
            let mut buffer = Buffer::new(before.as_str());
            let edit = Edit::carrying(changes.collect(), std::slice::from_ref(&(0..0)));
            let splices = buffer.edit(edit, Kind::Command, &[]).unwrap().splices;

            let hidden = |text: &Rope, fold: &FoldRange| {
                let start = position::line_start(text, fold.start_line + 1);
                start..position::line_start(text, fold.end_line)
            };
            let words = |text: &Rope, fold: &FoldRange| text.slice(hidden(text, fold)).to_string();
            // From its first line's beginning to the end of what it hides.
            let is_apart = |fold: &FoldRange| {
                let (first, end) =
                    (position::line_start(&rope, fold.start_line), hidden(&rope, fold).end);
                splices.iter().all(|one| one.old_end < first || one.start > end)
            };
            let mut left = folded.clone();
            follow(&mut left, &splices);
            let mut had = folded.iter();
            for fold in &left {
                let hid = words(buffer.text(), fold);
                let is_it = |one: &&FoldRange| {
                    let length = |fold: &FoldRange| fold.end_line - fold.start_line;
                    length(one) == length(fold) && words(&rope, one) == hid
                };
                prop_assert!(had.any(|one| is_it(&one)), "{fold:?} hides {hid:?}: {splices:?}");
            }
            let untouched = folded.iter().filter(|one| is_apart(one)).count();
            prop_assert!(left.len() >= untouched, "{left:?} of {folded:?}: {splices:?}");
            prop_assert!(left.is_sorted_by_key(|one| one.start_line));
            prop_assert!(left.windows(2).all(|two| two[0].start_line < two[1].start_line));
        }
    }
}
