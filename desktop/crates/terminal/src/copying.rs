//! Copy mode without a pane: a cursor moved over the lines held by keys that are vim's,
//! what it selects, and where the view goes with it. What the pane adds is in
//! `pane::copy_mode`: the terminal keeps the places, draws the selection and finds text.

use std::rc::Rc;

use ghostty_vt::{Key as Pressed, Modifiers, Point, Selection, Written};

use crate::keys::Stroke;

/// The lines it goes over.
pub trait Page {
    fn cols(&self) -> u16;
    /// How many show at once.
    fn rows(&self) -> u32;
    /// How many there are.
    fn total(&self) -> u32;
    fn row(&mut self, row: u32) -> Rc<Written>;
}

/// What a key says. A word that is `big` ends only at a blank.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Key {
    Left,
    Right,
    Up,
    Down,
    Word {
        big: bool,
    },
    Back {
        big: bool,
    },
    End {
        big: bool,
    },
    LineStart,
    LineText,
    LineEnd,
    /// Twice: the first line.
    G,
    Bottom,
    ViewTop,
    ViewMiddle,
    ViewBottom,
    HalfUp,
    HalfDown,
    PageUp,
    PageDown,
    ParagraphUp,
    ParagraphDown,
    Select,
    SelectLines,
    SwapEnds,
    Search {
        forward: bool,
    },
    Next,
    Previous,
    Digit(u32),
    Copy,
    Leave,
}

impl Key {
    /// By what it types, so that it follows the layout; the arrows and their like by what
    /// they are. None for one that means nothing here, or is another's: with Command, with
    /// Control and Shift, and off a Mac with Alt.
    pub fn of(stroke: &Stroke) -> Option<Self> {
        let held = |it| stroke.modifiers.contains(it);
        if held(Modifiers::SUPER) || (held(Modifiers::ALT) && !cfg!(target_os = "macos")) {
            return None;
        }
        if held(Modifiers::CONTROL) {
            if held(Modifiers::SHIFT) || held(Modifiers::ALT) {
                return None;
            }
            return match stroke.unshifted? {
                'u' => Some(Self::HalfUp),
                'd' => Some(Self::HalfDown),
                'b' => Some(Self::PageUp),
                'f' => Some(Self::PageDown),
                'c' | '[' => Some(Self::Leave),
                _ => None,
            };
        }
        Some(match stroke.key {
            Pressed::ArrowLeft => Self::Left,
            Pressed::ArrowRight => Self::Right,
            Pressed::ArrowUp => Self::Up,
            Pressed::ArrowDown => Self::Down,
            Pressed::Home => Self::LineStart,
            Pressed::End => Self::LineEnd,
            Pressed::PageUp => Self::PageUp,
            Pressed::PageDown => Self::PageDown,
            Pressed::Enter | Pressed::NumpadEnter => Self::Copy,
            Pressed::Escape => Self::Leave,
            _ => return Self::typed(&stroke.text),
        })
    }

    /// What was typed some other way than by a key alone: AltGr, or an accent's key twice.
    pub fn typed(text: &str) -> Option<Self> {
        let mut chars = text.chars();
        let char = chars.next().filter(|_| chars.next().is_none())?;
        Some(match char {
            'h' => Self::Left,
            'l' => Self::Right,
            'k' => Self::Up,
            'j' => Self::Down,
            'w' | 'W' => Self::Word { big: char == 'W' },
            'b' | 'B' => Self::Back { big: char == 'B' },
            'e' | 'E' => Self::End { big: char == 'E' },
            '^' => Self::LineText,
            '$' => Self::LineEnd,
            'g' => Self::G,
            'G' => Self::Bottom,
            'H' => Self::ViewTop,
            'M' => Self::ViewMiddle,
            'L' => Self::ViewBottom,
            '{' => Self::ParagraphUp,
            '}' => Self::ParagraphDown,
            'v' | ' ' => Self::Select,
            'V' => Self::SelectLines,
            'o' => Self::SwapEnds,
            '/' | '?' => Self::Search { forward: char == '/' },
            'n' => Self::Next,
            'N' => Self::Previous,
            'y' => Self::Copy,
            'q' => Self::Leave,
            _ => Self::Digit(char.to_digit(10)?),
        })
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Selecting {
    Characters,
    Lines,
}

/// What came of a key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Stayed,
    /// There was nothing to do it to. What is said has why, if there is anything to say.
    Refused,
    /// What is selected is to be copied, and the mode left.
    Copies,
    Leaves,
    /// The text is to be looked for, and [`Copying::found`] told of it.
    Looks {
        forward: bool,
        times: u32,
    },
}

/// A text being typed, to be looked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Typing {
    pub needle: String,
    pub forward: bool,
}

