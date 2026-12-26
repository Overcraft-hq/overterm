//! Vim's keys, joined to the pane. The engine (`overterm-vim`) says what a key
//! does; here is which keys it gets, how what it asks for is done, and what is
//! seen of it: the cursor, and the line at the foot.

use std::cell::Cell;
use std::ops::Range;
use std::time::Duration;

use gpui::{
    AnyElement, App, Bounds, ClipboardItem, ContentMask, Context, Entity, Focusable as _,
    InputPreference, Keystroke, KeystrokeEvent, Pixels, Role, SharedString, Subscription, Task,
    TextRun, TextStyle, Window, div, fill, prelude::*, px,
};
use gpui_base::input::{
    self as view, EditorLineNumberRenderer, FoldRange, RangeDecoration, RangeDecorationCollection,
    RangeDecorationStyle,
};
use overterm_text::{
    Applied, Buffer, Cancel, Edit, Finder, IndentStyle, Kind, Query, Selection, Splice, position,
};
use overterm_vim::{Answer, Do, Fold, Key, Memory, Mode, Scroll, Vim};

use crate::bridge::Place;
use crate::folding;
use crate::pane::{EditorEvent, EditorPane};

/// A key over a text as long as this may read all of it, and is pressed beside
/// the interface.
const FAR: usize = 1 << 20;
/// How long the interface waits for such a key; most take no time. After it
/// the pane goes on without, and the keys that come wait for this one.
const PATIENCE: Duration = Duration::from_millis(50);
/// The most matches marked at once, as the find bar's.
const MARKED: usize = 2_000;

pub(crate) struct Modal {
    engine: Vim,
    /// A key that takes long, on another thread.
    beside: Option<Beside>,
    /// What an input method puts together where nothing is typed: of no text.
    composing: Option<String>,
    /// Said at the foot until the next key, by the pane.
    said: Option<&'static str>,
    highlight: Option<Highlight>,
    /// Where the text is scrolled to at the next frame.
    scrolled: Cell<Option<f64>>,
    /// What changes now is the engine's own doing.
    is_doing: bool,
    /// The last key was a dead one: the next is the system's to finish.
    after_dead: bool,
    /// The view's own caret isn't drawn.
    hides_caret: bool,
    /// From this many bytes on.
    far: usize,
    _keys: Subscription,
}

/// What `/` found, marked in what is seen.
struct Highlight {
    query: Query,
    finder: Finder,
    marks: RangeDecorationCollection,
    /// Of which text, and what of it.
    marked: Option<(u64, Range<usize>)>,
    #[cfg(test)]
    count: usize,
}

struct Beside {
    /// What was pressed since, in its order.
    waiting: Vec<Waiting>,
    _task: Task<()>,
}

enum Waiting {
    Key(Keystroke),
    /// An input method's.
    Text(String),
}

/// The pane as the engine is told of it, but for the text and the clipboard.
struct About {
    selection: Selection,
    reversed: bool,
    screen: Range<usize>,
    indent: IndentStyle,
    tab_width: usize,
    language: Option<&'static str>,
    read_only: bool,
}

impl About {
    fn pane<'a>(
        &'a self,
        buffer: &'a Buffer,
        clipboard: &'a dyn Fn() -> Option<String>,
    ) -> overterm_vim::Pane<'a> {
        overterm_vim::Pane {
            buffer,
            selection: self.selection.clone(),
            reversed: self.reversed,
            screen: self.screen.clone(),
            indent: self.indent,
            tab_width: self.tab_width,
            language: self.language,
            read_only: self.read_only,
            clipboard,
        }
    }
}

/// What a key came to. The buffer is changed already, the view is not.
struct Came {
    taken: bool,
    applied: Option<Applied>,
    todo: Vec<Do>,
    said: Option<&'static str>,
}

/// A key pressed on another thread, and what it was pressed on as it is now.
pub(crate) struct Pressed {
    engine: Vim,
    buffer: Buffer,
    /// The buffer's version before it.
    version: u64,
    came: Came,
}

/// Gives the engine `key`, and does to the buffer what it asks for.
fn press(
    engine: &mut Vim,
    buffer: &mut Buffer,
    key: &Key,
    about: &About,
    clipboard: &dyn Fn() -> Option<String>,
) -> Came {
    let Answer { taken, mut todo } = engine.key(key, &about.pane(buffer, clipboard));
    let is_change = |ask: &Do| matches!(ask, Do::Edit { .. } | Do::Undo(_) | Do::Redo(_));
    let Some(at) = todo.iter().position(is_change) else {
        return Came { taken, applied: None, todo, said: None };
    };
    let mut said = None;
    let applied = match todo.remove(at) {
        Do::Edit { edit, before } => change(engine, buffer, edit, before),
        ask => {
            let redo = matches!(ask, Do::Redo(_));
            if let Do::Undo(times) | Do::Redo(times) = ask
                && times > 1
            {
                let rest = if redo { Do::Redo(times - 1) } else { Do::Undo(times - 1) };
                todo.insert(at, rest);
            }
            let applied = step(engine, buffer, redo);
            if applied.is_none() {
                said = Some(if redo { "Nothing to redo" } else { "Nothing to undo" });
            }
            applied
        }
    };
    if applied.is_some() {
        // Where the cursor was to be before the change.
        let mut index = 0;
        todo.retain(|ask| {
            index += 1;
            index > at || !matches!(ask, Do::Select { .. })
        });
    }
    Came { taken, applied, todo, said }
}

