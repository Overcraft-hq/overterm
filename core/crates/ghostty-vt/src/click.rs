//! A click at the shell's prompt that moves the cursor there. A shell says it
//! wants them with the prompt's mark (OSC 133;A): `cl` for arrow keys as if
//! they had been typed, `click_events` for the click itself. The library reads
//! those and doesn't hand them on, so they are read here again. How far the
//! arrows go is counted as Ghostty counts it (`Screen.zig`, promptClickMove).
//!
//! And whether anything is typed there, which the same marks tell.

use crate::raw::get;
use crate::{Point, Terminal, keys};
use ghostty_vt_sys as sys;
use sys::cell::{self, get as bits};

/// What the shell at the prompt does with a click.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Wish {
    #[default]
    Nothing,
    Arrows,
    /// The click, its row counted from the screen's top.
    Click,
    /// The same, from the prompt's first row.
    ClickInPrompt,
}

/// The longest mark read when it comes in pieces.
const LONGEST: usize = 512;
/// The most cells looked at, and rows for a prompt's first.
const MOST: usize = 8192;

#[derive(Default)]
pub(crate) struct Clicks {
    wish: Wish,
    /// The end of the output so far: a mark may come in pieces.
    before: Vec<u8>,
}

impl Clicks {
    /// Output that was parsed; `prompted` when a prompt began in it.
    pub fn read(&mut self, bytes: &[u8], prompted: bool) {
        if prompted {
            self.before.extend_from_slice(bytes);
            // A mark that says nothing of clicks leaves it as it was.
            if let Some(wish) = marks(&self.before).filter_map(wish).last() {
                self.wish = wish;
            }
        } else {
            self.before.extend_from_slice(&bytes[bytes.len().saturating_sub(LONGEST)..]);
        }
        let over = self.before.len().saturating_sub(LONGEST);
        self.before.drain(..over);
    }
}

/// The options of every mark of a prompt that is whole.
fn marks(output: &[u8]) -> impl Iterator<Item = &[u8]> {
    const START: &[u8] = b"\x1b]133;";
    let starts = output.windows(START.len()).enumerate().filter(|(_, part)| *part == START);
    starts.filter_map(|(at, _)| {
        let rest = output[at + START.len()..].strip_prefix(b"A").or_else(|| {
            // The same, and the end of the command before it.
            output[at + START.len()..].strip_prefix(b"N")
        })?;
        let end = rest.iter().take(LONGEST).position(|byte| *byte < 0x20)?;
        Some(&rest[..end])
    })
}

fn wish(options: &[u8]) -> Option<Wish> {
    let value = |name: &[u8]| {
        let mut options = options.split(|byte| *byte == b';');
        options.find_map(|option| option.strip_prefix(name)?.strip_prefix(b"="))
    };
    match value(b"click_events") {
        Some(b"1") => return Some(Wish::Click),
        Some(b"2") => return Some(Wish::ClickInPrompt),
        _ => {}
    }
    // Along the line; in several; up and down too, in two ways. The last three
    // are done as the first, which any shell can follow.
    matches!(value(b"cl")?, b"line" | b"m" | b"v" | b"w").then_some(Wish::Arrows)
}

impl Terminal {
    /// What to write to the program for a click at `at`, on the screen that
    /// shows. None when it is nothing to the shell: it is not at its prompt or
    /// doesn't say it wants clicks, or the click is above the prompt or on
    /// what stands at the line's right.
    pub fn click_prompt(&mut self, at: Point) -> Option<Vec<u8>> {
        if self.clicks.wish == Wish::Nothing
            || self.modes().alternate_screen
            || !self.is_at_prompt()
        {
            return None;
        }
        let first = self.prompt_row()?;
        if at.row < first {
            return None;
        }
        let top = match self.clicks.wish {
            Wish::Nothing => return None,
            Wish::Arrows => {
                let (left, right) = self.moves(at)?;
                let application = self.modes().application_cursor;
                let arrow = |to: char| format!("\x1b{}{to}", if application { 'O' } else { '[' });
                return Some((arrow('D').repeat(left) + &arrow('C').repeat(right)).into_bytes());
            }
            Wish::Click => u32::try_from(self.scroll_position().first).unwrap_or(u32::MAX),
            Wish::ClickInPrompt => first,
        };
        let row = at.row.saturating_sub(top);
        Some(format!("\x1b[<0;{};{}M", u32::from(at.col) + 1, u64::from(row) + 1).into_bytes())
    }