/// More than any count that is meant.
const MOST: u32 = 100_000;

#[derive(Debug, Default)]
pub struct Copying {
    /// On the cell its character begins in.
    pub cursor: Point,
    /// Where the selection began, while there is one.
    pub anchor: Option<Point>,
    kind: Option<Selecting>,
    /// The first line in view.
    pub top: u32,
    /// The column that up and down keep to, over shorter lines.
    wanted: Option<u16>,
    count: u32,
    g: bool,
    pub typing: Option<Typing>,
    /// What was looked for last.
    pub needle: String,
    forward: bool,
    /// A word on what just happened, until the next key.
    pub said: Option<String>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Blank,
    Word,
    Sign,
}

fn kind(char: char, big: bool) -> Kind {
    match char {
        _ if char.is_whitespace() => Kind::Blank,
        _ if big || char.is_alphanumeric() || char == '_' => Kind::Word,
        _ => Kind::Sign,
    }
}

/// A character by its line and its place there. One past the last is the blank that a
/// line's end is.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Spot {
    row: u32,
    index: usize,
}

/// The character a column falls on; past the end the last.
fn index_at(row: &Written, col: u16) -> Option<usize> {
    row.letters.partition_point(|it| it.col <= col).checked_sub(1)
}

fn is_blank(row: &Written) -> bool {
    row.letters.iter().all(|it| it.char.is_whitespace())
}

fn last(page: &impl Page) -> u32 {
    page.total().saturating_sub(1)
}

impl Copying {
    /// `at` is where to begin; none for the last line in view that has anything on it.
    pub fn new(top: u32, at: Option<Point>, page: &mut impl Page) -> Self {
        let mut it = Self { top, ..Self::default() };
        let at = at.unwrap_or_else(|| Point::new(0, it.last_written(page)));
        it.place(at, page);
        it
    }

    pub fn press(&mut self, key: Key, page: &mut impl Page) -> Outcome {
        self.said = None;
        if let Key::Digit(digit) = key {
            self.g = false;
            if digit > 0 || self.count > 0 {
                self.count = (self.count * 10 + digit).min(MOST);
            } else {
                self.go(Point::new(0, self.cursor.row), page);
            }
            return Outcome::Stayed;
        }
        let count = std::mem::take(&mut self.count);
        let times = count.max(1);
        let is_second = std::mem::take(&mut self.g) && key == Key::G;
        let Point { row, .. } = self.cursor;
        let (rows, half) = (page.rows(), (page.rows() / 2).max(1));
        let full = rows.saturating_sub(2).max(1);
        match key {
            Key::Digit(_) => {}
            Key::Left => self.along(-i64::from(times), page),
            Key::Right => self.along(times.into(), page),
            Key::Up => self.over(-i64::from(times), page),
            Key::Down => self.over(times.into(), page),
            Key::Word { big } => self.again(times, page, |at, page| word_after(at, big, page)),
            Key::Back { big } => self.again(times, page, |at, page| word_before(at, big, page)),
            Key::End { big } => self.again(times, page, |at, page| word_end(at, big, page)),
            Key::LineStart => self.go(Point::new(0, row), page),
            Key::LineText => {
                let text = page.row(row);
                let first = text.letters.iter().find(|it| !it.char.is_whitespace());
                self.go(Point::new(first.map_or(0, |it| it.col), row), page);
            }
            Key::LineEnd => {
                self.go(Point::new(u16::MAX, row), page);
                // Up and down keep to the ends from here.
                self.wanted = Some(u16::MAX);
            }
            Key::G if !is_second => self.g = true,
            Key::G => self.go(Point::default(), page),
            Key::Bottom => {
                self.show(last(page), page);
                let row = self.last_written(page);
                self.place(Point::new(0, row), page);
            }
            Key::ViewTop => {
                let down = count.saturating_sub(1).min(rows.saturating_sub(1));
                self.place(Point::new(0, self.top + down), page);
            }
            Key::ViewMiddle => {
                let row = self.top + (self.last_written(page) - self.top) / 2;
                self.place(Point::new(0, row), page);
            }
            Key::ViewBottom => {
                let row = self.last_written(page);
                self.place(Point::new(0, row), page);
            }
            Key::HalfUp => self.scroll(-i64::from(times) * i64::from(half), page),
            Key::HalfDown => self.scroll(i64::from(times) * i64::from(half), page),
            Key::PageUp => self.scroll(-i64::from(times) * i64::from(full), page),
            Key::PageDown => self.scroll(i64::from(times) * i64::from(full), page),
            Key::ParagraphUp => self.again(times, page, |at, page| blank_row(at, false, page)),
            Key::ParagraphDown => self.again(times, page, |at, page| blank_row(at, true, page)),
            Key::Select => self.select(Selecting::Characters),
            Key::SelectLines => self.select(Selecting::Lines),
            Key::SwapEnds => {
                let Some(anchor) = self.anchor.replace(self.cursor) else {
                    self.anchor = None;
                    return Outcome::Refused;
                };
                self.go(anchor, page);
            }
            Key::Search { forward } => {
                self.typing = Some(Typing { needle: String::new(), forward });
            }
            Key::Next => return self.looks(self.forward, times),
            Key::Previous => return self.looks(!self.forward, times),
            Key::Copy if self.anchor.is_none() => {
                self.said = Some("Nothing selected: v selects, V whole lines".into());
                return Outcome::Refused;
            }
            Key::Copy => return Outcome::Copies,
            Key::Leave => return Outcome::Leaves,
        }
        Outcome::Stayed
    }

