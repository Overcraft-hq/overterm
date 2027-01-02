//! Copy mode: the pane read, selected and copied with the keyboard, and the program none the
//! wiser. Which key does what is [`crate::copying`]'s.
//!
//! The terminal goes on under it. It keeps the places for us ([`Mark`]), so the cursor, the
//! selection and the view stay on their lines as output comes, as the oldest go and as the
//! pane gets another width. What is selected is the terminal's own selection: it is drawn,
//! copied and handed to an agent as any other.

use std::collections::HashMap;
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

use ghostty_vt::{
    Clipboard, Frame, Key as Pressed, Mark, Modifiers, Point, Scroll, Selection, Terminal,
    TextFormat, Written,
};
use gpui::accesskit::Role;
use gpui::{
    AnyElement, Context, FontWeight, KeyDownEvent, Pixels, SharedString, Task, TextRun, Window,
    div, prelude::*, px,
};

use super::{PaneEvent, TerminalPane, search};
use crate::copying::{Copying, Key, Outcome, Page, Selecting};
use crate::element::Reading;
use crate::ink::color;
use crate::keys::Stroke;
use crate::select::{self, Unit};

/// How long the interface waits for a search. What takes longer is read beside it.
const WAIT: Duration = Duration::from_millis(100);
/// Between two looks at whether that is still wanted.
const BATCH: Duration = Duration::from_millis(30);

const NOT_PASTED: &str = "Nothing pasted: the pane is in copy mode";

pub(super) struct CopyMode {
    it: Copying,
    places: Places,
    /// The first line in view before; none when that was the newest output.
    home: Option<Mark>,
    /// The size, and which of the two screens: the places are of one.
    of: (u16, u16, bool),
    /// What the terminal looks for now.
    asked: String,
    looking: Option<Task<()>>,
    /// The cells its cursor covers in the newest frame.
    cells: Range<u16>,
    /// Where the text is in what shows.
    pub marks: Vec<search::Mark>,
}

/// Where everything is, kept by the terminal.
#[derive(Default)]
struct Places {
    top: Option<Mark>,
    cursor: Option<Mark>,
    anchor: Option<Mark>,
}

/// The terminal's lines, each read once for as long as nothing changes.
struct Lines<'a> {
    terminal: &'a Terminal,
    size: (u16, u32, u32),
    read: HashMap<u32, Rc<Written>>,
}

impl<'a> Lines<'a> {
    fn of(terminal: &'a mut Terminal) -> Self {
        let (size, total) = (terminal.size(), terminal.scroll_position().total);
        let total = u32::try_from(total).unwrap_or(u32::MAX);
        Self { terminal, size: (size.cols, size.rows.into(), total), read: HashMap::new() }
    }
}

impl Page for Lines<'_> {
    fn cols(&self) -> u16 {
        self.size.0
    }

    fn rows(&self) -> u32 {
        self.size.1
    }

    fn total(&self) -> u32 {
        self.size.2
    }

    fn row(&mut self, row: u32) -> Rc<Written> {
        let read = || Rc::new(self.terminal.written(row));
        Rc::clone(self.read.entry(row).or_insert_with(read))
    }
}

fn first(terminal: &Terminal) -> u32 {
    u32::try_from(terminal.scroll_position().first).unwrap_or(u32::MAX)
}

fn is_of(terminal: &mut Terminal) -> (u16, u16, bool) {
    let size = terminal.size();
    (size.cols, size.rows, terminal.modes().alternate_screen)
}

/// The places a text begins at, the oldest first; those with its very letters alone if
/// it is to be exact.
fn places(terminal: &mut Terminal, exact: Option<&str>) -> Vec<Point> {
    let all = terminal.all_matches();
    let mut places: Vec<Point> =
        all.iter().filter(|it| is_exactly(terminal, it, exact)).map(|it| it.start).collect();
    places.sort();
    places
}

fn is_exactly(terminal: &Terminal, found: &Selection, exact: Option<&str>) -> bool {
    exact.is_none_or(|text| terminal.text(found, TextFormat::Plain) == text)
}