fn change(engine: &mut Vim, buffer: &mut Buffer, edit: Edit, before: Selection) -> Option<Applied> {
    match buffer.edit(edit, Kind::Command, &[before]) {
        Ok(applied) => {
            engine.followed(buffer, &applied.splices);
            Some(applied)
        }
        Err(error) => {
            debug_assert!(false, "{error}");
            None
        }
    }
}

/// One step back, or forward again, with the cursor where Vim has it then.
fn step(engine: &mut Vim, buffer: &mut Buffer, redo: bool) -> Option<Applied> {
    let mut applied = if redo { buffer.redo() } else { buffer.undo() }?;
    engine.followed(buffer, &applied.splices);
    applied.selections = vec![engine.undone(buffer, &applied, redo)];
    Some(applied)
}

/// Whose a key is that both Vim and the editor have: this is the one place
/// that says. In Vim's mode they are all Vim's (on Linux and Windows `^F` is a
/// page down, `^D` half of one, `^[` Esc), but where Control is what copies,
/// `^C` copies when something is selected. Such a key is Vim's `y` then: it
/// copies, and ends the selection.
fn copies(key: &Key, selects: bool) -> bool {
    !cfg!(target_os = "macos") && selects && *key == Key::Control('c')
}

/// The first row that is wholly seen. A pixel's part, lost on the way, takes
/// none off.
fn first_row(above: f64, line: f64) -> f64 {
    (above / line - 0.05).ceil().max(0.)
}

fn hides(fold: &FoldRange, line: usize) -> bool {
    (fold.start_line + 1..fold.end_line).contains(&line)
}

/// Esc, by any of its names.
fn ends(key: &Key) -> bool {
    matches!(key, Key::Escape | Key::Control('[' | 'c'))
}

/// The keys a keystroke is to Vim; none when it is the app's or the system's.
fn keys_of(event: &KeystrokeEvent, mode: Mode) -> Vec<Key> {
    let Keystroke { modifiers, key, key_char } = &event.keystroke;
    if modifiers.platform {
        return Vec::new();
    }
    let named = match key.as_str() {
        "escape" => Some(Key::Escape),
        "enter" => Some(Key::Enter),
        "backspace" => Some(Key::Backspace),
        "tab" => Some(Key::Tab),
        "delete" => Some(Key::Delete),
        "left" => Some(Key::Left),
        "right" => Some(Key::Right),
        "up" => Some(Key::Up),
        "down" => Some(Key::Down),
        "home" => Some(Key::Home),
        "end" => Some(Key::End),
        "pageup" => Some(Key::PageUp),
        "pagedown" => Some(Key::PageDown),
        _ => None,
    };
    if let Some(named) = named {
        // With a modifier they select, go by words, move lines: the pane's.
        let is_plain = !modifiers.control
            && !modifiers.alt
            && (!modifiers.shift || matches!(named, Key::Escape | Key::Enter | Key::Backspace));
        let is_vims = is_plain || mode == Mode::CommandLine;
        return if is_vims { vec![named] } else { Vec::new() };
    }
    // What the layout types with AltGr, which Windows says as Control and Alt.
    let is_typed = event.input_preference == InputPreference::CharacterInput;
    if modifiers.control && !is_typed {
        let mut chars = key.chars();
        return match (chars.next(), chars.next()) {
            (Some(char), None) if !modifiers.alt && !modifiers.shift => {
                char.to_lowercase().map(Key::Control).take(1).collect()
            }
            _ => Vec::new(),
        };
    }
    let Some(text) = key_char else { return Vec::new() };
    // Option gives a Mac's layout its brackets. What else it gives may be a
    // shortcut; if it is none, it comes back as typed text.
    let is_layouts = is_typed || (cfg!(target_os = "macos") && text.is_ascii());
    if modifiers.alt && !is_layouts {
        return Vec::new();
    }
    Key::typed(text)
}

/// A dead key as Windows gives it, with the sign it has alone. Elsewhere one
/// has no sign at all, and is no key to Vim for that.
fn is_dead(event: &KeystrokeEvent) -> bool {
    let modifiers = event.keystroke.modifiers;
    event.input_preference == InputPreference::CharacterInput
        && !modifiers.control
        && !modifiers.alt
}

