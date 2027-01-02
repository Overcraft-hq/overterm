use ghostty_vt::Letter;

use super::*;

/// Lines that are all written already; a wide character is one over 0x1100.
struct Lines {
    all: Vec<Rc<Written>>,
    cols: u16,
    rows: u32,
}

fn line(text: &str, wraps: bool) -> Rc<Written> {
    let mut col = 0;
    let letters = text.chars().map(|char| {
        let wide = char >= '\u{1100}';
        let letter = Letter { col, char, wide };
        col += if wide { 2 } else { 1 };
        letter
    });
    Rc::new(Written { letters: letters.collect(), wraps })
}

impl Lines {
    fn of(lines: &[impl AsRef<str>]) -> Self {
        // One that ends with a backslash goes on in the next.
        let all = lines.iter().map(|it| match it.as_ref().strip_suffix('\\') {
            Some(text) => line(text, true),
            None => line(it.as_ref(), false),
        });
        Self { all: all.collect(), cols: 40, rows: 5 }
    }

    fn numbered() -> Self {
        Self::of(&(0..100).map(|it| format!("line {it}")).collect::<Vec<_>>())
    }
}

impl Page for Lines {
    fn cols(&self) -> u16 {
        self.cols
    }

    fn rows(&self) -> u32 {
        self.rows
    }

    fn total(&self) -> u32 {
        self.rows.max(u32::try_from(self.all.len()).unwrap())
    }

    fn row(&mut self, row: u32) -> Rc<Written> {
        self.all.get(row as usize).cloned().unwrap_or_default()
    }
}

/// Presses what would be typed.
fn press(it: &mut Copying, keys: &str, page: &mut Lines) -> Outcome {
    let mut last = Outcome::Stayed;
    for key in keys.chars() {
        last = it.press(Key::typed(&key.to_string()).expect("a key"), page);
    }
    last
}

fn at(row: u32, col: u16) -> Point {
    Point::new(col, row)
}

fn cells(from: Point, to: Point) -> Option<Selection> {
    Some(Selection::new(from, to))
}

#[test]
fn keys_are_read_as_vims() {
    let stroke = |key: &'static str| {
        Key::of(&Stroke::from_gpui(&gpui::Keystroke::parse(key).unwrap(), false))
    };
    assert_eq!(stroke("h"), Some(Key::Left));
    assert_eq!(stroke("shift-w"), Some(Key::Word { big: true }));
    assert_eq!(stroke("shift-v"), Some(Key::SelectLines));
    assert_eq!(stroke("ctrl-u"), Some(Key::HalfUp));
    assert_eq!(stroke("ctrl-c"), Some(Key::Leave));
    assert_eq!(stroke("ctrl-["), Some(Key::Leave));
    assert_eq!(stroke("escape"), Some(Key::Leave));
    assert_eq!(stroke("enter"), Some(Key::Copy));
    assert_eq!(stroke("up"), Some(Key::Up));
    assert_eq!(stroke("4"), Some(Key::Digit(4)));
    // Others' keys: the menus', the terminal's copy, and what means nothing.
    assert_eq!(["cmd-k", "cmd-c", "ctrl-shift-c", "ctrl-v", "z", "f5"].map(stroke), [None; 6]);
    assert_eq!(Key::typed("٤"), None, "only these ten digits count");
    assert_eq!(Key::typed("gg"), None);
}

#[test]
fn it_moves_by_character_word_and_line() {
    let page = &mut Lines::of(&["ls -la foo_bar", "", "  second line"]);
    let it = &mut Copying::new(0, Some(at(0, 6)), page);
    assert_eq!(it.cursor, at(0, 6));
    press(it, "0", page);
    assert_eq!(it.cursor, at(0, 0));
    press(it, "w", page);
    assert_eq!(it.cursor, at(0, 3), "a sign is a word of its own");
    press(it, "w", page);
    assert_eq!(it.cursor, at(0, 4));
    press(it, "B", page);
    assert_eq!(it.cursor, at(0, 3));
    press(it, "We", page);
    assert_eq!(it.cursor, at(0, 13));
    press(it, "w", page);
    assert_eq!(it.cursor, at(2, 2), "over the empty line to the next word");
    press(it, "$k", page);
    assert_eq!(it.cursor, at(1, 0));
    press(it, "k", page);
    assert_eq!(it.cursor, at(0, 13), "$ keeps to the ends");
    press(it, "jj0^", page);
    assert_eq!(it.cursor, at(2, 2));
    press(it, "$w", page);
    assert_eq!(it.cursor, at(2, 12), "there is no next one");
    press(it, "99h99b", page);
    assert_eq!(it.cursor, at(0, 0));
}

