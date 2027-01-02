//! What the person's keys do, and settings that change while the pane is open.

use super::{PaneEvent, TerminalPane};
use crate::behind;
use crate::keys::Stroke;
use crate::settings::{POINT, TerminalSettings};
use ghostty_config::{
    Action, Adjust, Binding, CopyFormat, Keybinds, Modifiers, Neighbour, PhysicalKey, Press,
};
use ghostty_vt::{Clipboard, Scroll, TextFormat};
use gpui::{Context, KeyDownEvent, Window};

/// Whether the pane itself does an action. Another that is bound all the same
/// is given to the app, as [`PaneEvent::Asked`].
pub fn performs(action: &Action) -> bool {
    match action {
        Action::Copy(format) => *format != CopyFormat::Html,
        Action::Ignore
        | Action::Csi(_)
        | Action::Esc(_)
        | Action::Text(_)
        | Action::Reset
        | Action::Paste
        | Action::PasteSelection
        | Action::CopyUrl
        | Action::CopyTitle
        | Action::IncreaseFontSize(_)
        | Action::DecreaseFontSize(_)
        | Action::ResetFontSize
        | Action::SetFontSize(_)
        | Action::ClearScreen
        | Action::SelectAll
        | Action::ScrollToTop
        | Action::ScrollToBottom
        | Action::ScrollToSelection
        | Action::ScrollToRow(_)
        | Action::ScrollPageUp
        | Action::ScrollPageDown
        | Action::ScrollPages(_)
        | Action::ScrollLines(_)
        | Action::AdjustSelection(_)
        | Action::JumpToPrompt(_)
        | Action::StartSearch
        | Action::SearchSelection
        | Action::Search(_)
        | Action::NavigateSearch(_)
        | Action::EndSearch => true,
        _ => false,
    }
}

fn press(stroke: &Stroke) -> Press {
    let held = |modifier| stroke.modifiers.contains(modifier);
    let mut text = stroke.text.chars();
    let text = text.next().filter(|_| text.next().is_none());
    Press {
        key: u32::try_from(stroke.key as i32).ok().and_then(PhysicalKey::from_number),
        text,
        unshifted: stroke.unshifted,
        modifiers: Modifiers {
            shift: held(ghostty_vt::Modifiers::SHIFT),
            control: held(ghostty_vt::Modifiers::CONTROL),
            alt: held(ghostty_vt::Modifiers::ALT),
            command: held(ghostty_vt::Modifiers::SUPER),
        },
    }
}

/// What a key is bound to, of keys such as [`TerminalSettings`]' own: for the
/// rest of the window, where a pane doesn't have the keyboard.
pub fn binding<'a>(
    keybinds: &'a Keybinds,
    event: &KeyDownEvent,
    window: &Window,
) -> Option<&'a Binding> {
    keybinds.find(&press(&TerminalPane::stroke(&event.keystroke, window)))
}

impl TerminalPane {
    /// Does what a key is bound to; false when it is still the program's.
    pub(super) fn bound(
        &mut self,
        stroke: &Stroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        // One let go of unseen, in another window.
        self.swallowed.retain(|key| *key != stroke.key);
        let Some(binding) = self.settings.keybinds.find(&press(stroke)) else { return false };
        let Binding { actions, consumed, performable, .. } = binding.clone();
        let mut performed = false;
        for action in &actions {
            performed |= self.perform(action, window, cx);
        }
        if (performable && !performed) || !consumed {
            return false;
        }
        self.swallowed.push(stroke.key);
        true
    }

    /// A key pressed in the find bar: of those that are bound, the ones about
    /// the search are done there too. The others are the text's.
    pub(super) fn bound_in_bar(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let stroke = Self::stroke(&event.keystroke, window);
        let held = event.keystroke.modifiers;
        let types = !stroke.text.is_empty()
            && !stroke.text.chars().any(char::is_control)
            && !(held.control || held.platform);
        if types || event.prefer_character_input || self.is_composing_in_bar(cx) {
            return;
        }
        let Some(binding) = self.settings.keybinds.find(&press(&stroke)) else { return };
        let about_it = |action: &Action| {
            matches!(
                action,
                Action::StartSearch
                    | Action::SearchSelection
                    | Action::Search(_)
                    | Action::NavigateSearch(_)
                    | Action::EndSearch
            )
        };
        let actions = binding.actions.clone();
        if !actions.iter().all(about_it) {
            return;
        }
        let mut performed = false;
        for action in &actions {
            performed |= self.perform(action, window, cx);
        }
        if performed {
            cx.stop_propagation();
            self.swallow_after_bar(stroke.key);
        }
    }

    /// The bar closed at a key: the pane has the keyboard as it is let go of,
    /// and the program never heard of its being pressed.
    pub(super) fn swallow_after_bar(&mut self, key: ghostty_vt::Key) {
        if self.search.is_none() && !self.swallowed.contains(&key) {
            self.swallowed.push(key);
        }
    }

    /// The screen and what scrolled off it, but for the line being typed.
    pub fn clear(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.end_copy_mode(cx);
        self.perform(&Action::ClearScreen, window, cx);
    }