impl EditorPane {
    /// With Vim's keys, or without them. `memory` is what they remember
    /// (registers, the last search, what `.` does): the same one for all the
    /// panes of an app. A pane of one line has none.
    pub fn set_vim(&mut self, memory: Option<Memory>, window: &mut Window, cx: &mut Context<Self>) {
        self.options.vim.clone_from(&memory);
        if self.is_line() || memory.is_some() == self.vim.is_some() {
            return;
        }
        self.end_composing(window, cx);
        self.highlight(None, cx);
        self.vim = memory.map(|memory| {
            let (pane, focus) = (cx.weak_entity(), self.view.focus_handle(cx));
            // Before the keys' bindings and before the text.
            let keys = cx.intercept_keystrokes(move |event, window, cx| {
                // In the middle of a shortcut of several keys it is that one's.
                if !focus.is_focused(window) || window.has_pending_keystrokes() {
                    return;
                }
                let taken = pane.update(cx, |pane, cx| pane.pressed(event, window, cx));
                if matches!(taken, Ok(true)) {
                    cx.stop_propagation();
                }
            });
            Modal {
                engine: Vim::new(memory),
                beside: None,
                composing: None,
                said: None,
                highlight: None,
                scrolled: Cell::default(),
                is_doing: false,
                after_dead: false,
                hides_caret: true,
                far: FAR,
                _keys: keys,
            }
        });
        let is_on = self.vim.is_some();
        self.view.update(cx, |view, cx| {
            view.set_folding(is_on, window, cx);
            // `H` is the first line of the screen, and `zt` puts one there.
            view.set_cursor_surrounding_lines(is_on.then_some(0), window, cx);
        });
        self.dress(cx);
        self.vim_looks(cx);
        cx.notify();
    }

    /// Numbers the lines from the caret's, which keeps its own.
    pub fn set_relative_line_numbers(&mut self, relative: bool, cx: &mut Context<Self>) {
        self.options.relative_line_numbers = relative;
        cx.notify();
    }

    /// The mode Vim's keys are in, when they are on.
    pub fn vim_mode(&self) -> Option<Mode> {
        self.vim.as_ref().map(|vim| vim.engine.mode())
    }

    /// Another text: nothing of the old one's.
    pub(crate) fn reset_vim(&mut self, cx: &mut Context<Self>) {
        self.highlight(None, cx);
        if let Some(vim) = &mut self.vim {
            vim.engine.reset();
            (vim.beside, vim.composing, vim.said) = (None, None, None);
            vim.hides_caret = true;
        }
    }

    /// What is typed goes into the text, and isn't a command.
    pub(crate) fn types(&self) -> bool {
        self.vim_mode().is_none_or(|mode| mode == Mode::Insert)
    }

    pub(crate) fn hides_caret(&self) -> bool {
        self.vim.as_ref().is_some_and(|vim| vim.hides_caret)
    }

    /// A key is being pressed beside the interface: the text is to stay as it
    /// is until that is done.
    pub(crate) fn is_beside(&self) -> bool {
        self.vim.as_ref().is_some_and(|vim| vim.beside.is_some())
    }

    // The keys

    /// A keystroke, before anything else hears of it; whether it was Vim's.
    fn pressed(
        &mut self,
        event: &KeystrokeEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(vim) = &mut self.vim else { return false };
        let mode = vim.engine.mode();
        if is_dead(event) {
            vim.after_dead = true;
            return false;
        }
        if std::mem::take(&mut vim.after_dead) && event.keystroke.key_char.is_some() {
            // Taken here, the system would keep the accent for the key after.
            return false;
        }
        let mut keys = keys_of(event, mode);
        if vim.beside.is_some() {
            if keys.iter().any(ends) {
                vim.beside = None;
                self.press(&Key::Escape, window, cx);
                return true;
            }
            return self.wait(&event.keystroke);
        }
        if let [key] = &mut keys[..]
            && copies(key, self.standing(cx).iter().any(|(place, _)| !place.is_empty()))
        {
            if !matches!(mode, Mode::Visual | Mode::VisualLine) {
                // The pane's own copies, and leaves the selection.
                return false;
            }
            *key = Key::Letter("y".into());
        }
        let [key] = &keys[..] else {
            let Some(text) = event.keystroke.key_char.as_deref() else { return false };
            if keys.is_empty() || self.types() {
                return false;
            }
            // A layout's key of several letters.
            self.type_commands(text, window, cx);
            return true;
        };
        if self.press(key, window, cx) {
            return true;
        }
        let is_escape = matches!(key, Key::Control('[' | 'c'));
        if is_escape {
            // By another name, and with nothing of Vim's to end.
            window.dispatch_action(Box::new(view::Escape), cx);
        }
        is_escape
    }

    /// Typed at once, by an input method or a dead key, where nothing is
    /// typed into the text.
    pub(crate) fn type_commands(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(Modal { beside: Some(beside), .. }) = &mut self.vim {
            beside.waiting.push(Waiting::Text(text.to_owned()));
            return;
        }
        let mut rest = text;
        for key in Key::typed(text) {
            if self.is_beside() || self.types() {
                // What came before takes long, or began an insert.
                self.type_text(None, rest, window, cx);
                return;
            }
            self.press(&key, window, cx);
            let length = match &key {
                Key::Letter(letter) => letter.len(),
                _ if rest.starts_with("\r\n") => 2,
                _ => 1,
            };
            rest = &rest[length.min(rest.len())..];
        }
    }

    /// What an input method is putting together where nothing is typed.
    pub(crate) fn compose_command(&mut self, text: &str, cx: &mut Context<Self>) {
        if let Some(vim) = &mut self.vim {
            vim.composing = (!text.is_empty()).then(|| text.to_owned());
            cx.notify();
        }
    }

    /// The same, as far as it is.
    pub(crate) fn composed_command(&self) -> Option<&str> {
        self.vim.as_ref()?.composing.as_deref()
    }

