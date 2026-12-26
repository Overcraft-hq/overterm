use crate::click::Clicks;
use crate::event::{Modes, State, listen, scheme};
use crate::frame::{Frame, Renderer, ScrollPosition};
use crate::input::{Encoders, OptionAsAlt};
use crate::keys;
use crate::pointer::PointerShape;
use crate::raw::{Error, check, encoded, lend, read, set};
use crate::search::Search;
use crate::{Clipboard, Colors, CursorShape, Event, Mark, Output, Point, Size};
use ghostty_vt_sys as sys;
use std::path::{Path, PathBuf};
use std::ptr::{NonNull, null};
use std::sync::{Arc, Mutex, PoisonError};

/// What a terminal is made with. The limits are what a program can make it
/// hold, whatever it prints.
#[derive(Clone, Debug)]
pub struct Options {
    pub size: Size,
    pub colors: Colors,
    pub cursor: CursorShape,
    pub cursor_blinks: bool,
    /// Lines kept above the screen, rows as they are wrapped. Some hundreds
    /// more may be, since the library lets go of them by the page.
    pub scrollback_lines: usize,
    /// And the memory they may take, whichever comes first. A plain line of
    /// 200 columns is some 1.6 KB.
    pub scrollback_bytes: usize,
    /// Memory for images, for each of the two screens; 0 turns them off.
    pub image_bytes: u64,
    /// Where a program may leave an image for the terminal to take (Kitty's
    /// temporary files): the folder for such things in its environment. With
    /// it the system's own are allowed too (`/tmp`, `/dev/shm`). None: images
    /// come only in what the program writes.
    pub image_folder: Option<PathBuf>,
    /// Whether a taller screen takes lines back from the scrollback. Not on
    /// Windows: ConPTY keeps no scrollback and would disagree.
    pub pull_scrollback: bool,
    /// Which Option keys are Alt, on a Mac.
    pub option_as_alt: OptionAsAlt,
    /// `$TERM`, for a program that asks the terminal instead (XTGETTCAP).
    pub terminfo: String,
}

impl Default for Options {
    fn default() -> Self {
        Self {
            size: Size::default(),
            colors: Colors::default(),
            cursor: CursorShape::default(),
            cursor_blinks: true,
            scrollback_lines: 10_000,
            scrollback_bytes: 50 << 20,
            image_bytes: 320_000_000,
            image_folder: None,
            pull_scrollback: !cfg!(windows),
            option_as_alt: OptionAsAlt::default(),
            terminfo: String::new(),
        }
    }
}

/// How to move the viewport.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scroll {
    Top,
    Bottom,
    /// Down the lines, or up when negative.
    Lines(isize),
    /// This one first.
    To(u64),
    /// To the next prompts, or the ones before when negative.
    Prompts(isize),
}

/// What a terminal holds in memory, in bytes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Memory {
    pub lines: u64,
    pub images: u64,
}

/// A terminal, on whichever one thread has it. See [`SharedTerminal`].
///
/// [`SharedTerminal`]: crate::SharedTerminal
pub struct Terminal {
    raw: sys::GhosttyTerminal,
    /// Boxed and reached only through this pointer: the library has it too.
    state: NonNull<State>,
    renderer: Arc<Mutex<Renderer>>,
    modes: Modes,
    pointer: PointerShape,
    scrollback_lines: usize,
    pub(crate) clicks: Clicks,
    pub(crate) encoders: Encoders,
    pub(crate) search: Option<Search>,
}

// SAFETY: the library ties nothing to a thread: every handle here, and what
// they point to, goes with the terminal, and `&mut self` keeps their use to
// one thread at a time. Not Sync: even reading may write inside the library.
unsafe impl Send for Terminal {}

impl std::fmt::Debug for Terminal {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Terminal").finish_non_exhaustive()
    }
}

impl Drop for Terminal {
    fn drop(&mut self) {
        self.search = None;
        self.state().marks.free_all();
        // SAFETY: made in `new` and freed once, the terminal before the state
        // its callbacks are given.
        unsafe {
            sys::ghostty_terminal_free(self.raw);
            drop(Box::from_raw(self.state.as_ptr()));
        }
    }
}