    /// Whether there was something to do it to.
    fn perform(&mut self, action: &Action, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.is_in_copy_mode() && self.performs_in_copy_mode(action, window, cx) {
            return true;
        }
        match action {
            Action::Ignore => {}
            Action::Csi(rest) => self.typed(format!("\x1b[{rest}").into_bytes(), cx),
            Action::Esc(rest) => self.typed(format!("\x1b{rest}").into_bytes(), cx),
            Action::Text(text) => self.typed(text.0.clone(), cx),
            Action::Reset => {
                self.ask(window, cx, ghostty_vt::Terminal::reset);
                self.rest();
                self.look(cx);
            }
            Action::Copy(format) => {
                let format = match format {
                    CopyFormat::Styled => TextFormat::Styled,
                    _ => TextFormat::Plain,
                };
                let Some(text) = self.selected(format) else { return false };
                self.clipboards.write(Clipboard::Standard, text, cx);
            }
            Action::Paste | Action::PasteSelection => {
                let from = match action {
                    Action::Paste => Clipboard::Standard,
                    _ => Clipboard::Primary,
                };
                let Some(text) = self.clipboards.read(from, cx) else { return false };
                self.put(&text, true, window, cx);
            }
            Action::CopyUrl => {
                let Some(link) = &self.link else { return false };
                self.clipboards.write(Clipboard::Standard, link.uri.clone(), cx);
            }
            Action::CopyTitle => {
                if self.title.is_empty() {
                    return false;
                }
                self.clipboards.write(Clipboard::Standard, self.title.clone(), cx);
            }
            Action::IncreaseFontSize(by) => self.zoom(Some(self.points() + by.max(0.0)), cx),
            Action::DecreaseFontSize(by) => self.zoom(Some(self.points() - by.max(0.0)), cx),
            Action::SetFontSize(size) => self.zoom(Some(*size), cx),
            Action::ResetFontSize => self.zoom(None, cx),
            Action::ClearScreen => {
                let Some(bytes) = self.ask(window, cx, ghostty_vt::Terminal::clear) else {
                    return false;
                };
                self.write(bytes);
                self.rest();
                self.look(cx);
            }
            Action::SelectAll => self.select_all(cx),
            Action::ScrollToTop => self.go(Scroll::Top, cx),
            Action::ScrollToBottom => self.go(Scroll::Bottom, cx),
            Action::ScrollToSelection => {
                let selection = self.terminal.with(|terminal| terminal.selection());
                let Some(selection) = selection else { return false };
                let first = selection.start.row.min(selection.end.row);
                self.go(Scroll::To(first.into()), cx);
            }
            Action::ScrollToRow(row) => self.go(Scroll::To(*row), cx),
            Action::ScrollPageUp => self.go(Scroll::Lines(-self.pages(1.0)), cx),
            Action::ScrollPageDown => self.go(Scroll::Lines(self.pages(1.0)), cx),
            Action::ScrollPages(pages) => self.go(Scroll::Lines(self.pages(*pages)), cx),
            Action::ScrollLines(lines) => self.go(Scroll::Lines((*lines).into()), cx),
            Action::AdjustSelection(adjust) => return self.adjust(*adjust, cx),
            Action::JumpToPrompt(count) => self.go(Scroll::Prompts((*count).into()), cx),
            Action::StartSearch => self.find(window, cx),
            Action::SearchSelection => {
                let Some(text) = self.selected(TextFormat::Plain) else { return false };
                self.find_text(&text, window, cx);
            }
            Action::Search(text) if text.is_empty() => return self.stop_finding(window, cx),
            Action::Search(text) => self.find_text(text, window, cx),
            Action::NavigateSearch(to) => {
                if self.search.is_none() {
                    return false;
                }
                self.choose(*to == Neighbour::Next, cx);
            }
            Action::EndSearch => return self.stop_finding(window, cx),
            action => {
                if self.can.clone().is_some_and(|can| !can(action, cx)) {
                    return false;
                }
                cx.emit(PaneEvent::Asked(action.clone()));
            }
        }
        true
    }

    /// What is another thing in copy mode, or nothing: no text goes to the program, and the
    /// view and the selection are the mode's.
    fn performs_in_copy_mode(
        &mut self,
        action: &Action,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match action {
            Action::Copy(CopyFormat::Styled) => {
                self.copy_and_leave(TextFormat::Styled, window, cx);
            }
            Action::Copy(_) => self.copy_and_leave(TextFormat::Plain, window, cx),
            Action::Paste => self.paste_in_copy_mode(Clipboard::Standard, window, cx),
            Action::PasteSelection => self.paste_in_copy_mode(Clipboard::Primary, window, cx),
            Action::StartSearch => self.find_in_copy_mode(window, cx),
            Action::Csi(_)
            | Action::Esc(_)
            | Action::Text(_)
            | Action::Reset
            | Action::ClearScreen
            | Action::SelectAll
            | Action::ScrollToTop
            | Action::ScrollToBottom
            | Action::ScrollToSelection
            | Action::ScrollToRow(_)
            | Action::ScrollPageUp
            | Action::ScrollPageDown
            | Action::ScrollPages(_)
            | Action::ScrollLines(_)
            | Action::AdjustSelection(_)
            | Action::JumpToPrompt(_)
            | Action::SearchSelection
            | Action::Search(_)
            | Action::NavigateSearch(_)
            | Action::EndSearch => self.refuse_in_copy_mode(None, window, cx),
            _ => return false,
        }
        true
    }