    /// Pasted while a line is typed at the foot: into that.
    pub(crate) fn paste_command(&mut self, text: &str, cx: &mut Context<Self>) -> bool {
        let Some(vim) = &mut self.vim else { return false };
        let is_line = vim.engine.mode() == Mode::CommandLine;
        if is_line {
            // A line that was copied whole is meant without its end.
            vim.engine.paste(text.trim_end_matches(['\r', '\n']));
            cx.notify();
        }
        is_line
    }

    /// One key; whether it was Vim's. If not, it is the pane's.
    fn press(&mut self, key: &Key, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(vim) = &mut self.vim else { return false };
        let mode = vim.engine.mode();
        if mode == Mode::Insert && !ends(key) {
            return false;
        }
        (vim.said, vim.composing) = (None, None);
        let far = vim.far;
        self.end_composing(window, cx);
        // Every key that finds, or that ends a command, may; Esc never does.
        let reads = match mode {
            Mode::Insert | Mode::Replace => false,
            Mode::CommandLine => *key == Key::Enter,
            _ => matches!(key, Key::Letter(_) | Key::Enter | Key::Control('r')),
        };
        if reads && self.text().len() >= far {
            self.press_beside(key.clone(), window, cx);
            return true;
        }
        let about = self.about(cx);
        let Some(vim) = &mut self.vim else { return false };
        let app: &App = cx;
        let clipboard = || app.read_from_clipboard().and_then(|item| item.text());
        let buffer = self.document.buffer_mut();
        let came = press(&mut vim.engine, buffer, key, &about, &clipboard);
        // An arrow moves nothing in the text while a line is typed.
        let taken = came.taken || (mode == Mode::CommandLine && !matches!(key, Key::Control(_)));
        self.came(came, window, cx);
        taken
    }

    /// A key as a job for any thread.
    pub(crate) fn job(&self, key: Key, cx: &App) -> impl FnOnce() -> Option<Pressed> + use<> {
        let engine = self.vim.as_ref().map(|vim| vim.engine.clone());
        let (mut buffer, about) = (self.document.buffer().clone(), self.about(cx));
        // The system's clipboard is the interface's to read, and only what
        // puts asks for it.
        let puts = matches!(&key, Key::Letter(letter) if ["p", "P", "."].contains(&&**letter));
        let clipboard = if puts { cx.read_from_clipboard() } else { None };
        let clipboard = clipboard.and_then(|item| item.text());
        move || {
            let (mut engine, version) = (engine?, buffer.version());
            let came = press(&mut engine, &mut buffer, &key, &about, &|| clipboard.clone());
            Some(Pressed { engine, buffer, version, came })
        }
    }

    fn press_beside(&mut self, key: Key, window: &mut Window, cx: &mut Context<Self>) {
        let job = self.job(key, cx);
        let job = cx.background_executor().spawn(async move { job() });
        let job = match cx.foreground_executor().block_with_timeout(PATIENCE, job) {
            Ok(pressed) => {
                if let Some(pressed) = pressed {
                    self.take_over(pressed, window, cx);
                }
                return;
            }
            Err(job) => job,
        };
        let focus = self.view.focus_handle(cx);
        let task = cx.spawn_in(window, async move |pane, cx| {
            let pressed = job.await;
            let waiting = pane.update_in(cx, |pane, window, cx| {
                let beside = pane.vim.as_mut().and_then(|vim| vim.beside.take());
                if let Some(pressed) = pressed {
                    pane.take_over(pressed, window, cx);
                }
                beside.map_or(Vec::new(), |beside| beside.waiting)
            });
            // As if they were pressed now. If one of them takes long again,
            // the rest come to wait for that one.
            for one in waiting.unwrap_or_default() {
                let _ = match one {
                    Waiting::Key(key) => cx.update(|window, cx| {
                        // They were meant for this pane, and for nothing that
                        // has the keyboard since.
                        if focus.is_focused(window) {
                            window.dispatch_keystroke(key, cx);
                        }
                    }),
                    Waiting::Text(text) => pane
                        .update_in(cx, |pane, window, cx| pane.type_text(None, &text, window, cx)),
                };
            }
        });
        if let Some(vim) = &mut self.vim {
            vim.beside = Some(Beside { waiting: Vec::new(), _task: task });
        }
        cx.notify();
    }

    /// Any key while another is being pressed; whether it waits.
    fn wait(&mut self, key: &Keystroke) -> bool {
        let is_dead = key.key_char.is_none()
            && key.modifiers
                == gpui::Modifiers { shift: key.modifiers.shift, ..Default::default() }
            && key.key.chars().count() == 1;
        if let Some(Modal { beside: Some(beside), .. }) = &mut self.vim
            && !is_dead
        {
            beside.waiting.push(Waiting::Key(key.clone()));
            return true;
        }
        // It comes back from the input method, as what it makes.
        false
    }

    /// What was pressed elsewhere takes the place of what is here.
    pub(crate) fn take_over(
        &mut self,
        pressed: Pressed,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Pressed { engine, buffer, version, came } = pressed;
        if self.document.buffer().version() != version {
            // Its owner gave the pane another text, or the file changed.
            self.press(&Key::Escape, window, cx);
            if let Some(vim) = &mut self.vim {
                vim.said = Some("The text changed meanwhile: nothing was done");
            }
            return;
        }
        let Some(vim) = &mut self.vim else { return };
        vim.engine = engine;
        self.document.buffer_mut().go_on_as(buffer);
        self.came(came, window, cx);
    }

