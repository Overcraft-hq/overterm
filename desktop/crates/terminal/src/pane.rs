//! The view: a terminal, the program in it, and what the person does to it.

use crate::behind;
use crate::clipboard::Clipboards;
use crate::element::{Composed, Drawing, TerminalElement, rows};
use crate::ink::{Inks, cells_of, color};
use crate::integration::Integration;
use crate::keys::{self, Stroke};
use crate::metrics::Metrics;
use crate::paths::{self, Folders, Named};
use crate::pictures::{self, Name, Picture};
use crate::questions::{self, Question};
use crate::select::{self, Edge, Unit};
use crate::session::{Asks, Ended, Session, lock};
use crate::settings::{Padding, TerminalSettings, rgb};
use crate::{addresses, drops, records, shell};
use futures::StreamExt as _;
use futures::channel::mpsc;
use ghostty_config::{
    Action, CellColor, ClipboardAccess, CopyOnSelect, PictureFit, ShellIntegration,
};
use ghostty_vt::{
    Clipboard, Colors, CursorShape, Error, Event, Frame, Key, KeyAction, KeyPress, Link, Mark,
    Modes, Modifiers, MouseAction, MouseButton, MouseEvent, MouseTracking, Options, Output,
    PointerShape, Rgb, Row, RowContent, Run, Scroll, Selection, SharedTerminal, Size, Terminal,
    TextFormat,
};
use gpui::{
    AnyWindowHandle, App, Bounds, Context, CursorStyle, Entity, EventEmitter, ExternalPaths,
    FocusHandle, Focusable, IntoElement, KeyDownEvent, KeyUpEvent, ModifiersChangedEvent,
    MouseDownEvent, MouseMoveEvent, MouseUpEvent, Pixels, PromptButton, PromptLevel, Render,
    RenderImage, ScrollDelta, ScrollEvent, Subscription, Task, Window, WindowVisibility, div,
    point, prelude::*, px,
};
use overterm_field::{edit, here};
use overterm_platform::Platform;
use overterm_platform::process::{ProcessId, Processes};
use std::cell::Cell;
use std::collections::HashMap;
use std::ops::Range;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

mod binds;
mod commands;
mod copy_mode;
mod failures;
mod moving;
mod search;
mod secure_input;
pub use binds::{binding, performs};
pub use commands::{Placed, Ran};

/// How long the cursor is lit, and how long not.
const BLINK: Duration = Duration::from_millis(600);
/// Between two sizes told to the program while a window is dragged.
const RESIZE: Duration = Duration::from_millis(25);
/// Between two scrolls while a drag is held past the edge.
const DRAG: Duration = Duration::from_millis(50);
/// A shell that ends sooner than this, and badly, leaves the pane to say so.
const TOO_SOON: Duration = Duration::from_millis(250);

/// What the pane needs to start the person's shell.
#[derive(Clone)]
pub struct Launch {
    pub platform: Platform,
    pub processes: Processes,
    /// Home when none.
    pub directory: Option<PathBuf>,
    /// What the configuration says when none, and the person's own when that
    /// says nothing.
    pub shell: Option<PathBuf>,
    /// Whether a pane has started its program. One for all panes of an app:
    /// `initial-command` is for the first.
    pub started: Arc<AtomicBool>,
    /// What everything that runs in the pane finds in its environment, besides
    /// what a terminal says of itself. The host's to fill, for each pane.
    pub variables: Vec<(String, String)>,
}

/// What the rest of the app may want to know. Text in these is the program's.
#[derive(Debug)]
pub enum PaneEvent {
    /// Empty when the program took its title back.
    Title(String),
    Bell,
    /// A paste, of a picture and nothing else. A terminal can't send one: whoever knows
    /// what runs here may know how that reads it itself.
    Picture,
    /// The name of a file or a folder was pressed, one that is there. A program printed
    /// it: whoever opens it runs nothing.
    Named(Named),
    /// The program is gone, and the pane may go.
    Closed,
    /// The pointer's other button, where the program has no use for it.
    Menu(gpui::Point<Pixels>),
    /// What a key of the person's asks for, and the pane can't do itself.
    Asked(Action),
    /// Its keys are kept from other programs from now on, or aren't any more.
    Guarded,
    /// It went into copy mode, or out of it.
    CopyMode,
    /// Anything else it said: its folder, notifications, progress, commands.
    Said(Event),
}

/// Counters for the app's own measurements.
#[derive(Clone, Copy, Debug, Default)]
pub struct PaneStats {
    pub frames: u64,
    pub rows_shaped: u64,
    /// When the frame drawn last was gathered.
    pub drawn_at: Option<Instant>,
}

type Can = Rc<dyn Fn(&Action, &App) -> bool>;

type Strip = Rc<dyn Fn(&App) -> Option<gpui::AnyElement>>;
type Beside = Rc<dyn Fn(&App) -> Folders>;

/// Whether the text that may be a name is one: looked up beside the interface, once for
/// as long as the pointer is over it.
struct Looked {
    text: String,
    folders: Folders,
    /// How much of the text it is, once that is known; 0 for none.
    length: Option<usize>,
    _looks: Task<()>,
}

/// A press held, selecting.
struct Dragging {
    unit: Unit,
    /// Where it began: kept by the terminal, since rows move as text comes.
    anchor: Mark,
    /// Whether it began past the middle of that character.
    past: bool,
    block: bool,
    /// Where it was pressed, until the pointer leaves that cell: a click.
    click: Option<ghostty_vt::Point>,
    /// Where the pointer is now, in cells of the grid.
    at: (f32, f32),
    /// Runs while the pointer is held outside.
    scrolling: Option<Task<()>>,
}

pub struct TerminalPane {
    terminal: SharedTerminal,
    settings: TerminalSettings,
    focus: FocusHandle,
    /// The one it is in, until it goes to another.
    window: AnyWindowHandle,
    clipboards: Clipboards,
    /// Until the first frame says how large the pane is.
    launch: Option<Launch>,
    /// What was printed here before, until it is on the screen: it is put there on
    /// the thread that starts the program, and is in one of the two at any time.
    recalled: Arc<Mutex<Option<String>>>,
    /// The session's, until it has one.
    wake: Option<mpsc::Sender<()>>,
    session: Option<Session>,
    /// An isolated run's folder goes with the last of these, and the shell's
    /// home is in it.
    _platform: Option<Platform>,
    frame: Arc<Frame>,
    inks: Option<Inks>,
    /// The font's size, when the person changed it here.
    zoomed: Option<f32>,
    /// A frame was asked for and is not drawn yet.
    awaiting: bool,
    /// The grid's place in the window, once drawn.
    corner: gpui::Point<Pixels>,
    size: Size,
    wanted: Size,
    resizing: Option<Task<()>>,
    title: String,
    /// What it was started with, once it is.
    program: Arc<OnceLock<String>>,
    modes: Modes,
    pointer: PointerShape,
    focused: bool,
    /// Whether the window can be seen, and whether the pane is shown in it.
    visible: bool,
    shown: bool,
    lit: bool,
    blinking: Option<Task<()>>,
    again: Option<(Instant, Task<()>)>,
    held: keys::Held,
    /// Keys a program was told are down with Command. A Mac doesn't say when
    /// such a key is let go: it is told so with Command itself.
    commanded: Vec<Stroke>,
    /// Keys that did something of the app's: the program doesn't hear of their
    /// being let go either.
    swallowed: Vec<Key>,
    composing: String,
    composing_selection: Range<usize>,
    dragging: Option<Dragging>,
    /// The mouse button a program was told is down.
    reported: Option<MouseButton>,
    link: Option<Link>,
    /// What was shown when it was found.
    link_on: Arc<Frame>,
    /// While the find bar is open.
    search: Option<search::Search>,
    /// While it is read with the keyboard.
    copy_mode: Option<copy_mode::CopyMode>,
    failures: failures::Failures,
    commands: commands::Commands,
    strip: Option<Strip>,
    /// The mouse selected something, and nothing was done with that yet.
    picked: bool,
    /// Pixels scrolled that are less than a line, and those a program or the
    /// wheel has not been given yet.
    shift: f32,
    above: Option<Row>,
    owed: f32,
    pictures: HashMap<Name, Option<Arc<RenderImage>>>,
    /// The person's, behind the text.
    behind: Option<Entity<behind::Read>>,
    asking: bool,
    /// How often something was typed into it.
    typed: u64,
    last: Option<Last>,
    ended: bool,
    guard: secure_input::Guard,
    can: Option<Can>,
    beside: Option<Beside>,
    looked: Option<Looked>,
    /// Where the pointer is while the key is held that opens links.
    pointing: Option<gpui::Point<Pixels>>,
    stats: PaneStats,
    _subscriptions: Vec<Subscription>,
    _listening: Task<()>,
    #[cfg(any(test, feature = "test-support"))]
    written: std::cell::RefCell<Vec<u8>>,
    #[cfg(test)]
    asks: Option<Asks>,
}

impl EventEmitter<PaneEvent> for TerminalPane {}