/// The bytes the library allots lines by, at the most; a cell is 8.
const PAGE: usize = 512 << 10;
const GRAPHEME_CLUSTERS: sys::GhosttyMode = 2027;
/// The longest unfinished sequence `clear` is told of, in bytes.
const UNFINISHED: usize = 4096;

impl Terminal {
    pub fn new(options: &Options) -> Result<Self, Error> {
        crate::image::decode_png();
        let size = options.size.sane();
        let renderer = Arc::new(Mutex::new(Renderer::new()?));
        let encoders = Encoders::new(options.option_as_alt)?;
        let mut raw = std::ptr::null_mut();
        // SAFETY: a null allocator is the library's own; writes one handle.
        check(unsafe { sys::ghostty_terminal_new(null(), &raw mut raw, size.cols, size.rows) })?;
        let state = State::new(size, version(), Arc::clone(&renderer));
        let state = NonNull::from(Box::leak(Box::new(state)));
        let mut terminal = Self {
            raw,
            state,
            renderer,
            modes: Modes::default(),
            pointer: PointerShape::default(),
            scrollback_lines: options.scrollback_lines,
            clicks: Clicks::default(),
            encoders,
            search: None,
        };
        // SAFETY: a new terminal, ours; the state is freed after it. Each
        // option is given the type the headers name for it.
        unsafe {
            listen(raw, state.as_ptr());
            // No lines is said by the bytes.
            let bytes = if options.scrollback_lines == 0 { 0 } else { options.scrollback_bytes };
            set(raw, keys::GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_BYTES, Some(&bytes))?;
            set(
                raw,
                keys::GHOSTTY_TERMINAL_OPT_KITTY_IMAGE_STORAGE_LIMIT,
                Some(&options.image_bytes),
            )?;
            // An image is sent in pieces of 4 KB; this is for one piece.
            set(raw, keys::GHOSTTY_TERMINAL_OPT_APC_MAX_BYTES, Some(&(1_usize << 20)))?;
            // A file a program names, or a piece of memory, is of this machine
            // and read with this person's rights, wherever the program runs:
            // over ssh it would learn what is here, and a piece of memory is
            // removed once read, whoever's it is. The temporary files are
            // those with `tty-graphics-protocol` in their names, which are
            // made to be read and removed.
            set(raw, keys::GHOSTTY_TERMINAL_OPT_KITTY_IMAGE_MEDIUM_FILE, Some(&false))?;
            set(raw, keys::GHOSTTY_TERMINAL_OPT_KITTY_IMAGE_MEDIUM_SHARED_MEM, Some(&false))?;
            let folder = options.image_folder.as_deref().and_then(Path::to_str);
            let folder = folder.map(|folder| lend(folder.as_bytes()));
            set(raw, keys::GHOSTTY_TERMINAL_OPT_KITTY_IMAGE_MEDIUM_TEMP_FILE, folder.as_ref())?;
            // Refused all the same, so it need not be kept first.
            set(raw, keys::GHOSTTY_TERMINAL_OPT_CLIPBOARD_WRITE_MAX_BYTES, Some(&(1_usize << 20)))?;
            set(raw, keys::GHOSTTY_TERMINAL_OPT_GLYPH_PROTOCOL, Some(&false))?;
            set(raw, keys::GHOSTTY_TERMINAL_OPT_TITLE_REPORT, Some(&false))?;
            set(
                raw,
                keys::GHOSTTY_TERMINAL_OPT_RESIZE_PULL_SCROLLBACK,
                Some(&options.pull_scrollback),
            )?;
            let clusters = sys::GhosttyTerminalModeConfig { mode: GRAPHEME_CLUSTERS, value: true };
            set(raw, keys::GHOSTTY_TERMINAL_OPT_MODE_DEFAULT, Some(&clusters))?;
            // For `clear` to know whether output stops in the middle of a sequence.
            set(raw, keys::GHOSTTY_TERMINAL_OPT_CONTINUATION_MAX_BYTES, Some(&UNFINISHED))?;
            if !options.terminfo.is_empty() {
                let name = lend(options.terminfo.as_bytes());
                set(raw, keys::GHOSTTY_TERMINAL_OPT_TERMINFO_NAME, Some(&name))?;
            }
        }
        terminal.set_cursor(options.cursor, options.cursor_blinks)?;
        terminal.set_colors(&options.colors)?;
        terminal.resize(size)?;
        terminal.modes = terminal.read_modes();
        terminal.take_output();
        Ok(terminal)
    }