    // What it asks for

    /// The rest of what a key came to.
    fn came(&mut self, came: Came, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(vim) = &mut self.vim {
            vim.said = came.said;
        }
        if let Some(applied) = came.applied {
            self.follow_vim(applied, window, cx);
        }
        for ask in came.todo {
            self.make(ask, window, cx);
        }
        self.unfold_here(cx);
        self.show_mode(cx);
    }

    fn make(&mut self, ask: Do, window: &mut Window, cx: &mut Context<Self>) {
        match ask {
            Do::Edit { edit, before } => {
                let Some(vim) = &mut self.vim else { return };
                let applied = change(&mut vim.engine, self.document.buffer_mut(), edit, before);
                if let Some(applied) = applied {
                    self.follow_vim(applied, window, cx);
                }
            }
            Do::Undo(times) | Do::Redo(times) => {
                let redo = matches!(ask, Do::Redo(_));
                for _ in 0..times {
                    if !self.step_as_vim(redo, window, cx) {
                        break;
                    }
                }
            }
            Do::Select { selection, reversed } => self.go(vec![(selection, reversed)], cx),
            Do::Join(since) => {
                self.document.buffer_mut().join(since);
                self.tell_unsaved(cx);
            }
            Do::Copy(text) => cx.write_to_clipboard(ClipboardItem::new_string(text)),
            Do::Scroll(to) => self.scroll(to, cx),
            Do::Fold(what) => self.fold(what, window, cx),
            Do::Highlight(query) => self.highlight(query, cx),
            Do::Save => {
                if self.has_file() {
                    self.save(window, cx).detach();
                }
            }
            Do::SaveAndClose => {
                if self.has_file() {
                    let saved = self.save(window, cx);
                    cx.spawn(async move |pane, cx| {
                        if saved.await {
                            let close = EditorEvent::Close { discard: false };
                            let _ = pane.update(cx, |_, cx| cx.emit(close));
                        }
                    })
                    .detach();
                }
            }
            Do::SaveAll => cx.emit(EditorEvent::SaveAll),
            Do::Close { discard } => cx.emit(EditorEvent::Close { discard }),
            Do::CloseAll { discard } => cx.emit(EditorEvent::CloseAll { discard }),
        }
    }

    fn has_file(&mut self) -> bool {
        let has = self.document.file().is_some();
        if let Some(vim) = &mut self.vim
            && !has
        {
            vim.said = Some("This text has no file");
        }
        has
    }

    fn follow_vim(&mut self, applied: Applied, window: &mut Window, cx: &mut Context<Self>) {
        self.is_vims(true);
        self.follow(applied, window, cx);
        self.is_vims(false);
    }

    fn is_vims(&mut self, is_doing: bool) {
        if let Some(vim) = &mut self.vim {
            vim.is_doing = is_doing;
        }
    }

    fn step_as_vim(&mut self, redo: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(vim) = &mut self.vim else { return false };
        let applied = step(&mut vim.engine, self.document.buffer_mut(), redo);
        let is_done = applied.is_some();
        if let Some(applied) = applied {
            self.follow_vim(applied, window, cx);
        }
        is_done
    }

    /// The pane's own undo, by a menu or its key: as `u` does it, unless
    /// something is being typed. Whether it was Vim's to do.
    pub(crate) fn undo_as_vim(
        &mut self,
        redo: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        match self.vim_mode() {
            None | Some(Mode::Insert | Mode::Replace) => return false,
            Some(Mode::Normal) => {}
            // The first may only end half a command.
            Some(_) => {
                for _ in 0..2 {
                    self.press(&Key::Escape, window, cx);
                }
            }
        }
        self.step_as_vim(redo, window, cx);
        self.unfold_here(cx);
        self.show_mode(cx);
        true
    }

    /// The cursor: in a visual selection inside of it.
    pub(crate) fn cursor(&self, cx: &App) -> usize {
        let visual = self.vim.as_ref().and_then(|vim| vim.engine.visual_cursor());
        let cursor = visual.unwrap_or_else(|| {
            let (place, reversed) = &self.standing(cx)[0];
            if *reversed { place.start } else { place.end }
        });
        position::clamp(self.text(), cursor)
    }

    fn about(&self, cx: &App) -> About {
        let (selection, reversed) = self.standing(cx).swap_remove(0);
        About {
            selection,
            reversed,
            screen: self.screen(cx),
            indent: self.indent,
            tab_width: self.options.tab_width,
            language: self.language_id(),
            read_only: !self.can_edit(),
        }
    }

    /// How high a line is and how much of the text is seen, with how far that
    /// is from its beginning.
    fn window_of(&self, cx: &App) -> Option<(f64, f64, f64)> {
        let view = self.view.read(cx);
        let line = f64::from(f32::from(view.line_height()?));
        let seen = f64::from(f32::from(view.input_bounds().size.height));
        let asked = self.vim.as_ref().and_then(|vim| vim.scrolled.get());
        let above = asked.unwrap_or_else(|| -view.scroll_y_f64());
        (line > 0. && seen >= line).then_some((line, seen, above))
    }