    // The pointer.

    /// It is pressed on a cell, or held and moved there.
    pub fn point(&mut self, at: Point, held: bool, page: &mut impl Page) {
        self.said = None;
        if !held {
            (self.anchor, self.kind) = (None, None);
        } else if self.anchor.is_none() {
            (self.anchor, self.kind) = (Some(self.cursor), Some(Selecting::Characters));
        }
        self.place(at, page);
    }

    /// Words or lines taken whole by it.
    pub fn take(&mut self, (from, to): (Point, Point), kind: Selecting, page: &mut impl Page) {
        self.said = None;
        self.place(to, page);
        (self.anchor, self.kind) = (Some(from), Some(kind));
    }

    /// The view moves, and the cursor only to stay in it.
    pub fn wheel(&mut self, lines: i64, page: &mut impl Page) {
        let wanted = self.wanted.unwrap_or(self.cursor.col);
        let most = page.total().saturating_sub(page.rows());
        self.top = moved(self.top, lines, 0, most);
        let row = self.cursor.row.clamp(self.top, self.top + page.rows().saturating_sub(1));
        if row != self.cursor.row {
            self.place(Point::new(wanted, row), page);
            self.wanted = Some(wanted);
        }
    }

    // Looking for a text.

    pub fn type_text(&mut self, text: &str) {
        if let Some(typing) = &mut self.typing {
            self.said = None;
            typing.needle.extend(text.chars().filter(|it| !it.is_control()));
        }
    }

    /// The last character again; with none left it isn't typed any more.
    pub fn delete_typed(&mut self) {
        use unicode_segmentation::UnicodeSegmentation as _;
        let Some(typing) = &mut self.typing else { return };
        match typing.needle.grapheme_indices(true).next_back().map(|it| it.0) {
            Some(at) => typing.needle.truncate(at),
            None => self.typing = None,
        }
    }

    /// Return: what was typed is looked for, and where that is nothing, the last again.
    pub fn typed(&mut self) -> Outcome {
        let Some(typing) = self.typing.take() else { return Outcome::Refused };
        if !typing.needle.is_empty() {
            self.needle = typing.needle;
        }
        self.forward = typing.forward;
        self.looks(typing.forward, 1)
    }

    fn looks(&mut self, forward: bool, times: u32) -> Outcome {
        if self.needle.is_empty() {
            self.said = Some("Nothing searched for yet: / searches".into());
            return Outcome::Refused;
        }
        Outcome::Looks { forward, times }
    }

    /// As vim's `smartcase`: a capital asks for its case.
    pub fn is_exact(&self) -> bool {
        self.needle.chars().any(char::is_uppercase)
    }

    /// Goes to one of the places where the text begins, the oldest first.
    pub fn found(
        &mut self,
        places: &[Point],
        forward: bool,
        times: u32,
        page: &mut impl Page,
    ) -> Outcome {
        let (Some(first), Some(last)) = (places.first(), places.last()) else {
            self.said = Some(format!("No match for “{}”", self.needle));
            return Outcome::Refused;
        };
        let start = self.cursor;
        let mut at = start;
        self.said = None;
        for _ in 0..times {
            let next = match forward {
                true => places.get(places.partition_point(|it| *it <= at)),
                false => places.partition_point(|it| *it < at).checked_sub(1).map(|it| &places[it]),
            };
            at = *next.unwrap_or_else(|| {
                let end = if forward { "top" } else { "bottom" };
                self.said = Some(format!("Went on from the {end}"));
                if forward { first } else { last }
            });
        }
        self.go(at, page);
        if at == start {
            self.said = Some("No other match".into());
        }
        Outcome::Stayed
    }

