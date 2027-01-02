//! The text around a place, over the ends of rows, to be read for an address.

use crate::raw::get;
use crate::{Point, Selection, Terminal, keys};
use ghostty_vt_sys as sys;

/// The longest read, in cells to each side.
const LONGEST: usize = 8192;

/// A run of cells with no blank between them.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Run {
    /// A character a cell; a wide one is one.
    pub text: Vec<char>,
    /// The place asked for, in `text`.
    pub at: usize,
    places: Vec<(Point, bool)>,
}

impl Run {
    /// The cells of some of the characters.
    pub fn place(&self, text: std::ops::Range<usize>) -> Option<Selection> {
        if text.is_empty() {
            return None;
        }
        let (start, _) = *self.places.get(text.start)?;
        let (end, wide) = *self.places.get(text.end.checked_sub(1)?)?;
        Some(Selection::new(start, Point::new(end.col + u16::from(wide), end.row)))
    }
}

/// A character of a row, by the cell it begins in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Letter {
    pub col: u16,
    /// Of several code points the first; a space where nothing was written.
    pub char: char,
    /// It has the next cell too.
    pub wide: bool,
}

/// What stands in a row, to be gone through by character.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Written {
    /// Up to the last that isn't blank; all of them where the line goes on.
    pub letters: Vec<Letter>,
    /// The line goes on in the next row: it was broken and didn't end.
    pub wraps: bool,
}

enum Seen {
    Char(char, bool),
    /// The right half of a wide character.
    Tail,
    /// Left empty at a row's end: the wide character is on the next.
    Gap,
    /// Nothing, or what isn't read as text: hidden cells, a program's own
    /// links, and characters of several code points, which show more or less
    /// than the first of them says.
    Blank,
}

impl Terminal {
    /// The characters up to the blank on either side of a place. None on a
    /// blank, and when they go on for longer than anything a person reads.
    pub fn run_at(&self, at: Point) -> Option<Run> {
        let at = match self.seen(at) {
            Seen::Char(..) => at,
            Seen::Tail => Point::new(at.col.checked_sub(1)?, at.row),
            Seen::Gap | Seen::Blank => return None,
        };
        let Seen::Char(char, wide) = self.seen(at) else { return None };
        let cols = self.columns();
        let mut run = Run { text: vec![char], at: 0, places: vec![(at, wide)] };

        let mut place = at;
        for step in 0.. {
            place = match place.col {
                0 => match place.row.checked_sub(1) {
                    Some(row) if self.wraps(row) => Point::new(cols - 1, row),
                    _ => break,
                },
                col => Point::new(col - 1, place.row),
            };
            match self.seen(place) {
                Seen::Char(char, wide) => {
                    run.text.push(char);
                    run.places.push((place, wide));
                }
                Seen::Tail | Seen::Gap => {}
                Seen::Blank => break,
            }
            if step == LONGEST {
                return None;
            }
        }
        run.text.reverse();
        run.places.reverse();
        run.at = run.text.len() - 1;

        let mut place = at;
        for step in 0.. {
            place = if place.col + 1 < cols {
                Point::new(place.col + 1, place.row)
            } else if self.wraps(place.row) {
                Point::new(0, place.row + 1)
            } else {
                break;
            };
            match self.seen(place) {
                Seen::Char(char, wide) => {
                    run.text.push(char);
                    run.places.push((place, wide));
                }
                Seen::Tail | Seen::Gap => {}
                Seen::Blank => break,
            }
            if step == LONGEST {
                return None;
            }
        }
        Some(run)
    }

    /// What stands in one of the rows held; nothing in one that isn't there.
    pub fn written(&self, row: u32) -> Written {
        use sys::cell::{self, get as bits};
        let wraps = self.wraps(row);
        let mut letters = Vec::new();
        let Some(mut place) = self.grid(Point::new(0, row)) else { return Written::default() };
        for col in 0..self.columns() {
            place.x = col;
            let mut raw: sys::GhosttyCell = 0;
            // SAFETY: a reference just made, to another cell of the same row.
            if unsafe { sys::ghostty_grid_ref_cell(&raw const place, &raw mut raw) }
                != sys::GHOSTTY_SUCCESS
            {
                break;
            }
            let wide = match bits(raw, cell::WIDE) as i32 {
                sys::GHOSTTY_CELL_WIDE_SPACER_TAIL | sys::GHOSTTY_CELL_WIDE_SPACER_HEAD => continue,
                wide => wide == sys::GHOSTTY_CELL_WIDE_WIDE,
            };
            let has_text = matches!(
                bits(raw, cell::CONTENT_TAG) as i32,
                sys::GHOSTTY_CELL_CONTENT_CODEPOINT | sys::GHOSTTY_CELL_CONTENT_CODEPOINT_GRAPHEME
            );
            let char = has_text.then(|| char::from_u32(bits(raw, cell::CODEPOINT))).flatten();
            let char = char.filter(|it| *it != '\0').unwrap_or(' ');
            letters.push(Letter { col, char, wide });
        }
        if !wraps {
            let last = letters.iter().rposition(|it| !it.char.is_whitespace());
            letters.truncate(last.map_or(0, |last| last + 1));
        }
        Written { letters, wraps }
    }

    fn seen(&self, at: Point) -> Seen {
        use sys::cell::{self, get as bits};
        let Some(place) = self.grid(at) else { return Seen::Blank };
        let mut raw: sys::GhosttyCell = 0;
        // SAFETY: a reference just made.
        if unsafe { sys::ghostty_grid_ref_cell(&raw const place, &raw mut raw) }
            != sys::GHOSTTY_SUCCESS
        {
            return Seen::Blank;
        }
        let wide = match bits(raw, cell::WIDE) as i32 {
            sys::GHOSTTY_CELL_WIDE_SPACER_TAIL => return Seen::Tail,
            sys::GHOSTTY_CELL_WIDE_SPACER_HEAD => return Seen::Gap,
            wide => wide == sys::GHOSTTY_CELL_WIDE_WIDE,
        };
        if bits(raw, cell::CONTENT_TAG) as i32 != sys::GHOSTTY_CELL_CONTENT_CODEPOINT
            || bits(raw, cell::HYPERLINK) != 0
        {
            return Seen::Blank;
        }
        if bits(raw, cell::STYLE_ID) != 0 {
            let mut style =
                sys::GhosttyStyle { size: size_of::<sys::GhosttyStyle>(), ..Default::default() };
            // SAFETY: as above, and the sized struct it asks for.
            unsafe { sys::ghostty_grid_ref_style(&raw const place, &raw mut style) };
            if style.invisible {
                return Seen::Blank;
            }
        }
        match char::from_u32(bits(raw, cell::CODEPOINT)) {
            Some(char) if char != '\0' && !char.is_whitespace() => Seen::Char(char, wide),
            _ => Seen::Blank,
        }
    }

    /// Whether a row's text goes on in the next.
    pub(crate) fn wraps(&self, row: u32) -> bool {
        let Some(place) = self.grid(Point::new(0, row)) else { return false };
        let (mut raw, mut wraps): (sys::GhosttyRow, bool) = (0, false);
        // SAFETY: a reference just made, and the type the key takes.
        unsafe {
            sys::ghostty_grid_ref_row(&raw const place, &raw mut raw) == sys::GHOSTTY_SUCCESS
                && get(sys::ghostty_row_get, raw, keys::GHOSTTY_ROW_DATA_WRAP, &mut wraps)
                && wraps
        }
    }
}