impl Focusable for TerminalPane {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl TerminalPane {
    /// A pane with the person's shell in it, started once its size is known.
    pub fn open(
        launch: Launch,
        settings: TerminalSettings,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Entity<Self>, Error> {
        let terminal = SharedTerminal::new(&options(&settings, Some(&launch)))?;
        Ok(cx.new(|cx| Self::new(terminal, Some(launch), settings, window, cx)))
    }

    /// A pane with no program: its screen is what [`feed`](Self::feed) is
    /// given.
    pub fn scripted(
        settings: TerminalSettings,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Entity<Self>, Error> {
        let terminal = SharedTerminal::new(&options(&settings, None))?;
        Ok(cx.new(|cx| Self::new(terminal, None, settings, window, cx)))
    }

    fn new(
        terminal: SharedTerminal,
        launch: Option<Launch>,
        settings: TerminalSettings,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let private = launch.as_ref().is_none_or(|launch| launch.platform.is_isolated());
        let secure = launch.as_ref().and_then(|launch| launch.platform.secure_input().cloned());
        let focus = cx.focus_handle();
        let subscriptions = Self::ties(&focus, window, cx);
        let (wake, mut woken) = mpsc::channel(1);
        let wake = launch.as_ref().map(|_| wake);
        let listening = cx.spawn(async move |pane, cx| {
            while woken.next().await.is_some() {
                let Some(this) = pane.upgrade() else { return };
                let window = this.read_with(cx, |pane, _| pane.window);
                let woke = window.update(cx, |_, window, cx| {
                    this.update(cx, |pane, cx| pane.woken(window, cx));
                });
                if woke.is_err() {
                    return;
                }
            }
        });
        let frame = terminal.frame();
        let behind = settings.behind.as_ref().map(|it| behind::ask(it, cx));
        Self {
            terminal,
            behind,
            settings,
            focus,
            window: window.window_handle(),
            clipboards: Clipboards::new(private).of(cx.entity_id()),
            _platform: launch.as_ref().map(|launch| launch.platform.clone()),
            launch,
            recalled: Arc::default(),
            wake,
            session: None,
            frame: Arc::clone(&frame),
            inks: None,
            zoomed: None,
            awaiting: false,
            corner: gpui::Point::default(),
            size: Size::default(),
            wanted: Size::default(),
            resizing: None,
            title: String::new(),
            program: Arc::default(),
            modes: Modes::default(),
            pointer: PointerShape::Text,
            focused: false,
            visible: window.is_visible(),
            shown: true,
            lit: true,
            blinking: None,
            again: None,
            held: (gpui::Modifiers::default(), window.capslock().on),
            commanded: Vec::new(),
            swallowed: Vec::new(),
            composing: String::new(),
            composing_selection: 0..0,
            dragging: None,
            reported: None,
            link: None,
            link_on: Arc::clone(&frame),
            search: None,
            copy_mode: None,
            failures: failures::Failures::default(),
            commands: commands::Commands::default(),
            strip: None,
            picked: false,
            shift: 0.0,
            above: None,
            owed: 0.0,
            pictures: HashMap::new(),
            asking: false,
            typed: 0,
            last: None,
            ended: false,
            guard: secure_input::Guard::new(secure),
            can: None,
            beside: None,
            looked: None,
            pointing: None,
            stats: PaneStats::default(),
            _subscriptions: subscriptions,
            _listening: listening,
            #[cfg(any(test, feature = "test-support"))]
            written: std::cell::RefCell::default(),
            #[cfg(test)]
            asks: None,
        }
    }

    /// What it hears of the window it is in.
    fn ties(focus: &FocusHandle, window: &mut Window, cx: &mut Context<Self>) -> Vec<Subscription> {
        vec![
            cx.on_focus(focus, window, |pane, window, cx| pane.focus_changed(window, cx)),
            cx.on_blur(focus, window, |pane, window, cx| pane.focus_changed(window, cx)),
            cx.observe_window_activation(window, |pane, window, cx| {
                pane.focus_changed(window, cx);
            }),
            cx.observe_window_visibility(window, |pane, visibility, _, cx| {
                pane.visible = visibility == WindowVisibility::Visible;
                pane.awaiting = false;
                pane.hush();
                cx.notify();
            }),
            Self::let_go_with(window, cx),
        ]
    }

    /// Whether the window shows it, which it does until told otherwise: what
    /// isn't shown is read and never drawn.
    pub fn set_shown(&mut self, shown: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.shown != shown {
            self.shown = shown;
            self.awaiting = false;
            self.hush();
            self.keep_time(cx);
            // What came while nobody looked.
            self.woken(window, cx);
        }
    }

    fn is_seen(&self) -> bool {
        self.visible && self.shown
    }

    /// Whether the shell runs something now. It looks at the system's
    /// processes, on Windows at every one: not on the interface's thread.
    pub fn runs_something(&self) -> impl Fn() -> bool + Send + use<> {
        let session = self.session.as_ref().map(Session::runs_something);
        move || session.as_ref().is_some_and(|runs| runs())
    }

    /// Whether the shell waits for a line, so that one of any length can be put in: it
    /// shows its prompt, or takes a paste as one, and nothing else runs. Never for a
    /// shell that says neither. Something may be typed there already, which
    /// [`is_free`](Self::is_free) knows where a shell marks its prompts. As
    /// [`runs_something`](Self::runs_something), not on the interface's thread.
    pub fn waits_for_a_line(&self) -> impl FnOnce() -> bool + Send + use<> {
        let shows = self.terminal.with(|terminal| {
            let modes = terminal.modes();
            !modes.alternate_screen && (terminal.is_at_prompt() || modes.bracketed_paste)
        });
        let shows = shows && !self.asking && !self.is_in_copy_mode();
        let reads = self.session.as_ref().map(Session::reads_letters);
        move || shows && reads.is_some_and(|reads| reads())
    }

    /// Whether [`waits_for_a_line`](Self::waits_for_a_line) is ever so for the shell that is
    /// started here. A plain `sh` marks no prompt and takes no paste as one, and nor do some
    /// others while the person has shell integration off.
    pub fn says_when_it_waits(&self) -> bool {
        let is_marked = self.settings.shell_integration != ShellIntegration::None;
        let name = self.program().unwrap_or_default();
        match name.strip_suffix(".exe").unwrap_or(name) {
            "zsh" | "fish" => true,
            "bash" | "pwsh" | "powershell" | "cmd" => is_marked,
            _ => false,
        }
    }

    /// Whether a shell that marks its prompts also says that a command of its is over, and
    /// how. `cmd` has no word for it: its prompt is all that it tells of.
    pub fn says_how_one_ends(&self) -> bool {
        let name = self.program().unwrap_or_default();
        name.strip_suffix(".exe").unwrap_or(name) != "cmd"
    }

    /// Whether the shell is at a prompt by a mark of its own, whatever is typed there.
    pub fn marks_prompts(&self) -> bool {
        self.terminal.with(|terminal| terminal.is_at_prompt())
    }

    /// Another number than before when something was typed into it since, by the person
    /// or from inside the app.
    pub fn typed_into(&self) -> u64 {
        self.typed
    }

    /// Whether a line can be put in for the shell: it waits at its prompt, by its own
    /// marks, nothing is typed there, and the pane asks nothing and isn't being read in copy
    /// mode. What a program that made no mark does is known to
    /// [`is_shells`](Self::is_shells) alone.
    pub fn is_free(&self) -> bool {
        !self.asking
            && !self.is_in_copy_mode()
            && self.terminal.with(ghostty_vt::Terminal::is_at_empty_prompt)
    }

    /// [`is_free`](Self::is_free), and nothing of what was typed is still to come. What was
    /// typed before there was a prompt stands behind it only once the shell has read it, and
    /// until then the prompt is an empty one, as it is for a moment after each key. What was
    /// typed has to have stood there, and stand there no more, or its line has to have ended.
    /// This is for whoever types a line where the person may have been first: behind what
    /// stands there it would be the rest of theirs.
    pub fn is_surely_free(&self) -> bool {
        // Before the look at the prompt, which then has what was printed by now.
        let printed = self.prints();
        self.heed();
        let is_read = self.last.as_ref().is_none_or(|last| {
            let is_answered = !last.at_a_prompt || printed != last.printed;
            last.stood.get() || (last.ends && is_answered)
        });
        is_read && self.is_free()
    }

    /// Notes whether what was typed last has come to stand at the prompt.
    fn heed(&self) {
        if let Some(last) = self.last.as_ref().filter(|it| !it.stood.get()) {
            last.stood.set(self.terminal.with(ghostty_vt::Terminal::has_typed_line) == Some(true));
        }
    }

    /// Whether the shell has the terminal itself, no where that can't be told. As
    /// [`runs_something`](Self::runs_something), not on the interface's thread.
    pub fn is_shells(&self) -> impl Fn() -> bool + Send + use<> {
        let session = self.session.as_ref().map(Session::is_shells);
        move || session.as_ref().is_some_and(|is_it| is_it())
    }

    /// What was started in it, once it is: the shell most often.
    pub fn root(&self) -> Option<ProcessId> {
        self.session.as_ref()?.root()
    }

    /// Asked before the app is, for a key that is the program's when there is
    /// nothing to do it to (`performable`): one that goes to another tab.
    pub fn set_can(&mut self, can: impl Fn(&Action, &App) -> bool + 'static) {
        self.can = Some(Rc::new(can));
    }

    /// Where the files are looked for that are named in its text. Asked as the pointer
    /// goes over such a name.
    pub fn set_folders(&mut self, beside: impl Fn(&App) -> Folders + 'static) {
        self.beside = Some(Rc::new(beside));
    }

    /// What is drawn over text that the mouse selected, for as long as it is in sight.
    pub fn set_strip(&mut self, strip: impl Fn(&App) -> Option<gpui::AnyElement> + 'static) {
        self.strip = Some(Rc::new(strip));
    }

    /// Something was done with what is selected: it has no strip any more.
    pub fn unpick(&mut self, cx: &mut Context<Self>) {
        if std::mem::take(&mut self.picked) {
            cx.notify();
        }
    }

    /// Where the strip is: over the first row that is selected, else under the last, and
    /// never out of the pane.
    fn strip_at(&self) -> Option<gpui::Point<Pixels>> {
        // About as large as the window makes it.
        const WIDE: f32 = 430.;
        const HIGH: f32 = 34.;
        const FREE: f32 = 6.;
        let metrics = self.inks.as_ref()?.metrics;
        let (wide, high) = (metrics.width / metrics.scale, metrics.height / metrics.scale);
        let rows = || self.frame.rows.iter().enumerate();
        let (first, row) = rows().find(|it| it.1.selected.is_some())?;
        let last = rows().rfind(|it| it.1.selected.is_some())?.0;
        let left = f32::from(row.selected.as_ref()?.start) * wide;
        let left = left.min(f32::from(self.size.cols) * wide - WIDE).max(0.);
        let over = first as f32 * high - HIGH - FREE;
        let under = (last + 1) as f32 * high + FREE;
        let bottom = f32::from(self.size.rows) * high - HIGH;
        let top = if over >= 0. { over } else { under.min(bottom).max(0.) };
        Some(self.corner + point(px(left), px(top)))
    }

    fn strip(&self, cx: &App) -> Option<impl IntoElement + use<>> {
        let strip = self.strip.as_ref().filter(|_| self.picked)?;
        let strip = div().occlude().child(strip(cx)?);
        Some(gpui::anchored().position(self.strip_at()?).child(strip))
    }

    /// Output for a pane without a program.
    pub fn feed(&mut self, bytes: &[u8], window: &mut Window, cx: &mut Context<Self>) {
        let output = self.terminal.feed(bytes);
        self.said(output, window, cx);
        self.woken(window, cx);
    }

    /// What was printed in a pane that was, over what the program will print,
    /// and a line that says so. Before the program starts: it knows nothing of
    /// that.
    pub fn recall(
        &mut self,
        text: String,
        note: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Its colours end with it.
        let text =
            format!("{}\x1b[0m\r\n\x1b[2m── {note} ──\x1b[0m\r\n", text.replace('\n', "\r\n"));
        if self.launch.is_some() {
            *lock(&self.recalled) = Some(text);
        } else {
            self.feed(text.as_bytes(), window, cx);
        }
    }

    /// The last lines that were printed, and their colours. It is asked for
    /// elsewhere than on the interface's thread: the screen is held meanwhile.
    /// None while a program has the whole of it for itself, as an editor does.
    pub fn printed(&self, lines: usize) -> impl FnOnce() -> Option<String> + Send + use<> {
        let (recalled, terminal) = (self.recalled.clone(), self.terminal.clone());
        move || {
            let read = |terminal: &mut Terminal| {
                if terminal.modes().alternate_screen {
                    return None;
                }
                let Some(mut all) = terminal.all() else { return Some(String::new()) };
                let most = u32::try_from(lines).unwrap_or(u32::MAX);
                let first = (all.end.row + 1).saturating_sub(most);
                if all.start.row < first {
                    all.start = ghostty_vt::Point::new(0, first);
                }
                Some(terminal.text(&all, TextFormat::Styled))
            };
            let recalled = lock(&recalled).clone();
            recalled.or_else(|| terminal.with(read))
        }
    }

    /// What the program shows, wherever the person has scrolled to, and how many
    /// columns it has: a line for rows that the terminal broke. To be read
    /// elsewhere than on the interface's thread: the screen is held meanwhile.
    pub fn shows(&self) -> impl FnOnce() -> (String, usize) + Send + use<> {
        let (terminal, size) = (self.terminal.clone(), self.size);
        move || {
            let read = |terminal: &mut Terminal| {
                let end = u32::try_from(terminal.scroll_position().total).unwrap_or(u32::MAX);
                let first = ghostty_vt::Point::new(0, end.saturating_sub(size.rows.into()));
                let last =
                    ghostty_vt::Point::new(size.cols.saturating_sub(1), end.saturating_sub(1));
                let screen = ghostty_vt::Selection::new(first, last);
                terminal.text(&screen, TextFormat::Plain)
            };
            (terminal.with(read), size.cols.into())
        }
    }

    /// Another number than before when something was printed since.
    pub fn prints(&self) -> u64 {
        self.terminal.fed()
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    /// What it was started with, by name: `zsh`. None before that.
    pub fn program(&self) -> Option<&str> {
        self.program.get().map(String::as_str)
    }

    pub fn stats(&self) -> PaneStats {
        let rows_shaped = self.inks.as_ref().map_or(0, |inks| inks.shaped);
        PaneStats { rows_shaped, ..self.stats }
    }

    /// The font it is drawn in, once it is drawn.
    pub fn font(&self) -> Option<&str> {
        self.inks.as_ref().map(Inks::family)
    }

    /// The text on the screen.
    pub fn text(&self) -> String {
        self.terminal.frame().text()
    }

    pub fn grid(&self) -> Size {
        self.size
    }

    /// How wide a pane of so many columns is, in this one's letters. None
    /// before it was drawn.
    pub fn width_of(&self, columns: u16) -> Option<Pixels> {
        let metrics = self.inks.as_ref()?.metrics;
        let Padding { left, right, .. } = self.settings.padding;
        Some(px(f32::from(columns) * metrics.width / metrics.scale + left + right))
    }

    /// How many lines it holds, the screen's among them.
    pub fn lines(&self) -> u64 {
        self.frame.scroll.total
    }

    /// What the terminal holds in memory: lines and images, in bytes.
    pub fn memory(&self) -> ghostty_vt::Memory {
        self.terminal.with(|terminal| terminal.memory())
    }

    /// Behaves as if it had the keyboard, for the app's checks of itself: they
    /// never take it from what the person is doing.
    #[cfg(feature = "diagnose")]
    pub fn assume_focus(&mut self, cx: &mut Context<Self>) {
        self.focused = true;
        cx.notify();
    }

    /// When what was typed last had gone to the program.
    #[cfg(feature = "diagnose")]
    pub fn wrote_at(&self) -> Option<Instant> {
        self.session.as_ref().and_then(Session::wrote_at)
    }

    #[cfg(feature = "diagnose")]
    pub fn show_composing(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.compose(text, None, window, cx);
    }

    /// Points at a cell with the key held that opens what is there.
    #[cfg(feature = "diagnose")]
    pub fn point_at(&mut self, col: u16, row: u16, cx: &mut Context<Self>) {
        let Some(metrics) = self.inks.as_ref().map(|inks| inks.metrics) else { return };
        let middle = |at: u16, size: f32| px((f32::from(at) + 0.5) * size / metrics.scale);
        let at = self.corner + point(middle(col, metrics.width), middle(row, metrics.height));
        self.hover(at, gpui::Modifiers::secondary_key(cx), cx);
    }

    #[cfg(feature = "diagnose")]
    pub fn scroll_by(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        self.wheel(event, cx);
    }

    // MARK: What the program does

    /// The session has news, or something new to draw.
    fn woken(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.heed();
        if let Some(session) = &self.session {
            let news = session.news();
            for event in news.events {
                self.happened(event, window, cx);
            }
            if let Some(ended) = news.ended {
                self.ended(ended, cx);
            }
        }
        // A hidden pane is read and never drawn; one that waits for its frame
        // takes the newest when that comes.
        if !self.is_seen() || self.awaiting {
            return;
        }
        let frame = self.newest();
        if !Arc::ptr_eq(&frame, &self.frame) {
            self.frame = frame;
            self.redraw(cx);
        }
    }

    fn redraw(&mut self, cx: &mut Context<Self>) {
        self.awaiting = self.is_seen();
        self.hush();
        cx.notify();
    }

    /// Output says nothing while a frame that will have it is due, nor to a
    /// pane nobody sees.
    fn hush(&self) {
        if let Some(session) = &self.session {
            session.hush(self.awaiting || !self.is_seen());
        }
    }

    fn ended(&mut self, ended: Ended, cx: &mut Context<Self>) {
        self.ended = true;
        self.guard_keys(cx);
        let words = match ended {
            Ended::Failed(reason) => format!("The shell could not be started: {reason}."),
            Ended::Exited(exit, ran) if ran < TOO_SOON && !exit.succeeded() => {
                let code = exit.shell_code().map(|code| format!(" with {code}"));
                format!("The shell ended at once{}.", code.unwrap_or_default())
            }
            Ended::Exited(..) => {
                cx.emit(PaneEvent::Closed);
                return;
            }
        };
        // Its reader is gone, so nothing else feeds the terminal.
        let words: String = words.chars().filter(|char| !char.is_control()).collect();
        self.terminal.feed(format!("\x1b[0m\r\n{words}\x1b[?25l\r\n").as_bytes());
    }

    /// Asks the terminal, and does what came of it besides: replies are
    /// written before anything typed later.
    fn ask<R>(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
        ask: impl FnOnce(&mut Terminal) -> R,
    ) -> R {
        let (answer, output) = self.terminal.with(|terminal| {
            let answer = ask(terminal);
            (answer, terminal.take_output())
        });
        self.said(output, window, cx);
        answer
    }

    fn said(&mut self, output: Output, window: &mut Window, cx: &mut Context<Self>) {
        self.write(output.replies);
        for event in output.events {
            self.happened(event, window, cx);
        }
    }

    fn happened(&mut self, event: Event, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            Event::Title(title) => {
                self.title.clone_from(&title);
                cx.emit(PaneEvent::Title(title));
            }
            Event::Bell => cx.emit(PaneEvent::Bell),
            Event::Pointer(shape) => {
                self.pointer = shape;
                cx.notify();
            }
            Event::Modes(modes) => {
                if modes.alternate_screen != self.modes.alternate_screen {
                    self.rest();
                }
                let asks = modes.focus_reports && !self.modes.focus_reports;
                self.modes = modes;
                if asks {
                    // One that begins to listen is told how it is now.
                    let focused = self.focused;
                    let bytes = self.terminal.with(|terminal| terminal.encode_focus(focused));
                    self.write(bytes);
                }
                cx.notify();
            }
            Event::ClipboardWrite { clipboard, text } => {
                self.clipboard_written(clipboard, text, window, cx);
            }
            Event::ClipboardRead { clipboard } => self.clipboard_asked(clipboard, window, cx),
            Event::Reset => {
                self.title.clear();
                self.pointer = PointerShape::Text;
                cx.emit(PaneEvent::Title(String::new()));
                cx.notify();
            }
            // A window is the person's to size.
            Event::ResizeRequest { .. } => {}
            Event::Command(mark) => {
                let (failures, commands) = (&mut self.failures, &mut self.commands);
                self.terminal.with(|terminal| {
                    failures.step(&mark, terminal);
                    commands.step(&mark, terminal);
                });
                cx.emit(PaneEvent::Said(Event::Command(mark)));
            }
            event => cx.emit(PaneEvent::Said(event)),
        }
    }

    /// A program wants the clipboard: only the person can say so. A refusal is
    /// an empty answer, so that the program does not wait for one.
    fn clipboard_asked(&mut self, from: Clipboard, window: &mut Window, cx: &mut Context<Self>) {
        let access = self.settings.clipboard_read;
        let text = match access {
            ClipboardAccess::Deny => String::new(),
            _ => self.clipboards.read(from, cx).unwrap_or_default(),
        };
        if access == ClipboardAccess::Allow || text.is_empty() || self.asking {
            let text = if access == ClipboardAccess::Allow { &text } else { "" };
            self.answer(from, text, window, cx);
            return;
        }
        let question = questions::clipboard_read(self.name(), &text);
        self.question(&question, window, cx, move |pane, allowed, window, cx| {
            pane.answer(from, if allowed { &text } else { "" }, window, cx);
        });
    }

    fn clipboard_written(
        &mut self,
        to: Clipboard,
        text: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match self.settings.clipboard_write {
            ClipboardAccess::Allow => self.clipboards.write(to, text, cx),
            ClipboardAccess::Ask if !self.asking => {
                let question = questions::clipboard_write(self.name(), &text);
                self.question(&question, window, cx, move |pane, allowed, _, cx| {
                    if allowed {
                        pane.clipboards.write(to, text, cx);
                    }
                });
            }
            _ => {}
        }
    }

    fn answer(&mut self, to: Clipboard, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.ask(window, cx, |terminal| terminal.answer_clipboard(to, text));
    }

    fn name(&self) -> &str {
        if self.title.is_empty() { "Terminal" } else { &self.title }
    }

    /// One question at a time; the first button, Return's, is the refusal.
    fn question(
        &mut self,
        question: &Question,
        window: &mut Window,
        cx: &mut Context<Self>,
        then: impl FnOnce(&mut Self, bool, &mut Window, &mut Context<Self>) + 'static,
    ) {
        self.asking = true;
        let answers =
            [PromptButton::Cancel(question.refuse.into()), PromptButton::new(question.allow)];
        let detail = Some(question.detail.as_str());
        let answer = window.prompt(PromptLevel::Warning, question.title, detail, &answers, cx);
        cx.spawn_in(window, async move |pane, cx| {
            let allowed = answer.await == Ok(1);
            // It stays in this window as long as it asks.
            here::update(&pane, cx, |pane, window, cx| {
                pane.asking = false;
                then(pane, allowed, window, cx);
            });
        })
        .detach();
    }

    // MARK: What the person types

    fn write(&self, bytes: Vec<u8>) {
        #[cfg(any(test, feature = "test-support"))]
        self.written.borrow_mut().extend(&bytes);
        if let Some(session) = &self.session {
            session.write(bytes);
        }
    }

    /// Bytes the person typed: the view goes back to where they go.
    fn typed(&mut self, bytes: Vec<u8>, cx: &mut Context<Self>) {
        if bytes.is_empty() {
            return;
        }
        // From inside the app, or dropped on it: no key gets here in the mode.
        self.end_copy_mode(cx);
        self.typed += 1;
        // Before it is written: the answer may be here at once.
        self.last = Some(Last {
            at_a_prompt: self.marks_prompts(),
            printed: self.prints(),
            ends: ends_a_line(&bytes),
            stood: Cell::new(false),
        });
        // Something may stand there already, and this take it back.
        self.heed();
        self.write(bytes);
        self.link = None;
        self.rest();
        self.terminal.with(|terminal| {
            if !terminal.scroll_position().is_at_bottom() {
                terminal.scroll(Scroll::Bottom);
            }
            if terminal.selection().is_some() {
                let _ = terminal.select(None);
            }
        });
        self.light(cx);
        self.look(cx);
    }

    /// Draws again if the terminal's picture is another.
    fn look(&mut self, cx: &mut Context<Self>) {
        let frame = self.newest();
        if !Arc::ptr_eq(&frame, &self.frame) {
            self.frame = frame;
            self.redraw(cx);
        }
    }

    /// Text typed from inside the app: as keys would, with no Return of its
    /// own.
    pub fn type_text(&mut self, text: &str, cx: &mut Context<Self>) {
        let press = KeyPress { text, ..KeyPress::default() };
        let bytes = self.terminal.with(|terminal| terminal.encode_key(&press));
        self.typed(bytes, cx);
    }

    /// A digit's key pressed from inside the app. Typed as text it would be a
    /// paste to some programs.
    pub fn press_digit(&mut self, digit: u8, cx: &mut Context<Self>) {
        if let Some(char) = char::from_digit(digit.into(), 10) {
            self.press_char(char, Modifiers::NONE, cx);
        }
    }

    /// The key of a small letter or a digit, with others held.
    pub fn press_char(&mut self, char: char, modifiers: Modifiers, cx: &mut Context<Self>) {
        let text = char.to_string();
        let stroke = Stroke {
            key: keys::printed(char),
            modifiers,
            plain: text.clone(),
            text,
            unshifted: Some(char),
            ..Stroke::default()
        };
        let bytes = self.encode(&stroke, KeyAction::Press);
        self.typed(bytes, cx);
    }

    /// A line put in from inside the app: whole, where the program takes a
    /// paste so. An agent reads letters and a Return that come at once as a
    /// text of two lines.
    pub fn paste_text(&mut self, line: &str, cx: &mut Context<Self>) {
        let bytes = self.terminal.with(|terminal| terminal.paste(line, true));
        self.typed(bytes.unwrap_or_default(), cx);
    }

    /// Whether what runs there takes a paste as one, whatever lines it has. To any other
    /// each of them ends with a Return.
    pub fn takes_a_paste(&self) -> bool {
        self.terminal.with(|terminal| terminal.modes().bracketed_paste)
    }

    /// What was typed into it, for the tests of what types.
    #[cfg(any(test, feature = "test-support"))]
    pub fn written(&self) -> Vec<u8> {
        self.written.borrow().clone()
    }

    /// Something copied elsewhere, for the tests of what pastes it.
    #[cfg(any(test, feature = "test-support"))]
    pub fn copied(&mut self, item: gpui::ClipboardItem) {
        self.clipboards.put(item);
    }

    /// A key pressed from inside the app.
    pub fn press(&mut self, key: Key, modifiers: Modifiers, cx: &mut Context<Self>) {
        let bytes = self.encode(&Stroke { key, modifiers, ..Stroke::default() }, KeyAction::Press);
        self.typed(bytes, cx);
    }

    fn stroke(stroke: &gpui::Keystroke, window: &Window) -> Stroke {
        #[cfg(target_os = "macos")]
        if let Some(stroke) = keys::native::stroke() {
            return stroke;
        }
        Stroke::from_gpui(stroke, window.capslock().on)
    }

    fn encode(&self, stroke: &Stroke, action: KeyAction) -> Vec<u8> {
        // The Kitty protocol says more, and a console hands it on.
        let records = self.modes.kitty_keyboard == 0
            && self.session.as_ref().is_some_and(Session::takes_records);
        if let Some(record) = records.then(|| records::encode(stroke, action)).flatten() {
            return record;
        }
        self.terminal.with(|terminal| {
            let alt = !cfg!(target_os = "macos") || terminal.option_is_alt(stroke.modifiers);
            terminal.encode_key(&stroke.press(action, alt))
        })
    }

    fn key_down(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        let stroke = Self::stroke(&event.keystroke, window);
        if self.is_in_copy_mode() {
            return self.key_in_copy_mode(event, &stroke, window, cx);
        }
        if self.composing.is_empty()
            && !event.prefer_character_input
            && self.bound(&stroke, window, cx)
        {
            cx.stop_propagation();
            return;
        }
        // An accent's first half, and on Windows what AltGr types: left alone
        // here, the system makes the text and gives it to the input handler.
        let alt = self.terminal.with(|terminal| terminal.option_is_alt(stroke.modifiers));
        if (stroke.dead && !alt) || event.prefer_character_input {
            return;
        }
        let command = event.keystroke.modifiers.platform;
        // The rest of a key that an input method is putting together.
        if !self.composing.is_empty() {
            if !command {
                cx.stop_propagation();
            }
            return;
        }
        let action = if event.is_held { KeyAction::Repeat } else { KeyAction::Press };
        let bytes = self.encode(&stroke, action);
        // With Command a key says something only as a sequence: it is the
        // system's otherwise, and off a Mac the library would write its letter.
        if command && !bytes.starts_with(b"\x1b") {
            return;
        }
        if command && cfg!(target_os = "macos") {
            self.commanded.retain(|one| one.key != stroke.key);
            self.commanded.push(stroke);
        }
        cx.stop_propagation();
        self.typed(bytes, cx);
    }

    fn key_up(&mut self, event: &KeyUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        let stroke = Self::stroke(&event.keystroke, window);
        if let Some(at) = self.swallowed.iter().position(|key| *key == stroke.key) {
            self.swallowed.swap_remove(at);
            return;
        }
        self.commanded.retain(|one| one.key != stroke.key);
        if !self.composing.is_empty() || self.is_in_copy_mode() {
            return;
        }
        let bytes = self.encode(&stroke, KeyAction::Release);
        if !bytes.is_empty() {
            self.write(bytes);
            cx.stop_propagation();
        }
    }

    fn modifiers_changed(
        &mut self,
        event: &ModifiersChangedEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let now = (event.modifiers, event.capslock.on);
        let before = std::mem::replace(&mut self.held, now);
        if !event.modifiers.platform {
            for stroke in std::mem::take(&mut self.commanded) {
                // It was told of those before the mode, if it is in that.
                let bytes = self.encode(&stroke, KeyAction::Release);
                self.write(bytes);
                // It may be down still, and be let go of like any other.
                self.swallowed.push(stroke.key);
            }
        }
        // Only the Kitty protocol has a word for a modifier alone.
        let hears = self.focused && !self.is_in_copy_mode();
        if self.modes.kitty_keyboard != 0 && self.composing.is_empty() && hears {
            for (key, down) in keys::changed(before, now) {
                #[cfg(target_os = "macos")]
                let (key, modifiers) =
                    keys::native::modifier().unwrap_or((key, keys::modifiers(now)));
                #[cfg(not(target_os = "macos"))]
                let modifiers = keys::modifiers(now);
                let action = if down { KeyAction::Press } else { KeyAction::Release };
                let press = KeyPress { key, action, modifiers, ..KeyPress::default() };
                let bytes = self.terminal.with(|terminal| terminal.encode_key(&press));
                self.write(bytes);
            }
        }
        self.hover(window.mouse_position(), event.modifiers, cx);
    }

    // MARK: Input methods

    pub(crate) fn composing(&self) -> &str {
        &self.composing
    }

    pub(crate) fn composing_selection(&self) -> Range<usize> {
        self.composing_selection.clone()
    }

    /// Text an input method is making: shown at the cursor, not typed.
    pub(crate) fn compose(
        &mut self,
        text: &str,
        selected: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_in_copy_mode() && !self.is_typing_a_needle() {
            return;
        }
        let length = text.encode_utf16().count();
        text.clone_into(&mut self.composing);
        let end = selected.unwrap_or(length..length);
        self.composing_selection = end.start.min(length)..end.end.min(length);
        window.invalidate_character_coordinates();
        cx.notify();
    }

    /// Text an input method is done with.
    pub(crate) fn composed(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !self.composing.is_empty() {
            self.composing.clear();
            self.composing_selection = 0..0;
            window.invalidate_character_coordinates();
            cx.notify();
        }
        if self.is_in_copy_mode() {
            self.type_in_copy_mode(text, window, cx);
        } else if text.chars().any(char::is_control) {
            // Dictated or inserted whole, with line ends in it.
            self.put(text, false, window, cx);
        } else if !text.is_empty() {
            self.type_text(text, cx);
        }
    }

    /// Where the composed text's character `index` is, for the candidates to
    /// be shown beside it.
    pub(crate) fn composing_bounds(&self, index: usize) -> Option<Bounds<Pixels>> {
        let metrics = self.inks.as_ref()?.metrics;
        let at = match self.is_in_copy_mode() {
            // Under the line that it is typed on.
            true => Some((self.size.cols / 2, 1)),
            false => self.frame.cursor.at,
        };
        let (col, row) = at.unwrap_or((0, 0));
        let mut units = 0;
        let before = self.composing.chars().take_while(|char| {
            units += char.len_utf16();
            units <= index
        });
        let col = f32::from(col) + f32::from(before.map(cells_of).sum::<u16>());
        let (width, height) = (metrics.width / metrics.scale, metrics.height / metrics.scale);
        let origin = self.corner + point(px(col * width), px(f32::from(row) * height));
        Some(Bounds { origin, size: gpui::size(px(width), px(height)) })
    }

    // MARK: The clipboard

    /// In copy mode it is that mode's: it is left with it.
    pub fn copy(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_in_copy_mode() {
            return self.copy_and_leave(TextFormat::Plain, window, cx);
        }
        if let Some(text) = self.selected_text() {
            self.clipboards.write(Clipboard::Standard, text, cx);
        }
    }

    pub fn selected_text(&self) -> Option<String> {
        self.selected(TextFormat::Plain)
    }

    fn selected(&self, format: TextFormat) -> Option<String> {
        self.terminal.with(|terminal| {
            let selection = terminal.selection()?;
            Some(terminal.text(&selection, format)).filter(|text| !text.is_empty())
        })
    }

    pub fn paste(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.paste_from(Clipboard::Standard, window, cx);
    }

    fn paste_from(&mut self, from: Clipboard, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_in_copy_mode() {
            return self.paste_in_copy_mode(from, window, cx);
        }
        if let Some(text) = self.clipboards.read(from, cx) {
            self.put(&text, true, window, cx);
        } else if from == Clipboard::Standard && self.clipboards.has_only_a_picture(cx) {
            cx.emit(PaneEvent::Picture);
        }
    }

    /// Puts text in, once the person said so where it could run something.
    fn put(&mut self, text: &str, pasted: bool, window: &mut Window, cx: &mut Context<Self>) {
        // A line's end is two characters on Windows, and each would be a
        // Return.
        let lines = cfg!(windows).then(|| text.replace("\r\n", "\n"));
        let text = lines.as_deref().unwrap_or(text);
        let put = move |terminal: &mut Terminal, text: &str, sure| {
            if pasted { terminal.paste(text, sure) } else { terminal.insert(text, sure) }
        };
        let settings = &self.settings;
        let sure = pasted && !settings.paste_protection;
        // A program that takes pastes whole doesn't make one safe, if the
        // person says so.
        let asks = pasted
            && settings.paste_protection
            && !settings.paste_bracketed_safe
            && text.contains(['\n', '\r']);
        let refused = || Err(ghostty_vt::UnsafePaste);
        let bytes =
            if asks { refused() } else { self.terminal.with(|terminal| put(terminal, text, sure)) };
        match bytes {
            Ok(bytes) => self.typed(bytes, cx),
            // Another question is open: this one waits for the person to try
            // again rather than for a queue they can't see.
            Err(_) if self.asking => {}
            Err(_) => {
                let question = questions::unsafe_paste(self.name(), text);
                let text = text.to_owned();
                self.question(&question, window, cx, move |pane, sure, _, cx| {
                    if sure {
                        let bytes = pane.terminal.with(|terminal| put(terminal, &text, true));
                        pane.typed(bytes.unwrap_or_default(), cx);
                    }
                });
            }
        }
    }

    /// Not in copy mode, whose selection is from its cursor on.
    pub fn select_all(&mut self, cx: &mut Context<Self>) {
        if self.is_in_copy_mode() {
            return;
        }
        self.terminal.with(|terminal| {
            let all = terminal.all();
            let _ = terminal.select(all);
        });
        self.look(cx);
    }

    /// Files dropped on the pane: their paths typed, never a Return.
    pub fn drop_files(&mut self, paths: &[PathBuf], window: &mut Window, cx: &mut Context<Self>) {
        let shell = self.launch.as_ref().and_then(|launch| launch.shell.as_deref());
        let words = drops::typed(paths, drops::Quotes::of(shell));
        self.put(&words, false, window, cx);
        window.focus(&self.focus, cx);
    }

    // MARK: The mouse

    /// A point of the window, in cells from the first row shown.
    fn cells(&self, at: gpui::Point<Pixels>) -> (f32, f32) {
        let Some(inks) = &self.inks else { return (0.0, 0.0) };
        let from = at - self.corner;
        let (x, y) = inks.metrics.cells(from.x.into(), from.y.into());
        (x, y - self.shift / inks.metrics.height)
    }

    /// Where somebody types, in the window: the cursor's row, and the find bar
    /// from its field to its last button. For whoever lays something over it.
    pub fn typing_places(&self, cx: &App) -> Vec<Bounds<Pixels>> {
        let Some(metrics) = self.inks.as_ref().map(|inks| inks.metrics) else { return Vec::new() };
        let (width, height) = (metrics.width / metrics.scale, metrics.height / metrics.scale);
        let whole = px(f32::from(self.size.cols) * width);
        let row = self.frame.cursor.at.map(|(_, row)| {
            let origin = self.corner + point(px(0.0), px(f32::from(row) * height));
            Bounds { origin, size: gpui::size(whole, px(height)) }
        });
        row.into_iter().chain(self.bar_at(self.corner.x + whole, cx)).collect()
    }

    /// Whether it is typed into in its upper half, as in a new shell.
    pub fn types_high(&self) -> bool {
        self.frame.cursor.at.is_some_and(|(_, row)| row < self.size.rows / 2)
    }

    /// Whether the mouse is the program's now: Shift takes it back.
    fn reports(&self, modifiers: gpui::Modifiers) -> bool {
        self.modes.mouse != MouseTracking::Off && !modifiers.shift && !self.is_in_copy_mode()
    }

    fn report(
        &self,
        action: MouseAction,
        button: Option<MouseButton>,
        at: gpui::Point<Pixels>,
        modifiers: gpui::Modifiers,
    ) {
        let (x, y) = self.cells(at);
        let size = self.size;
        let event = MouseEvent {
            action,
            button,
            modifiers: keys::modifiers((modifiers, false)),
            x: x * size.cell_width as f32,
            y: y * size.cell_height as f32,
        };
        let bytes = self.terminal.with(|terminal| terminal.encode_mouse(&event));
        self.write(bytes);
    }

    pub(crate) fn mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        // The click that brought the window forward is for that alone.
        if event.first_mouse {
            return;
        }
        let Some(button) = button(event.button) else { return };
        if self.reports(event.modifiers) {
            self.reported = Some(button);
            self.report(MouseAction::Press, Some(button), event.position, event.modifiers);
            return;
        }
        match button {
            MouseButton::Left => self.press_at(event, cx),
            MouseButton::Middle if cfg!(target_os = "linux") => {
                self.paste_from(Clipboard::Primary, window, cx);
            }
            MouseButton::Right => cx.emit(PaneEvent::Menu(event.position)),
            _ => {}
        }
    }

    fn press_at(&mut self, event: &MouseDownEvent, cx: &mut Context<Self>) {
        if event.modifiers.secondary(cx) && self.open_link(event.position, cx) {
            return;
        }
        self.picked = false;
        let at = self.cells(event.position);
        let (cols, rows, first) = self.shown();
        let point = select::point(at.0, at.1, cols, rows, first);
        let edge = select::edge(at.0, at.1, cols, rows, first);
        let unit = Unit::of_clicks(event.click_count);
        if self.is_in_copy_mode() {
            self.point_in_copy_mode(point, event.modifiers.shift);
            let anchor = self.terminal.with(|terminal| terminal.mark(point));
            self.dragging = anchor.map(|anchor| Dragging {
                unit,
                anchor,
                past: false,
                block: false,
                click: None,
                at,
                scrolling: None,
            });
            return self.drag(cx);
        }
        // With Shift, on from what is selected.
        let on = event.modifiers.shift && unit == Unit::Character;
        let anchor = self.terminal.with(|terminal| {
            let old = if on { terminal.selection().map(|selection| selection.start) } else { None };
            let past = old.is_none() && edge.col > point.col;
            terminal.mark(old.unwrap_or(point)).map(|mark| (mark, past))
        });
        let Some((anchor, past)) = anchor else { return };
        let block = event.modifiers.alt;
        // The second click of a double one selects, and Shift does.
        let click = (unit == Unit::Character && !event.modifiers.shift).then_some(point);
        self.dragging = Some(Dragging { unit, anchor, past, block, click, at, scrolling: None });
        self.drag(cx);
    }

    /// Selects from where the press began to where the pointer is.
    fn drag(&mut self, cx: &mut Context<Self>) {
        if self.is_in_copy_mode() {
            return self.drag_in_copy_mode(cx);
        }
        let (cols, rows, first) = self.shown();
        let Some(dragging) = &self.dragging else { return };
        let (x, y) = dragging.at;
        self.terminal.with(|terminal| {
            // Text let go of from the scrollback's far end takes it along.
            let from = terminal.position(&dragging.anchor).unwrap_or_default();
            let selection = if dragging.unit == Unit::Character {
                let edge = Edge { row: from.row, col: from.col + u16::from(dragging.past) };
                let to = select::edge(x, y, cols, rows, first);
                select::characters(edge, to, cols, dragging.block)
            } else {
                let to = select::point(x, y, cols, rows, first);
                Some(select::whole(terminal, dragging.unit, from, to))
            };
            let _ = terminal.select(selection);
        });
        self.look(cx);
    }

    fn shown(&self) -> (u16, u16, u64) {
        let first = self.terminal.with(|terminal| terminal.scroll_position().first);
        (self.size.cols, self.size.rows, first)
    }

    pub(crate) fn mouse_moved(
        &mut self,
        event: &MouseMoveEvent,
        inside: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let at = self.cells(event.position);
        let (cols, rows, first) = self.shown();
        if let Some(dragging) = &mut self.dragging {
            if event.pressed_button != Some(gpui::MouseButton::Left) {
                self.dragging = None;
                return;
            }
            dragging.at = at;
            let over = select::point(at.0, at.1, cols, rows, first);
            dragging.click = dragging.click.filter(|click| *click == over);
            let outside = select::scroll_step(at.1, rows) != 0;
            if !outside {
                dragging.scrolling = None;
            } else if dragging.scrolling.is_none() {
                dragging.scrolling = Some(Self::scroll_while_held(window, cx));
            }
            self.drag(cx);
            return;
        }
        if matches!(self.modes.mouse, MouseTracking::Drags | MouseTracking::Motion)
            && !event.modifiers.shift
            && !self.is_in_copy_mode()
            && (inside || self.reported.is_some())
        {
            self.report(MouseAction::Motion, self.reported, event.position, event.modifiers);
        }
        if inside {
            self.hover(event.position, event.modifiers, cx);
        } else {
            self.pointing = None;
            if self.link.take().is_some() {
                cx.notify();
            }
        }
    }

    fn scroll_while_held(window: &mut Window, cx: &mut Context<Self>) -> Task<()> {
        cx.spawn_in(window, async move |pane, cx| {
            loop {
                cx.background_executor().timer(DRAG).await;
                let more = pane.update(cx, |pane, cx| {
                    let step = pane
                        .dragging
                        .as_ref()
                        .map_or(0, |dragging| select::scroll_step(dragging.at.1, pane.size.rows));
                    if step != 0 {
                        pane.rest();
                        if pane.is_in_copy_mode() {
                            pane.wheel_in_copy_mode(step as i64, cx);
                        } else {
                            pane.terminal.with(|terminal| terminal.scroll(Scroll::Lines(step)));
                        }
                        pane.drag(cx);
                    }
                    step != 0
                });
                if !more.unwrap_or(false) {
                    return;
                }
            }
        })
    }

    pub(crate) fn mouse_up(
        &mut self,
        event: &MouseUpEvent,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let button = button(event.button);
        if button.is_some() && self.reported == button {
            self.reported = None;
            self.report(MouseAction::Release, button, event.position, event.modifiers);
            return;
        }
        if event.button != gpui::MouseButton::Left {
            return;
        }
        let Some(dragging) = self.dragging.take() else { return };
        if let Some(click) = dragging.click {
            self.click(click);
        }
        self.picked = self.selected_text().is_some_and(|it| !it.trim().is_empty());
        cx.notify();
        if self.settings.copy_on_select != CopyOnSelect::None
            && let Some(text) = self.selected_text()
        {
            let to = self.settings.copy_on_select;
            if to != CopyOnSelect::Clipboard {
                self.clipboards.write(Clipboard::Primary, text.clone(), cx);
            }
            if to != CopyOnSelect::Primary {
                self.clipboards.write(Clipboard::Standard, text, cx);
            }
        }
    }

    /// At the shell's prompt the cursor goes where the click was.
    fn click(&mut self, at: ghostty_vt::Point) {
        if !self.settings.click_to_move {
            return;
        }
        let bytes = self.terminal.with(|terminal| {
            if terminal.selection().is_some() { None } else { terminal.click_prompt(at) }
        });
        if let Some(bytes) = bytes.filter(|bytes| !bytes.is_empty()) {
            self.write(bytes);
        }
    }

    /// Finds the link under the pointer, to be underlined.
    fn hover(
        &mut self,
        at: gpui::Point<Pixels>,
        modifiers: gpui::Modifiers,
        cx: &mut Context<Self>,
    ) {
        let reports = self.reports(modifiers);
        self.pointing = (!reports && modifiers.secondary(cx)).then_some(at);
        let link = if reports { None } else { self.link_at(at, self.pointing.is_some()) };
        let link = link.or_else(|| self.name_at(self.pointing?, cx));
        self.mark(link, cx);
    }

    fn mark(&mut self, link: Option<Link>, cx: &mut Context<Self>) {
        if link != self.link {
            self.link = link;
            self.link_on = Arc::clone(&self.frame);
            cx.notify();
        }
    }

    /// The program's own link, or with the key held an address in the text.
    fn link_at(&self, at: gpui::Point<Pixels>, held: bool) -> Option<Link> {
        let (x, y) = self.cells(at);
        let within = |value: f32, count: u16| value >= 0.0 && value < f32::from(count);
        if !within(x, self.size.cols) || !within(y, self.size.rows) {
            return None;
        }
        let cell = self.frame.rows.get(y as usize)?.content.cells.get(x as usize)?;
        if !cell.link && !(held && self.settings.plain_links) {
            return None;
        }
        let point = select::point(x, y, self.size.cols, self.size.rows, self.frame.scroll.first);
        if cell.link {
            return self.terminal.with(|terminal| terminal.link_at(point));
        }
        let run = self.terminal.with(|terminal| terminal.run_at(point))?;
        let address = addresses::around(&run.text, run.at)?;
        let uri = addresses::uri(&run.text[address.clone()]);
        Some(Link { uri, range: run.place(address)? })
    }

    /// What may be the name of a file in the text there, and where it stands.
    fn text_at(&self, at: gpui::Point<Pixels>) -> Option<(String, Run, Range<usize>)> {
        let (x, y) = self.cells(at);
        let within = |value: f32, count: u16| value >= 0.0 && value < f32::from(count);
        let is_in = within(x, self.size.cols) && within(y, self.size.rows);
        if !is_in || !self.settings.plain_links || self.beside.is_none() {
            return None;
        }
        let point = select::point(x, y, self.size.cols, self.size.rows, self.frame.scroll.first);
        let run = self.terminal.with(|terminal| terminal.run_at(point))?;
        let range = paths::around(&run.text, run.at)?;
        let text = run.text[range.clone()].iter().collect();
        Some((text, run, range))
    }

    /// The name of a file there, if it is known to be one. If not, that is looked up, and
    /// the name is marked once it is found.
    fn name_at(&mut self, at: gpui::Point<Pixels>, cx: &mut Context<Self>) -> Option<Link> {
        let (text, run, range) = self.text_at(at)?;
        let folders = self.beside.clone()?(cx);
        let is_same = |it: &&Looked| it.text == text && it.folders == folders;
        if self.looked.as_ref().filter(is_same).is_none() {
            let (name, beside) = (text.clone(), folders.clone());
            let looks = cx
                .background_executor()
                .spawn(async move { paths::find(&name, &beside).map_or(0, |(_, length)| length) });
            let looks = cx.spawn(async move |this, cx| {
                let length = looks.await;
                let _ = this.update(cx, |this, cx| {
                    if let Some(looked) = &mut this.looked {
                        looked.length = Some(length);
                    }
                    if let Some(link) = this.pointing.and_then(|at| this.known_name(at)) {
                        this.mark(Some(link), cx);
                    }
                });
            });
            self.looked = Some(Looked { text, folders, length: None, _looks: looks });
            return None;
        }
        self.name_in(text, &run, range)
    }

    /// The same, of what was looked up already.
    fn known_name(&self, at: gpui::Point<Pixels>) -> Option<Link> {
        let (text, run, range) = self.text_at(at)?;
        self.name_in(text, &run, range)
    }

    /// So much of a text as is the name, where the pointer is over that.
    fn name_in(&self, text: String, run: &Run, range: Range<usize>) -> Option<Link> {
        let length = self.looked.as_ref().filter(|it| it.text == text)?.length?;
        let name = range.start..range.start + length;
        let place = run.place(name.clone()).filter(|_| name.contains(&run.at))?;
        Some(Link { uri: text, range: place })
    }

    /// Whether there was a link. Only kinds a browser or the mail opens: a
    /// program chooses the address, and others can start programs. A file is said to
    /// whoever has the pane, which runs none.
    fn open_link(&mut self, at: gpui::Point<Pixels>, cx: &mut Context<Self>) -> bool {
        if let Some(link) = self.link_at(at, true) {
            if opens(&link.uri) {
                cx.open_url(&link.uri);
            } else if link.uri.starts_with("file://") {
                self.open_name(link.uri, cx);
            }
            return true;
        }
        let Some((text, run, range)) = self.text_at(at) else { return false };
        let is_known =
            self.looked.as_ref().is_some_and(|it| it.text == text && it.length.is_some());
        if is_known && self.name_in(text.clone(), &run, range).is_none() {
            return false;
        }
        self.open_name(text, cx);
        true
    }

    fn open_name(&mut self, name: String, cx: &mut Context<Self>) {
        let Some(beside) = self.beside.clone() else { return };
        let folders = beside(cx);
        let looks = cx.background_executor().spawn(async move { paths::find(&name, &folders) });
        cx.spawn(async move |this, cx| {
            let Some((named, _)) = looks.await else { return };
            let _ = this.update(cx, |_, cx| cx.emit(PaneEvent::Named(named)));
        })
        .detach();
    }

    pub(crate) fn wheel(&mut self, event: &ScrollEvent, cx: &mut Context<Self>) {
        let Some(metrics) = self.inks.as_ref().map(|inks| inks.metrics) else { return };
        // Pixels of the screen, down the text when positive.
        let faster = self.settings.scroll;
        let (delta, smooth) = match event.delta {
            ScrollDelta::Pixels(delta) => {
                (-f32::from(delta.y) * metrics.scale * faster.precision, true)
            }
            ScrollDelta::Lines(delta) => {
                // Elsewhere GPUI has made three lines of a notch already.
                let notch = if cfg!(target_os = "macos") { 1.0 } else { 3.0 };
                (-delta.y / notch * faster.discrete * metrics.height, false)
            }
        };
        if delta == 0.0 || !delta.is_finite() {
            return;
        }
        let reports = self.reports(event.modifiers);
        let is_read = self.is_in_copy_mode();
        if !reports && !self.modes.alternate_screen && !is_read {
            self.scroll(delta, smooth, &metrics, cx);
            return;
        }
        // Whole lines, and what is left of one for the next event.
        if self.owed * delta < 0.0 {
            self.owed = 0.0;
        }
        self.owed += delta / metrics.height;
        let lines = self.owed.trunc();
        self.owed -= lines;
        if is_read {
            return self.wheel_in_copy_mode(lines as i64, cx);
        }
        let count = (lines.abs() as usize).min(usize::from(self.size.rows));
        if reports {
            let button = if lines < 0.0 { MouseButton::WheelUp } else { MouseButton::WheelDown };
            for _ in 0..count {
                self.report(MouseAction::Press, Some(button), event.position, event.modifiers);
            }
        } else if self.modes.alternate_scroll {
            let key = if lines < 0.0 { Key::ArrowUp } else { Key::ArrowDown };
            let press = KeyPress { key, ..KeyPress::default() };
            let bytes = self.terminal.with(|terminal| terminal.encode_key(&press));
            self.write(bytes.repeat(count));
        }
    }

    /// Scrolls the lines held, to the pixel for a device that is so precise.
    fn scroll(&mut self, delta: f32, smooth: bool, metrics: &Metrics, cx: &mut Context<Self>) {
        let now = self.terminal.with(|terminal| terminal.scroll_position());
        let last = now.total.saturating_sub(now.shown) as f64;
        let height = f64::from(metrics.height);
        let from = now.first as f64 - f64::from(self.shift) / height;
        let to = (from + f64::from(delta) / height).clamp(0.0, last);
        let to = if smooth { to } else { to.round() };
        // The frame begins with the first line that is whole; the one above
        // it, part of which shows, is taken apart.
        let whole = to.ceil();
        let shift = ((whole - to) * height).round() as f32;
        self.above = None;
        if shift > 0.0 {
            self.terminal.with(|terminal| terminal.scroll(Scroll::To(whole as u64 - 1)));
            self.above = self.terminal.frame().rows.first().cloned();
        }
        self.terminal.with(|terminal| terminal.scroll(Scroll::To(whole as u64)));
        let moved = self.shift != shift;
        self.shift = shift;
        self.frame = self.terminal.frame();
        if moved || whole as u64 != now.first {
            self.link = None;
            self.redraw(cx);
        }
    }

    /// Back on a whole line.
    fn rest(&mut self) {
        self.shift = 0.0;
        self.above = None;
        self.owed = 0.0;
    }

    // MARK: Focus, time and size

    fn focus_changed(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focused = self.focus.is_focused(window) && window.is_window_active();
        if focused == self.focused {
            return;
        }
        self.focused = focused;
        self.guard_keys(cx);
        let bytes = self.terminal.with(|terminal| terminal.encode_focus(focused));
        self.write(bytes);
        self.light(cx);
        cx.notify();
    }

    /// Lights the cursor and begins its blinking again.
    fn light(&mut self, cx: &mut Context<Self>) {
        self.blinking = None;
        if !self.lit {
            self.lit = true;
            cx.notify();
        }
    }

    /// Keeps the timers a frame asks for, and no others: a pane that is
    /// hidden, or whose cursor stands still, wakes nobody.
    fn keep_time(&mut self, cx: &mut Context<Self>) {
        self.guard_keys(cx);
        let blinks = self.frame.cursor.blinking
            && self.frame.cursor.at.is_some()
            && self.focused
            && self.is_seen()
            && self.composing.is_empty();
        if !blinks {
            self.blinking = None;
            self.lit = true;
        } else if self.blinking.is_none() {
            self.blinking = Some(cx.spawn(async move |pane, cx| {
                loop {
                    cx.background_executor().timer(BLINK).await;
                    let there = pane.update(cx, |pane, cx| {
                        pane.lit = !pane.lit;
                        cx.notify();
                    });
                    if there.is_err() {
                        return;
                    }
                }
            }));
        }
        let at = self.frame.again_at.filter(|_| self.is_seen());
        if at != self.again.as_ref().map(|(at, _)| *at) {
            self.again = at.map(|at| {
                let wait = at.saturating_duration_since(Instant::now());
                let task = cx.spawn(async move |pane, cx| {
                    cx.background_executor().timer(wait).await;
                    let _ = pane.update(cx, |pane, cx| {
                        pane.again = None;
                        pane.redraw(cx);
                    });
                });
                (at, task)
            });
        }
    }

    /// What starts the program, once what was printed before is on the screen.
    fn over<R, S: FnOnce() -> R>(&self, start: S) -> impl FnOnce() -> R + use<R, S> {
        let (terminal, rows) = (self.terminal.clone(), usize::from(self.size.rows));
        let recalled = Arc::clone(&self.recalled);
        move || {
            let mut recalled = lock(&recalled);
            if let Some(text) = &*recalled {
                let mut text = text.clone();
                if cfg!(windows) {
                    // ConPTY takes the screen for an empty one, and draws its
                    // own over it: the text goes above it whole.
                    text += &"\r\n".repeat(rows);
                    text += "\x1b[H";
                }
                // Nobody is there yet to be told what it says.
                terminal.feed(text.as_bytes());
            }
            *recalled = None;
            drop(recalled);
            start()
        }
    }

    /// Its program starts now, though nobody has looked at it: as large as `like`, a pane of
    /// the same window. What several agents are given at once goes on in each of their tabs,
    /// and only one of them is in front.
    pub fn starts_unseen(&mut self, like: Option<&Self>) {
        if let Some(like) = like.filter(|_| self.launch.is_some()) {
            self.wanted = like.wanted;
        }
        self.starts();
    }

    /// Starts the program, once.
    fn starts(&mut self) {
        if let Some(launch) = self.launch.take() {
            self.terminal.with(|terminal| terminal.resize(self.wanted)).ok();
            self.size = self.wanted;
            let Launch { platform, processes, directory, shell, started, variables } = launch;
            if let Some(wake) = self.wake.take() {
                let integration = Integration {
                    shell: self.settings.shell_integration,
                    features: self.settings.shell_features,
                    blinks: self.settings.cursor_blinks,
                };
                let first = !started.swap(true, Ordering::Relaxed);
                let initial = self.settings.initial_command.as_ref().filter(|_| first);
                let asked = initial.or(self.settings.command.as_ref()).cloned();
                let program = self.program.clone();
                let command = move || {
                    let asked = asked.as_ref();
                    let command = shell::login_shell(
                        &platform,
                        shell,
                        asked,
                        directory,
                        integration,
                        variables,
                    )?;
                    if let Some(name) = command.program().file_stem() {
                        let _ = program.set(name.to_string_lossy().into_owned());
                    }
                    Ok(command)
                };
                let terminal = self.terminal.clone();
                let command = self.over(command);
                self.session = Some(Session::start(terminal, processes, self.size, command, wake));
            }
        }
    }

    /// The pane is `bounds` large: starts the program the first time, and
    /// tells it of every change after, though not of each on the way.
    fn fit(&mut self, bounds: Bounds<Pixels>, metrics: &Metrics, cx: &mut Context<Self>) {
        let Padding { left, right, top, bottom } = self.settings.padding;
        let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
        let (cols, rows) = metrics.grid(width - left - right, height - top - bottom);
        let (cell_width, cell_height) = (metrics.width as u32, metrics.height as u32);
        self.wanted = Size { cols, rows, cell_width, cell_height };
        self.starts();
        if self.wanted == self.size || self.resizing.is_some() {
            return;
        }
        if self.session.is_none() {
            // Nobody to tell, and little to lay out.
            self.terminal.with(|terminal| terminal.resize(self.wanted)).ok();
            self.size = self.wanted;
            return;
        }
        self.resizing = Some(cx.spawn(async move |pane, cx| {
            loop {
                let next = pane.update(cx, |pane, _| {
                    let resizer = pane.session.as_ref()?.resizer();
                    (pane.wanted != pane.size)
                        .then(move || (pane.wanted, resizer, pane.terminal.clone()))
                });
                let Ok(Some((size, resizer, terminal))) = next else { break };
                // Laying ten thousand lines out again takes a while.
                let output = cx.background_executor().spawn(async move {
                    let output = terminal.with(|terminal| {
                        terminal.resize(size).ok();
                        terminal.take_output()
                    });
                    resizer(size);
                    output
                });
                let output = output.await;
                let there = pane.update(cx, |pane, cx| {
                    pane.size = size;
                    pane.write(output.replies);
                    pane.rest();
                    pane.redraw(cx);
                });
                if there.is_err() {
                    return;
                }
                cx.background_executor().timer(RESIZE).await;
            }
            let _ = pane.update(cx, |pane, _| pane.resizing = None);
        }));
    }

    // MARK: Drawing

    /// Gathers what the element draws.
    pub(crate) fn draw(
        &mut self,
        bounds: Bounds<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Drawing {
        let metrics = self.measured(window);
        self.fit(bounds, &metrics, cx);
        self.corner = self.settings.padding.corner(bounds.origin, metrics.scale);
        let before = self.frame.scroll;
        // In this order: what comes after the frame is taken wakes the pane.
        self.awaiting = false;
        self.hush();
        self.take_frame(cx);
        if self.link.is_some() && !Arc::ptr_eq(&self.link_on, &self.frame) {
            // Something else may stand under the pointer now.
            let (at, held) = (window.mouse_position(), window.modifiers().secondary(cx));
            let name = || self.known_name(at).filter(|_| held);
            self.link = self.link_at(at, held).or_else(name);
            self.link_on = Arc::clone(&self.frame);
        }
        if self.shift > 0.0 && self.frame.scroll.is_at_bottom() && self.frame.scroll != before {
            // Following the output, the line half scrolled in is another.
            self.rest();
        }
        self.keep_time(cx);
        self.show_pictures(window, cx);
        self.gathered(metrics, window, cx)
    }

    /// What it shows, for a small picture of it: neither its size nor what it is
    /// waiting for changes by that. None before anything has run in it.
    pub(crate) fn sketch(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<Drawing> {
        if self.launch.is_some() {
            return None;
        }
        let metrics = self.measured(window);
        self.frame = self.newest();
        self.show_pictures(window, cx);
        Some(self.gathered(metrics, window, cx))
    }

    /// Whether it shows something else than when it was last drawn, at any size.
    pub fn is_other(&self) -> bool {
        !Arc::ptr_eq(&self.terminal.frame(), &self.frame)
    }

    /// Of the font on this screen.
    fn measured(&mut self, window: &Window) -> Metrics {
        let scale = window.scale_factor();
        if self.inks.as_ref().is_none_or(|inks| inks.metrics.scale != scale) {
            self.inks =
                Some(Inks::new(&self.settings, self.font_size(), &self.frame.colors, window));
            self.rest();
        }
        self.inks.as_ref().map(|inks| inks.metrics).expect("just made")
    }

    fn gathered(&mut self, metrics: Metrics, window: &Window, cx: &App) -> Drawing {
        let frame = Arc::clone(&self.frame);
        let inks = self.inks.as_mut().expect("made above");
        let rows = rows(inks, &frame, self.above.as_ref(), self.shift, window);
        // In copy mode it is on that mode's line.
        let composes = !self.composing.is_empty() && self.copy_mode.is_none();
        let composed = composes.then(|| {
            let text = color(frame.colors.foreground);
            let (glyphs, cols) = inks.composed(&self.composing, text, window);
            Composed { glyphs, cols }
        });
        let cursor = if self.copy_mode.is_some() {
            // There is one cursor, and it is the mode's.
            None
        } else if !self.focused {
            Some(CursorShape::Hollow)
        } else {
            self.lit.then_some(frame.cursor.shape)
        };
        self.stats.frames += 1;
        self.stats.drawn_at = Some(Instant::now());
        Drawing {
            metrics,
            rows,
            shift: self.shift,
            cursor,
            composed,
            link: self.linked(&frame),
            marks: self.marks(&frame),
            reading: self.reading(&frame),
            pictures: self.placed(&frame, &metrics),
            behind: self.behind(cx),
            selection: self.selection_colors(&frame),
            cursor_colors: self.cursor_colors(&frame),
            padding: self.settings.padding,
            pointer: self.pointer(window, cx),
            frame,
        }
    }

    fn behind(&self, cx: &App) -> Option<(Arc<RenderImage>, PictureFit)> {
        let image = self.behind.as_ref()?.read(cx).image()?;
        Some((image, self.settings.behind.as_ref()?.fit))
    }

    /// Behind what is selected, and of the text in it: the screen's own two the
    /// other way round where nobody says.
    fn selection_colors(&self, frame: &Frame) -> (Rgb, Rgb) {
        let TerminalSettings { selection, selection_text, .. } = &self.settings;
        let colors = &frame.colors;
        (selection.unwrap_or(colors.foreground), selection_text.unwrap_or(colors.background))
    }

    /// The cursor's colour, and that of the character under a block.
    fn cursor_colors(&self, frame: &Frame) -> (Rgb, Rgb) {
        let colors = &frame.colors;
        let at = frame
            .cursor
            .at
            .and_then(|(col, row)| Some((&*frame.rows.get(usize::from(row))?.content, col)));
        let one = |color| cell_color(color, at, colors);
        let cursor = frame.cursor.color.or_else(|| self.settings.cursor_color.map(one));
        let text = self.settings.cursor_text.map(one);
        (cursor.unwrap_or(colors.foreground), text.unwrap_or(colors.background))
    }

    /// The cells of the link under the pointer, by the frame's rows.
    fn linked(&self, frame: &Frame) -> Vec<(u16, Range<u16>)> {
        let Some(Link { range: Selection { start, end, .. }, .. }) = &self.link else {
            return Vec::new();
        };
        let first = frame.scroll.first;
        let row = |row: u32| u64::from(row).checked_sub(first);
        let mut found = Vec::new();
        for index in 0..frame.rows.len() as u64 {
            if u64::from(end.row) < first + index || row(start.row).is_some_and(|row| row > index) {
                continue;
            }
            let from = if row(start.row) == Some(index) { start.col } else { 0 };
            let to = if row(end.row) == Some(index) { end.col + 1 } else { frame.cols };
            found.push((index as u16, from..to));
        }
        found
    }

    fn pointer(&self, window: &Window, cx: &App) -> CursorStyle {
        if self.link.is_some() && window.modifiers().secondary(cx) {
            return CursorStyle::PointingHand;
        }
        if self.modes.mouse != MouseTracking::Off && self.pointer == PointerShape::Text {
            return CursorStyle::Arrow;
        }
        cursor_style(self.pointer)
    }

    /// Makes textures of the images on the screen, beside the interface, and
    /// lets go of those that left it.
    fn show_pictures(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let frame = Arc::clone(&self.frame);
        if frame.images.is_empty() && self.pictures.is_empty() {
            return;
        }
        let shown: Vec<Name> = frame.images.iter().map(|one| pictures::name(&one.image)).collect();
        let gone: Vec<Name> =
            self.pictures.keys().filter(|name| !self.stays(**name, &shown)).copied().collect();
        for name in gone {
            if let Some(Some(image)) = self.pictures.remove(&name) {
                let _ = window.drop_image(image);
            }
        }
        for placement in frame.images.iter() {
            let name = pictures::name(&placement.image);
            if self.pictures.contains_key(&name) {
                continue;
            }
            self.pictures.insert(name, None);
            let image = Arc::clone(&placement.image);
            let made = cx.background_executor().spawn(async move { pictures::render(&image) });
            cx.spawn(async move |pane, cx| {
                let made = made.await;
                let _ = pane.update(cx, |pane, cx| {
                    // Still wanted, if it is still on the screen.
                    if let Some(place) = pane.pictures.get_mut(&name) {
                        *place = made;
                        cx.notify();
                    }
                });
            })
            .detach();
        }
    }

    /// Whether a picture is still of use: one that is shown, and while the next
    /// pixels of the same image are not ready, the last that are. A step of an
    /// animation would be blank for a moment otherwise.
    fn stays(&self, name: Name, shown: &[Name]) -> bool {
        let ready = |name: &Name| matches!(self.pictures.get(name), Some(Some(_)));
        shown.contains(&name)
            || (shown.iter().any(|next| next.0 == name.0 && !ready(next))
                && (!ready(&name) || self.last_of(name.0) == Some(name)))
    }

    /// The newest pixels of an image that are ready.
    fn last_of(&self, id: u32) -> Option<Name> {
        let ready = self.pictures.iter().filter(|(name, made)| name.0 == id && made.is_some());
        ready.map(|(name, _)| *name).max()
    }

    fn placed(&self, frame: &Frame, metrics: &Metrics) -> Vec<Picture> {
        frame
            .images
            .iter()
            .filter_map(|placement| {
                let name = pictures::name(&placement.image);
                let last = || self.pictures.get(&self.last_of(name.0)?)?.clone();
                let image = self.pictures.get(&name).cloned().flatten().or_else(|| {
                    let (wide, high) = (placement.image.width, placement.image.height);
                    last().filter(|last| {
                        let size = last.size(0);
                        (size.width.0, size.height.0) == (wide as i32, high as i32)
                    })
                })?;
                let (seen, whole) = pictures::place(placement, metrics)?;
                Some(Picture { image, layer: placement.layer, seen, whole })
            })
            .collect()
    }
}

/// A colour of the person's for a cell, which may be the cell's own.
fn cell_color(color: CellColor, at: Option<(&RowContent, u16)>, colors: &Colors) -> Rgb {
    let style = || at.and_then(|(row, col)| Some(row.style(*row.cells.get(usize::from(col))?)));
    match color {
        CellColor::Color(color) => rgb(color),
        CellColor::Foreground => style().map_or(colors.foreground, |style| style.foreground),
        CellColor::Background => {
            style().and_then(|style| style.background).unwrap_or(colors.background)
        }
    }
}

/// `launch` is what a program will be started by: it says where that may leave
/// an image.
fn options(settings: &TerminalSettings, launch: Option<&Launch>) -> Options {
    let folder = launch.map(|launch| {
        let environment = launch.platform.environment();
        let named = environment.get(if cfg!(windows) { "TEMP" } else { "TMPDIR" });
        named.map_or_else(std::env::temp_dir, PathBuf::from)
    });
    Options {
        colors: settings.colors.clone(),
        cursor: settings.cursor,
        cursor_blinks: settings.cursor_blinks,
        scrollback_lines: settings.scrollback_lines,
        scrollback_bytes: settings.scrollback_bytes,
        image_bytes: settings.image_bytes.into(),
        option_as_alt: settings.option_as_alt,
        terminfo: shell::TERM.to_owned(),
        image_folder: folder,
        ..Options::default()
    }
}

impl Render for TerminalPane {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let is_selected =
            self.is_in_copy_mode() || self.terminal.with(|terminal| terminal.selection().is_some());
        let terminal = div()
            .size_full()
            .key_context("Terminal")
            .track_focus(&self.focus)
            .when(is_selected, |it| {
                it.on_action(cx.listener(|pane, _: &edit::Copy, window, cx| pane.copy(window, cx)))
            })
            .on_action(cx.listener(|pane, _: &edit::Paste, window, cx| pane.paste(window, cx)))
            .on_action(cx.listener(|pane, _: &edit::SelectAll, _, cx| pane.select_all(cx)))
            .on_key_down(cx.listener(Self::key_down))
            .on_key_up(cx.listener(Self::key_up))
            .on_modifiers_changed(cx.listener(Self::modifiers_changed))
            .on_drop(cx.listener(|pane, paths: &ExternalPaths, window, cx| {
                pane.drop_files(paths.paths(), window, cx);
            }))
            .child(TerminalElement { pane: cx.entity(), focus: self.focus.clone() });
        // Beside it and not in it: what is typed there is not the program's.
        div()
            .relative()
            .size_full()
            .on_action(cx.listener(|pane, _: &edit::Find, window, cx| pane.find(window, cx)))
            .child(terminal)
            .children(self.strip(cx))
            .children(self.copy_mode_line(window))
            .children(self.find_bar(cx))
    }
}

/// What was typed last, by the person or from inside the app.
struct Last {
    /// It was typed at the shell's prompt, which shows it.
    at_a_prompt: bool,
    /// How much was printed until then.
    printed: u64,
    ends: bool,
    /// Something was seen to stand at the prompt since.
    stood: Cell<bool>,
}

/// Whether nothing stands in the line after it: Return, Ctrl-C and Ctrl-D, as bytes or as
/// a console's record.
fn ends_a_line(typed: &[u8]) -> bool {
    let record = typed.strip_prefix(b"\x1b[").and_then(|it| it.strip_suffix(b"_"));
    match record {
        Some(record) => record
            .split(|it| *it == b';')
            .nth(2)
            .is_some_and(|char| matches!(char, b"3" | b"4" | b"10" | b"13")),
        None => matches!(typed.last(), Some(3 | 4 | b'\n' | b'\r')),
    }
}

fn button(button: gpui::MouseButton) -> Option<MouseButton> {
    Some(match button {
        gpui::MouseButton::Left => MouseButton::Left,
        gpui::MouseButton::Right => MouseButton::Right,
        gpui::MouseButton::Middle => MouseButton::Middle,
        gpui::MouseButton::Navigate(gpui::NavigationDirection::Back) => MouseButton::Back,
        gpui::MouseButton::Navigate(gpui::NavigationDirection::Forward) => MouseButton::Forward,
    })
}

/// Whether a link's address is one to hand to the system.
fn opens(uri: &str) -> bool {
    let scheme = uri.split_once(':').map(|(scheme, _)| scheme.to_ascii_lowercase());
    matches!(scheme.as_deref(), Some("http" | "https" | "mailto"))
        && !uri.chars().any(|char| char.is_control() || char.is_whitespace())
}

fn cursor_style(shape: PointerShape) -> CursorStyle {
    match shape {
        PointerShape::Text | PointerShape::Cell => CursorStyle::IBeam,
        PointerShape::VerticalText => CursorStyle::IBeamCursorForVerticalLayout,
        PointerShape::Pointer => CursorStyle::PointingHand,
        PointerShape::Crosshair => CursorStyle::Crosshair,
        PointerShape::Grab => CursorStyle::OpenHand,
        PointerShape::Grabbing | PointerShape::Move | PointerShape::AllScroll => {
            CursorStyle::ClosedHand
        }
        PointerShape::NotAllowed | PointerShape::NoDrop => CursorStyle::OperationNotAllowed,
        PointerShape::ContextMenu => CursorStyle::ContextualMenu,
        PointerShape::Copy => CursorStyle::DragCopy,
        PointerShape::Alias => CursorStyle::DragLink,
        PointerShape::ColResize => CursorStyle::ResizeColumn,
        PointerShape::RowResize => CursorStyle::ResizeRow,
        PointerShape::EResize | PointerShape::WResize | PointerShape::EwResize => {
            CursorStyle::ResizeLeftRight
        }
        PointerShape::NResize | PointerShape::SResize | PointerShape::NsResize => {
            CursorStyle::ResizeUpDown
        }
        PointerShape::NwResize | PointerShape::SeResize | PointerShape::NwseResize => {
            CursorStyle::ResizeUpLeftDownRight
        }
        PointerShape::NeResize | PointerShape::SwResize | PointerShape::NeswResize => {
            CursorStyle::ResizeUpRightDownLeft
        }
        _ => CursorStyle::Arrow,
    }
}

#[cfg(test)]
mod tests;