    /// The lines that are wholly on the screen.
    fn screen(&self, cx: &App) -> Range<usize> {
        let Some((line, seen, above)) = self.window_of(cx) else {
            return 0..position::lines(self.text());
        };
        let map = self.view.read(cx).display_map();
        let last = map.display_row_count().saturating_sub(1);
        let line_at = |row: f64| map.display_row_to_buffer_line((row as usize).min(last));
        let first = first_row(above, line);
        let end = ((above + seen) / line + 0.05).floor();
        line_at(first)..line_at((end - 1.).max(first)) + 1
    }

    fn scroll(&mut self, to: Scroll, cx: &mut Context<Self>) {
        let Some((line, seen, above)) = self.window_of(cx) else { return };
        let (cursor, view) = (self.cursor(cx), self.view.read(cx));
        if cursor > view.text().len() {
            return;
        }
        let row = view.display_map().offset_to_display_row(cursor, false) as f64;
        let above = match to {
            Scroll::Top => row * line,
            Scroll::Center => row * line - (seen - line) / 2.,
            Scroll::Bottom => (row + 1.) * line - seen,
            Scroll::Lines(lines) => (first_row(above, line) + lines as f64) * line,
        };
        // Never away from the cursor.
        let above = above.clamp((row + 1.) * line - seen, row * line).max(0.);
        if let Some(vim) = &self.vim {
            vim.scrolled.set(Some(above));
        }
        self.view.update(cx, |view, cx| view.set_scroll_y_f64(-above, cx));
    }

    fn fold(&mut self, what: Fold, window: &mut Window, cx: &mut Context<Self>) {
        self.fill_whole(window, cx);
        let (text, width) = (self.text().clone(), self.options.tab_width);
        let line = position::line(&text, self.cursor(cx));
        let mut folds = self.view.read(cx).display_map().folded_ranges().to_vec();
        let own = folds.iter().position(|fold| fold.start_line == line);
        let found = match (what, own) {
            (Fold::OpenAll, _) => {
                folds.clear();
                true
            }
            (Fold::Open | Fold::Toggle, Some(own)) => {
                folds.remove(own);
                true
            }
            (Fold::Open, None) => false,
            (Fold::Close | Fold::Toggle, _) => {
                let is_open = |line| folds.iter().all(|fold| fold.start_line != line);
                let block = folding::around(&text, line, width, is_open);
                folds.extend(block);
                block.is_some()
            }
            (Fold::CloseAll, _) => {
                let all = folding::all(&text, width);
                let is_any = !all.is_empty();
                folds = if is_any { all } else { folds };
                is_any
            }
        };
        if !found {
            if let Some(vim) = &mut self.vim {
                let is_long = what == Fold::CloseAll && position::lines(&text) > folding::FAR;
                let long = "This text is too long to fold all of it";
                vim.said = Some(if is_long { long } else { "No fold here" });
            }
            return;
        }
        self.set_folds(folds, cx);
        // The cursor goes to the line that stays.
        let mut folds = self.view.read(cx).display_map().folded_ranges().iter();
        if let Some(outer) = folds.find(|fold| hides(fold, line)) {
            let start = position::line_start(&text, outer.start_line);
            self.go(vec![(start..start, false)], cx);
        }
    }

    /// The cursor came into a fold: it is opened, and those around it.
    fn unfold_here(&mut self, cx: &mut Context<Self>) {
        let map = self.view.read(cx).display_map();
        if map.folded_ranges().is_empty() {
            return;
        }
        let line = position::line(self.text(), self.cursor(cx));
        if map.is_buffer_line_hidden(line) {
            let mut folds = map.folded_ranges().to_vec();
            folds.retain(|fold| !hides(fold, line));
            self.set_folds(folds, cx);
        }
    }

    fn set_folds(&mut self, folds: Vec<FoldRange>, cx: &mut Context<Self>) {
        self.view.update(cx, |view, cx| {
            // Those left out would be let go, but what they hide stay hidden.
            view.unfold_all(cx);
            // Only what is folded can be: a mark is beside its line, and none
            // beside the others.
            view.apply_highlighter_fold_candidates(folds, cx);
            view.fold_all(cx);
        });
    }

    fn highlight(&mut self, query: Option<Query>, cx: &mut Context<Self>) {
        let Some(vim) = &mut self.vim else { return };
        if vim.highlight.as_ref().map(|old| &old.query) == query.as_ref() {
            return;
        }
        if let Some(old) = vim.highlight.take() {
            old.marks.dispose(cx);
        }
        vim.highlight = query.and_then(|query| {
            // One that isn't a pattern is looked for as it is written.
            let written = |_| Finder::new(&Query { regex: false, ..query.clone() });
            let finder = Finder::new(&query).or_else(written).ok().flatten()?;
            let marks = self
                .view
                .update(cx, |view, cx| view.create_range_decorations_collection(vec![], cx));
            Some(Highlight {
                query,
                finder,
                marks,
                marked: None,
                #[cfg(test)]
                count: 0,
            })
        });
        cx.notify();
    }

    /// Whether what is seen lacks the marks of what `/` found.
    pub(crate) fn lacks_highlight(&self, seen: &Range<usize>) -> bool {
        let highlight = self.vim.as_ref().and_then(|vim| vim.highlight.as_ref());
        highlight.is_some_and(|highlight| {
            let version = self.document.buffer().version();
            highlight.marked.as_ref() != Some(&(version, seen.clone()))
        })
    }