    // What is selected.

    /// Its cells, with a whole character at its end. Whole lines are those the program
    /// printed, however many rows they have.
    pub fn selection(&self, page: &mut impl Page) -> Option<Selection> {
        let anchor = self.anchor?;
        let (from, to) = (anchor.min(self.cursor), anchor.max(self.cursor));
        if self.kind == Some(Selecting::Lines) {
            let (mut first, mut end) = (from.row, to.row);
            while first > 0 && page.row(first - 1).wraps {
                first -= 1;
            }
            while end < last(page) && page.row(end).wraps {
                end += 1;
            }
            let right = page.cols().saturating_sub(1);
            return Some(Selection::new(Point::new(0, first), Point::new(right, end)));
        }
        let cells = self.cells_at(to, page);
        Some(Selection::new(from, Point::new(cells.end.max(to.col + 1) - 1, to.row)))
    }

    /// The rows from one end to the other.
    pub fn selected_rows(&self) -> Option<u32> {
        Some(self.anchor?.row.abs_diff(self.cursor.row) + 1)
    }

    /// The cells that the cursor covers.
    pub fn cursor_cells(&self, page: &mut impl Page) -> std::ops::Range<u16> {
        self.cells_at(self.cursor, page)
    }

    fn cells_at(&self, at: Point, page: &mut impl Page) -> std::ops::Range<u16> {
        let row = page.row(at.row);
        match index_at(&row, at.col).map(|it| row.letters[it]) {
            Some(it) if at.col <= it.col + 1 => it.col..it.col + if it.wide { 2 } else { 1 },
            _ => at.col..at.col + 1,
        }
    }

    fn select(&mut self, kind: Selecting) {
        if self.kind == Some(kind) {
            (self.anchor, self.kind) = (None, None);
        } else {
            self.anchor = self.anchor.or(Some(self.cursor));
            self.kind = Some(kind);
        }
    }

    // The terminal went on meanwhile.

    /// Its lines have other numbers, or the view another size: where everything is now.
    pub fn carried(
        &mut self,
        top: u32,
        cursor: Point,
        anchor: Option<Point>,
        page: &mut impl Page,
    ) {
        self.top = top.min(page.total().saturating_sub(page.rows()));
        self.cursor = cursor;
        self.anchor = anchor;
        self.show(cursor.row, page);
    }

    /// Its line is gone, and it begins again in what is there.
    pub fn lost(&mut self, top: u32, page: &mut impl Page) {
        (self.anchor, self.kind) = (None, None);
        (self.count, self.g) = (0, false);
        self.top = top.min(page.total().saturating_sub(page.rows()));
        let row = self.last_written(page);
        self.place(Point::new(0, row), page);
        self.said = Some("The lines you were on are gone from the pane".into());
    }

    // Moving.

    /// The last line in view with anything on it: below a prompt a screen is empty.
    fn last_written(&self, page: &mut impl Page) -> u32 {
        let end = (self.top + page.rows()).min(page.total());
        (self.top..end).rev().find(|it| !is_blank(&page.row(*it))).unwrap_or(self.top)
    }

    /// The view so that a line is in it, by as little as does that.
    fn show(&mut self, row: u32, page: &impl Page) {
        let rows = page.rows().max(1);
        self.top = self.top.clamp((row + 1).saturating_sub(rows), row);
    }

    /// On the character there, in the view as it is.
    fn place(&mut self, at: Point, page: &mut impl Page) {
        let row = page.row(at.row);
        let col = index_at(&row, at.col).map_or(0, |it| row.letters[it].col);
        self.cursor = Point::new(col, at.row);
        self.wanted = None;
    }

    fn go(&mut self, at: Point, page: &mut impl Page) {
        self.show(at.row, page);
        self.place(at, page);
    }

    fn along(&mut self, by: i64, page: &mut impl Page) {
        let row = page.row(self.cursor.row);
        let Some(index) = index_at(&row, self.cursor.col) else { return };
        let most = u32::try_from(row.letters.len() - 1).unwrap_or(u32::MAX);
        let to = moved(u32::try_from(index).unwrap_or(0), by, 0, most);
        self.go(Point::new(row.letters[to as usize].col, self.cursor.row), page);
    }

    fn over(&mut self, by: i64, page: &mut impl Page) {
        let wanted = self.wanted.unwrap_or(self.cursor.col);
        self.go(Point::new(wanted, moved(self.cursor.row, by, 0, last(page))), page);
        self.wanted = Some(wanted);
    }