    pub(crate) fn raw(&self) -> sys::GhosttyTerminal {
        self.raw
    }

    /// The callbacks' state. Let go of it before calling what calls back.
    pub(crate) fn state(&mut self) -> &mut State {
        // SAFETY: alive as long as the terminal; no callback runs, since those
        // run only inside calls that take `self`.
        unsafe { self.state.as_mut() }
    }

    pub(crate) fn renderer(&self) -> Arc<Mutex<Renderer>> {
        Arc::clone(&self.renderer)
    }

    /// Parses a program's output, however it is cut. What comes of it is in
    /// [`take_output`](Self::take_output).
    pub fn feed(&mut self, bytes: &[u8]) {
        self.state().marks.sweep();
        // SAFETY: the terminal is ours, and the bytes are read during the
        // call. Its callbacks take the state for themselves: `state()`'s
        // borrow is over.
        unsafe { sys::ghostty_terminal_vt_write(self.raw, bytes.as_ptr(), bytes.len()) };
        let prompted = std::mem::take(&mut self.state().prompted);
        self.clicks.read(bytes, prompted);
        self.notice();
    }

    /// What was said since the last time.
    pub fn take_output(&mut self) -> Output {
        self.state().take()
    }

    /// Changes the library doesn't tell of are found by looking.
    fn notice(&mut self) {
        let modes = self.read_modes();
        if modes != self.modes {
            if modes.mouse != self.modes.mouse {
                self.encoders.cell = None;
            }
            self.modes = modes;
            self.state().push(Event::Modes(modes));
        }
        let mut shape = 0;
        // SAFETY: our terminal; the shape is a C enum.
        unsafe { read(self.raw, keys::GHOSTTY_TERMINAL_DATA_MOUSE_SHAPE, &mut shape) };
        let pointer = PointerShape::from_raw(shape);
        if pointer != self.pointer {
            self.pointer = pointer;
            self.state().push(Event::Pointer(pointer));
        }
    }

    /// The modes in force now.
    pub fn modes(&self) -> Modes {
        self.modes
    }

    pub(crate) fn mode(&self, mode: sys::GhosttyMode) -> bool {
        let mut config = sys::GhosttyTerminalModeConfig { mode, value: false };
        // SAFETY: our terminal; the mode asked for goes in with the struct.
        unsafe { read(self.raw, keys::GHOSTTY_TERMINAL_DATA_MODE, &mut config) };
        config.value
    }

    fn read_modes(&mut self) -> Modes {
        let mut screen = 0;
        let mut kitty: sys::GhosttyKittyKeyFlags = 0;
        // SAFETY: our terminal; types as the headers give them.
        unsafe {
            read(self.raw, keys::GHOSTTY_TERMINAL_DATA_ACTIVE_SCREEN, &mut screen);
            read(self.raw, keys::GHOSTTY_TERMINAL_DATA_KITTY_KEYBOARD_FLAGS, &mut kitty);
        }
        Modes {
            alternate_screen: screen == sys::GHOSTTY_TERMINAL_SCREEN_ALTERNATE,
            bracketed_paste: self.mode(2004),
            mouse: self.mouse_tracking(),
            alternate_scroll: self.mode(1007),
            focus_reports: self.mode(1004),
            application_cursor: self.mode(1),
            synchronized_output: self.mode(2026),
            color_scheme_reports: self.mode(2031),
            kitty_keyboard: kitty,
        }
    }

    pub fn size(&mut self) -> Size {
        self.state().size
    }