    pub(crate) fn mark_highlight(&mut self, seen: &Range<usize>, cx: &mut Context<Self>) {
        if !self.lacks_highlight(seen) {
            return;
        }
        let buffer = self.document.buffer();
        let Some(Modal { highlight: Some(highlight), .. }) = &mut self.vim else { return };
        let found =
            highlight.finder.find_all(buffer.text(), seen.clone(), MARKED, &Cancel::default());
        let color = self.look.found;
        #[cfg(test)]
        (highlight.count = found.matches.len());
        let marks = found.matches.into_iter().map(|place| {
            RangeDecoration::new(place).with_style(RangeDecorationStyle::Fill).with_color(color)
        });
        highlight.marks.set(marks.collect(), cx);
        highlight.marked = Some((buffer.version(), seen.clone()));
    }

    /// Another look: they are drawn again.
    pub(crate) fn forget_highlight_marks(&mut self) {
        if let Some(Modal { highlight: Some(highlight), .. }) = &mut self.vim {
            highlight.marked = None;
        }
    }

    // What others do

    /// The text changed: by typing, by another command of the pane's, by
    /// someone else.
    pub(crate) fn vim_follows(&mut self, splices: &[Splice], cx: &mut Context<Self>) {
        let Some(vim) = &mut self.vim else { return };
        if vim.is_doing {
            return;
        }
        if !splices.is_empty() {
            vim.engine.followed(self.document.buffer(), splices);
        }
        let (place, _) = self.standing(cx).swap_remove(0);
        let Some(vim) = &self.vim else { return };
        let is_vims = match vim.engine.mode() {
            Mode::Normal => false,
            // Else what was selected went, or a command left another selection.
            Mode::Visual | Mode::VisualLine => vim.engine.visual_cursor().is_some_and(|cursor| {
                let ends = [place.start, position::letter_before(self.text(), place.end)];
                !place.is_empty()
                    && (ends.contains(&cursor)
                        || vim.engine.mode() == Mode::VisualLine && place.contains(&cursor))
            }),
            _ => true,
        };
        if !is_vims {
            self.vim_looks(cx);
        }
    }

    /// The selections may be others than the engine left.
    pub(crate) fn vim_looks(&mut self, cx: &mut Context<Self>) {
        if self.vim.is_none() {
            return;
        }
        let about = self.about(cx);
        let Some(vim) = &mut self.vim else { return };
        let todo = vim.engine.selected(&about.pane(self.document.buffer(), &|| None));
        for ask in todo {
            match ask {
                Do::Select { selection, reversed } => self.go(vec![(selection, reversed)], cx),
                Do::Join(since) => {
                    self.document.buffer_mut().join(since);
                    self.tell_unsaved(cx);
                }
                ask => debug_assert!(false, "{ask:?} of a selection"),
            }
        }
        self.unfold_here(cx);
        self.show_mode(cx);
    }

    // What is seen

    /// After a frame.
    pub(crate) fn vim_was_drawn(&self) {
        if let Some(vim) = &self.vim {
            vim.scrolled.set(None);
        }
    }

    fn show_mode(&mut self, cx: &mut Context<Self>) {
        let Some(vim) = &mut self.vim else { return };
        let hides = !matches!(vim.engine.mode(), Mode::Insert | Mode::Replace);
        if std::mem::replace(&mut vim.hides_caret, hides) != hides {
            self.dress(cx);
        }
        cx.notify();
    }

    /// The letters the block cursors are on, as they are drawn.
    fn blocks(&self, cx: &App) -> Vec<Range<usize>> {
        let (Some(vim), Some(seen)) = (&self.vim, self.seen(cx)) else { return Vec::new() };
        let text = self.text();
        let cursor = |(index, (place, reversed)): (usize, &Place)| {
            let at = match vim.engine.visual_cursor() {
                Some(cursor) if index == 0 => cursor,
                _ if place.is_empty() || *reversed => place.start,
                _ => position::letter_before(text, place.end),
            };
            let at = position::clamp(text, at);
            let is_end = at == text.len()
                || text.byte(at) == b'\n'
                || (text.byte(at) == b'\r' && at + 1 < text.len() && text.byte(at + 1) == b'\n');
            at..if is_end { at } else { position::letter_after(text, at) }
        };
        let places = self.places(cx);
        let blocks = places.iter().enumerate().map(cursor);
        blocks.filter(|at| (seen.start..=seen.end).contains(&at.start)).collect()
    }

