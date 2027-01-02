//! The commands, from their keys to the buffer.

use std::borrow::Cow;

use gpui::{App, ClipboardItem, Context, Window};
use gpui_base::input::{self as view, Enter};
use overterm_text::commands::{self, Direction, Occurrences};
use overterm_text::{Applied, Edit, Kind, LineEnding, Rope, Selection, Splice};

use crate::bridge::{self, Place, sorted};
use crate::colors::LONG_LINE;
use crate::filling::{Filling, Going};
use crate::input::put_at;
use crate::keys;
use crate::pane::{EditorEvent, EditorPane};

impl EditorPane {
    /// The view's selections, the active one first.
    pub(crate) fn places(&self, cx: &App) -> Vec<Place> {
        bridge::apart(self.view.read(cx).selections(), self.text())
    }

    /// Where the person is: the view's selections, or where it is to go when it
    /// has that much of the text. The active one is first.
    pub(crate) fn standing(&self, cx: &App) -> Vec<Place> {
        match self.filling.as_ref().and_then(Filling::going) {
            Some(places) => bridge::apart(places.to_vec(), self.text()),
            None => self.places(cx),
        }
    }

    /// Every change of the text by the person goes through here: to the
    /// buffer, and from there to the view.
    pub(crate) fn edit(
        &mut self,
        edit: Edit,
        kind: Kind,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.can_edit() {
            return;
        }
        let before = sorted(&self.standing(cx));
        match self.document.buffer_mut().edit(edit, kind, &before) {
            Ok(applied) => self.follow(applied, window, cx),
            Err(error) => debug_assert!(false, "{error}"),
        }
    }

    /// Brings the view, and all that follows the text, to the buffer's.
    pub(crate) fn follow(&mut self, applied: Applied, window: &mut Window, cx: &mut Context<Self>) {
        self.composing = None;
        let (whole, most) = (self.filling.is_none(), 4 * self.piece);
        let scrolled = self.view.read(cx).scroll_y_f64();
        let text = self.document.buffer().text();
        let (places, is_cut) = self
            .view
            .update(cx, |view, cx| bridge::follow(view, text, &applied, whole, most, window, cx));
        self.aim_at_caret(cx);
        let scrolled = is_cut.then_some(scrolled);
        self.fill(Going { scrolled, ..Going::to(places) }, window, cx);
        self.followed(&applied.splices, window, cx);
    }

    /// The view has what the buffer has; the rest is told.
    pub(crate) fn followed(
        &mut self,
        splices: &[Splice],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let text = self.document.buffer().text().clone();
        if !bridge::agrees(self.view.read(cx), &text, self.filling.is_some()) {
            // It never is so; if it were, what is seen would not be what is
            // saved. The view is given the whole text again.
            let held = self.view.read(cx).text();
            debug_assert!(false, "the view holds {held:?}, not {text:?}, after {splices:?}");
            let places = self.places(cx);
            self.view.update(cx, |view, cx| {
                view.set_value(text.to_string(), window, cx);
                view.set_selections(places, cx);
            });
        }
        self.seen = self.places(cx);
        self.whole_word = false;
        self.folds_follow(splices, cx);
        self.vim_follows(splices, cx);
        if !splices.is_empty() {
            self.mind_long_lines(splices, window, cx);
            if let Some(old) = self.colors.follow(&text, splices) {
                cx.background_executor().spawn(async move { drop(old) }).detach();
            }
            self.parse(cx);
            self.server_follows(splices, &text);
            self.picker_follows(splices);
            self.history_follows(splices);
            self.renaming_follows(splices);
            self.completion_follows(splices);
            self.signature_follows(splices);
            self.breadcrumb_follows(splices, cx);
            self.go_on();
            self.hover_goes();
            self.search_followed(splices, cx);
            self.marks_follow(splices, cx);
            self.conflicts_follow(splices, cx);
            self.live_reads(cx);
            cx.emit(EditorEvent::Changed);
        } else {
            self.live_looks(cx);
        }
        self.tell_unsaved(cx);
        cx.notify();
    }

