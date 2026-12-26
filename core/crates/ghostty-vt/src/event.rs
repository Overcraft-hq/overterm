//! What a program said beyond the text on the screen, and the callbacks that
//! hear it. The library calls them in the middle of parsing, so they only take
//! notes: the caller reads those after the bytes are in.

use crate::frame::Renderer;
use crate::keys::{self, Key};
use crate::marks::{Mark, Marks};
use crate::pointer::PointerShape;
use crate::raw::{bytes, guard, read};
use crate::{Rgb, Size};
use ghostty_vt_sys as sys;
use std::collections::VecDeque;
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

/// What came out of the bytes fed in.
#[derive(Debug, Default)]
pub struct Output {
    /// To write to the pty, in order, before anything typed later.
    pub replies: Vec<u8>,
    pub events: Vec<Event>,
}

/// Something a program or its shell told the terminal. All text in it is the
/// program's: untrusted, and shown outside the pane only as such.
#[derive(Debug, PartialEq)]
#[non_exhaustive]
pub enum Event {
    /// OSC 0 and 2; empty when it was cleared.
    Title(String),
    /// OSC 7, and OSC 9;9 and 1337 that say the same.
    Directory(Directory),
    /// Once for a run of them.
    Bell,
    /// OSC 9 and 777.
    Notification { title: String, body: String },
    /// OSC 9;4.
    Progress(Progress),
    /// OSC 7501: what a long-running program is doing.
    Status(Status),
    /// OSC 133, from the shell's integration.
    Command(CommandMark),
    /// OSC 52: a program asks to put text on a clipboard. Nothing is done
    /// unless the caller does it. Empty text asks to clear it.
    ClipboardWrite { clipboard: Clipboard, text: String },
    /// OSC 52 with `?`: a program asks what is on a clipboard. It hears
    /// nothing until [`answer_clipboard`](crate::Terminal::answer_clipboard).
    ClipboardRead { clipboard: Clipboard },
    /// OSC 22.
    Pointer(PointerShape),
    /// The modes the pane acts by, whenever one of them changed.
    Modes(Modes),
    /// `CSI 8 t`: a program asks for a size in cells; 0 keeps the present one.
    ResizeRequest { cols: u16, rows: u16 },
    /// A full reset: what is known of the program is gone, its title and
    /// folder with it.
    Reset,
}

/// A folder as a shell reported it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Directory {
    /// The machine it is on, if it was said: over ssh, not this one.
    pub host: Option<String>,
    pub path: PathBuf,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    None,
    /// Percent.
    At(u8),
    /// Failed, at a percentage if one was given.
    Failed(Option<u8>),
    Unknown,
    Paused(Option<u8>),
}

