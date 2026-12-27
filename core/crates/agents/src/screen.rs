//! A pane's text as its rows stand on the screen: out of their boxes, and with
//! the column where each had to end, for an agent breaks a long line by itself
//! and what it was has to be put together again.

use std::fmt;

use unicode_width::{UnicodeWidthChar, UnicodeWidthStr};

use crate::question::{self, Asks};
use crate::shown;

/// More rows than a screen has. What is asked is at its end.
const MOST_ROWS: usize = 200;

/// So many columns an agent may leave free on the right of what it draws.
const PADDING: usize = 3;

/// What a pane shows, from its first row to its last.
#[derive(Clone)]
pub struct Screen {
    pub(crate) rows: Vec<Row>,
    pub(crate) columns: usize,
}

#[derive(Clone, Default)]
pub(crate) struct Row {
    /// Without its boxes' sides and the space around it.
    pub text: String,
    /// The columns where the text begins, and after its last letter.
    pub start: usize,
    pub end: usize,
    /// The column that it couldn't pass: its box's side, or the pane's.
    pub edge: usize,
    /// The sides on its left.
    pub boxes: usize,
}

/// Without its text, which has passwords in it.
impl fmt::Debug for Screen {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        write!(f, "Screen({} rows, {} columns)", self.rows.len(), self.columns)
    }
}

impl Screen {
    /// `text` is a line a row, or a line for rows that the terminal itself broke;
    /// what ends each may be Windows'. `columns` is how wide the pane is.
    pub fn new(text: &str, columns: usize) -> Self {
        let lines: Vec<&str> = text.trim_end().split('\n').collect();
        let last = &lines[lines.len().saturating_sub(MOST_ROWS)..];
        Self { rows: last.iter().map(|line| Row::new(line, columns)).collect(), columns }
    }

    /// What an agent waits with on it.
    pub fn asks(&self) -> Asks {
        question::read(self)
    }

    /// The last lines that say something, `most` of them at most: what a card shows of
    /// an agent whose log isn't read. Without what is only drawn, and as it may be
    /// [`shown`].
    pub fn last_lines(&self, most: usize) -> Vec<String> {
        const LONGEST: usize = 160;
        let is_drawn = |it: char| it == ' ' || ('\u{2500}'..='\u{259f}').contains(&it);
        let says = |it: &usize| self.rows[*it].text.contains(char::is_alphanumeric);
        let mut last: Vec<usize> = (0..self.rows.len()).rev().filter(says).take(most).collect();
        last.reverse();
        let texts: Vec<String> =
            last.iter().map(|it| self.rows[*it].text.trim_matches(is_drawn).to_owned()).collect();
        let goes_on =
            |at: usize| last.get(at + 1) == Some(&(last[at] + 1)) && self.goes_on(last[at]);
        let cut = |line: String| match line.char_indices().nth(LONGEST) {
            Some(_) => line.chars().take(LONGEST - 1).chain(['…']).collect(),
            None => line,
        };
        shown::lines(&texts, goes_on).into_iter().map(cut).collect()
    }

    /// Whether the row under `row` goes on with what it says: `row` is full, so
    /// the next word had to go under it.
    pub(crate) fn goes_on(&self, row: usize) -> bool {
        let (Some(above), Some(below)) = (self.rows.get(row), self.rows.get(row + 1)) else {
            return false;
        };
        // Longer than the pane: the terminal broke it, and it is all here.
        let is_whole = above.end > self.columns;
        let is_text = |it: &Row| !it.is_blank() && !it.is_line();
        is_text(above)
            && is_text(below)
            && !is_whole
            && above.boxes == below.boxes
            && above.end + below.before_a_break() + PADDING > above.edge
    }

    /// The last row of what begins on `row`.
    pub(crate) fn last_of(&self, row: usize) -> usize {
        (row..self.rows.len()).find(|it| !self.goes_on(*it)).unwrap_or(row)
    }

    /// The rows from `first` to `last` as the one line that they were.
    pub(crate) fn joined(&self, first: usize, last: usize) -> String {
        let mut whole = String::new();
        for row in &self.rows[first..=last] {
            // Scripts written without spaces are broken between any two letters.
            let is_between = whole.chars().next_back().is_some_and(is_wide)
                && row.text.chars().next().is_some_and(is_wide);
            if !whole.is_empty() && !is_between {
                whole.push(' ');
            }
            whole.push_str(&row.text);
        }
        whole
    }
}