    /// Changes the grid; lines are wrapped again to a new width. The pty is
    /// told by the caller.
    pub fn resize(&mut self, size: Size) -> Result<(), Error> {
        let size = size.sane();
        self.state().size = size;
        self.encoders.cell = None;
        // The library drops a whole page of lines as soon as there is one more
        // than the limit, and so keeps fewer: a page more is asked for.
        let page = PAGE / (8 * usize::from(size.cols));
        let lines = self.scrollback_lines.saturating_add(page);
        // SAFETY: our terminal; a count.
        unsafe { set(self.raw, keys::GHOSTTY_TERMINAL_OPT_SCROLLBACK_MAX_LINES, Some(&lines))? };
        // SAFETY: our terminal; it may call back.
        check(unsafe {
            sys::ghostty_terminal_resize(
                self.raw,
                size.cols,
                size.rows,
                size.cell_width,
                size.cell_height,
            )
        })?;
        self.notice();
        Ok(())
    }

    /// Another limit for images, on both screens. Those over it go, the ones
    /// that are shown last; 0 lets go of all.
    pub fn set_image_bytes(&mut self, bytes: u64) -> Result<(), Error> {
        // SAFETY: our terminal; a count.
        unsafe { set(self.raw, keys::GHOSTTY_TERMINAL_OPT_KITTY_IMAGE_STORAGE_LIMIT, Some(&bytes)) }
    }

    /// Everything as in a new terminal, the lines too.
    pub fn reset(&mut self) {
        // SAFETY: our terminal; it may call back.
        unsafe { sys::ghostty_terminal_reset(self.raw) };
        self.notice();
    }

    /// The cursor where no program asked for another.
    pub fn set_cursor(&mut self, shape: CursorShape, blinks: bool) -> Result<(), Error> {
        let shape = match shape {
            CursorShape::Block => sys::GHOSTTY_TERMINAL_CURSOR_STYLE_BLOCK,
            CursorShape::Bar => sys::GHOSTTY_TERMINAL_CURSOR_STYLE_BAR,
            CursorShape::Underline => sys::GHOSTTY_TERMINAL_CURSOR_STYLE_UNDERLINE,
            CursorShape::Hollow => sys::GHOSTTY_TERMINAL_CURSOR_STYLE_BLOCK_HOLLOW,
        };
        // SAFETY: our terminal; types as the headers give them.
        unsafe {
            set(self.raw, keys::GHOSTTY_TERMINAL_OPT_DEFAULT_CURSOR_STYLE, Some(&shape))?;
            set(self.raw, keys::GHOSTTY_TERMINAL_OPT_DEFAULT_CURSOR_BLINK, Some(&blinks))
        }
    }

    /// Clears the lines above the cursor's and the scrollback, for the person
    /// rather than the program: the bytes to write to it, a form feed for a
    /// shell at its prompt to draw that again. None when it was not done: on
    /// the alternate screen, which is the program's own, and while output has
    /// stopped in the middle of a character or a sequence.
    pub fn clear(&mut self) -> Option<Vec<u8>> {
        if self.modes.alternate_screen {
            return None;
        }
        let mut unfinished = [0_u8; UNFINISHED];
        let mut length = 0;
        // SAFETY: our terminal; it writes at most the room it is told of, and
        // how much.
        let result = unsafe {
            sys::ghostty_terminal_continuation_buf(
                self.raw,
                unfinished.as_mut_ptr(),
                unfinished.len(),
                &raw mut length,
            )
        };
        // Ours would be read as the rest of it.
        if check(result).is_err() || length > 0 {
            return None;
        }
        let _ = self.select(None);
        let prompt = self.is_at_prompt();
        let mut bytes = Vec::new();
        if prompt {
            bytes.extend(b"\x1b[2J\x1b[3J");
        } else {
            let mut above = 0_u16;
            // SAFETY: our terminal; types as the headers give them.
            unsafe { read(self.raw, keys::GHOSTTY_TERMINAL_DATA_CURSOR_Y, &mut above) };
            if above > 0 {
                bytes.extend(format!("\x1b[{above}S\x1b[{above}A").as_bytes());
            }
            bytes.extend(b"\x1b[3J\x1b_Ga=d,d=A,q=2\x1b\\");
        }
        self.feed(&bytes);
        Some(if prompt { vec![0x0c] } else { Vec::new() })
    }