    /// A line too long to wrap has come in: the text is wrapped no more.
    fn mind_long_lines(&mut self, splices: &[Splice], window: &mut Window, cx: &mut Context<Self>) {
        let grown = |splice: &Splice| {
            splice.new_end - splice.start > LONG_LINE
                || splice.old_end_point.line > splice.start_point.line
        };
        if self.has_long_lines || !splices.iter().any(grown) {
            return;
        }
        let text = self.document.buffer().text();
        let (first, last) = (splices.last(), splices.first());
        let (Some(first), Some(last)) = (first, last) else { return };
        let grown: isize =
            splices.iter().map(|splice| splice.new_end as isize - splice.old_end as isize).sum();
        let end = last.old_end.saturating_add_signed(grown).min(text.len());
        if bridge::longest_line(text, first.start.min(end)..end) > LONG_LINE {
            self.has_long_lines = true;
            self.set_wraps(false, window, cx);
        }
    }

    /// Text from elsewhere as this one takes it: with its line endings, and
    /// in a field of one line none.
    pub(crate) fn fitting<'a>(&self, text: &'a str) -> Cow<'a, str> {
        if self.is_line() {
            if !text.contains(['\n', '\r']) {
                return text.into();
            }
            return text.replace("\r\n", " ").replace(['\n', '\r'], " ").into();
        }
        let ending = LineEnding::for_new_lines(self.text());
        if !text.contains('\r') && (ending == "\n" || !text.contains('\n')) {
            return text.into();
        }
        let text = text.replace("\r\n", "\n").replace('\r', "\n");
        if ending == "\n" { text.into() } else { text.replace('\n', ending).into() }
    }

    /// Pasted, or given by a service: as many lines as there are carets go one
    /// to each.
    pub(crate) fn put(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.paste_command(text, cx) {
            return;
        }
        if let Some(edit) = self.note_link(text, cx) {
            return self.edit(edit, Kind::Command, window, cx);
        }
        let text = self.fitting(text);
        let selections = sorted(&self.standing(cx));
        let lines: Vec<&str> = text.lines().collect();
        let texts = if selections.len() > 1 && lines.len() == selections.len() {
            lines
        } else {
            vec![&*text]
        };
        self.edit(put_at(&selections, &texts), Kind::Command, window, cx);
    }

    /// One of the core's commands.
    fn command(
        &mut self,
        kind: Kind,
        window: &mut Window,
        cx: &mut Context<Self>,
        command: impl FnOnce(&Self, &Rope, &[Selection]) -> Option<Edit>,
    ) {
        let selections = sorted(&self.standing(cx));
        if let Some(edit) = command(self, self.text(), &selections) {
            self.edit(edit, kind, window, cx);
        }
    }

    fn delete(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        what: impl FnOnce(&Rope, &[Selection]) -> Edit,
    ) {
        self.command(Kind::Deleting, window, cx, |_, text, at| {
            let edit = what(text, at);
            // At the text's edge there is nothing to take out.
            edit.changes.iter().any(|change| !change.range.is_empty()).then_some(edit)
        });
        self.signature_hears("", cx);
    }

    fn select_occurrences(&mut self, found: Option<Occurrences>, cx: &mut Context<Self>) {
        let Some(Occurrences { selections, whole_word }) = found else { return };
        let before = self.places(cx);
        // The new one is where the view goes; it is the active one from now.
        let new = selections.iter().find(|one| before.iter().all(|(place, _)| place != *one));
        let active = new.or(selections.first()).cloned();
        let rest = selections.iter().filter(|one| Some(*one) != active.as_ref()).cloned();
        let places = active.iter().cloned().chain(rest).map(|one| (one, false)).collect();
        self.go(places, cx);
        self.document.buffer_mut().end_step();
        self.seen = self.places(cx);
        self.whole_word = whole_word;
        self.vim_looks(cx);
        self.live_looks(cx);
        self.primary_looks(cx);
        cx.notify();
    }

    /// The selections are others than after the last edit: what is typed now
    /// is a step of its own.
    pub(crate) fn looked_at(&mut self, cx: &mut Context<Self>) {
        let places = self.places(cx);
        if places != self.view.read(cx).selections() {
            self.view.update(cx, |view, cx| view.set_selections(places.clone(), cx));
        }
        if places != self.seen {
            self.stay();
            self.aim_looks(cx);
            // What can be copied, or opened, a menu says.
            let selects = |all: &[Place]| all.iter().any(|(one, _)| !one.is_empty());
            let is_told = selects(&places) != selects(&self.seen) || !self.folds.is_empty();
            if self.reveal(&places, cx) {
                self.aim_at_caret(cx);
            }
            self.seen = places;
            self.whole_word = false;
            self.document.buffer_mut().end_step();
            self.vim_looks(cx);
            self.live_looks(cx);
            self.primary_looks(cx);
            self.completion_looks(cx);
            self.signature_looks(cx);
            self.leave_hover(cx);
            self.breadcrumb_looks(cx);
            cx.emit(EditorEvent::Selected);
            // The foot says what is wrong where the caret is, or whose line it
            // is, and the bar over the text which conflict that is.
            let says = self.said.is_some()
                || !self.service.problems.is_empty()
                || self.tells_who()
                || self.tells_of_conflicts();
            self.go_on();
            if is_told || self.options.relative_line_numbers || says {
                cx.notify();
            }
        }
    }

    /// Whether [`take_back`](Self::take_back) has something to do.
    pub fn takes_back(&self, redo: bool) -> bool {
        let buffer = self.document.buffer();
        self.can_edit() && if redo { buffer.can_redo() } else { buffer.can_undo() }
    }

    /// The last edit, for who shows the text in another way: as Undo and Redo do it.
    pub fn take_back(&mut self, redo: bool, window: &mut Window, cx: &mut Context<Self>) {
        match redo {
            true => self.redo(&view::Redo, window, cx),
            false => self.undo(&view::Undo, window, cx),
        }
    }

    // Each key's

    pub(crate) fn undo(&mut self, _: &view::Undo, window: &mut Window, cx: &mut Context<Self>) {
        if self.can_edit()
            && !self.undo_as_vim(false, window, cx)
            && let Some(applied) = self.document.buffer_mut().undo()
        {
            self.follow(applied, window, cx);
        }
    }

    pub(crate) fn redo(&mut self, _: &view::Redo, window: &mut Window, cx: &mut Context<Self>) {
        if self.can_edit()
            && !self.undo_as_vim(true, window, cx)
            && let Some(applied) = self.document.buffer_mut().redo()
        {
            self.follow(applied, window, cx);
        }
    }

    pub(crate) fn cut(&mut self, _: &view::Cut, window: &mut Window, cx: &mut Context<Self>) {
        let texts = self.selected_texts(cx);
        if texts.is_empty() || !self.can_edit() {
            return;
        }
        cx.write_to_clipboard(ClipboardItem::new_string(texts.join("\n")));
        self.command(Kind::Command, window, cx, |_, _, at| Some(put_at(at, &[""])));
    }

    pub(crate) fn paste(&mut self, _: &view::Paste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(item) = cx.read_from_clipboard() {
            self.paste_item(&item, window, cx);
        }
    }

    pub(crate) fn enter(&mut self, enter: &Enter, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_line() {
            cx.emit(EditorEvent::Entered { shift: enter.shift });
            return;
        }
        self.command(Kind::Command, window, cx, |pane, text, at| {
            let plain = || commands::newline(text, at, pane.indent, pane.language_id());
            Some(pane.note_newline(text, at).unwrap_or_else(plain))
        });
    }

    pub(crate) fn tab(
        &mut self,
        _: &view::IndentInline,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_line() || !self.can_edit() {
            // To the next field.
            cx.propagate();
            return;
        }
        self.command(Kind::Command, window, cx, |pane, text, at| {
            Some(commands::insert_tab(text, at, pane.indent, pane.options.tab_width))
        });
    }

    pub(crate) fn back_tab(
        &mut self,
        _: &view::OutdentInline,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_line() || !self.can_edit() {
            cx.propagate();
            return;
        }
        self.outdent(&view::Outdent, window, cx);
    }

    pub(crate) fn indent(&mut self, _: &view::Indent, window: &mut Window, cx: &mut Context<Self>) {
        self.command(Kind::Command, window, cx, |pane, text, at| {
            commands::indent(text, at, pane.indent)
        });
    }

    pub(crate) fn outdent(
        &mut self,
        _: &view::Outdent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.command(Kind::Command, window, cx, |pane, text, at| {
            commands::outdent(text, at, pane.indent, pane.options.tab_width)
        });
    }

    pub(crate) fn backspace(
        &mut self,
        _: &view::Backspace,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.delete(window, cx, |text, at| {
            commands::delete_pair(text, at)
                .unwrap_or_else(|| commands::delete_character(text, at, Direction::Up))
        });
    }

    pub(crate) fn delete_forward(
        &mut self,
        _: &view::Delete,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.delete(window, cx, |text, at| commands::delete_character(text, at, Direction::Down));
    }

    pub(crate) fn delete_word_back(
        &mut self,
        _: &view::DeleteToPreviousWordStart,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.delete(window, cx, |text, at| commands::delete_word(text, at, Direction::Up));
    }

    pub(crate) fn delete_word_forward(
        &mut self,
        _: &view::DeleteToNextWordEnd,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.delete(window, cx, |text, at| commands::delete_word(text, at, Direction::Down));
    }

    pub(crate) fn delete_to_line_start(
        &mut self,
        _: &view::DeleteToBeginningOfLine,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.delete(window, cx, |text, at| commands::delete_to_line_edge(text, at, Direction::Up));
    }

    pub(crate) fn delete_to_line_end(
        &mut self,
        _: &view::DeleteToEndOfLine,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.delete(window, cx, |text, at| {
            commands::delete_to_line_edge(text, at, Direction::Down)
        });
    }

    pub(crate) fn insert_line_below(
        &mut self,
        _: &keys::InsertLineBelow,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_line() {
            cx.propagate();
            return;
        }
        self.command(Kind::Command, window, cx, |pane, text, at| {
            Some(commands::insert_line_below(text, at, pane.indent, pane.language_id()))
        });
    }

    pub(crate) fn insert_line_above(
        &mut self,
        _: &keys::InsertLineAbove,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_line() {
            cx.propagate();
            return;
        }
        self.command(Kind::Command, window, cx, |_, text, at| {
            Some(commands::insert_line_above(text, at))
        });
    }

    pub(crate) fn toggle_comment(
        &mut self,
        _: &keys::ToggleComment,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.command(Kind::Command, window, cx, |pane, text, at| {
            let style = pane.colors.language().or(pane.options.language)?.comment?;
            commands::toggle_comment(text, at, style)
        });
    }

    fn move_lines(&mut self, direction: Direction, window: &mut Window, cx: &mut Context<Self>) {
        self.command(Kind::Command, window, cx, |_, text, at| {
            commands::move_lines(text, at, direction)
        });
    }

    pub(crate) fn move_lines_up(
        &mut self,
        _: &keys::MoveLinesUp,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.move_lines(Direction::Up, window, cx);
    }

    pub(crate) fn move_lines_down(
        &mut self,
        _: &keys::MoveLinesDown,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.move_lines(Direction::Down, window, cx);
    }

    fn copy_lines(&mut self, direction: Direction, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_line() {
            return;
        }
        self.command(Kind::Command, window, cx, |_, text, at| {
            Some(commands::duplicate_lines(text, at, direction))
        });
    }

    pub(crate) fn copy_lines_up(
        &mut self,
        _: &keys::CopyLinesUp,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.copy_lines(Direction::Up, window, cx);
    }

    pub(crate) fn copy_lines_down(
        &mut self,
        _: &keys::CopyLinesDown,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.copy_lines(Direction::Down, window, cx);
    }

    pub(crate) fn delete_lines(
        &mut self,
        _: &keys::DeleteLines,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.command(Kind::Command, window, cx, |_, text, at| {
            Some(commands::delete_lines(text, at))
        });
    }

    pub(crate) fn join_lines(
        &mut self,
        _: &keys::JoinLines,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.command(Kind::Command, window, cx, |_, text, at| commands::join_lines(text, at));
    }

    pub(crate) fn select_next_match(
        &mut self,
        _: &keys::SelectNextMatch,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let selections = sorted(&self.standing(cx));
        let found = commands::select_next_occurrence(self.text(), &selections, self.whole_word);
        self.select_occurrences(found, cx);
    }

    pub(crate) fn select_all_matches(
        &mut self,
        _: &keys::SelectAllMatches,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let selections = sorted(&self.standing(cx));
        let found = commands::select_all_occurrences(self.text(), &selections, self.whole_word);
        self.select_occurrences(found, cx);
    }

    pub(crate) fn escape(&mut self, _: &view::Escape, window: &mut Window, cx: &mut Context<Self>) {
        let places = self.places(cx);
        if places.len() > 1 {
            self.view.update(cx, |view, cx| view.set_selections(vec![places[0].clone()], cx));
        } else if !self.close_change(cx) && !self.close_find(window, cx) {
            // Whoever this is a part of may have something to close.
            cx.propagate();
        }
    }

    pub(crate) fn selected_texts(&self, cx: &App) -> Vec<String> {
        let selections = sorted(&self.standing(cx));
        let text = |one: &Selection| self.text().slice(one.clone()).to_string();
        selections.iter().filter(|one| !one.is_empty()).map(text).collect()
    }
}