    fn pages(&self, pages: f32) -> isize {
        (pages * f32::from(self.size.rows)) as isize
    }

    pub(super) fn go(&mut self, to: Scroll, cx: &mut Context<Self>) {
        // Somebody is led elsewhere in it: to a command say.
        self.end_copy_mode(cx);
        self.rest();
        self.link = None;
        self.terminal.with(|terminal| terminal.scroll(to));
        self.look(cx);
    }

    /// Moves the end of the selection, and shows it.
    fn adjust(&mut self, adjust: Adjust, cx: &mut Context<Self>) -> bool {
        let adjust = match adjust {
            Adjust::Left => ghostty_vt::Adjust::Left,
            Adjust::Right => ghostty_vt::Adjust::Right,
            Adjust::Up => ghostty_vt::Adjust::Up,
            Adjust::Down => ghostty_vt::Adjust::Down,
            Adjust::PageUp => ghostty_vt::Adjust::PageUp,
            Adjust::PageDown => ghostty_vt::Adjust::PageDown,
            Adjust::Home => ghostty_vt::Adjust::Top,
            Adjust::End => ghostty_vt::Adjust::Bottom,
            Adjust::LineStart => ghostty_vt::Adjust::LineStart,
            Adjust::LineEnd => ghostty_vt::Adjust::LineEnd,
        };
        let moved = self.terminal.with(|terminal| {
            let selection = terminal.selection()?;
            let selection = terminal.adjusted(selection, adjust)?;
            let _ = terminal.select(Some(selection));
            let (row, now) = (u64::from(selection.end.row), terminal.scroll_position());
            if row < now.first {
                terminal.scroll(Scroll::To(row));
            } else if row >= now.first + now.shown {
                terminal.scroll(Scroll::To(row + 1 - now.shown));
            }
            Some(())
        });
        if moved.is_some() {
            self.rest();
            self.look(cx);
        }
        moved.is_some()
    }

    /// The font's size now, in points.
    fn points(&self) -> f32 {
        self.font_size() / POINT
    }

    pub(super) fn font_size(&self) -> f32 {
        self.zoomed.unwrap_or(self.settings.font_size)
    }

    /// Another font size for this pane alone, in points; none for the
    /// person's own again.
    pub(super) fn zoom(&mut self, points: Option<f32>, cx: &mut Context<Self>) {
        self.zoomed = points.map(|points| points.clamp(1.0, 255.0) * POINT);
        self.inks = None;
        cx.notify();
    }

    pub fn settings(&self) -> &TerminalSettings {
        &self.settings
    }

    /// Other settings, with the screen and the program left as they are. How
    /// many lines are kept is for terminals made after; a font size the person
    /// chose in this pane stays.
    pub fn apply(
        &mut self,
        settings: TerminalSettings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if settings == self.settings {
            return;
        }
        let before = std::mem::replace(&mut self.settings, settings);
        let now = self.settings.clone();
        self.ask(window, cx, |terminal| {
            // What a program set itself is its own.
            if now.colors != before.colors {
                let _ = terminal.set_colors(&now.colors);
            }
            if (now.cursor, now.cursor_blinks) != (before.cursor, before.cursor_blinks) {
                let _ = terminal.set_cursor(now.cursor, now.cursor_blinks);
            }
            if now.image_bytes != before.image_bytes {
                let _ = terminal.set_image_bytes(now.image_bytes.into());
            }
            terminal.set_option_as_alt(now.option_as_alt);
        });
        if now.behind != before.behind {
            self.behind = now.behind.as_ref().map(|it| behind::ask(it, cx));
        }
        if now.plain_links != before.plain_links {
            self.link = None;
        }
        self.guard_keys(cx);
        // The grid follows as it is drawn.
        self.inks = None;
        self.look(cx);
        cx.notify();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ghostty_vt::Key;

    /// Two crates have the keys, one for what the library takes and one for
    /// what the configuration names.
    #[test]
    fn a_keys_number_is_the_one_its_name_has() {
        let is = |key: Key, name: &str| {
            let found = u32::try_from(key as i32).ok().and_then(PhysicalKey::from_number);
            assert_eq!(found.map(PhysicalKey::name), Some(name), "{key:?}");
        };
        is(Key::Backquote, "backquote");
        is(Key::Digit0, "digit_0");
        is(Key::A, "key_a");
        is(Key::Z, "key_z");
        is(Key::Slash, "slash");
        is(Key::Enter, "enter");
        is(Key::ArrowUp, "arrow_up");
        is(Key::F1, "f1");
        is(Key::F25, "f25");
        is(Key::NumpadEnter, "numpad_enter");
        is(Key::Paste, "paste");
    }
}