impl Row {
    fn new(line: &str, columns: usize) -> Self {
        const SIDES: [char; 3] = ['│', '┃', '║'];
        let line = line.replace('\u{a0}', " ");
        let (mut from, mut to) = (0, line.len());
        let (mut boxes, mut edge) = (0, columns);
        loop {
            let inner = &line[from..to];
            from += inner.len() - inner.trim_start().len();
            to = from + line[from..to].trim_end().len();
            let mut is_cut = false;
            if let Some(side) = line[from..to].chars().next().filter(|it| SIDES.contains(it)) {
                from += side.len_utf8();
                boxes += 1;
                is_cut = true;
            }
            if let Some(side) = line[from..to].chars().next_back().filter(|it| SIDES.contains(it)) {
                to -= side.len_utf8();
                edge = line[..to].width();
                is_cut = true;
            }
            if !is_cut {
                break;
            }
        }
        let text = line[from..to].to_owned();
        let start = line[..from].width();
        Self { end: start + text.width(), text, start, edge, boxes }
    }

    pub fn is_blank(&self) -> bool {
        self.text.is_empty()
    }

    /// A box's edge, or a line drawn across.
    pub fn is_line(&self) -> bool {
        const DRAWN: &str = "─━═╌╍┄┅┈┉╭╮╰╯┌┐└┘┏┓┗┛╔╗╚╝├┤┬┴┼";
        !self.is_blank() && self.text.chars().all(|it| DRAWN.contains(it) || it == ' ')
    }

    /// The columns up to where the row could be broken first.
    fn before_a_break(&self) -> usize {
        match self.text.chars().next() {
            Some(first) if is_wide(first) => 2,
            // And the space before it.
            _ => 1 + self.text.split(' ').next().unwrap_or_default().width(),
        }
    }
}

pub(crate) fn is_wide(letter: char) -> bool {
    letter.width() == Some(2)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(line: &str) -> (String, usize, usize, usize, usize) {
        let Row { text, start, end, edge, boxes } = Row::new(line, 80);
        (text, start, end, edge, boxes)
    }

    #[test]
    fn a_row_is_what_stands_in_its_boxes() {
        for (line, expected) in [
            ("", ("", 0, 0, 80, 0)),
            ("  plain  \r", ("plain", 2, 7, 80, 0)),
            ("│ one │", ("one", 2, 5, 6, 1)),
            ("│ │ two  │ │\r", ("two", 4, 7, 9, 2)),
            ("┃  open", ("open", 3, 7, 80, 1)),
            ("│", ("", 1, 1, 80, 1)),
            ("│\u{a0}❯\u{a0}1. Yes │", ("❯ 1. Yes", 2, 10, 11, 1)),
            // Two columns a letter, and none for what is put on one.
            ("│ 保存 │", ("保存", 2, 6, 7, 1)),
            ("e\u{301}te\u{301}", ("e\u{301}te\u{301}", 0, 3, 80, 0)),
        ] {
            let (text, start, end, edge, boxes) = row(line);
            assert_eq!((text.as_str(), start, end, edge, boxes), expected, "{line:?}");
        }
    }

    #[test]
    fn the_last_lines_are_what_is_said_there() {
        let screen = "\
╭──────────────────────────────╮
│ > fix the login test         │
╰──────────────────────────────╯

• Ran make test
  └ 12 passed

▌ Ask anything
────────────────────────────────
";
        let last = |text: &str, most| Screen::new(text, 80).last_lines(most);
        assert_eq!(last(screen, 3), ["• Ran make test", "12 passed", "Ask anything"]);
        assert_eq!(last(screen, 10)[0], "> fix the login test");
        assert!(last("\n\n───\n  \n", 4).is_empty());
        let long = last(&"a".repeat(300), 4);
        assert_eq!((long[0].chars().count(), long[0].ends_with("a…")), (160, true));
        assert_eq!(last("$ login --password\nmade-up-pw", 4), ["$ login --password", "••••••"]);
    }

    #[test]
    fn a_row_goes_on_when_the_next_word_had_no_room() {
        let goes_on = |text: &str, columns| Screen::new(text, columns).goes_on(0);
        assert!(goes_on("run the tests in the\nfolder", 24));
        assert!(!goes_on("run the tests\nfolder", 24), "there was room");
        assert!(!goes_on("run the tests in the\n\nfolder", 24));
        assert!(!goes_on("run the tests in the\n────", 24));
        assert!(!goes_on("────────────────────────\nfolder", 24));
        assert!(!goes_on("│ run the tests in the │\nfolder", 24), "out of its box");
        assert!(goes_on("│ run the tests in the │\n│ folder               │", 80));
        assert!(!goes_on("a line longer than the pane is wide\nfolder", 24), "the terminal's own");
        // A path that is longer than the row goes under it, and leaves much free.
        assert!(goes_on("in\n/repo/acme/apps/checkout", 25));
        // Without spaces each letter may be the last of its row.
        assert!(!goes_on("変更を保存\nしますか保存しますか保存", 24));
        assert!(goes_on("変更を保存しますか保存\nしますか", 24));
        let joined = |text: &str| Screen::new(text, 24).joined(0, 1);
        assert_eq!(joined("変更を保存しますか保存\nしますか"), "変更を保存しますか保存しますか");
        assert_eq!(joined("run the tests in the\nfolder"), "run the tests in the folder");
    }
}
