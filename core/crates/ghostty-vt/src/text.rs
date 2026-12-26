//! Reading and selecting what is on the screen and above it.

use crate::keys;
use crate::raw::set;
use crate::{Error, Point, Terminal};
use ghostty_vt_sys as sys;
use std::ptr::{null, null_mut};

/// The cells from one to another, both included, in either order: as text is
/// read, or the block between them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub start: Point,
    pub end: Point,
    pub block: bool,
}

impl Selection {
    pub const fn new(start: Point, end: Point) -> Self {
        Self { start, end, block: false }
    }
}

/// How text comes out.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TextFormat {
    #[default]
    Plain,
    /// With the escape sequences that make it look so again.
    Styled,
    Html,
}

/// A link a program printed (OSC 8), and the cells around that are part of it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Link {
    pub uri: String,
    pub range: Selection,
}

/// How a selection's end moves by the keyboard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Adjust {
    Left,
    Right,
    Up,
    Down,
    PageUp,
    PageDown,
    Top,
    Bottom,
    LineStart,
    LineEnd,
}

/// The longest link followed, in cells.
const LONGEST_LINK: usize = 8192;

impl Terminal {
    pub(crate) fn grid(&self, at: Point) -> Option<sys::GhosttyGridRef> {
        let mut found =
            sys::GhosttyGridRef { size: size_of::<sys::GhosttyGridRef>(), ..Default::default() };
        let at = at.raw(sys::GHOSTTY_POINT_TAG_SCREEN);
        // SAFETY: our terminal, and the sized struct it asks for.
        let result = unsafe { sys::ghostty_terminal_grid_ref(self.raw(), at, &raw mut found) };
        (result == sys::GHOSTTY_SUCCESS).then_some(found)
    }

    /// `at` was made since the terminal last changed.
    pub(crate) fn point(&self, at: &sys::GhosttyGridRef) -> Option<Point> {
        let mut point = sys::GhosttyPointCoordinate::default();
        let tag = sys::GHOSTTY_POINT_TAG_SCREEN;
        // SAFETY: our terminal and a reference into it.
        let result = unsafe {
            sys::ghostty_terminal_point_from_grid_ref(self.raw(), at, tag, &raw mut point)
        };
        (result == sys::GHOSTTY_SUCCESS).then_some(Point { col: point.x, row: point.y })
    }

    fn cells(&self, selection: &Selection) -> Option<sys::GhosttySelection> {
        Some(sys::GhosttySelection {
            size: size_of::<sys::GhosttySelection>(),
            start: self.grid(selection.start)?,
            end: self.grid(selection.end)?,
            rectangle: selection.block,
        })
    }

    /// `selection` was made since the terminal last changed.
    pub(crate) fn points(&self, selection: &sys::GhosttySelection) -> Option<Selection> {
        Some(Selection {
            start: self.point(&selection.start)?,
            end: self.point(&selection.end)?,
            block: selection.rectangle,
        })
    }

    /// What a call finds, if it finds something.
    fn found(
        &self,
        call: impl FnOnce(*mut sys::GhosttySelection) -> sys::GhosttyResult,
    ) -> Option<Selection> {
        let mut out = empty();
        (call(&raw mut out) == sys::GHOSTTY_SUCCESS).then(|| self.points(&out))?
    }

    /// Selects, or lets go. The selection stays on its text as output comes,
    /// and shows in the frames; it is gone when the text is.
    pub fn select(&mut self, selection: Option<Selection>) -> Result<(), Error> {
        let option = keys::GHOSTTY_TERMINAL_OPT_SELECTION;
        let cells = selection.and_then(|selection| self.cells(&selection));
        // SAFETY: our terminal; references just made; none lets go.
        unsafe { set(self.raw(), option, cells.as_ref())? };
        self.show();
        Ok(())
    }

    pub fn selection(&self) -> Option<Selection> {
        let key = keys::GHOSTTY_TERMINAL_DATA_SELECTION;
        // SAFETY: our terminal, and the sized struct this key takes.
        self.found(|out| unsafe { sys::ghostty_terminal_get(self.raw(), key.id, out.cast()) })
    }

