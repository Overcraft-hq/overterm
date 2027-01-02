//! A change since the last commit, opened by a press on its mark. What the
//! lines were is shown under what they are, in rows the view keeps free for
//! it, and can be put back. That is an edit like any other: nothing is saved,
//! and nothing is written of git's.

use std::cell::Cell;
use std::ops::Range;

use gpui::{
    AnyElement, App, AvailableSpace, Bounds, ClipboardItem, ContentMask, Context, Entity,
    MouseButton, Pixels, Point, ScrollHandle, SharedString, Task, Window, canvas, div, point,
    prelude::*, px, size,
};
use gpui_base::input::{GutterColumn, InputHitArea, Spacer};
use overterm_text::{
    Cancel, Change, ChangedLines, Edit, Fingerprint, Kind, LineEnding, Rope, Selection, position,
};

use crate::keys;
use crate::marks::Mark;
use crate::pane::EditorPane;

/// So many of the old lines are shown, and of one so many letters. All of
/// them are put back.
const SHOWN: usize = 200;
const LETTERS: usize = 1_000;
/// So many rows of them at once; the rest is scrolled to.
const ROWS: usize = 12;

const UNCHANGED: &str = "Nothing is changed here since the last commit";
const UNREADABLE: &str = "The last commit's text can't be read any more";

pub(crate) struct Opened {
    /// Which of the marks' changes it is.
    pub index: usize,
    /// The last commit's text; None until git has given it.
    old: Option<Rope>,
    asking: Option<Task<()>>,
    lines: Vec<SharedString>,
    /// How many rows are kept free, and how many it takes as last drawn.
    rows: usize,
    wants: Cell<Option<usize>>,
    scroll: ScrollHandle,
}

impl Opened {
    fn new(index: usize, old: Option<Rope>) -> Self {
        Self {
            index,
            old,
            asking: None,
            lines: Vec::new(),
            rows: 0,
            wants: Cell::default(),
            scroll: ScrollHandle::new(),
        }
    }

    /// For the tests: the lines, and how many rows they have.
    #[cfg(test)]
    pub fn said(&self) -> (Vec<String>, usize) {
        (self.lines.iter().map(ToString::to_string).collect(), self.rows)
    }
}

/// What puts back the lines that `changed` says were there, and where they
/// begin then.
fn put_back(changed: &ChangedLines, old: &Rope, text: &Rope) -> (Change, usize) {
    let part = |text: &Rope, lines: &Range<usize>| {
        position::line_start(text, lines.start)..position::line_start(text, lines.end)
    };
    let (mut place, had) = (part(text, &changed.now), part(old, &changed.before));
    let had_ending = LineEnding::for_new_lines(old);
    let has_endings = LineEnding::of(text).is_some();
    let ending = if has_endings { LineEnding::for_new_lines(text) } else { had_ending };
    let mut lines = old.slice(had.clone()).to_string();
    if ending != had_ending {
        lines = lines.replace("\r\n", "\n").replace('\n', ending);
    }
    // The last line may have no ending, there and here.
    let is_line_start =
        |text: &Rope, at| position::line_start(text, position::line(text, at)) == at;
    let mut begins = 0;
    if !lines.is_empty() && !is_line_start(text, place.start) {
        lines.insert_str(0, ending);
        begins = ending.len();
    }
    let is_last = place.end == text.len() && had.end == old.len();
    if lines.is_empty() && is_last && place.start > 0 && !is_line_start(old, old.len()) {
        let before = position::line(text, place.start) - 1;
        let line = position::line_start(text, before);
        place.start = overterm_text::Line::at(text, line).text_end;
    }
    let begins = place.start + begins;
    (Change::new(place, lines), begins)
}

/// The one of `changes` that is where `place` is: its lines may be more or
/// fewer by now.
pub(crate) fn touching(changes: &[Mark], place: &Selection) -> Option<usize> {
    let touches =
        |(_, one): &(usize, &Mark)| one.place.start <= place.end && one.place.end >= place.start;
    let all = changes.iter().enumerate().filter(touches);
    all.min_by_key(|(_, one)| one.place.start.abs_diff(place.start)).map(|(index, _)| index)
}