    /// Whether the shell waits at its prompt with nothing typed there. That is by its
    /// marks alone: a shell that makes none is never said to wait, and one that was left
    /// without a mark, for another program, still is.
    pub fn is_at_empty_prompt(&mut self) -> bool {
        self.has_typed_line() == Some(false)
    }

    /// Whether something is typed at the prompt that the shell waits at. None where it waits
    /// at none, by the same marks.
    pub fn has_typed_line(&mut self) -> Option<bool> {
        // Typing begins once the whole prompt is there.
        if !self.state().typing || self.modes().alternate_screen || !self.is_at_prompt() {
            return None;
        }
        let first = self.prompt_row()?;
        // Below the cursor too, which may have been moved up in what is typed.
        let end = u32::try_from(self.scroll_position().total).unwrap_or(u32::MAX);
        let (cursor, cols) = (self.cursor(), self.columns());
        let is_there = |at: Point| {
            // zsh takes back what was typed by blanks over it, where something is shown
            // at the line's right: one after the cursor is no text.
            let is_before = (at.row, at.col) < (cursor.row, cursor.col);
            self.is_typed(at) && (is_before || self.cell(at).is_some_and(|it| !is_blank(it)))
        };
        Some((first..end).any(|row| (0..cols).any(|col| is_there(Point::new(col, row)))))
    }

    /// The first row of the prompt the cursor is at.
    fn prompt_row(&self) -> Option<u32> {
        let mut within = None;
        for row in (0..=self.cursor().row).rev().take(MOST) {
            match self.prompt_of(row) {
                sys::GHOSTTY_ROW_SEMANTIC_PROMPT => return Some(row),
                sys::GHOSTTY_ROW_SEMANTIC_PROMPT_CONTINUATION => within = Some(row),
                // Its first row went with the scrollback.
                _ if within.is_some() => return within,
                _ => {}
            }
        }
        within
    }

    /// How often left and right are to be pressed for the cursor to be at a
    /// place, or at the end of what is typed when that is past it. Only typed
    /// characters are counted: the shell goes from one to the next.
    fn moves(&mut self, at: Point) -> Option<(usize, usize)> {
        let cursor = self.cursor();
        // One place each, however wide; Ghostty counts a wide one twice.
        let at = match self.cell(at).map(|cell| bits(cell, cell::WIDE) as i32) {
            Some(sys::GHOSTTY_CELL_WIDE_SPACER_TAIL) => {
                Point::new(at.col.saturating_sub(1), at.row)
            }
            _ => at,
        };
        let after = (at.row, at.col) > (cursor.row, cursor.col);
        if after && self.content(at) == sys::GHOSTTY_CELL_SEMANTIC_PROMPT {
            return None;
        }
        let on_text = self.content(cursor) == sys::GHOSTTY_CELL_SEMANTIC_INPUT;
        if !self.state().typing && !on_text || at == cursor {
            return Some((0, 0));
        }
        let cols = self.columns();
        let (mut count, mut seen) = (0, 0);
        let mut row = cursor.row;
        loop {
            let mut col = if row != cursor.row {
                if after { 0 } else { cols }
            } else {
                cursor.col + u16::from(after)
            };
            while if after { col < cols } else { col > 0 } {
                let place = Point::new(if after { col } else { col - 1 }, row);
                col = if after { col + 1 } else { col - 1 };
                let typed = self.is_typed(place);
                count += usize::from(typed);
                seen += 1;
                if typed && place == at {
                    return Some(if after { (0, count) } else { (count, 0) });
                }
                if seen == MOST {
                    return Some((0, 0));
                }
            }
            if after {
                if !self.wraps(row) {
                    // Past the last character, if the cursor is before it.
                    return Some((0, count + usize::from(on_text)));
                }
                row += 1;
                if row > at.row
                    || self.prompt_of(row) != sys::GHOSTTY_ROW_SEMANTIC_PROMPT_CONTINUATION
                {
                    return Some((0, count));
                }
            } else {
                if row == at.row || row == 0 || !self.wraps(row - 1) {
                    return Some((count, 0));
                }
                row -= 1;
            }
        }
    }