    /// The person's colours. What a program set over them stays, and one that
    /// asked to is told whether they are light or dark.
    pub fn set_colors(&mut self, colors: &Colors) -> Result<(), Error> {
        let before = std::mem::replace(&mut self.state().background, colors.background);
        let palette = colors.palette.map(crate::Rgb::raw);
        // SAFETY: our terminal; none clears the cursor's.
        unsafe {
            set(
                self.raw,
                keys::GHOSTTY_TERMINAL_OPT_COLOR_FOREGROUND,
                Some(&colors.foreground.raw()),
            )?;
            set(
                self.raw,
                keys::GHOSTTY_TERMINAL_OPT_COLOR_BACKGROUND,
                Some(&colors.background.raw()),
            )?;
            set(self.raw, keys::GHOSTTY_TERMINAL_OPT_COLOR_PALETTE, Some(&palette))?;
            let cursor = colors.cursor.map(crate::Rgb::raw);
            set(self.raw, keys::GHOSTTY_TERMINAL_OPT_COLOR_CURSOR, cursor.as_ref())?;
        }
        let scheme = scheme(colors.background);
        if self.modes.color_scheme_reports && scheme != crate::event::scheme(before) {
            let report = encoded(|out, room, length| {
                // SAFETY: writes at most `room` bytes and their number.
                unsafe { sys::ghostty_color_scheme_report_encode(scheme, out, room, length) }
            });
            self.state().reply(&report);
        }
        Ok(())
    }

    /// Moves the viewport over the lines held.
    pub fn scroll(&mut self, to: Scroll) {
        use sys::GhosttyTerminalScrollViewportValue as Value;
        let none = Value { _padding: [0; 2] };
        let (tag, value) = match to {
            Scroll::Top => (sys::GHOSTTY_SCROLL_VIEWPORT_TOP, none),
            Scroll::Bottom => (sys::GHOSTTY_SCROLL_VIEWPORT_BOTTOM, none),
            Scroll::Lines(delta) => (sys::GHOSTTY_SCROLL_VIEWPORT_DELTA, Value { delta }),
            Scroll::To(row) => (
                sys::GHOSTTY_SCROLL_VIEWPORT_ROW,
                Value { row: usize::try_from(row).unwrap_or(usize::MAX) },
            ),
            Scroll::Prompts(delta_prompt) => {
                (sys::GHOSTTY_SCROLL_VIEWPORT_DELTA_PROMPT, Value { delta_prompt })
            }
        };
        // SAFETY: our terminal, and the arm of the union the tag names.
        unsafe {
            sys::ghostty_terminal_scroll_viewport(
                self.raw,
                sys::GhosttyTerminalScrollViewport { tag, value },
            );
        }
        self.show();
    }

    /// The person did something to the view: it shows at once, whatever hold
    /// a program has on the screen.
    pub(crate) fn show(&mut self) {
        self.renderer.lock().unwrap_or_else(PoisonError::into_inner).release();
    }

    pub fn scroll_position(&self) -> ScrollPosition {
        let mut bar = sys::GhosttyTerminalScrollbar::default();
        // SAFETY: our terminal, and the struct this key takes.
        unsafe { read(self.raw, keys::GHOSTTY_TERMINAL_DATA_SCROLLBAR, &mut bar) };
        ScrollPosition { total: bar.total, first: bar.offset, shown: bar.len }
    }

    /// The viewport as it is now.
    pub fn frame(&mut self) -> Arc<Frame> {
        let mut renderer = self.renderer.lock().unwrap_or_else(PoisonError::into_inner);
        // SAFETY: our terminal.
        unsafe { renderer.capture(self.raw) };
        renderer.frame()
    }

    /// Where the cursor is among the lines held.
    pub fn cursor(&self) -> Point {
        let (mut col, mut row, mut held) = (0_u16, 0_u16, 0_usize);
        // SAFETY: our terminal; types as the headers give them.
        unsafe {
            read(self.raw, keys::GHOSTTY_TERMINAL_DATA_CURSOR_X, &mut col);
            read(self.raw, keys::GHOSTTY_TERMINAL_DATA_CURSOR_Y, &mut row);
            read(self.raw, keys::GHOSTTY_TERMINAL_DATA_SCROLLBACK_ROWS, &mut held);
        }
        Point { col, row: u32::try_from(held).unwrap_or(u32::MAX).saturating_add(u32::from(row)) }
    }