#[test]
fn a_word_goes_over_the_end_of_a_row_that_goes_on() {
    let page = &mut Lines::of(&["one tw\\", "o three", "four"]);
    let it = &mut Copying::new(0, Some(at(0, 0)), page);
    press(it, "ww", page);
    assert_eq!(it.cursor, at(1, 2));
    press(it, "b", page);
    assert_eq!(it.cursor, at(0, 4));
    press(it, "e", page);
    assert_eq!(it.cursor, at(1, 0));
}

#[test]
fn a_wide_character_is_two_cells() {
    let page = &mut Lines::of(&["a日b本c"]);
    let it = &mut Copying::new(0, Some(at(0, 2)), page);
    assert_eq!((it.cursor, it.cursor_cells(page)), (at(0, 1), 1..3), "its second cell is still it");
    press(it, "l", page);
    assert_eq!((it.cursor, it.cursor_cells(page)), (at(0, 3), 3..4));
    press(it, "v3h", page);
    assert_eq!(it.cursor, at(0, 0));
    press(it, "ol", page);
    assert_eq!(it.selection(page), cells(at(0, 0), at(0, 5)), "the whole of its last one");
}

#[test]
fn counts_and_the_lines_above() {
    let page = &mut Lines::numbered();
    let it = &mut Copying::new(95, Some(at(99, 0)), page);
    press(it, "10k", page);
    assert_eq!((it.cursor.row, it.top), (89, 89), "scrolled by as little as shows it");
    press(it, "gg", page);
    assert_eq!((it.cursor.row, it.top), (0, 0));
    press(it, "G", page);
    assert_eq!((it.cursor.row, it.top), (99, 95));
    it.press(Key::HalfUp, page);
    assert_eq!((it.cursor.row, it.top), (97, 93));
    press(it, "H", page);
    assert_eq!(it.cursor.row, 93);
    press(it, "3H", page);
    assert_eq!(it.cursor.row, 95);
    press(it, "L", page);
    assert_eq!(it.cursor.row, 97);
    press(it, "M", page);
    assert_eq!(it.cursor.row, 95);
    it.press(Key::PageUp, page);
    assert_eq!((it.cursor.row, it.top), (92, 90));
    // At the end the cursor alone goes on.
    press(it, "G", page);
    press(it, "3k", page);
    it.press(Key::HalfDown, page);
    assert_eq!((it.cursor.row, it.top), (98, 95));
    press(it, "999999999999j", page);
    assert_eq!(it.cursor.row, 99);
}

#[test]
fn paragraphs_end_at_blank_lines() {
    let page = &mut Lines::of(&["a", "b", "", "", "c", "d", " ", "e"]);
    let it = &mut Copying::new(0, Some(at(0, 0)), page);
    let mut goes = |keys| {
        press(it, keys, page);
        it.cursor.row
    };
    assert_eq!([goes("}"), goes("}"), goes("}"), goes("{"), goes("2{")], [2, 6, 7, 6, 0]);
}

#[test]
fn it_selects_from_where_it_was() {
    let page = &mut Lines::of(&["one two", "three", "four five"]);
    let it = &mut Copying::new(0, Some(at(0, 4)), page);
    assert_eq!(press(it, "y", page), Outcome::Refused);
    assert!(it.said.as_ref().unwrap().contains("Nothing selected"));
    assert_eq!(press(it, "o", page), Outcome::Refused);
    assert_eq!(it.anchor, None);
    press(it, "vjj", page);
    let both = cells(at(0, 4), at(2, 4));
    // `three` is shorter: the column is kept over it.
    assert_eq!((it.selection(page), it.selected_rows()), (both, Some(3)));
    press(it, "o", page);
    assert_eq!((it.cursor, it.selection(page)), (at(0, 4), both), "only the end that moves");
    assert_eq!(press(it, "y", page), Outcome::Copies);
    press(it, "v", page);
    assert_eq!(it.selection(page), None, "again lets go");
    press(it, "vV", page);
    assert_eq!(it.selection(page), cells(at(0, 0), at(0, 39)), "the other one changes what");
}