/// Lines of the old text as they are drawn: no tab, and not a whole book.
fn drawn(old: &Rope, lines: &Range<usize>, tab: usize) -> Vec<SharedString> {
    let one = |line: usize| {
        let start = position::line_start(old, line);
        let end = overterm_text::Line::at(old, start).text_end;
        let mut words = String::new();
        let mut column = 0;
        for letter in old.slice(start..end).chars().take(LETTERS) {
            if letter == '\t' {
                let blanks = tab.max(1) - column % tab.max(1);
                words.extend(std::iter::repeat_n(' ', blanks));
                column += blanks;
            } else {
                words.push(letter);
                column += 1;
            }
        }
        SharedString::from(words)
    };
    let mut all: Vec<_> = lines.clone().take(SHOWN).map(one).collect();
    if lines.len() > SHOWN {
        all.push(format!("… {} more", lines.len() - SHOWN).into());
    }
    all
}

impl EditorPane {
    // Which one

    /// The change a line is in, or that is at an edge of it.
    fn change_at(&self, line: usize, is_lower_half: bool) -> Option<usize> {
        let (text, changes) = (self.text(), &self.marks.changes);
        let (start, end) = (position::line_start(text, line), position::line_start(text, line + 1));
        let holds = |one: &Mark| one.place.start < end && one.place.end > start;
        let gone = |at| changes.iter().position(|one| one.place == (at..at));
        let (near, far) = if is_lower_half { (end, start) } else { (start, end) };
        changes.iter().position(holds).or_else(|| gone(near)).or_else(|| gone(far))
    }

    fn change_at_caret(&self, cx: &App) -> Option<usize> {
        let caret = self.standing(cx)[0].0.start;
        self.change_at(position::line(self.text(), caret), false)
    }

    pub(crate) fn is_at_change(&self, cx: &App) -> bool {
        self.change_at_caret(cx).is_some()
    }

    // Opened and closed

    /// A press on a mark, before the view hears of it.
    pub(crate) fn presses_mark(
        &mut self,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let view = self.view.read(cx);
        let hit = view.hit_test(at).filter(|hit| !hit.spacer);
        let Some((InputHitArea::Gutter { column, .. }, Some(line))) =
            hit.map(|hit| (hit.area, hit.row))
        else {
            return false;
        };
        let is_lower = view.row_bounds(line).is_some_and(|row| at.y > row.center().y);
        let change = self.change_at(line, is_lower);
        let Some(index) = change.filter(|_| column == Some(GutterColumn::Decorations)) else {
            return false;
        };
        self.take_keyboard(window, cx);
        self.toggle_change(index, cx);
        true
    }

    pub(crate) fn show_old_lines(
        &mut self,
        _: &keys::ShowOldLines,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.change_at_caret(cx) {
            Some(index) => self.toggle_change(index, cx),
            None => self.say(UNCHANGED, cx),
        }
    }

    fn toggle_change(&mut self, index: usize, cx: &mut Context<Self>) {
        match &self.marks.opened {
            Some(opened) if opened.index == index => {
                self.close_change(cx);
            }
            _ => self.open_change(index, cx),
        }
    }

    pub(crate) fn open_change(&mut self, index: usize, cx: &mut Context<Self>) {
        // It is the same text for another change.
        let old = self.marks.opened.as_ref().and_then(|opened| opened.old.clone());
        // What was pressed stays under the pointer.
        let aim = self.aim_beside(self.marks.changes[index].place.start, cx);
        if self.close_change(cx) {
            self.aim.set(aim);
        }
        let mut opened = Opened::new(index, old);
        if opened.old.is_none() {
            let Some(asked) = self.ask_old_text(cx) else { return };
            opened.asking = Some(cx.spawn(async move |pane, cx| {
                let old = asked.await;
                let _ = pane.update(cx, |pane, cx| match (old, &mut pane.marks.opened) {
                    (Some(old), Some(opened)) => {
                        (opened.old, opened.asking) = (Some(old), None);
                        pane.write_old_lines(cx);
                    }
                    _ => {
                        pane.close_change(cx);
                        pane.say(UNREADABLE, cx);
                    }
                });
            }));
        }
        self.marks.opened = Some(opened);
        self.unfold_change(cx);
        self.set_spacers(cx);
        self.write_old_lines(cx);
    }

    /// Beside a line that is folded away there would be no rows.
    fn unfold_change(&mut self, cx: &mut Context<Self>) {
        if let Some((line, _)) = self.change_line() {
            let start = position::line_start(self.text(), line);
            self.reveal(&[(start..start, false)], cx);
        }
    }

    /// Without git: `old` is what the marks were compared with.
    #[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
    pub(crate) fn open_with(&mut self, index: usize, old: Rope, cx: &mut Context<Self>) {
        self.marks.opened = Some(Opened::new(index, Some(old)));
        self.open_change(index, cx);
    }