    /// The selection with its end moved, for Shift and the arrows.
    pub fn adjusted(&self, selection: Selection, adjust: Adjust) -> Option<Selection> {
        let mut cells = self.cells(&selection)?;
        let adjust = match adjust {
            Adjust::Left => sys::GHOSTTY_SELECTION_ADJUST_LEFT,
            Adjust::Right => sys::GHOSTTY_SELECTION_ADJUST_RIGHT,
            Adjust::Up => sys::GHOSTTY_SELECTION_ADJUST_UP,
            Adjust::Down => sys::GHOSTTY_SELECTION_ADJUST_DOWN,
            Adjust::PageUp => sys::GHOSTTY_SELECTION_ADJUST_PAGE_UP,
            Adjust::PageDown => sys::GHOSTTY_SELECTION_ADJUST_PAGE_DOWN,
            Adjust::Top => sys::GHOSTTY_SELECTION_ADJUST_HOME,
            Adjust::Bottom => sys::GHOSTTY_SELECTION_ADJUST_END,
            Adjust::LineStart => sys::GHOSTTY_SELECTION_ADJUST_BEGINNING_OF_LINE,
            Adjust::LineEnd => sys::GHOSTTY_SELECTION_ADJUST_END_OF_LINE,
        };
        // SAFETY: our terminal and references just made into it.
        let result =
            unsafe { sys::ghostty_terminal_selection_adjust(self.raw(), &raw mut cells, adjust) };
        (result == sys::GHOSTTY_SUCCESS).then(|| self.points(&cells))?
    }

    /// The word at a place, by Ghostty's idea of one: a path or a URL without
    /// its scheme is one, quotes and brackets end it.
    pub fn word_at(&self, at: Point) -> Option<Selection> {
        let options = sys::GhosttyTerminalSelectWordOptions {
            size: size_of::<sys::GhosttyTerminalSelectWordOptions>(),
            ref_: self.grid(at)?,
            boundary_codepoints: null(),
            boundary_codepoints_len: 0,
        };
        // SAFETY: our terminal, a reference just made, the default boundaries.
        self.found(|out| unsafe {
            sys::ghostty_terminal_select_word(self.raw(), &raw const options, out)
        })
    }

    /// From the first word between two places to the last, for a drag that
    /// began with a double click.
    pub fn words_between(&self, one: Point, other: Point) -> Option<Selection> {
        let first = self.nearest_word(one.min(other), one.max(other))?;
        let last = self.nearest_word(one.max(other), one.min(other)).unwrap_or(first);
        Some(Selection::new(first.start.min(last.start), first.end.max(last.end)))
    }

    fn nearest_word(&self, from: Point, toward: Point) -> Option<Selection> {
        let options = sys::GhosttyTerminalSelectWordBetweenOptions {
            size: size_of::<sys::GhosttyTerminalSelectWordBetweenOptions>(),
            start: self.grid(from)?,
            end: self.grid(toward)?,
            boundary_codepoints: null(),
            boundary_codepoints_len: 0,
        };
        // SAFETY: as `word_at`'s.
        self.found(|out| unsafe {
            sys::ghostty_terminal_select_word_between(self.raw(), &raw const options, out)
        })
    }

    /// The whole line at a place, however many rows it wraps over, without the
    /// blanks around it. On a prompt's line, only the prompt or what was typed.
    pub fn line_at(&self, at: Point) -> Option<Selection> {
        let options = sys::GhosttyTerminalSelectLineOptions {
            size: size_of::<sys::GhosttyTerminalSelectLineOptions>(),
            ref_: self.grid(at)?,
            whitespace: null(),
            whitespace_len: 0,
            semantic_prompt_boundary: true,
        };
        // SAFETY: as `word_at`'s.
        self.found(|out| unsafe {
            sys::ghostty_terminal_select_line(self.raw(), &raw const options, out)
        })
    }

    /// The output of the command a place is in, where the shell marks it.
    pub fn command_output_at(&self, at: Point) -> Option<Selection> {
        let at = self.grid(at)?;
        // SAFETY: as `word_at`'s.
        self.found(|out| unsafe { sys::ghostty_terminal_select_output(self.raw(), at, out) })
    }

    /// Everything held, the blanks at the end aside.
    pub fn all(&self) -> Option<Selection> {
        // SAFETY: our terminal.
        self.found(|out| unsafe { sys::ghostty_terminal_select_all(self.raw(), out) })
    }