#[test]
fn a_line_is_whole_though_it_goes_over_rows() {
    let page = &mut Lines::of(&["before", "0123456789\\", "abcdefghij\\", "end", "after"]);
    page.cols = 10;
    for row in 1..=3 {
        let it = &mut Copying::new(0, Some(at(row, 0)), page);
        press(it, "V", page);
        assert_eq!(it.selection(page), cells(at(1, 0), at(3, 9)), "from {row}");
    }
}

#[test]
fn the_pointer_selects_and_the_wheel_keeps_the_cursor_in_view() {
    let page = &mut Lines::numbered();
    let it = &mut Copying::new(95, None, page);
    assert_eq!(it.cursor, at(99, 0));
    it.point(at(96, 3), false, page);
    it.point(at(97, 1), true, page);
    assert_eq!(it.selection(page), cells(at(96, 3), at(97, 1)));
    it.point(at(96, 30), false, page);
    assert_eq!((it.anchor, it.cursor), (None, at(96, 6)));
    it.wheel(-10, page);
    assert_eq!((it.top, it.cursor), (85, at(89, 6)));
    it.wheel(500, page);
    assert_eq!((it.top, it.cursor), (95, at(95, 6)));
}

#[test]
fn a_text_is_found_both_ways_and_round() {
    let page = &mut Lines::numbered();
    let it = &mut Copying::new(95, None, page);
    assert_eq!(press(it, "n", page), Outcome::Refused);
    press(it, "?", page);
    it.type_text("nee\ndle");
    assert!(!it.is_exact());
    assert_eq!(it.typed(), Outcome::Looks { forward: false, times: 1 });
    assert_eq!((it.needle.as_str(), it.is_exact()), ("needle", false));
    let places = [at(10, 4), at(50, 0), at(50, 6)];
    let mut goes = |it: &mut Copying, key: &str| {
        let Outcome::Looks { forward, times } = press(it, key, page) else { panic!("{key}") };
        it.found(&places, forward, times, page);
        (it.cursor, it.said.clone())
    };
    let round = |from: &str| Some(format!("Went on from the {from}"));
    assert_eq!(goes(it, "n"), (at(50, 6), None));
    assert_eq!(goes(it, "n"), (at(50, 0), None));
    assert_eq!(goes(it, "n"), (at(10, 4), None));
    assert_eq!(goes(it, "n"), (at(50, 6), round("bottom")));
    assert_eq!(goes(it, "N"), (at(10, 4), round("top")));
    assert_eq!(goes(it, "2N"), (at(50, 6), None));
    it.found(&[it.cursor], true, 1, page);
    assert_eq!(it.said.as_deref(), Some("No other match"));
    let before = it.cursor;
    assert_eq!(it.found(&[], true, 1, page), Outcome::Refused);
    assert_eq!((it.cursor, it.said.as_deref()), (before, Some("No match for “needle”")));
}

#[test]
fn what_is_typed_can_be_taken_back() {
    let page = &mut Lines::numbered();
    let it = &mut Copying::new(95, None, page);
    press(it, "/", page);
    it.type_text("Ae\u{301}");
    it.delete_typed();
    assert_eq!(it.typing, Some(Typing { needle: "A".into(), forward: true }));
    it.typed();
    assert!(it.is_exact(), "a capital asks for its case");
    press(it, "/", page);
    assert_eq!(it.typed(), Outcome::Looks { forward: true, times: 1 }, "nothing is the last again");
    assert_eq!(it.needle, "A");
    press(it, "/", page);
    it.delete_typed();
    assert_eq!(it.typing, None);
}

#[test]
fn it_is_carried_with_its_lines_or_begins_again() {
    let page = &mut Lines::numbered();
    let it = &mut Copying::new(95, Some(at(97, 2)), page);
    press(it, "vk", page);
    it.carried(75, at(76, 2), Some(at(77, 2)), page);
    assert_eq!((it.top, it.selection(page)), (75, cells(at(76, 2), at(77, 2))));
    // Fewer rows show.
    page.rows = 2;
    it.carried(70, at(76, 2), Some(at(77, 2)), page);
    assert_eq!(it.top, 75);
    *page = Lines::of(&["prompt"]);
    it.lost(99, page);
    assert_eq!((it.top, it.cursor, it.anchor), (0, at(0, 0), None));
    assert!(it.said.is_some());
}