    /// The text the marks were compared with.
    fn ask_old_text(&self, cx: &App) -> Option<Task<Option<Rope>>> {
        let (files, file) = (self.options.files.clone()?, self.file()?.to_owned());
        let id = self.marks.committed.as_ref()?.id.clone();
        Some(cx.background_executor().spawn(async move { files.old_text(&file, &id).await }))
    }

    /// Whether there was one.
    pub(crate) fn close_change(&mut self, cx: &mut Context<Self>) -> bool {
        let rows = self.change_rows(cx);
        if self.marks.opened.take().is_none() {
            return false;
        }
        match (rows, self.view.read(cx).line_height()) {
            // The screen begins in it: with what is under it, then.
            (Some(rows), Some(height)) if rows.contains(&self.first_row(height, cx)) => {
                self.scroll_beside_change(rows.start, height, cx);
            }
            _ => self.aim.set(self.aim(cx)),
        }
        self.set_spacers(cx);
        cx.notify();
        true
    }

    /// The changes are others: the opened one was at `place`, and had `before`.
    pub(crate) fn change_follows(
        &mut self,
        place: &Selection,
        before: &Range<usize>,
        cx: &mut Context<Self>,
    ) {
        let index = touching(&self.marks.changes, place);
        let (Some(index), Some(opened)) = (index, &mut self.marks.opened) else {
            self.close_change(cx);
            return;
        };
        opened.index = index;
        if self.marks.changes[index].before != *before {
            self.write_old_lines(cx);
        }
        self.set_spacers(cx);
    }

    fn write_old_lines(&mut self, cx: &mut Context<Self>) {
        let marks = &mut self.marks;
        if let Some(opened) = &mut marks.opened
            && let Some(mark) = marks.changes.get(opened.index)
            && let Some(old) = &opened.old
        {
            opened.lines = drawn(old, &mark.before, self.options.tab_width);
            cx.notify();
        }
    }

    // Its rows

    /// The line its rows are beside, and whether they are over it: those of
    /// lines that are gone are where these were.
    fn change_line(&self) -> Option<(usize, bool)> {
        let place = &self.marks.changes.get(self.marks.opened.as_ref()?.index)?.place;
        let text = self.document.buffer().text();
        if !place.is_empty() {
            return Some((position::line(text, place.end - 1), false));
        }
        let line = position::line(text, place.start);
        Some((line, position::line_start(text, line) == place.start))
    }

    pub(crate) fn change_spacer(&self) -> Option<Spacer> {
        let (opened, (line, is_over)) = (self.marks.opened.as_ref()?, self.change_line()?);
        let mark = &self.marks.changes[opened.index];
        let color = if mark.before.is_empty() { self.look.added } else { self.look.removed };
        let spacer = if is_over { Spacer::above } else { Spacer::below };
        (opened.rows > 0).then(|| spacer(line, opened.rows).with_background(color.opacity(0.1)))
    }

    /// The view's rows that are its own; None while its line isn't seen.
    fn change_rows(&self, cx: &App) -> Option<Range<usize>> {
        let (rows, (line, is_over)) = (self.marks.opened.as_ref()?.rows, self.change_line()?);
        let own = self.view.read(cx).display_map().buffer_line_to_display_row_range(line)?;
        let first = if is_over { own.start.saturating_sub(rows) } else { own.end };
        Some(first..first + rows)
    }

    /// How many rows it takes, if others than it has.
    pub(crate) fn lacks_change_rows(&self) -> Option<usize> {
        let opened = self.marks.opened.as_ref()?;
        opened.wants.get().filter(|wants| *wants != opened.rows)
    }

    pub(crate) fn make_change_rows(&mut self, rows: usize, cx: &mut Context<Self>) {
        let Some(opened) = &mut self.marks.opened else { return };
        let is_new = opened.rows == 0;
        if !is_new {
            self.aim.set(self.aim(cx));
        }
        // Where they will be: the view makes them when it is next drawn.
        let first = self.change_rows(cx).map(|rows| rows.start);
        if let Some(opened) = &mut self.marks.opened {
            opened.rows = rows;
        }
        self.set_spacers(cx);
        let view = self.view.read(cx);
        let (Some(first), Some(height)) = (first.filter(|_| is_new), view.line_height()) else {
            return;
        };
        let seen = (view.input_bounds().size.height / height).floor() as usize;
        let top = self.first_row(height, cx);
        // As little as shows all of it, or its beginning.
        let wanted = top.max((first + rows).saturating_sub(seen)).min(first);
        if wanted != top {
            self.scroll_beside_change(wanted, height, cx);
        }
    }

