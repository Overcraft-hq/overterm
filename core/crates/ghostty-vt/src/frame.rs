//! What a pane draws: the viewport as rows of cells, taken from the terminal
//! in a moment and then the caller's own, whatever is parsed meanwhile.

use crate::image::{Placement, images};
use crate::keys;
use crate::raw::{Error, check, get, pointer, read, set};
use crate::{Colors, Rgb};
use ghostty_vt_sys as sys;
use std::collections::HashMap;
use std::ops::Range;
use std::ptr::null_mut;
use std::sync::Arc;
use std::time::{Duration, Instant};

/// The viewport at one moment. Rows that did not change since the last frame
/// are the same `Arc`s in both.
#[derive(Clone, Debug)]
pub struct Frame {
    pub cols: u16,
    pub rows: Vec<Row>,
    pub cursor: Cursor,
    /// The colours in force, what the program set over the person's included.
    pub colors: Arc<Colors>,
    pub scroll: ScrollPosition,
    /// In the order to draw them: by layer, then z.
    pub images: Arc<[Placement]>,
    /// When to take another frame though no output came: an animation's next
    /// picture, or the end of a program's hold on the screen.
    pub again_at: Option<Instant>,
}

impl Frame {
    /// The rows that are not as they were in `before`.
    pub fn changed_rows<'a>(&'a self, before: &'a Frame) -> impl Iterator<Item = usize> + 'a {
        let same_shape = self.cols == before.cols && self.colors == before.colors;
        self.rows.iter().enumerate().filter_map(move |(index, row)| {
            let same = same_shape && before.rows.get(index).is_some_and(|old| old == row);
            (!same).then_some(index)
        })
    }

    /// The viewport's text, a line a row.
    pub fn text(&self) -> String {
        let lines: Vec<String> = self.rows.iter().map(|row| row.content.text()).collect();
        lines.join("\n")
    }

    fn is(&self, other: &Frame) -> bool {
        self.cols == other.cols
            && self.rows == other.rows
            && self.cursor == other.cursor
            && Arc::ptr_eq(&self.colors, &other.colors)
            && self.scroll == other.scroll
            && Arc::ptr_eq(&self.images, &other.images)
            && self.again_at == other.again_at
    }
}

/// A row of the viewport.
#[derive(Clone, Debug)]
pub struct Row {
    pub content: Arc<RowContent>,
    /// The selected columns.
    pub selected: Option<Range<u16>>,
}

/// The same content, by identity, and the same selection.
impl PartialEq for Row {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.content, &other.content) && self.selected == other.selected
    }
}

/// What is on a row. It never changes once made, so what is prepared from it
/// (shaped text) may be kept by its `version`: a row that only moved, by
/// output or by scrolling, still has it.
#[derive(Debug)]
pub struct RowContent {
    /// This content's and no other's, in the whole process.
    pub version: u64,
    /// One a column.
    pub cells: Box<[Cell]>,
    /// The first is the plain one.
    pub styles: Box<[Style]>,
    /// The text of the cells that take more than one code point, by column.
    pub clusters: Box<[(u16, Box<str>)]>,
    /// The line goes on in the next row.
    pub wrapped: bool,
}

impl RowContent {
    pub fn style(&self, cell: Cell) -> &Style {
        self.styles.get(usize::from(cell.style)).unwrap_or(&self.styles[0])
    }

    /// Everything in the cell at a column, when that is more than its `char`.
    pub fn cluster(&self, col: u16) -> Option<&str> {
        let index = self.clusters.binary_search_by_key(&col, |(col, _)| *col).ok()?;
        Some(&self.clusters[index].1)
    }

    /// The row's text without the blanks at its end.
    pub fn text(&self) -> String {
        let mut text = String::with_capacity(self.cells.len());
        for (col, cell) in self.cells.iter().enumerate() {
            match cell.width {
                CellWidth::Tail | CellWidth::Gap => {}
                _ if cell.clustered => text.push_str(self.cluster(col as u16).unwrap_or(" ")),
                _ => text.push(cell.char),
            }
        }
        text.truncate(text.trim_end_matches(' ').len());
        text
    }