    fn cell(&self, at: Point) -> Option<sys::GhosttyCell> {
        let place = self.grid(at)?;
        let mut raw: sys::GhosttyCell = 0;
        // SAFETY: a reference just made.
        let result = unsafe { sys::ghostty_grid_ref_cell(&raw const place, &raw mut raw) };
        (result == sys::GHOSTTY_SUCCESS).then_some(raw)
    }

    /// Whether a cell is output, a prompt or what was typed.
    fn content(&self, at: Point) -> i32 {
        self.cell(at).map_or(sys::GHOSTTY_CELL_SEMANTIC_OUTPUT, |cell| {
            bits(cell, cell::SEMANTIC_CONTENT) as i32
        })
    }

    /// Whether a character of what was typed begins in a cell.
    fn is_typed(&self, at: Point) -> bool {
        self.cell(at).is_some_and(|cell| {
            let wide = bits(cell, cell::WIDE) as i32;
            bits(cell, cell::SEMANTIC_CONTENT) as i32 == sys::GHOSTTY_CELL_SEMANTIC_INPUT
                && wide != sys::GHOSTTY_CELL_WIDE_SPACER_TAIL
                && wide != sys::GHOSTTY_CELL_WIDE_SPACER_HEAD
        })
    }

    fn prompt_of(&self, row: u32) -> sys::GhosttyRowSemanticPrompt {
        let mut kind = sys::GHOSTTY_ROW_SEMANTIC_NONE;
        let Some(place) = self.grid(Point::new(0, row)) else { return kind };
        let mut raw: sys::GhosttyRow = 0;
        // SAFETY: a reference just made, and the type the key takes.
        unsafe {
            if sys::ghostty_grid_ref_row(&raw const place, &raw mut raw) == sys::GHOSTTY_SUCCESS {
                get(sys::ghostty_row_get, raw, keys::GHOSTTY_ROW_DATA_SEMANTIC_PROMPT, &mut kind);
            }
        }
        kind
    }
}

/// A cell with nothing to see in it.
fn is_blank(cell: sys::GhosttyCell) -> bool {
    matches!(bits(cell, cell::CODEPOINT), 0 | 0x20)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_shells_wish_is_read_however_its_mark_is_cut() {
        let whole = b"text\x1b]133;D\x07\x1b]133;A;redraw=last;cl=line\x07$ ";
        for cut in 0..whole.len() {
            let mut clicks = Clicks::default();
            let ends = cut > whole.len() - 3;
            clicks.read(&whole[..cut], ends);
            clicks.read(&whole[cut..], !ends);
            assert_eq!(clicks.wish, Wish::Arrows, "{cut}");
            assert!(clicks.before.len() <= LONGEST);
        }
    }

    #[test]
    fn the_last_mark_that_says_something_counts() {
        let mut clicks = Clicks::default();
        let mut read = |text: &str| {
            clicks.read(text.as_bytes(), true);
            clicks.wish
        };
        assert_eq!(read("\x1b]133;A\x07"), Wish::Nothing);
        assert_eq!(read("\x1b]133;A;cl=fast\x07"), Wish::Nothing);
        assert_eq!(read("\x1b]133;A;cl=m;click_events=1\x1b\\"), Wish::Click);
        assert_eq!(read("\x1b]133;A;aid=3\x07"), Wish::Click);
        assert_eq!(read("\x1b]133;N;click_events=2\x07"), Wish::ClickInPrompt);
        assert_eq!(read("\x1b]133;A;click_events=0;cl=w\x07"), Wish::Arrows);
        assert_eq!(read("\x1b]133;B;click_events=1\x07"), Wish::Arrows);
    }
}