    /// The first row on the screen.
    fn first_row(&self, height: Pixels, cx: &App) -> usize {
        (-self.view.read(cx).scroll_y_f64() / f64::from(f32::from(height))) as usize
    }

    /// Scrolls by something that stays where it is when the rows come or go.
    fn scroll_beside_change(&mut self, row: usize, height: Pixels, cx: &mut Context<Self>) {
        let opened = self.marks.opened.as_ref();
        let place = opened.and_then(|opened| self.marks.changes.get(opened.index));
        let at = place.map_or(0, |mark| match &mark.place {
            place if place.is_empty() => place.start.saturating_sub(1),
            place => place.start,
        });
        self.scroll_to(row as f64 * f64::from(f32::from(height)), at, cx);
    }

    // As it is drawn

    /// It is laid out when the view is, so that it scrolls with the text.
    pub(crate) fn change_box(&self, cx: &Context<Self>) -> Option<AnyElement> {
        self.marks.opened.as_ref()?.old.as_ref()?;
        let pane = cx.entity();
        let drawn = canvas(
            move |_, window, cx| Self::lay_change(&pane, window, cx),
            |_, laid, window, cx| {
                if let Some((mask, mut laid)) = laid {
                    window.with_content_mask(Some(mask), |window| laid.paint(window, cx));
                }
            },
        );
        Some(drawn.absolute().top_0().left_0().size_full().into_any_element())
    }

    fn lay_change(
        pane: &Entity<Self>,
        window: &mut Window,
        cx: &mut App,
    ) -> Option<(ContentMask<Pixels>, AnyElement)> {
        let this = pane.read(cx);
        let view = this.view.read(cx);
        let (height, area) = (view.line_height()?, view.input_bounds());
        let left = view.text_bounds()?.left() + view.text_origin_offset()?;
        let width = area.right() - left;
        let mut element = this.change_element(pane, (width, height), cx)?;
        let room = size(AvailableSpace::Definite(width), AvailableSpace::MaxContent);
        let takes = element.layout_as_root(room, window, cx);

        let this = pane.read(cx);
        let opened = this.marks.opened.as_ref()?;
        // What is rounded isn't a row.
        opened.wants.set(Some((takes.height / height - 0.1).ceil() as usize));
        let rows = this.change_rows(cx).filter(|rows| !rows.is_empty())?;
        let view = this.view.read(cx);
        let seen = view.visible_row_range()?.start;
        let from = view.display_map().buffer_line_to_display_row(seen);
        let top = view.row_bounds(seen)?.top() + height * (rows.start as f32 - from as f32);
        let bounds =
            Bounds::new(point(left, top), size(width, height * rows.len() as f32)).intersect(&area);
        if bounds.is_empty() {
            return None;
        }
        let mask = ContentMask { bounds };
        window.with_content_mask(Some(mask), |window| {
            element.prepaint_at(point(left, top), window, cx);
        });
        Some((mask, element))
    }