/// One program status report. A report replaces the whole record of its `id`;
/// `Clear` removes the record and those beneath it (`a` and `a/b`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Status {
    pub state: StatusState,
    pub progress: Option<u8>,
    pub id: String,
    pub app: String,
    pub title: String,
    pub message: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StatusState {
    Idle,
    Working,
    Done,
    /// Waits for the person.
    Blocked(Need),
    Failed,
    Clear,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Need {
    Unsaid,
    Permission,
    Question,
    Credential,
}

/// A step of a command, and where on the screen it happened.
#[derive(Debug, PartialEq)]
pub struct CommandMark {
    pub step: CommandStep,
    /// None on the alternate screen, or while too many marks are kept.
    pub at: Option<Mark>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CommandStep {
    Prompt(PromptKind),
    /// The prompt is drawn; what follows is typed.
    Input,
    /// The command started. Its line, from the shells that send it.
    Output {
        command: Option<String>,
    },
    /// The command ended.
    End {
        exit_code: Option<i32>,
        /// How long it ran, by when both words of it were read; None when it
        /// wasn't said to start: Return on an empty line, or Control-C.
        ran: Option<Duration>,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PromptKind {
    Primary,
    Right,
    /// A further line of the same command.
    Continuation,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Clipboard {
    Standard,
    Selection,
    Primary,
}

/// The modes a pane behaves by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct Modes {
    pub alternate_screen: bool,
    pub bracketed_paste: bool,
    pub mouse: MouseTracking,
    /// The wheel is arrow keys on the alternate screen (1007).
    pub alternate_scroll: bool,
    pub focus_reports: bool,
    pub application_cursor: bool,
    /// The program holds the screen while it draws (2026); [`Frame`]s already
    /// respect it.
    ///
    /// [`Frame`]: crate::Frame
    pub synchronized_output: bool,
    /// Wants to hear of light and dark (2031); [`set_colors`] tells it.
    ///
    /// [`set_colors`]: crate::Terminal::set_colors
    pub color_scheme_reports: bool,
    /// The Kitty keyboard protocol's flags in force; 0 is off.
    pub kitty_keyboard: u8,
}

/// Which mouse events the program asked for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum MouseTracking {
    #[default]
    Off,
    /// Presses alone (X10).
    Presses,
    /// Presses and releases.
    Clicks,
    /// Motion too, with a button held.
    Drags,
    /// All motion.
    Motion,
}

/// What the callbacks write to. The library holds its address, so it is only
/// ever reached through a raw pointer, and no reference to it lives across a
/// call that can call back.
pub(crate) struct State {
    replies: Vec<u8>,
    events: VecDeque<Event>,
    /// Bytes of text in `events`.
    held: usize,
    /// Set while a clipboard request is refused, or a paste encoded: what the
    /// library writes goes here, not to `replies`.
    pub aside: Option<Vec<u8>>,
    /// What the person last pasted, for the read a paste event leads to.
    pub pasted: Vec<u8>,
    /// When the command that runs now started.
    started: Option<Instant>,
    /// Whether what comes now is typed at a prompt.
    pub typing: bool,
    /// Whether a prompt began in the output being parsed.
    pub prompted: bool,
    pub size: Size,
    pub background: Rgb,
    pub version: Vec<u8>,
    pub marks: Marks,
    pub renderer: Arc<Mutex<Renderer>>,
}

/// Replies nobody took: a program asking for more is asking for nothing good.
const MOST_REPLIES: usize = 4 << 20;
/// Events nobody took; the oldest go first.
const MOST_EVENTS: usize = 10_000;
const MOST_TEXT: usize = 32 << 20;
/// The longest title, notification, folder or status kept.
const LONGEST: usize = 16 << 10;

impl State {
    pub fn new(size: Size, version: Vec<u8>, renderer: Arc<Mutex<Renderer>>) -> Self {
        Self {
            replies: Vec::new(),
            events: VecDeque::new(),
            held: 0,
            aside: None,
            pasted: Vec::new(),
            started: None,
            typing: false,
            prompted: false,
            size,
            background: Rgb::default(),
            version,
            marks: Marks::default(),
            renderer,
        }
    }

    pub fn push(&mut self, event: Event) {
        if event == Event::Bell && self.events.back() == Some(&Event::Bell) {
            return;
        }
        self.held += event.text();
        self.events.push_back(event);
        while self.events.len() > MOST_EVENTS || (self.held > MOST_TEXT && self.events.len() > 1) {
            let Some(oldest) = self.events.pop_front() else { break };
            self.held -= oldest.text();
        }
    }

    pub fn reply(&mut self, bytes: &[u8]) {
        if bytes.starts_with(b"\x1b]5522;type=write")
            && matches!(self.events.back(), Some(Event::ClipboardWrite { .. }))
            && let Some(refused) = self.events.pop_back()
        {
            self.held -= refused.text();
        }
        if let Some(aside) = &mut self.aside {
            aside.extend_from_slice(bytes);
        } else if self.replies.len() + bytes.len() <= MOST_REPLIES {
            self.replies.extend_from_slice(bytes);
        }
    }

    pub fn take(&mut self) -> Output {
        self.held = 0;
        Output {
            replies: std::mem::take(&mut self.replies),
            events: std::mem::take(&mut self.events).into(),
        }
    }
}

impl Event {
    fn text(&self) -> usize {
        match self {
            Self::Title(text) | Self::ClipboardWrite { text, .. } => text.len(),
            Self::Notification { title, body } => title.len() + body.len(),
            Self::Directory(directory) => directory.path.as_os_str().len(),
            Self::Status(status) => {
                status.id.len() + status.app.len() + status.title.len() + status.message.len()
            }
            Self::Command(CommandMark {
                step: CommandStep::Output { command: Some(command) },
                ..
            }) => command.len(),
            _ => 0,
        }
    }
}

/// Text of a program's, whatever its bytes, no longer than [`LONGEST`].
fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(&bytes[..bytes.len().min(LONGEST)]).into_owned()
}

/// Runs `body` on the state a callback was given.
///
/// # Safety
/// `userdata` is the live terminal's `State`, and no reference to it is held
/// up the stack: `Terminal` makes none across a call into the library.
unsafe fn with<R>(userdata: *mut c_void, otherwise: R, body: impl FnOnce(&mut State) -> R) -> R {
    // SAFETY: the caller's word.
    let state = unsafe { &mut *userdata.cast::<State>() };
    guard(otherwise, || body(state))
}

/// Installs every callback on a new terminal.
///
/// # Safety
/// `terminal` is alive, and `state` stays where it is until it is freed.
pub(crate) unsafe fn listen(terminal: sys::GhosttyTerminal, state: *mut State) {
    let set = |option, value: *const c_void| {
        // SAFETY: each option below takes the pointer it is given as it is,
        // and each function has the type the headers name for it.
        unsafe { sys::ghostty_terminal_set(terminal, option, value) };
    };
    set(sys::GHOSTTY_TERMINAL_OPT_USERDATA, state.cast_const().cast());
    // Function pointers of the headers' types, checked by each binding.
    macro_rules! callback {
        ($option:ident, $kind:ident, $function:ident) => {
            let key: Key<sys::$kind> = keys::$option;
            let function: sys::$kind = Some($function);
            set(key.id, function.map_or(std::ptr::null(), |function| function as *const _));
        };
    }
    callback!(GHOSTTY_TERMINAL_OPT_WRITE_PTY, GhosttyTerminalWritePtyFn, on_reply);
    callback!(GHOSTTY_TERMINAL_OPT_BELL, GhosttyTerminalBellFn, on_bell);
    callback!(GHOSTTY_TERMINAL_OPT_XTVERSION, GhosttyTerminalXtversionFn, on_version);
    callback!(GHOSTTY_TERMINAL_OPT_TITLE_CHANGED, GhosttyTerminalTitleChangedFn, on_title);
    callback!(GHOSTTY_TERMINAL_OPT_PWD_CHANGED, GhosttyTerminalPwdChangedFn, on_directory);
    callback!(GHOSTTY_TERMINAL_OPT_SIZE, GhosttyTerminalSizeFn, on_size);
    callback!(GHOSTTY_TERMINAL_OPT_COLOR_SCHEME, GhosttyTerminalColorSchemeFn, on_scheme);
    callback!(
        GHOSTTY_TERMINAL_OPT_DEVICE_ATTRIBUTES,
        GhosttyTerminalDeviceAttributesFn,
        on_attributes
    );
    callback!(
        GHOSTTY_TERMINAL_OPT_DESKTOP_NOTIFICATION,
        GhosttyTerminalDesktopNotificationFn,
        on_notification
    );
    callback!(GHOSTTY_TERMINAL_OPT_PROGRESS_REPORT, GhosttyTerminalProgressReportFn, on_progress);
    callback!(GHOSTTY_TERMINAL_OPT_PROGRAM_STATUS, GhosttyTerminalProgramStatusFn, on_status);
    callback!(GHOSTTY_TERMINAL_OPT_SEMANTIC_PROMPT, GhosttyTerminalSemanticPromptFn, on_command);
    callback!(GHOSTTY_TERMINAL_OPT_CLIPBOARD_WRITE, GhosttyTerminalClipboardWriteFn, on_copy);
    callback!(GHOSTTY_TERMINAL_OPT_CLIPBOARD_READ, GhosttyTerminalClipboardReadFn, on_read);
    callback!(GHOSTTY_TERMINAL_OPT_RESIZE_WINDOW, GhosttyTerminalResizeWindowFn, on_resize_request);
    callback!(GHOSTTY_TERMINAL_OPT_RESET, GhosttyTerminalResetFn, on_reset);
    callback!(GHOSTTY_TERMINAL_OPT_RENDER_HOLD, GhosttyTerminalRenderHoldFn, on_hold);
}

unsafe extern "C" fn on_reply(
    _: sys::GhosttyTerminal,
    userdata: *mut c_void,
    data: *const u8,
    length: usize,
) {
    // SAFETY: the library's userdata and the bytes it lends.
    unsafe {
        let data = bytes(sys::GhosttyString { ptr: data, len: length });
        with(userdata, (), |state| state.reply(data));
    }
}

unsafe extern "C" fn on_bell(_: sys::GhosttyTerminal, userdata: *mut c_void) {
    // SAFETY: the library's userdata.
    unsafe { with(userdata, (), |state| state.push(Event::Bell)) }
}

unsafe extern "C" fn on_version(
    _: sys::GhosttyTerminal,
    userdata: *mut c_void,
) -> sys::GhosttyString {
    // SAFETY: the library's userdata; the version outlives the callback.
    unsafe { with(userdata, crate::raw::lend(&[]), |state| crate::raw::lend(&state.version)) }
}

/// A string field of the terminal's, copied.
///
/// # Safety
/// `terminal` is the one that is calling back.
unsafe fn field(terminal: sys::GhosttyTerminal, key: Key<sys::GhosttyString>) -> Vec<u8> {
    let mut text = sys::GhosttyString::default();
    // SAFETY: the string is alive until the next write.
    unsafe { if read(terminal, key, &mut text) { bytes(text).to_vec() } else { Vec::new() } }
}

unsafe extern "C" fn on_title(terminal: sys::GhosttyTerminal, userdata: *mut c_void) {
    // SAFETY: the calling terminal and its userdata.
    unsafe {
        let title = field(terminal, keys::GHOSTTY_TERMINAL_DATA_TITLE);
        with(userdata, (), |state| state.push(Event::Title(text(&title))));
    }
}

unsafe extern "C" fn on_directory(terminal: sys::GhosttyTerminal, userdata: *mut c_void) {
    // SAFETY: the calling terminal and its userdata.
    unsafe {
        let uri = field(terminal, keys::GHOSTTY_TERMINAL_DATA_PWD);
        with(userdata, (), |state| {
            if let Some(directory) = directory(&uri) {
                state.push(Event::Directory(directory));
            }
        });
    }
}

/// What OSC 7 says: a `file:` URI with its path percent-encoded, a
/// `kitty-shell-cwd:` one with it as it is, or a bare path.
fn directory(uri: &[u8]) -> Option<Directory> {
    let uri = &uri[..uri.len().min(LONGEST)];
    let after = |scheme: &[u8]| uri.strip_prefix(scheme);
    let (rest, encoded) = match (after(b"file://"), after(b"kitty-shell-cwd://")) {
        (Some(rest), _) => (rest, true),
        (_, Some(rest)) => (rest, false),
        _ => {
            let absolute = uri.first() == Some(&b'/') || uri.get(1) == Some(&b':');
            return absolute.then(|| Directory { host: None, path: path(uri) });
        }
    };
    let slash = rest.iter().position(|byte| *byte == b'/')?;
    let (host, rest) = rest.split_at(slash);
    let mut decoded = Vec::with_capacity(rest.len());
    let mut at = 0;
    while at < rest.len() {
        let hex = rest.get(at + 1..at + 3).and_then(|two| std::str::from_utf8(two).ok());
        let byte = hex.filter(|_| encoded && rest[at] == b'%');
        // from_str_radix takes a sign.
        let byte = byte.filter(|two| two.bytes().all(|byte| byte.is_ascii_hexdigit()));
        match byte.and_then(|two| u8::from_str_radix(two, 16).ok()) {
            Some(byte) => {
                decoded.push(byte);
                at += 3;
            }
            None => {
                decoded.push(rest[at]);
                at += 1;
            }
        }
    }
    if decoded.contains(&0) {
        return None;
    }
    // file:///C:/Users
    let drive =
        decoded.get(1).is_some_and(u8::is_ascii_alphabetic) && decoded.get(2) == Some(&b':');
    let host = (!host.is_empty()).then(|| text(host));
    Some(Directory { host, path: path(if drive { &decoded[1..] } else { &decoded }) })
}

#[cfg(unix)]
fn path(bytes: &[u8]) -> PathBuf {
    use std::os::unix::ffi::OsStrExt;
    PathBuf::from(std::ffi::OsStr::from_bytes(bytes))
}

#[cfg(not(unix))]
fn path(bytes: &[u8]) -> PathBuf {
    PathBuf::from(String::from_utf8_lossy(bytes).into_owned())
}

unsafe extern "C" fn on_size(
    _: sys::GhosttyTerminal,
    userdata: *mut c_void,
    out: *mut sys::GhosttySizeReportSize,
) -> bool {
    // SAFETY: the library's userdata, and a size of its own to fill in.
    unsafe {
        with(userdata, false, |state| {
            *out = sys::GhosttySizeReportSize {
                rows: state.size.rows,
                columns: state.size.cols,
                cell_width: state.size.cell_width,
                cell_height: state.size.cell_height,
            };
            true
        })
    }
}

unsafe extern "C" fn on_scheme(
    _: sys::GhosttyTerminal,
    userdata: *mut c_void,
    out: *mut sys::GhosttyColorScheme,
) -> bool {
    // SAFETY: the library's userdata, and a scheme of its own to fill in.
    unsafe {
        with(userdata, false, |state| {
            *out = scheme(state.background);
            true
        })
    }
}

/// Light or dark, by the background.
pub(crate) fn scheme(background: Rgb) -> sys::GhosttyColorScheme {
    let color = background.raw();
    // SAFETY: reads one colour.
    let luminance = unsafe { sys::ghostty_color_perceived_luminance(&raw const color) };
    if luminance > 0.5 { sys::GHOSTTY_COLOR_SCHEME_LIGHT } else { sys::GHOSTTY_COLOR_SCHEME_DARK }
}

unsafe extern "C" fn on_attributes(
    _: sys::GhosttyTerminal,
    _: *mut c_void,
    out: *mut sys::GhosttyDeviceAttributes,
) -> bool {
    guard(false, || {
        let mut attributes = sys::GhosttyDeviceAttributes::default();
        // As Ghostty itself answers: a VT220 with colours (22) that takes
        // writes to the clipboard (52).
        attributes.primary.conformance_level = 62;
        attributes.primary.features[..2].copy_from_slice(&[22, 52]);
        attributes.primary.num_features = 2;
        attributes.secondary.device_type = 1;
        attributes.secondary.firmware_version = 10;
        // SAFETY: the library's own struct to fill in.
        unsafe { *out = attributes };
        true
    })
}

unsafe extern "C" fn on_notification(
    _: sys::GhosttyTerminal,
    userdata: *mut c_void,
    notification: *const sys::GhosttyTerminalDesktopNotification,
) {
    // SAFETY: the library's userdata and the notification it lends.
    unsafe {
        let (title, body) = (bytes((*notification).title), bytes((*notification).body));
        with(userdata, (), |state| {
            state.push(Event::Notification { title: text(title), body: text(body) });
        });
    }
}

fn percent(progress: i8) -> Option<u8> {
    u8::try_from(progress).ok().filter(|percent| *percent <= 100)
}

unsafe extern "C" fn on_progress(
    _: sys::GhosttyTerminal,
    userdata: *mut c_void,
    report: *const sys::GhosttyTerminalProgressReport,
) {
    // SAFETY: the library's userdata and the report it lends.
    unsafe {
        let (state, progress) = ((*report).state, percent((*report).progress));
        let progress = match state {
            sys::GHOSTTY_TERMINAL_PROGRESS_STATE_SET => Progress::At(progress.unwrap_or(0)),
            sys::GHOSTTY_TERMINAL_PROGRESS_STATE_ERROR => Progress::Failed(progress),
            sys::GHOSTTY_TERMINAL_PROGRESS_STATE_INDETERMINATE => Progress::Unknown,
            sys::GHOSTTY_TERMINAL_PROGRESS_STATE_PAUSE => Progress::Paused(progress),
            _ => Progress::None,
        };
        with(userdata, (), |state| state.push(Event::Progress(progress)));
    }
}

unsafe extern "C" fn on_status(
    _: sys::GhosttyTerminal,
    userdata: *mut c_void,
    report: *const sys::GhosttyTerminalProgramStatus,
) {
    // SAFETY: the library's userdata and the report it lends.
    unsafe {
        let report = *report;
        let state = match report.state {
            sys::GHOSTTY_PROGRAM_STATUS_STATE_IDLE => StatusState::Idle,
            sys::GHOSTTY_PROGRAM_STATUS_STATE_WORKING => StatusState::Working,
            sys::GHOSTTY_PROGRAM_STATUS_STATE_DONE => StatusState::Done,
            sys::GHOSTTY_PROGRAM_STATUS_STATE_BLOCKED => StatusState::Blocked(match report.kind {
                sys::GHOSTTY_PROGRAM_STATUS_KIND_PERMISSION => Need::Permission,
                sys::GHOSTTY_PROGRAM_STATUS_KIND_QUESTION => Need::Question,
                sys::GHOSTTY_PROGRAM_STATUS_KIND_AUTH => Need::Credential,
                _ => Need::Unsaid,
            }),
            sys::GHOSTTY_PROGRAM_STATUS_STATE_ERROR => StatusState::Failed,
            sys::GHOSTTY_PROGRAM_STATUS_STATE_CLEAR => StatusState::Clear,
            _ => return,
        };
        let status = Status {
            state,
            progress: percent(report.progress),
            id: text(bytes(report.id)),
            app: text(bytes(report.app)),
            title: text(bytes(report.title)),
            message: text(bytes(report.message)),
        };
        with(userdata, (), |state| state.push(Event::Status(status)));
    }
}

unsafe extern "C" fn on_command(
    terminal: sys::GhosttyTerminal,
    userdata: *mut c_void,
    event: *const sys::GhosttyTerminalSemanticPrompt,
) {
    // SAFETY: the calling terminal, its userdata and the event it lends.
    unsafe {
        let event = *event;
        let step = match event.kind {
            sys::GHOSTTY_SEMANTIC_PROMPT_PROMPT_START => {
                CommandStep::Prompt(match event.prompt_kind {
                    sys::GHOSTTY_SEMANTIC_PROMPT_PROMPT_PRIMARY => PromptKind::Primary,
                    sys::GHOSTTY_SEMANTIC_PROMPT_PROMPT_RIGHT => PromptKind::Right,
                    _ => PromptKind::Continuation,
                })
            }
            sys::GHOSTTY_SEMANTIC_PROMPT_INPUT_START => CommandStep::Input,
            sys::GHOSTTY_SEMANTIC_PROMPT_OUTPUT_START => {
                let command = bytes(event.command);
                CommandStep::Output { command: (!command.is_empty()).then(|| text(command)) }
            }
            sys::GHOSTTY_SEMANTIC_PROMPT_COMMAND_END => {
                let exit_code = event.has_exit_code.then_some(event.exit_code);
                CommandStep::End { exit_code, ran: None }
            }
            _ => return,
        };
        with(userdata, (), |state| {
            let mut step = step;
            state.typing = step == CommandStep::Input;
            state.prompted |= step == CommandStep::Prompt(PromptKind::Primary);
            match &mut step {
                CommandStep::Output { .. } => state.started = Some(Instant::now()),
                CommandStep::End { ran, .. } => {
                    *ran = state.started.take().map(|started| started.elapsed());
                }
                // Its end went unsaid.
                CommandStep::Prompt(PromptKind::Primary) => state.started = None,
                CommandStep::Prompt(_) | CommandStep::Input => {}
            }
            let at = state.marks.at_cursor(terminal);
            state.push(Event::Command(CommandMark { step, at }));
        });
    }
}

fn clipboard(location: sys::GhosttyClipboardLocation) -> Clipboard {
    match location {
        sys::GHOSTTY_CLIPBOARD_LOCATION_SELECTION => Clipboard::Selection,
        sys::GHOSTTY_CLIPBOARD_LOCATION_PRIMARY => Clipboard::Primary,
        _ => Clipboard::Standard,
    }
}

/// Refuses to read a clipboard at once, and says whether it came by the Kitty
/// protocol (OSC 5522). There the refusal is an answer the program was sent.
/// An OSC 52 read has an empty one, taken back here so the person can be asked
/// first.
///
/// # Safety
/// `userdata` is the live terminal's, and no reference to its state is held.
unsafe fn refused(userdata: *mut c_void, reply: impl FnOnce()) -> bool {
    // SAFETY: the caller's word. `reply` calls back into `on_reply`, so the
    // state is let go before it and taken again after.
    unsafe {
        with(userdata, (), |state| state.aside = Some(Vec::new()));
        reply();
        with(userdata, true, |state| {
            let answer = state.aside.take().unwrap_or_default();
            let kitty = answer.starts_with(b"\x1b]5522");
            if kitty {
                state.reply(&answer);
            }
            kitty
        })
    }
}

unsafe extern "C" fn on_copy(
    _: sys::GhosttyTerminal,
    userdata: *mut c_void,
    write: *const sys::GhosttyClipboardWrite,
) {
    // SAFETY: the library's userdata and the request it lends.
    unsafe {
        // Not answered, which refuses it: OSC 52 has no answer, and the Kitty
        // protocol's must come now, before a person could give one. Its
        // refusal is sent after this, and takes the event back (`reply`).
        let request = *write;
        let content = if request.contents_len == 0 || request.contents.is_null() {
            &[]
        } else {
            std::slice::from_raw_parts(request.contents, request.contents_len)
        };
        let data = content.first().map_or(&[][..], |content| bytes(content.data));
        with(userdata, (), |state| {
            state.push(Event::ClipboardWrite {
                clipboard: clipboard(request.location),
                text: String::from_utf8_lossy(data).into_owned(),
            });
        });
    }
}

unsafe extern "C" fn on_read(
    _: sys::GhosttyTerminal,
    userdata: *mut c_void,
    read: *const sys::GhosttyClipboardRead,
) {
    // SAFETY: the library's userdata and the request it lends; the reply is
    // its own function, called while the request is alive.
    unsafe {
        let request = *read;
        let Some(answer) = request.reply else { return };
        let size = size_of::<sys::GhosttyClipboardReadReply>();
        if request.granted || request.mimes_len == 0 {
            // The read that follows a paste event: the person pasted this
            // text, so the program has it. Taken out first, since the answer
            // calls back.
            let pasted = with(userdata, Vec::new(), |state| state.pasted.clone());
            let kind = crate::raw::lend(b"text/plain");
            let content =
                sys::GhosttyClipboardContent { mime: kind, data: crate::raw::lend(&pasted) };
            let given = request.granted && request.mimes_len > 0;
            let reply = sys::GhosttyClipboardReadReply {
                size,
                result: sys::GHOSTTY_CLIPBOARD_READ_RESULT_SUCCESS,
                contents: &raw const content,
                contents_len: usize::from(given),
                available: &raw const kind,
                available_len: usize::from(request.list),
                remember: false,
            };
            answer(read, &raw const reply);
            return;
        }
        let kitty = refused(userdata, || {
            let reply = sys::GhosttyClipboardReadReply {
                size,
                result: sys::GHOSTTY_CLIPBOARD_READ_RESULT_DENIED,
                ..Default::default()
            };
            answer(read, &raw const reply);
        });
        if !kitty {
            let clipboard = clipboard(request.location);
            with(userdata, (), |state| state.push(Event::ClipboardRead { clipboard }));
        }
    }
}

unsafe extern "C" fn on_resize_request(
    _: sys::GhosttyTerminal,
    userdata: *mut c_void,
    request: *const sys::GhosttyTerminalResizeWindow,
) {
    // SAFETY: the library's userdata and the request it lends; the tag says
    // which arm of the union holds.
    unsafe {
        if (*request).tag != sys::GHOSTTY_TERMINAL_RESIZE_WINDOW_GRID {
            return;
        }
        let grid = (*request).value.grid;
        with(userdata, (), |state| {
            state.push(Event::ResizeRequest { cols: grid.columns, rows: grid.rows });
        });
    }
}

unsafe extern "C" fn on_reset(_: sys::GhosttyTerminal, userdata: *mut c_void) {
    // SAFETY: the library's userdata.
    unsafe { with(userdata, (), |state| state.push(Event::Reset)) }
}

unsafe extern "C" fn on_hold(terminal: sys::GhosttyTerminal, userdata: *mut c_void, held: bool) {
    // SAFETY: the calling terminal and its userdata. Whoever feeds a terminal
    // has it to themselves, so the renderer may read it here.
    unsafe {
        with(userdata, (), |state| {
            let mut renderer = state.renderer.lock().unwrap_or_else(PoisonError::into_inner);
            renderer.hold(terminal, held);
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn directory_of(uri: &str) -> Option<(Option<String>, String)> {
        let found = directory(uri.as_bytes())?;
        Some((found.host, found.path.to_string_lossy().into_owned()))
    }

    #[test]
    fn folders_are_read_from_their_uris() {
        let on = |host: &str, path: &str| {
            Some(((!host.is_empty()).then(|| host.to_owned()), path.to_owned()))
        };
        assert_eq!(directory_of("file://box/Users/a%20b/%C5%9F"), on("box", "/Users/a b/\u{15f}"));
        assert_eq!(directory_of("file:///tmp"), on("", "/tmp"));
        assert_eq!(directory_of("file:///C:/Users"), on("", "C:/Users"));
        assert_eq!(directory_of("kitty-shell-cwd://box/a%20b"), on("box", "/a%20b"));
        assert_eq!(directory_of("/plain/path"), on("", "/plain/path"));
        assert_eq!(directory_of("file:///100%/%+1/%4"), on("", "/100%/%+1/%4"));
        assert_eq!(directory_of("file:///a%00b"), None);
        assert_eq!(directory_of("relative"), None);
        assert_eq!(directory_of("file://box"), None);
        assert_eq!(directory_of(""), None);
    }

    #[test]
    fn events_nobody_takes_are_bounded() {
        let renderer = Arc::new(Mutex::new(Renderer::new().expect("made")));
        let mut state = State::new(Size::default(), Vec::new(), renderer);
        for number in 0..MOST_EVENTS + 5 {
            state.push(Event::Title(number.to_string()));
        }
        state.reply(&vec![0; MOST_REPLIES]);
        state.reply(b"more");
        let output = state.take();
        assert_eq!(output.events.len(), MOST_EVENTS);
        assert_eq!(output.events[0], Event::Title("5".into()));
        assert_eq!(output.replies.len(), MOST_REPLIES);
        for _ in 0..40 {
            let text = "x".repeat(1 << 20);
            state.push(Event::ClipboardWrite { clipboard: Clipboard::Standard, text });
        }
        assert_eq!(state.take().events.len(), 32);
    }
}