    /// The view, and the cursor with it. With nowhere left to scroll to, the cursor alone.
    fn scroll(&mut self, by: i64, page: &mut impl Page) {
        let wanted = self.wanted.unwrap_or(self.cursor.col);
        let (line, before) = (self.cursor.row - self.top, self.top);
        self.top = moved(self.top, by, 0, page.total().saturating_sub(page.rows()));
        let row = if self.top == before {
            let most = self.last_written(page).max(self.cursor.row);
            moved(self.cursor.row, by, self.top, most)
        } else {
            self.top + line
        };
        self.place(Point::new(wanted, row), page);
        self.wanted = Some(wanted);
    }

    fn again<P: Page>(&mut self, times: u32, page: &mut P, step: impl Fn(Point, &mut P) -> Point) {
        let mut at = self.cursor;
        for _ in 0..times {
            let next = step(at, page);
            if next == at {
                break;
            }
            at = next;
        }
        self.go(at, page);
    }
}

fn moved(from: u32, by: i64, least: u32, most: u32) -> u32 {
    let to = (i64::from(from) + by).clamp(least.into(), i64::from(most.max(least)));
    u32::try_from(to).unwrap_or(from)
}

/// The next blank line with something before it.
fn blank_row(from: Point, down: bool, page: &mut impl Page) -> Point {
    let end = if down { last(page) } else { 0 };
    let mut was_blank = is_blank(&page.row(from.row));
    let mut row = from.row;
    while row != end {
        row = if down { row + 1 } else { row - 1 };
        let is_blank = is_blank(&page.row(row));
        if is_blank && !was_blank {
            break;
        }
        was_blank = is_blank;
    }
    Point::new(0, row)
}

// Words.

fn spot(at: Point, page: &mut impl Page) -> Spot {
    Spot { row: at.row, index: index_at(&page.row(at.row), at.col).unwrap_or(0) }
}

fn point(at: Spot, page: &mut impl Page) -> Point {
    let row = page.row(at.row);
    let letter = row.letters.get(at.index).or(row.letters.last());
    Point::new(letter.map_or(0, |it| it.col), at.row)
}

fn kind_at(at: Spot, big: bool, page: &mut impl Page) -> Kind {
    page.row(at.row).letters.get(at.index).map_or(Kind::Blank, |it| kind(it.char, big))
}

fn after(at: Spot, page: &mut impl Page) -> Option<Spot> {
    let row = page.row(at.row);
    let next = at.index + 1;
    // The blank that a line's end is, unless it goes on in the next row.
    if next < row.letters.len() || (next == row.letters.len() && !row.wraps) {
        return Some(Spot { index: next, ..at });
    }
    (at.row < last(page)).then(|| Spot { row: at.row + 1, index: 0 })
}

fn before(at: Spot, page: &mut impl Page) -> Option<Spot> {
    if let Some(index) = at.index.checked_sub(1) {
        return Some(Spot { index, ..at });
    }
    let row = at.row.checked_sub(1)?;
    let above = page.row(row);
    let length = above.letters.len();
    Some(Spot { row, index: if above.wraps { length.saturating_sub(1) } else { length } })
}

fn word_after(from: Point, big: bool, page: &mut impl Page) -> Point {
    let mut at = spot(from, page);
    let was = kind_at(at, big, page);
    let mut is_past = was == Kind::Blank;
    loop {
        let now = kind_at(at, big, page);
        is_past |= now != was;
        if is_past && now != Kind::Blank {
            return point(at, page);
        }
        let Some(next) = after(at, page) else { return from };
        at = next;
    }
}

fn word_before(from: Point, big: bool, page: &mut impl Page) -> Point {
    let start = spot(from, page);
    let Some(mut at) = before(start, page) else { return from };
    while kind_at(at, big, page) == Kind::Blank {
        let Some(next) = before(at, page) else { return Point::default() };
        at = next;
    }
    let of = kind_at(at, big, page);
    while let Some(next) = before(at, page).filter(|it| kind_at(*it, big, page) == of) {
        at = next;
    }
    point(at, page)
}

fn word_end(from: Point, big: bool, page: &mut impl Page) -> Point {
    let start = spot(from, page);
    let Some(mut at) = after(start, page) else { return from };
    while kind_at(at, big, page) == Kind::Blank {
        let Some(next) = after(at, page) else { return from };
        at = next;
    }
    let of = kind_at(at, big, page);
    while let Some(next) = after(at, page).filter(|it| kind_at(*it, big, page) == of) {
        at = next;
    }
    point(at, page)
}

#[cfg(test)]
mod tests;