    /// The text of a range: wrapped lines whole, but a block row by row; no
    /// blanks at their ends.
    pub fn text(&self, range: &Selection, format: TextFormat) -> String {
        let Some(cells) = self.cells(range) else { return String::new() };
        let options = sys::GhosttyTerminalSelectionFormatOptions {
            size: size_of::<sys::GhosttyTerminalSelectionFormatOptions>(),
            emit: match format {
                TextFormat::Plain => sys::GHOSTTY_FORMATTER_FORMAT_PLAIN,
                TextFormat::Styled => sys::GHOSTTY_FORMATTER_FORMAT_VT,
                TextFormat::Html => sys::GHOSTTY_FORMATTER_FORMAT_HTML,
            },
            unwrap: !range.block,
            trim: true,
            selection: &raw const cells,
        };
        let (mut text, mut length) = (null_mut(), 0);
        // SAFETY: our terminal, and a selection that outlives the call. What
        // the library allocated is copied, then freed with the same allocator.
        unsafe {
            let result = sys::ghostty_terminal_selection_format_alloc(
                self.raw(),
                null(),
                options,
                &raw mut text,
                &raw mut length,
            );
            if result != sys::GHOSTTY_SUCCESS || text.is_null() {
                return String::new();
            }
            let copy =
                String::from_utf8_lossy(std::slice::from_raw_parts(text, length)).into_owned();
            sys::ghostty_free(null(), text, length);
            copy
        }
    }

    /// The link at a place.
    pub fn link_at(&self, at: Point) -> Option<Link> {
        let uri = self.uri_at(at)?;
        // The library knows only the URI: cells side by side with the same one
        // are taken for one link.
        let width = self.columns();
        let before = |at: Point| match at.col {
            0 => Some(Point::new(width - 1, at.row.checked_sub(1)?)),
            col => Some(Point::new(col - 1, at.row)),
        };
        let after = |at: Point| {
            if at.col + 1 < width {
                Some(Point::new(at.col + 1, at.row))
            } else {
                Some(Point::new(0, at.row + 1))
            }
        };
        let (mut start, mut end) = (at, at);
        for _ in 0..LONGEST_LINK {
            match before(start).filter(|at| self.uri_at(*at).as_ref() == Some(&uri)) {
                Some(earlier) => start = earlier,
                None => break,
            }
        }
        for _ in 0..LONGEST_LINK {
            match after(end).filter(|at| self.uri_at(*at).as_ref() == Some(&uri)) {
                Some(later) => end = later,
                None => break,
            }
        }
        let uri = String::from_utf8_lossy(&uri).into_owned();
        Some(Link { uri, range: Selection::new(start, end) })
    }

    pub(crate) fn columns(&self) -> u16 {
        let mut cols = 0_u16;
        // SAFETY: our terminal, and the number this key takes.
        unsafe { crate::raw::read(self.raw(), keys::GHOSTTY_TERMINAL_DATA_COLS, &mut cols) };
        cols.max(1)
    }

    fn uri_at(&self, at: Point) -> Option<Vec<u8>> {
        let cell = self.grid(at)?;
        let mut uri = vec![0_u8; 256];
        for _ in 0..2 {
            let mut length = 0;
            // SAFETY: a reference just made, and a buffer of the size said.
            let result = unsafe {
                sys::ghostty_grid_ref_hyperlink_uri(
                    &raw const cell,
                    uri.as_mut_ptr(),
                    uri.len(),
                    &raw mut length,
                )
            };
            match result {
                sys::GHOSTTY_SUCCESS => {
                    uri.truncate(length);
                    return (length > 0).then_some(uri);
                }
                sys::GHOSTTY_OUT_OF_SPACE => uri.resize(length, 0),
                _ => return None,
            }
        }
        None
    }
}

pub(crate) fn empty() -> sys::GhosttySelection {
    let mut selection =
        sys::GhosttySelection { size: size_of::<sys::GhosttySelection>(), ..Default::default() };
    selection.start.size = size_of::<sys::GhosttyGridRef>();
    selection.end.size = size_of::<sys::GhosttyGridRef>();
    selection
}