    /// The block cursors, over the letters they are on: the view draws only a
    /// caret between two. After the view, and before what lies over it.
    pub(crate) fn paint_cursors(pane: &Entity<Self>, window: &mut Window, cx: &mut App) {
        let this = pane.read(cx);
        let view = this.view.read(cx);
        if !this.hides_caret()
            || !view.focus_handle(cx).is_focused(window)
            || !window.is_window_active()
        {
            return;
        }
        let (Some(area), Some(line)) = (view.text_bounds(), view.line_height()) else { return };
        let (look, size) = (this.look.clone(), px(this.look.font_size));
        let mut drawn = Vec::new();
        for place in this.blocks(cx) {
            let Some(caret) = view.range_to_bounds(&(place.start..place.start)) else { continue };
            let letter = this.text().slice(place.clone()).to_string();
            let is_drawn = !letter.is_empty() && !letter.chars().any(char::is_control);
            let shown = SharedString::from(if is_drawn { letter } else { " ".into() });
            let run = TextRun {
                len: shown.len(),
                font: look.font.clone(),
                color: look.background,
                background_color: None,
                underline: None,
                strikethrough: None,
            };
            let shaped = window.text_system().shape_line(shown, size, &[run], None);
            // As wide as the view has it: a tab goes to its stop.
            let whole = view
                .range_to_bounds(&place)
                .filter(|whole| whole.size.height < line * 1.5 && whole.size.width > px(0.));
            let width = whole.map_or(shaped.width(), |whole| whole.size.width);
            drawn.push((Bounds::new(caret.origin, gpui::size(width, line)), shaped, is_drawn));
        }
        // Not over the numbers when the text is scrolled to the side.
        let gutter = view.text_origin_offset().unwrap_or_default();
        let mut area = area;
        area.origin.x += gutter;
        area.size.width -= gutter;
        window.with_content_mask(Some(ContentMask { bounds: area }), |window| {
            for (block, letter, is_drawn) in drawn {
                window.paint_quad(fill(block, look.caret));
                if is_drawn {
                    let align = gpui::TextAlign::Left;
                    let _ = letter.paint(block.origin, line, align, None, window, cx);
                }
            }
        });
    }

    /// Vim's last line, at the pane's foot: what is being typed there, what
    /// was said, or the mode, and the keys that wait for more.
    pub(crate) fn foot(&self) -> Option<AnyElement> {
        let vim = self.vim.as_ref()?;
        let (look, engine) = (&self.look, &vim.engine);
        let mode = match engine.mode() {
            Mode::Normal | Mode::CommandLine => "NORMAL",
            Mode::Insert => "INSERT",
            Mode::Replace => "REPLACE",
            Mode::Visual => "VISUAL",
            Mode::VisualLine => "VISUAL LINE",
        };
        let said = if vim.beside.is_some() { Some("Working… Esc stops it") } else { vim.said };
        let line = engine.command_line().filter(|_| said.is_none());
        let words = said.or(line).or(engine.message());
        let left: SharedString =
            words.map_or_else(|| format!("-- {mode} --"), str::to_owned).into();
        let right = engine.pending() + vim.composing.as_deref().unwrap_or_default();
        let mut label =
            words.map_or_else(|| format!("{} mode", mode.to_lowercase()), str::to_owned);
        if !right.is_empty() {
            label = format!("{label}, {right}");
        }
        let is_line = line.is_some();
        Some(
            div()
                .id("vim")
                .role(Role::Status)
                .aria_label(SharedString::from(label))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(12.))
                .h(px(24.))
                .px(px(12.))
                .border_t_1()
                .border_color(look.border)
                .text_size(px(12.))
                .line_height(px(18.))
                .text_color(if words.is_some() { look.text } else { look.dim })
                // Longer than there is room for, a line shows its end.
                .child(
                    div()
                        .flex()
                        .flex_1()
                        .min_w_0()
                        .child(
                            div()
                                .flex()
                                .min_w_0()
                                .overflow_hidden()
                                .when(is_line, |line| line.justify_end())
                                .child(div().flex_none().whitespace_nowrap().child(left)),
                        )
                        .when(is_line, |foot| {
                            foot.child(div().flex_none().w(px(7.)).h(px(16.)).bg(look.caret))
                        }),
                )
                .child(div().flex_none().whitespace_nowrap().child(SharedString::from(right)))
                .into_any_element(),
        )
    }

    #[cfg(test)]
    pub(crate) fn engine(&self) -> &Vim {
        &self.vim.as_ref().expect("Vim is on").engine
    }

    #[cfg(test)]
    pub(crate) fn said(&self) -> Option<&'static str> {
        self.vim.as_ref().and_then(|vim| vim.said)
    }

    /// How many of what `/` found are marked, when any are to be.
    #[cfg(test)]
    pub(crate) fn highlights(&self) -> Option<usize> {
        let highlight = self.vim.as_ref()?.highlight.as_ref()?;
        Some(highlight.count)
    }

    /// Whatever its length, the text counts as a long one.
    #[cfg(test)]
    pub(crate) fn always_press_beside(&mut self) {
        if let Some(vim) = &mut self.vim {
            vim.far = 0;
        }
    }
}

/// The lines' numbers, counted from the caret's.
pub(crate) struct Relative {
    /// The caret's own, from 1.
    pub line: usize,
}

impl EditorLineNumberRenderer for Relative {
    fn measure_line_numbers(
        &self,
        digits: usize,
        style: &TextStyle,
        window: &Window,
    ) -> (Pixels, Pixels) {
        ().measure_line_numbers(digits, style, window)
    }

    fn shape_line_number(
        &self,
        number: usize,
        is_active: bool,
        style: &TextStyle,
        window: &Window,
        cx: &App,
    ) -> gpui::ShapedLine {
        let number = if number == self.line { number } else { number.abs_diff(self.line) };
        ().shape_line_number(number, is_active, style, window, cx)
    }
}