    fn change_element(
        &self,
        pane: &Entity<Self>,
        (width, height): (Pixels, Pixels),
        cx: &App,
    ) -> Option<AnyElement> {
        let opened = self.marks.opened.as_ref()?;
        let mark = self.marks.changes.get(opened.index)?;
        let words = SharedString::from(self.change_words(opened.index));
        let button = |id, sign, name, does: fn(&mut Self, &mut Window, &mut Context<Self>)| {
            let pane = pane.clone();
            self.button(id, sign, name)
                .text_color(self.look.text)
                .debug_selector(|| id.to_owned())
                .on_click(move |_, window, cx| pane.update(cx, |pane, cx| does(pane, window, cx)))
        };
        let head = div()
            .flex_none()
            .h(height)
            .flex()
            .items_center()
            .gap(px(4.))
            .overflow_hidden()
            .text_size(px(self.look.font_size * 0.9))
            .child(div().flex_none().pr(px(6.)).text_color(self.look.dim).child(words.clone()))
            .when(self.can_edit(), |head| {
                head.child(button("old-revert", "Revert", "Revert Hunk", Self::revert_opened))
            })
            .when(!mark.before.is_empty(), |head| {
                head.child(button("old-copy", "Copy", "Copy the old lines", Self::copy_old_lines))
            })
            .child(button("old-close", "×", "Close", |pane, _, cx| {
                pane.close_change(cx);
            }));
        let (wraps, by) = (self.wraps, self.view.read(cx).scroll_offset().x);
        let line = |words: &SharedString| {
            let line = div().flex_none().min_h(height).line_height(height).child(words.clone());
            if wraps { line } else { line.whitespace_nowrap().ml(by) }
        };
        let is_longer = opened.scroll.max_offset().y > px(0.);
        let lines = div()
            .id("old-lines")
            .debug_selector(|| "old-lines".to_owned())
            .max_h(height * ROWS as f32)
            .overflow_y_scroll()
            .track_scroll(&opened.scroll)
            .flex()
            .flex_col()
            // Else the wheel is the text's.
            .when(is_longer, |lines| lines.occlude())
            .children(opened.lines.iter().map(line));
        let all = div()
            .id("old")
            .role(gpui::Role::Group)
            .aria_label(words)
            .w(width)
            .flex()
            .flex_col()
            .block_mouse_except_scroll()
            .cursor_default()
            .on_mouse_down(MouseButton::Left, |_, window, cx| {
                // The text keeps the keyboard.
                window.prevent_default();
                cx.stop_propagation();
            })
            .child(head)
            .when(!opened.lines.is_empty(), |all| all.child(lines));
        Some(all.into_any_element())
    }

    // Put back

    /// The one that the caret is in.
    pub(crate) fn revert_hunk(
        &mut self,
        _: &keys::RevertHunk,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.change_at_caret(cx) {
            Some(index) => self.revert(index, window, cx),
            None => self.say(UNCHANGED, cx),
        }
    }

    fn revert_opened(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(opened) = &self.marks.opened {
            self.revert(opened.index, window, cx);
        }
    }

    /// Looked for again in the text as it is, which may be another than the
    /// marks are of; when it is edited meanwhile, nothing is done.
    fn revert(&mut self, index: usize, window: &mut Window, cx: &mut Context<Self>) {
        let marks = &self.marks;
        let (Some(mark), Some(committed)) = (marks.changes.get(index), &marks.committed) else {
            return;
        };
        let (place, lines) = (mark.place.clone(), committed.lines.clone());
        let old = marks.opened.as_ref().and_then(|opened| opened.old.clone());
        let old = match (old, self.ask_old_text(cx)) {
            (Some(old), _) => Task::ready(Some(old)),
            (None, Some(asked)) => asked,
            (None, None) => return,
        };
        let buffer = self.document.buffer();
        let (text, version) = (buffer.text().clone(), buffer.version());
        let made = cx.background_executor().spawn(async move {
            let old = old.await?;
            let changed = lines.changed_in(&Fingerprint::of(&text), &Cancel::default())?;
            let marks: Vec<_> = changed.iter().map(|one| Mark::new(one, &text)).collect();
            Some(put_back(&changed[touching(&marks, &place)?], &old, &text))
        });
        self.marks.reverting = Some(cx.spawn_in(window, async move |pane, cx| {
            let made = made.await;
            let _ = Self::in_window(&pane, cx, |pane, window, cx| {
                pane.marks.reverting = None;
                match made {
                    Some((change, at)) if pane.document.buffer().version() == version => {
                        pane.close_change(cx);
                        if pane.change_at_caret(cx).is_none() {
                            pane.leave_place(cx);
                        }
                        pane.marks.compare_now();
                        let selections = std::iter::once(at..at).collect();
                        let edit = Edit { changes: vec![change], selections };
                        pane.edit(edit, Kind::Command, window, cx);
                    }
                    Some(_) => pane.say("The text was changed meanwhile: nothing was done", cx),
                    None => pane.say(UNREADABLE, cx),
                }
            });
        }));
    }

    fn copy_old_lines(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        if let Some(opened) = &self.marks.opened
            && let Some(old) = &opened.old
            && let Some(mark) = self.marks.changes.get(opened.index)
        {
            let start = position::line_start(old, mark.before.start);
            let lines = old.slice(start..position::line_start(old, mark.before.end)).to_string();
            cx.write_to_clipboard(ClipboardItem::new_string(lines));
        }
    }
}

#[cfg(test)]
mod tests {
    use overterm_text::Buffer;
    use proptest::prelude::*;

    use super::*;

    fn changes(old: &Rope, text: &Rope) -> Vec<ChangedLines> {
        let (old, text) = (Fingerprint::of(old), Fingerprint::of(text));
        old.changed_in(&text, &Cancel::default()).unwrap()
    }