impl CopyMode {
    fn new(terminal: &mut Terminal) -> Self {
        let scroll = terminal.scroll_position();
        let (top, cursor) = (first(terminal), terminal.cursor());
        // Where the program is, when that is what shows.
        let at = scroll.is_at_bottom().then_some(cursor);
        let it = Copying::new(top, at, &mut Lines::of(terminal));
        let home = if at.is_none() { terminal.mark(Point::new(0, top)) } else { None };
        let mut mode = Self {
            it,
            places: Places::default(),
            home,
            of: is_of(terminal),
            asked: String::new(),
            looking: None,
            cells: 0..1,
            marks: Vec::new(),
        };
        mode.keep(terminal);
        mode
    }

    /// Has the terminal show and keep what is so now.
    fn keep(&mut self, terminal: &mut Terminal) {
        let selection = self.it.selection(&mut Lines::of(terminal));
        if terminal.selection() != selection {
            let _ = terminal.select(selection);
        }
        if first(terminal) != self.it.top {
            terminal.scroll(Scroll::To(self.it.top.into()));
        }
        self.places = Places {
            top: terminal.mark(Point::new(0, self.it.top)),
            cursor: terminal.mark(self.it.cursor),
            anchor: self.it.anchor.and_then(|it| terminal.mark(it)),
        };
    }

    /// Finds everything again after output: first of all, whatever is done.
    fn hold(&mut self, terminal: &mut Terminal) {
        let of = is_of(terminal);
        let is_same_screen = self.of.2 == of.2;
        let mut place =
            |mark: &Option<Mark>| terminal.position(mark.as_ref()?).filter(|_| is_same_screen);
        let (top, cursor) = (place(&self.places.top), place(&self.places.cursor));
        let anchor = place(&self.places.anchor);
        let is_resized = self.of != of;
        self.of = of;
        let Some(cursor) = cursor else {
            self.it.lost(first(terminal), &mut Lines::of(terminal));
            return self.keep(terminal);
        };
        // Of a selection whose beginning is gone there is what is left.
        let anchor = self.it.anchor.map(|_| anchor.unwrap_or_default());
        let top = top.map_or(0, |it| it.row);
        let before = (self.it.top, self.it.cursor, self.it.anchor);
        if is_resized || before != (top, cursor, anchor) {
            self.it.carried(top, cursor, anchor, &mut Lines::of(terminal));
            self.keep(terminal);
        } else if first(terminal) != top {
            terminal.scroll(Scroll::To(top.into()));
        }
    }

    /// Does something to it, as it stands now.
    fn on<R>(
        &mut self,
        terminal: &mut Terminal,
        does: impl FnOnce(&mut Copying, &mut Lines) -> R,
    ) -> R {
        self.hold(terminal);
        let done = does(&mut self.it, &mut Lines::of(terminal));
        self.keep(terminal);
        done
    }

    fn exact(&self) -> Option<&str> {
        self.it.is_exact().then_some(self.it.needle.as_str())
    }

    pub fn frame(&mut self, terminal: &mut Terminal) -> Arc<Frame> {
        self.hold(terminal);
        self.cells = self.it.cursor_cells(&mut Lines::of(terminal));
        let frame = terminal.frame();
        self.marks.clear();
        if !self.asked.is_empty() {
            let found = terminal.matches_in_view();
            let found = found.iter().filter(|it| is_exactly(terminal, it, self.exact()));
            let rows = found.flat_map(|it| search::on_rows(it, &frame));
            self.marks =
                rows.map(|(row, cols)| search::Mark { row, cols, chosen: false }).collect();
        }
        frame
    }

    /// Its cursor in a frame.
    pub fn reading(&self, frame: &Frame) -> Option<Reading> {
        let row = u64::from(self.it.cursor.row).checked_sub(frame.scroll.first)?;
        let row = u16::try_from(row).ok().filter(|it| usize::from(*it) < frame.rows.len())?;
        let is_first = self.it.anchor.is_some_and(|it| self.it.cursor < it);
        Some(Reading { row, cols: self.cells.clone(), is_first })
    }