    fn same(&self, other: &Self) -> bool {
        self.wrapped == other.wrapped
            && self.cells == other.cells
            && self.styles == other.styles
            && self.clusters == other.clusters
    }
}

/// One column of a row. An empty one is a space.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cell {
    pub char: char,
    /// Its place in the row's `styles`.
    pub style: u16,
    pub width: CellWidth,
    /// Part of a link; [`link_at`](crate::Terminal::link_at) says which.
    pub link: bool,
    /// `char` is only the first of several code points: `cluster` has them.
    pub clustered: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[repr(u8)]
pub enum CellWidth {
    #[default]
    One,
    /// Two columns, this and the next.
    Two,
    /// The second column of a wide one.
    Tail,
    /// Left empty at a row's end because a wide character did not fit.
    Gap,
}

/// How a cell looks, its colours resolved: inverse is already applied.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
#[allow(clippy::struct_excessive_bools)]
pub struct Style {
    pub foreground: Rgb,
    /// None where the pane's own background shows.
    pub background: Option<Rgb>,
    pub underline: Underline,
    /// None for the foreground's.
    pub underline_color: Option<Rgb>,
    pub bold: bool,
    pub italic: bool,
    pub faint: bool,
    pub blink: bool,
    pub invisible: bool,
    pub strikethrough: bool,
    pub overline: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Underline {
    #[default]
    None,
    Single,
    Double,
    Curly,
    Dotted,
    Dashed,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Cursor {
    /// Column and row in the viewport; None when it is hidden or out of view.
    pub at: Option<(u16, u16)>,
    pub shape: CursorShape,
    /// Asked for by the program; the pane keeps the time.
    pub blinking: bool,
    /// None: the pane chooses, from the cell under it.
    pub color: Option<Rgb>,
    /// It covers two columns, the one at `at` and the next.
    pub wide: bool,
}

impl Default for Cursor {
    fn default() -> Self {
        Self { at: None, shape: CursorShape::Block, blinking: false, color: None, wide: false }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum CursorShape {
    #[default]
    Block,
    Bar,
    Underline,
    Hollow,
}

/// Where the viewport is in the lines held.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ScrollPosition {
    /// The lines there are, scrollback and screen.
    pub total: u64,
    /// The first one shown.
    pub first: u64,
    /// How many are shown.
    pub shown: u64,
}

impl ScrollPosition {
    /// At the end, where new output appears.
    pub fn is_at_bottom(&self) -> bool {
        self.first + self.shown >= self.total
    }
}

/// How long a program may hold the screen while it draws.
const LONGEST_HOLD: Duration = Duration::from_secs(1);

/// The library's copy of the viewport and the last frame made of it. Under a
/// lock of its own: the terminal is needed only to copy from.
pub(crate) struct Renderer {
    state: sys::GhosttyRenderState,
    rows: sys::GhosttyRenderStateRowIterator,
    cells: sys::GhosttyRenderStateRowCells,
    images: sys::GhosttyRenderStateImageIterator,
    /// When the program began to hold the screen.
    held: Option<Instant>,
    /// Copied from the terminal, not yet finished by `end_update`.
    unfinished: bool,
    /// Copied and not yet made a frame.
    fresh: bool,
    /// The program shows images, or did.
    has_images: bool,
    images_generation: Option<u64>,
    placements: Arc<[Placement]>,
    scroll: ScrollPosition,
    again_at: Option<Instant>,
    epoch: Instant,
    ids: Vec<RowId>,
    last: Arc<Frame>,
}

type RowId = [u64; 2];

// SAFETY: the handles are the renderer's alone and not tied to a thread.
unsafe impl Send for Renderer {}

impl Drop for Renderer {
    fn drop(&mut self) {
        // SAFETY: each made in `new`, or null, which is let through.
        unsafe {
            sys::ghostty_render_state_image_iterator_free(self.images);
            sys::ghostty_render_state_row_cells_free(self.cells);
            sys::ghostty_render_state_row_iterator_free(self.rows);
            sys::ghostty_render_state_free(self.state);
        }
    }
}

impl Renderer {
    pub fn new() -> Result<Self, Error> {
        let mut new = Self {
            state: null_mut(),
            rows: null_mut(),
            cells: null_mut(),
            images: null_mut(),
            held: None,
            unfinished: false,
            fresh: false,
            has_images: false,
            images_generation: None,
            placements: Arc::default(),
            scroll: ScrollPosition::default(),
            again_at: None,
            epoch: Instant::now(),
            ids: Vec::new(),
            last: Arc::new(Frame {
                cols: 0,
                rows: Vec::new(),
                cursor: Cursor::default(),
                colors: Arc::default(),
                scroll: ScrollPosition::default(),
                images: Arc::default(),
                again_at: None,
            }),
        };
        let allocator = std::ptr::null();
        // SAFETY: a null allocator is the library's own; each call writes one
        // handle, which `drop` frees.
        unsafe {
            check(sys::ghostty_render_state_new(allocator, &raw mut new.state))?;
            check(sys::ghostty_render_state_row_iterator_new(allocator, &raw mut new.rows))?;
            check(sys::ghostty_render_state_row_cells_new(allocator, &raw mut new.cells))?;
            check(sys::ghostty_render_state_image_iterator_new(allocator, &raw mut new.images))?;
        }
        Ok(new)
    }

    /// A program's hold on the screen begins or ends. At the beginning, the
    /// screen is the last finished one: it is what shows until the end.
    ///
    /// # Safety
    /// `terminal` is alive and the caller's.
    pub unsafe fn hold(&mut self, terminal: sys::GhosttyTerminal, held: bool) {
        self.held = None;
        if held {
            // SAFETY: the caller's word.
            unsafe { self.copy(terminal) };
            self.held = Some(Instant::now());
        }
    }

    /// Shows what there is, held or not: the person scrolled or selected.
    pub fn release(&mut self) {
        self.held = None;
    }

    /// Copies what changed from the terminal: all a frame needs it for.
    ///
    /// # Safety
    /// `terminal` is alive and the caller's.
    pub unsafe fn capture(&mut self, terminal: sys::GhosttyTerminal) {
        if let Some(since) = self.held {
            if since.elapsed() < LONGEST_HOLD {
                return;
            }
            self.held = None;
            let off = sys::GhosttyTerminalModeConfig { mode: 2026, value: false };
            // SAFETY: the caller's word; sets the mode and calls nobody back.
            let _ = unsafe { set(terminal, keys::GHOSTTY_TERMINAL_OPT_MODE, Some(&off)) };
        }
        // SAFETY: the caller's word.
        unsafe { self.copy(terminal) };
    }

    /// # Safety
    /// `terminal` is alive and the caller's.
    unsafe fn copy(&mut self, terminal: sys::GhosttyTerminal) {
        self.finish();
        // SAFETY: the caller's word, and out types as the headers give them.
        unsafe {
            self.again_at = None;
            let mut graphics = std::ptr::null_mut();
            let mut generation = 0_u64;
            if read(terminal, keys::GHOSTTY_TERMINAL_DATA_KITTY_GRAPHICS, &mut graphics) {
                let key = keys::GHOSTTY_KITTY_GRAPHICS_DATA_GENERATION;
                get(sys::ghostty_kitty_graphics_get, graphics, key, &mut generation);
            }
            self.has_images |= generation != 0;
            if self.has_images {
                let now = self.epoch.elapsed().as_millis() as u64;
                let mut next = 0;
                let playing =
                    sys::ghostty_kitty_graphics_animation_tick(graphics, now, &raw mut next);
                if playing == sys::GHOSTTY_SUCCESS {
                    self.again_at = Some(self.epoch + Duration::from_millis(next));
                }
            }
            if sys::ghostty_render_state_begin_update(self.state, terminal) != sys::GHOSTTY_SUCCESS
            {
                return;
            }
            self.unfinished = true;
            self.fresh = true;
            let mut bar = sys::GhosttyTerminalScrollbar::default();
            if read(terminal, keys::GHOSTTY_TERMINAL_DATA_SCROLLBAR, &mut bar) {
                self.scroll =
                    ScrollPosition { total: bar.total, first: bar.offset, shown: bar.len };
            }
            if self.has_images {
                // Their pixels are the terminal's, so they are read with it.
                self.finish();
                self.copy_images(graphics);
            }
        }
    }

    /// The part of an update that needs no terminal.
    fn finish(&mut self) {
        if std::mem::take(&mut self.unfinished) {
            // SAFETY: the renderer's own state, begun by `copy`.
            unsafe { sys::ghostty_render_state_end_update(self.state) };
        }
    }

    /// # Safety
    /// `graphics` is the captured terminal's, which is the caller's.
    unsafe fn copy_images(&mut self, graphics: sys::GhosttyKittyGraphics) {
        let mut generation = 0_u64;
        // SAFETY: the renderer's own handles, finished; the caller's graphics.
        unsafe {
            let key = keys::GHOSTTY_RENDER_STATE_DATA_IMAGE_PLACEMENTS_GENERATION;
            get(sys::ghostty_render_state_get, self.state, key, &mut generation);
            if self.images_generation == Some(generation) {
                return;
            }
            self.images_generation = Some(generation);
            let key = keys::GHOSTTY_RENDER_STATE_DATA_IMAGE_ITERATOR;
            get(sys::ghostty_render_state_get, self.state, key, &mut self.images);
            self.placements = images(self.images, graphics, &self.placements);
        }
    }

    /// The frame of what was last copied; the last one again if it is no
    /// different.
    pub fn frame(&mut self) -> Arc<Frame> {
        self.finish();
        let again_at = self.held.map(|since| since + LONGEST_HOLD).or(self.again_at);
        if !std::mem::take(&mut self.fresh) && self.last.again_at == again_at {
            return Arc::clone(&self.last);
        }
        let (mut cols, mut dirty) = (0_u16, sys::GHOSTTY_RENDER_STATE_DIRTY_FALSE);
        let mut cursor = sys::GhosttyRenderStateCursor {
            size: size_of::<sys::GhosttyRenderStateCursor>(),
            ..Default::default()
        };
        // SAFETY: the renderer's own state; out types as the headers say.
        unsafe {
            let call = sys::ghostty_render_state_get;
            get(call, self.state, keys::GHOSTTY_RENDER_STATE_DATA_COLS, &mut cols);
            get(call, self.state, keys::GHOSTTY_RENDER_STATE_DATA_DIRTY, &mut dirty);
            get(call, self.state, keys::GHOSTTY_RENDER_STATE_DATA_CURSOR, &mut cursor);
        }
        let colors = self.colors();
        let recolored = !Arc::ptr_eq(&colors, &self.last.colors);
        let rows = if dirty == sys::GHOSTTY_RENDER_STATE_DIRTY_FALSE && !recolored {
            self.last.rows.clone()
        } else {
            self.read_rows(&colors, recolored || dirty != sys::GHOSTTY_RENDER_STATE_DIRTY_PARTIAL)
        };
        // SAFETY: the renderer's own state: all of it has been read.
        unsafe { sys::ghostty_render_state_clean(self.state) };

        let shown = cursor.visible && cursor.viewport_has_value;
        // On the second column of a wide character it is drawn on both.
        let col = cursor.viewport_x.saturating_sub(u16::from(cursor.wide_tail));
        let at = shown.then_some((col, cursor.viewport_y));
        let under = at.and_then(|(col, row)| {
            rows.get(usize::from(row))?.content.cells.get(usize::from(col)).copied()
        });
        let frame = Frame {
            cols,
            cursor: Cursor {
                at,
                shape: match cursor.visual_style {
                    sys::GHOSTTY_RENDER_STATE_CURSOR_VISUAL_STYLE_BAR => CursorShape::Bar,
                    sys::GHOSTTY_RENDER_STATE_CURSOR_VISUAL_STYLE_UNDERLINE => {
                        CursorShape::Underline
                    }
                    sys::GHOSTTY_RENDER_STATE_CURSOR_VISUAL_STYLE_BLOCK_HOLLOW => {
                        CursorShape::Hollow
                    }
                    _ => CursorShape::Block,
                },
                blinking: cursor.blinking,
                color: colors.cursor,
                wide: under.is_some_and(|cell| cell.width == CellWidth::Two),
            },
            rows,
            colors,
            scroll: self.scroll,
            images: Arc::clone(&self.placements),
            again_at,
        };
        if !frame.is(&self.last) {
            self.last = Arc::new(frame);
        }
        Arc::clone(&self.last)
    }

    /// The colours in force: the last frame's again if they are the same.
    fn colors(&self) -> Arc<Colors> {
        let mut raw = sys::GhosttyRenderStateColors {
            size: size_of::<sys::GhosttyRenderStateColors>(),
            ..Default::default()
        };
        // SAFETY: the renderer's own state, and the sized struct it asks for.
        unsafe {
            let key = keys::GHOSTTY_RENDER_STATE_DATA_COLORS;
            get(sys::ghostty_render_state_get, self.state, key, &mut raw);
        }
        let colors = Colors {
            foreground: raw.foreground.into(),
            background: raw.background.into(),
            cursor: raw.cursor_has_value.then(|| raw.cursor.into()),
            palette: raw.palette.map(Rgb::from),
        };
        if colors == *self.last.colors { Arc::clone(&self.last.colors) } else { Arc::new(colors) }
    }

    fn read_rows(&mut self, colors: &Colors, all: bool) -> Vec<Row> {
        let before = std::mem::take(&mut self.ids);
        let mut moved: Option<HashMap<RowId, usize>> = None;
        let last = Arc::clone(&self.last);
        let mut rows = Vec::with_capacity(last.rows.len());
        // SAFETY: the renderer's own state and iterator; the iterator is read
        // only until the next update, which needs `self`.
        unsafe {
            let key = keys::GHOSTTY_RENDER_STATE_DATA_ROW_ITERATOR;
            get(sys::ghostty_render_state_get, self.state, key, &mut self.rows);
            while sys::ghostty_render_state_row_iterator_next(self.rows) {
                let call = sys::ghostty_render_state_row_get;
                let mut id = sys::GhosttyRenderStateRowId::default();
                let mut dirty = true;
                get(call, self.rows, keys::GHOSTTY_RENDER_STATE_ROW_DATA_ID, &mut id);
                get(call, self.rows, keys::GHOSTTY_RENDER_STATE_ROW_DATA_DIRTY, &mut dirty);
                let mut range = sys::GhosttyRenderStateRowSelection {
                    size: size_of::<sys::GhosttyRenderStateRowSelection>(),
                    ..Default::default()
                };
                let selected =
                    get(call, self.rows, keys::GHOSTTY_RENDER_STATE_ROW_DATA_SELECTION, &mut range);
                let selected = selected.then(|| range.start_x..range.end_x.saturating_add(1));

                // The row as it was: in the same place, or where it moved from.
                let index = rows.len();
                let old = if before.get(index) == Some(&id.bits) {
                    Some(index)
                } else {
                    let index_of = moved.get_or_insert_with(|| {
                        before.iter().enumerate().map(|(index, id)| (*id, index)).collect()
                    });
                    index_of.get(&id.bits).copied()
                };
                let old = old.and_then(|index| last.rows.get(index)).map(|row| &row.content);
                let content = match old {
                    Some(old) if !dirty && !all => Arc::clone(old),
                    _ => {
                        let new = self.read_row(colors);
                        match old {
                            Some(old) if old.same(&new) => Arc::clone(old),
                            _ => Arc::new(RowContent { version: next_version(), ..new }),
                        }
                    }
                };
                self.ids.push(id.bits);
                rows.push(Row { content, selected });
            }
        }
        rows
    }

    /// Reads the row the iterator is on.
    ///
    /// # Safety
    /// The iterator is on a row of the state as it was last updated.
    unsafe fn read_row(&mut self, colors: &Colors) -> RowContent {
        let mut view = sys::GhosttyCellsView { ptr: std::ptr::null_mut(), len: 0 };
        let mut raw_row: sys::GhosttyRow = 0;
        let mut wrapped = false;
        // SAFETY: the caller's word; out types as the headers say. The cells
        // stay the state's until the next update, which needs `self`.
        let raw = unsafe {
            let call = sys::ghostty_render_state_row_get;
            get(call, self.rows, keys::GHOSTTY_RENDER_STATE_ROW_DATA_CELLS_RAW, &mut view);
            get(call, self.rows, keys::GHOSTTY_RENDER_STATE_ROW_DATA_CELLS, &mut self.cells);
            get(call, self.rows, keys::GHOSTTY_RENDER_STATE_ROW_DATA_RAW, &mut raw_row);
            get(sys::ghostty_row_get, raw_row, keys::GHOSTTY_ROW_DATA_WRAP, &mut wrapped);
            if view.ptr.is_null() { &[] } else { std::slice::from_raw_parts(view.ptr, view.len) }
        };

        let plain = Style { foreground: colors.foreground, ..Style::default() };
        let mut styles = vec![plain];
        // What the last styles were made from; the cells of one style mostly
        // stand together. A style made twice is harmless.
        let mut made: [(u64, u16); 4] = [(0, 0); 4];
        let mut clusters = Vec::new();
        let mut cells = Vec::with_capacity(raw.len());
        for (col, &raw) in raw.iter().enumerate() {
            let tag = sys::cell::get(raw, sys::cell::CONTENT_TAG) as i32;
            let filled = tag == sys::GHOSTTY_CELL_CONTENT_BG_COLOR_PALETTE
                || tag == sys::GHOSTTY_CELL_CONTENT_BG_COLOR_RGB;
            let id = sys::cell::get(raw, sys::cell::STYLE_ID);
            // What the style depends on: its id, or the colour in the cell.
            let content = sys::cell::get(raw, sys::cell::CONTENT);
            let key = u64::from(id)
                | if filled { u64::from(content) << 16 | (tag as u64) << 48 } else { 0 };
            let style = if key == 0 {
                0
            } else if let Some((_, style)) = made.iter().find(|(made, _)| *made == key) {
                *style
            } else {
                let background = match tag {
                    sys::GHOSTTY_CELL_CONTENT_BG_COLOR_PALETTE => {
                        Some(colors.palette[(content & 0xff) as usize])
                    }
                    sys::GHOSTTY_CELL_CONTENT_BG_COLOR_RGB => {
                        let [r, g, b, _] = content.to_le_bytes();
                        Some(Rgb { r, g, b })
                    }
                    _ => None,
                };
                let new = if id == 0 {
                    Style { background, ..plain }
                } else {
                    // SAFETY: the caller's word: a column of the iterator's row.
                    let style = unsafe { self.read_style(col as u16, colors) };
                    Style { background: background.or(style.background), ..style }
                };
                styles.push(new);
                let index = (styles.len() - 1) as u16;
                made.rotate_right(1);
                made[0] = (key, index);
                index
            };

            let clustered = tag == sys::GHOSTTY_CELL_CONTENT_CODEPOINT_GRAPHEME;
            if clustered {
                // SAFETY: as above.
                clusters.push((col as u16, unsafe { self.read_cluster(col as u16) }));
            }
            let code = if filled { 0 } else { sys::cell::get(raw, sys::cell::CODEPOINT) };
            let char = char::from_u32(code).filter(|char| *char != '\0').unwrap_or(' ');
            cells.push(Cell {
                char,
                style,
                width: match sys::cell::get(raw, sys::cell::WIDE) as i32 {
                    sys::GHOSTTY_CELL_WIDE_WIDE => CellWidth::Two,
                    sys::GHOSTTY_CELL_WIDE_SPACER_TAIL => CellWidth::Tail,
                    sys::GHOSTTY_CELL_WIDE_SPACER_HEAD => CellWidth::Gap,
                    _ => CellWidth::One,
                },
                link: sys::cell::get(raw, sys::cell::HYPERLINK) != 0,
                clustered,
            });
        }
        RowContent {
            version: 0,
            cells: cells.into(),
            styles: styles.into(),
            clusters: clusters.into(),
            wrapped,
        }
    }

    /// # Safety
    /// `col` is a column of the row `self.cells` was last given.
    unsafe fn read_style(&mut self, col: u16, colors: &Colors) -> Style {
        let mut raw =
            sys::GhosttyStyle { size: size_of::<sys::GhosttyStyle>(), ..Default::default() };
        // SAFETY: the caller's word, and the sized struct it asks for.
        unsafe {
            sys::ghostty_render_state_row_cells_select(self.cells, col);
            let key = keys::GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_STYLE;
            get(sys::ghostty_render_state_row_cells_get, self.cells, key, &mut raw);
        }
        let color = |color: sys::GhosttyStyleColor| match color.tag {
            // SAFETY: the tag says which arm holds.
            sys::GHOSTTY_STYLE_COLOR_PALETTE => unsafe {
                Some(colors.palette[usize::from(color.value.palette)])
            },
            // SAFETY: as above.
            sys::GHOSTTY_STYLE_COLOR_RGB => Some(unsafe { color.value.rgb }.into()),
            _ => None,
        };
        let mut foreground = color(raw.fg_color).unwrap_or(colors.foreground);
        let mut background = color(raw.bg_color);
        if raw.inverse {
            let behind = background.unwrap_or(colors.background);
            background = Some(foreground);
            foreground = behind;
        }
        Style {
            foreground,
            background,
            underline: match raw.underline {
                sys::GHOSTTY_SGR_UNDERLINE_SINGLE => Underline::Single,
                sys::GHOSTTY_SGR_UNDERLINE_DOUBLE => Underline::Double,
                sys::GHOSTTY_SGR_UNDERLINE_CURLY => Underline::Curly,
                sys::GHOSTTY_SGR_UNDERLINE_DOTTED => Underline::Dotted,
                sys::GHOSTTY_SGR_UNDERLINE_DASHED => Underline::Dashed,
                _ => Underline::None,
            },
            underline_color: color(raw.underline_color),
            bold: raw.bold,
            italic: raw.italic,
            faint: raw.faint,
            blink: raw.blink,
            invisible: raw.invisible,
            strikethrough: raw.strikethrough,
            overline: raw.overline,
        }
    }

    /// # Safety
    /// As `read_style`'s.
    unsafe fn read_cluster(&mut self, col: u16) -> Box<str> {
        let mut text = vec![0_u8; 64];
        // SAFETY: the caller's word, and a buffer of the size it is said to be.
        unsafe {
            sys::ghostty_render_state_row_cells_select(self.cells, col);
            for _ in 0..2 {
                let mut buffer =
                    sys::GhosttyBuffer { ptr: text.as_mut_ptr(), cap: text.len(), len: 0 };
                let key = keys::GHOSTTY_RENDER_STATE_ROW_CELLS_DATA_GRAPHEMES_UTF8;
                match sys::ghostty_render_state_row_cells_get(
                    self.cells,
                    key.id,
                    pointer(&mut buffer),
                ) {
                    sys::GHOSTTY_SUCCESS => {
                        text.truncate(buffer.len);
                        return String::from_utf8_lossy(&text).into();
                    }
                    sys::GHOSTTY_OUT_OF_SPACE => text.resize(buffer.len, 0),
                    _ => break,
                }
            }
        }
        " ".into()
    }
}

fn next_version() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}