    /// Whether the shell waits at its prompt, as far as its integration says.
    pub fn is_at_prompt(&self) -> bool {
        let mut at_prompt = false;
        // SAFETY: our terminal, and a bool.
        unsafe { read(self.raw, keys::GHOSTTY_TERMINAL_DATA_CURSOR_AT_PROMPT, &mut at_prompt) };
        at_prompt
    }

    /// Keeps a place, None where there is none.
    pub fn mark(&mut self, at: Point) -> Option<Mark> {
        let raw = self.raw;
        let marks = &mut self.state().marks;
        marks.sweep();
        // SAFETY: our terminal.
        unsafe { marks.track(raw, at.raw(sys::GHOSTTY_POINT_TAG_SCREEN)) }
    }

    /// Where a place is now; None once its line is gone. A place on the main
    /// screen keeps its answer while the alternate one shows.
    pub fn position(&mut self, mark: &Mark) -> Option<Point> {
        self.state().marks.position(mark)
    }

    /// The person's answer to [`Event::ClipboardRead`]: the text, for the
    /// program to have. To refuse, do nothing: the program hears nothing, as
    /// from a terminal without the feature.
    pub fn answer_clipboard(&mut self, clipboard: Clipboard, text: &str) {
        let location = match clipboard {
            Clipboard::Standard => 'c',
            Clipboard::Selection => 's',
            Clipboard::Primary => 'p',
        };
        let reply = format!("\x1b]52;{location};{}\x1b\\", base64(text.as_bytes()));
        self.state().reply(reply.as_bytes());
    }

    /// Packs lines out of view tighter, a little at a time; true while there
    /// is more to do. For a pane nobody has used for a while.
    pub fn compress(&mut self) -> bool {
        let mut result = sys::GHOSTTY_TERMINAL_COMPRESSION_RESULT_COMPLETE;
        let mode = sys::GHOSTTY_TERMINAL_COMPRESSION_MODE_INCREMENTAL;
        // SAFETY: our terminal, and a result to write to.
        unsafe { sys::ghostty_terminal_compress(self.raw, mode, &raw mut result) };
        result == sys::GHOSTTY_TERMINAL_COMPRESSION_RESULT_PENDING
    }

    pub fn memory(&self) -> Memory {
        let mut usage = sys::GhosttyTerminalMemoryUsage {
            size: size_of::<sys::GhosttyTerminalMemoryUsage>(),
            ..Default::default()
        };
        // SAFETY: our terminal, and the sized struct this key takes.
        unsafe { read(self.raw, keys::GHOSTTY_TERMINAL_DATA_MEMORY_USAGE, &mut usage) };
        Memory {
            lines: usage.primary_resident_bytes + usage.alternate_resident_bytes,
            images: usage.primary_image_bytes + usage.alternate_image_bytes,
        }
    }
}

/// What a program that asks (XTVERSION) is told. The name is Ghostty's: some
/// look for it before they use what this core can do.
fn version() -> Vec<u8> {
    format!("ghostty {}", sys::GHOSTTY).into_bytes()
}

fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for three in bytes.chunks(3) {
        let bits = three.iter().fold(0_u32, |bits, byte| bits << 8 | u32::from(*byte));
        let bits = bits << (8 * (3 - three.len()));
        for place in 0..4 {
            let letter = LETTERS[(bits >> (18 - 6 * place) & 63) as usize];
            text.push(if place <= three.len() { char::from(letter) } else { '=' });
        }
    }
    text
}

#[cfg(test)]
mod tests {
    #[test]
    fn base64_is_the_standards() {
        for (plain, encoded) in
            [("", ""), ("f", "Zg=="), ("fo", "Zm8="), ("foo", "Zm9v"), ("foob", "Zm9vYg==")]
        {
            assert_eq!(super::base64(plain.as_bytes()), encoded);
        }
        assert_eq!(super::base64(&[0xfb, 0xff, 0xbf]), "+/+/");
    }
}