    /// What its line says, the longest first.
    fn words(&self, composing: &str) -> Vec<String> {
        const TITLE: &str = "Copy Mode";
        if let Some(typing) = &self.it.typing {
            let sign = if typing.forward { '/' } else { '?' };
            let needle = format!("{sign}{}{composing}▏", typing.needle);
            return vec![format!("{needle}   ↩ search · esc cancel"), needle];
        }
        if let Some(said) = &self.it.said {
            return vec![format!("{TITLE} · {said}"), said.clone(), TITLE.into()];
        }
        if let Some(rows) = self.it.selected_rows() {
            let count = if rows == 1 { "1 line".into() } else { format!("{rows} lines") };
            return vec![
                format!("{TITLE} · {count} · y copy · o other end · esc leave"),
                format!("{TITLE} · y copy · esc leave"),
                TITLE.into(),
            ];
        }
        vec![
            format!("{TITLE} · v select · V lines · / search · esc leave"),
            format!("{TITLE} · v select · esc leave"),
            TITLE.into(),
        ]
    }
}

impl TerminalPane {
    /// Whether its keys move and select in it, and none reaches the program.
    pub fn is_in_copy_mode(&self) -> bool {
        self.copy_mode.is_some()
    }

    /// Whether there is a screen to go over yet.
    pub fn can_copy_mode(&self) -> bool {
        self.launch.is_none() && self.size.cols > 1 && self.size.rows > 1
    }