    /// All of them put back, or only one.
    fn back(old: &str, text: &str, one: Option<usize>) -> (String, Vec<usize>) {
        let (old, rope) = (Rope::from_str(old), Rope::from_str(text));
        let all = changes(&old, &rope);
        let all: Vec<_> = all
            .iter()
            .enumerate()
            .filter(|(index, _)| one.is_none_or(|one| one == *index))
            .map(|(_, changed)| put_back(changed, &old, &rope))
            .collect();
        let (changes, places) = all.into_iter().unzip::<_, _, Vec<_>, Vec<_>>();
        let mut buffer = Buffer::new(text);
        buffer.edit(Edit::carrying(changes, &[]), Kind::Command, &[]).unwrap();
        (buffer.text().to_string(), places)
    }

    #[test]
    fn each_is_put_back() {
        let old = "a\nb\nc\nd\n";
        let one = |text, index| {
            let (back, places) = back(old, text, Some(index));
            (back, places[0])
        };
        assert_eq!(one("a\nB\nBB\nc\nd\n", 0), (old.into(), 2));
        assert_eq!(one("a\nd\n", 0), (old.into(), 2));
        assert_eq!(one("new\na\nb\nc\nd\n", 0), (old.into(), 0));
        // The others stay.
        assert_eq!(one("A\nb\nc\nd\ne\n", 0), ("a\nb\nc\nd\ne\n".into(), 0));
        assert_eq!(one("A\nb\nc\nd\ne\n", 1), ("A\nb\nc\nd\n".into(), 8));
        assert_eq!(one("", 0), (old.into(), 0));
        assert_eq!(back("", "a\nb", None).0, "");
    }

    /// The last line has no ending: there, here, or in neither.
    #[test]
    fn the_last_line() {
        assert_eq!(back("a\nb\n", "a", None), ("a\nb\n".into(), vec![2]));
        assert_eq!(back("a\nb", "a\n", None), ("a\nb".into(), vec![2]));
        assert_eq!(back("a", "a\nb\n", None), ("a".into(), vec![1]));
        assert_eq!(back("a", "a\r\nb", None), ("a".into(), vec![1]));
        assert_eq!(back("a\n", "a\nb", None), ("a\n".into(), vec![2]));
        assert_eq!(back("a\nb", "a\nB\n", None), ("a\nb".into(), vec![2]));
        assert_eq!(back("a\nb\n", "a\nB", None), ("a\nb\n".into(), vec![2]));
    }

    /// They end as the text's own lines do.
    #[test]
    fn line_endings() {
        assert_eq!(back("a\nb\nc\n", "a\r\nc\r\n", None).0, "a\r\nb\r\nc\r\n");
        assert_eq!(back("a\r\nb\r\nc\r\n", "a\nc\n", None).0, "a\nb\nc\n");
        assert_eq!(back("a\r\nb\r\n", "a", None), ("a\r\nb\r\n".into(), vec![3]));
    }

    fn text() -> impl Strategy<Value = String> {
        let lines = proptest::collection::vec("[abş]{0,2}", 0..12);
        (lines, any::<bool>())
            .prop_map(|(lines, ends)| lines.join("\n") + if ends { "\n" } else { "" })
    }

    proptest! {
        #[test]
        fn all_put_back_is_what_was(old in text(), text in text(), crlf in any::<bool>()) {
            let text = if crlf { text.replace('\n', "\r\n") } else { text };
            let (rope, now) = (Rope::from_str(&old), Rope::from_str(&text));
            let all = changes(&rope, &now);
            let (whole, _) = back(&old, &text, None);
            prop_assert_eq!(changes(&rope, &Rope::from_str(&whole)), []);
            // To the letter where the end was other lines.
            let last = all.last().filter(|one| {
                position::line_start(&now, one.now.end) == now.len()
                    && position::line_start(&rope, one.before.end) == rope.len()
            });
            if last.is_some() {
                prop_assert_eq!(whole.replace("\r\n", "\n"), old.clone());
            }
            // One after another it comes to the same: each leaves less to do,
            // which may be cut into other parts than it was.
            let mut text = text;
            let lines = old.len() + text.len();
            for _ in 0..=lines {
                if changes(&rope, &Rope::from_str(&text)).is_empty() {
                    return Ok(());
                }
                (text, _) = back(&old, &text, Some(0));
            }
            prop_assert!(false, "it goes on and on");
        }
    }
}