    /// Into it, or out with the view back where it was.
    pub fn toggle_copy_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_in_copy_mode() {
            return self.leave_copy_mode(cx);
        }
        if !self.can_copy_mode() {
            return;
        }
        self.stop_finding(window, cx);
        self.composed("", window, cx);
        self.rest();
        (self.picked, self.dragging, self.link) = (false, None, None);
        self.copy_mode = Some(self.terminal.with(CopyMode::new));
        self.copy_mode_changed(cx);
    }

    pub fn leave_copy_mode(&mut self, cx: &mut Context<Self>) {
        let Some(mode) = self.end_copy_mode(cx) else { return };
        self.terminal.with(|terminal| {
            let is_same_screen = mode.of.2 == terminal.modes().alternate_screen;
            let to = match &mode.home {
                Some(home) if is_same_screen => {
                    // Its lines may be gone: then those that are the oldest now.
                    terminal.position(home).map_or(Scroll::Top, |it| Scroll::To(it.row.into()))
                }
                _ => Scroll::Bottom,
            };
            terminal.scroll(to);
        });
        self.look(cx);
    }

    /// Out of it, and the view is whoever's wants it next.
    pub(super) fn end_copy_mode(&mut self, cx: &mut Context<Self>) -> Option<CopyMode> {
        let mode = self.copy_mode.take()?;
        self.terminal.with(|terminal| {
            let _ = (terminal.find(""), terminal.select(None));
        });
        (self.picked, self.dragging) = (false, None);
        self.composing.clear();
        self.composing_selection = 0..0;
        self.rest();
        self.copy_mode_changed(cx);
        Some(mode)
    }

    fn copy_mode_changed(&mut self, cx: &mut Context<Self>) {
        cx.emit(PaneEvent::CopyMode);
        cx.notify();
        self.look(cx);
    }

    /// The newest frame, of the lines it is on while it is in the mode.
    pub(super) fn newest(&mut self) -> Arc<Frame> {
        match &mut self.copy_mode {
            Some(mode) => self.terminal.with(|terminal| mode.frame(terminal)),
            None => self.terminal.frame(),
        }
    }

    // Its keys.

    /// A key pressed in it, which is never the program's.
    pub(super) fn key_in_copy_mode(
        &mut self,
        event: &KeyDownEvent,
        stroke: &Stroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let is_command = event.keystroke.modifiers.platform;
        if !self.composing.is_empty() {
            // The rest of a key that an input method is putting together.
            if !is_command {
                cx.stop_propagation();
            }
            return;
        }
        // What the system makes of it comes as text.
        if stroke.dead || event.prefer_character_input {
            return;
        }
        if self.is_typing_a_needle() {
            if !self.key_of_needle(stroke, window, cx) && !self.bound(stroke, window, cx) {
                if is_command {
                    return;
                }
                window.play_system_bell();
            }
        } else if let Some(key) = Key::of(stroke) {
            self.press_in_copy_mode(key, window, cx);
        } else if !self.bound(stroke, window, cx) {
            if is_command {
                return;
            }
            window.play_system_bell();
        }
        cx.stop_propagation();
        // Nor does it hear of its being let go of, which may be after the mode.
        if !self.swallowed.contains(&stroke.key) {
            self.swallowed.push(stroke.key);
        }
    }

    pub(super) fn is_typing_a_needle(&self) -> bool {
        self.copy_mode.as_ref().is_some_and(|it| it.it.typing.is_some())
    }

    /// Whether what is typed is text, and not a key of the mode's.
    pub(crate) fn types_text(&self) -> bool {
        !self.is_in_copy_mode() || self.is_typing_a_needle()
    }

    /// False for one that says nothing in the text that is typed.
    fn key_of_needle(
        &mut self,
        stroke: &Stroke,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let Some(mode) = &mut self.copy_mode else { return false };
        let held = |it| stroke.modifiers.contains(it);
        match stroke.key {
            _ if Key::of(stroke) == Some(Key::Leave) && stroke.text != "q" => mode.it.typing = None,
            Pressed::Enter | Pressed::NumpadEnter => {
                let outcome = mode.it.typed();
                self.came_of_it(outcome, window, cx);
            }
            Pressed::Backspace => mode.it.delete_typed(),
            _ if held(Modifiers::CONTROL) || held(Modifiers::SUPER) => return false,
            _ if held(Modifiers::ALT) && !cfg!(target_os = "macos") => return false,
            _ if stroke.text.is_empty() || stroke.text.chars().any(char::is_control) => {
                return false;
            }
            _ => mode.it.type_text(&stroke.text),
        }
        cx.notify();
        true
    }

    fn press_in_copy_mode(&mut self, key: Key, window: &mut Window, cx: &mut Context<Self>) {
        let Some(mode) = &mut self.copy_mode else { return };
        mode.looking = None;
        mode.it.typing = None;
        self.picked = false;
        let outcome = self.terminal.with(|it| mode.on(it, |it, lines| it.press(key, lines)));
        self.came_of_it(outcome, window, cx);
    }

    fn came_of_it(&mut self, outcome: Outcome, window: &mut Window, cx: &mut Context<Self>) {
        match outcome {
            Outcome::Stayed => {}
            Outcome::Refused => window.play_system_bell(),
            Outcome::Copies => return self.copy_and_leave(TextFormat::Plain, window, cx),
            Outcome::Leaves => return self.leave_copy_mode(cx),
            Outcome::Looks { forward, times } => self.look_in_copy_mode(forward, times, window, cx),
        }
        self.look(cx);
        cx.notify();
    }

    /// What is selected is copied, as it is out of the mode: a pane whose copies are kept
    /// secret has this one marked too.
    pub(super) fn copy_and_leave(
        &mut self,
        format: TextFormat,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mode) = &mut self.copy_mode else { return };
        if mode.it.typing.is_some() {
            // The text being typed has nothing selected.
            return;
        }
        if mode.it.anchor.is_none() {
            return self.press_in_copy_mode(Key::Copy, window, cx);
        }
        // As far as it goes now.
        self.terminal.with(|terminal| mode.hold(terminal));
        let Some(text) = self.selected(format) else {
            return self.refuse_in_copy_mode(Some("Nothing written there"), window, cx);
        };
        self.clipboards.write(Clipboard::Standard, text, cx);
        self.leave_copy_mode(cx);
    }

    /// Something that it doesn't do, and why, where that isn't plain.
    pub(super) fn refuse_in_copy_mode(
        &mut self,
        why: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if let Some(mode) = &mut self.copy_mode {
            mode.it.said = why.map(str::to_owned).or(mode.it.said.take());
        }
        window.play_system_bell();
        cx.notify();
    }

    /// A paste goes into the text that is looked for, or nowhere.
    pub(super) fn paste_in_copy_mode(
        &mut self,
        from: Clipboard,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.is_typing_a_needle() {
            return self.refuse_in_copy_mode(Some(NOT_PASTED), window, cx);
        }
        let text = self.clipboards.read(from, cx).unwrap_or_default();
        self.type_in_copy_mode(text.lines().next().unwrap_or_default(), window, cx);
    }

    /// Text that no key alone typed: an input method's, AltGr's, an accent's key twice.
    pub(super) fn type_in_copy_mode(
        &mut self,
        text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match &mut self.copy_mode {
            Some(mode) if mode.it.typing.is_some() => {
                mode.it.type_text(text);
                cx.notify();
            }
            _ if text.is_empty() => {}
            _ => match Key::typed(text) {
                Some(key) => self.press_in_copy_mode(key, window, cx),
                None => self.refuse_in_copy_mode(None, window, cx),
            },
        }
    }

    /// The find key: a text to look for is typed on the mode's own line.
    pub(super) fn find_in_copy_mode(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_typing_a_needle() {
            self.press_in_copy_mode(Key::Search { forward: true }, window, cx);
        }
    }

    // Looking for a text: the pane's own search, over every line held.

    fn look_in_copy_mode(
        &mut self,
        forward: bool,
        times: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mode) = &mut self.copy_mode else { return };
        if mode.asked != mode.it.needle {
            let asked = self.terminal.with(|terminal| terminal.find(&mode.it.needle).is_ok());
            mode.asked = if asked { mode.it.needle.clone() } else { String::new() };
        }
        let begun = Instant::now();
        while begun.elapsed() < WAIT {
            if self.terminal.with(Terminal::find_more).complete {
                return self.found_in_copy_mode(forward, times, window, cx);
            }
        }
        let Some(mode) = &mut self.copy_mode else { return };
        mode.it.said = Some("Searching…".into());
        let terminal = self.terminal.clone();
        // Any key but the modifiers' ends it.
        mode.looking = Some(cx.spawn_in(window, async move |pane, cx| {
            loop {
                let terminal = terminal.clone();
                let steps = cx.background_executor().spawn(async move {
                    let begun = Instant::now();
                    loop {
                        // Let go of between two steps, for whoever waits.
                        let is_read = terminal.with(Terminal::find_more).complete;
                        if is_read || begun.elapsed() > BATCH {
                            return is_read;
                        }
                    }
                });
                if steps.await {
                    break;
                }
            }
            let _ = pane.update_in(cx, |pane, window, cx| {
                pane.found_in_copy_mode(forward, times, window, cx);
                pane.look(cx);
                cx.notify();
            });
        }));
    }

    fn found_in_copy_mode(
        &mut self,
        forward: bool,
        times: u32,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(mode) = &mut self.copy_mode else { return };
        let outcome = self.terminal.with(|terminal| {
            let places = places(terminal, mode.exact());
            mode.on(terminal, |it, lines| it.found(&places, forward, times, lines))
        });
        if outcome == Outcome::Refused {
            self.refuse_in_copy_mode(None, window, cx);
        }
    }

    // The mouse, which is the mode's too, whatever a program asked for.

    /// Selects from where it was pressed to where it is.
    pub(super) fn drag_in_copy_mode(&mut self, cx: &mut Context<Self>) {
        let (cols, rows, first) = self.shown();
        let (Some(mode), Some(dragging)) = (&mut self.copy_mode, &self.dragging) else { return };
        let (x, y) = dragging.at;
        let to = select::point(x, y, cols, rows, first);
        let unit = dragging.unit;
        self.terminal.with(|terminal| {
            let from = terminal.position(&dragging.anchor).unwrap_or_default();
            if unit == Unit::Character {
                // Until it leaves that cell it is a press.
                if mode.it.anchor.is_some() || from != to {
                    mode.on(terminal, |it, lines| it.point(to, true, lines));
                }
                return;
            }
            let whole = select::whole(terminal, unit, from, to);
            let kind = match unit {
                Unit::Line => Selecting::Lines,
                _ => Selecting::Characters,
            };
            mode.on(terminal, |it, lines| it.take((whole.start, whole.end), kind, lines));
        });
        self.look(cx);
        cx.notify();
    }

    /// Puts the cursor on a cell; `on` with Shift, which selects as far as that.
    pub(super) fn point_in_copy_mode(&mut self, at: Point, on: bool) {
        if let Some(mode) = &mut self.copy_mode {
            mode.looking = None;
            mode.it.typing = None;
            self.terminal.with(|it| mode.on(it, |it, lines| it.point(at, on, lines)));
        }
    }

    pub(super) fn wheel_in_copy_mode(&mut self, lines: i64, cx: &mut Context<Self>) {
        if let Some(mode) = &mut self.copy_mode {
            self.terminal.with(|it| mode.on(it, |it, page| it.wheel(lines, page)));
            self.look(cx);
        }
    }

    // Drawing.

    pub(super) fn reading(&self, frame: &Frame) -> Option<Reading> {
        self.copy_mode.as_ref()?.reading(frame)
    }

    /// The line over the pane that says it is in the mode, and what its keys are.
    pub(super) fn copy_mode_line(&self, window: &Window) -> Option<AnyElement> {
        const SIZE: Pixels = px(11.);
        const EDGE: Pixels = px(8.);
        const HIGH: Pixels = px(22.);
        let mode = self.copy_mode.as_ref()?;
        let metrics = self.inks.as_ref()?.metrics;
        let (wide, high) = (metrics.width / metrics.scale, metrics.height / metrics.scale);
        let whole = px(f32::from(self.size.cols) * wide);
        let room = (whole - EDGE * 4.).max(px(0.));
        let mut font = window.text_style().font();
        font.weight = FontWeight::MEDIUM;
        let width = |words: &str| {
            let run = TextRun { len: words.len(), font: font.clone(), ..TextRun::default() };
            window.text_system().shape_line(words.to_owned().into(), SIZE, &[run], None).width()
        };
        let mut choices = mode.words(&self.composing);
        let fits = choices.iter().position(|it| width(it) <= room);
        let words = choices.swap_remove(fits.unwrap_or(choices.len() - 1));
        let taken = width(&words).min(room) + EDGE * 2.;
        // Out of the cursor's way.
        let cursor = self.reading(&self.frame);
        let is_in_its_way = cursor.is_some_and(|Reading { row, cols, .. }| {
            px(f32::from(row) * high) < HIGH + EDGE * 2.
                && px(f32::from(cols.end) * wide) > whole - taken - EDGE * 2.
        });
        let colors = &self.frame.colors;
        let line = div()
            .id("copy mode")
            .debug_selector(|| "copy mode".into())
            .role(Role::Status)
            .aria_label(SharedString::from(words.clone()))
            .absolute()
            .right(EDGE)
            .map(|it| if is_in_its_way { it.bottom(EDGE) } else { it.top(EDGE) })
            .max_w(room + EDGE * 2.)
            .h(HIGH)
            .flex()
            .items_center()
            // What is longer shows its end, where it is typed.
            .when(mode.it.typing.is_some(), |it| it.justify_end())
            .overflow_hidden()
            .px(EDGE)
            .rounded(px(6.))
            .bg(color(colors.foreground))
            .text_color(color(colors.background))
            .text_size(SIZE)
            .font_weight(FontWeight::MEDIUM)
            .whitespace_nowrap()
            .child(div().flex_none().child(words));
        Some(line.into_any_element())
    }

    /// What its line says, for the tests and the app's checks of itself.
    #[cfg(any(test, feature = "test-support", feature = "diagnose"))]
    pub fn copy_mode_says(&self) -> Option<String> {
        Some(self.copy_mode.as_ref()?.words(&self.composing).swap_remove(0))
    }
}
