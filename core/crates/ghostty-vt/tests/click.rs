//! Clicks at a shell's prompt.

mod common;

use common::{at, fed};
use ghostty_vt::Terminal;

const PROMPT: &str = "\x1b]133;A;cl=line\x07$ \x1b]133;B\x07";

/// The arrows a click is, as a number: to the left when negative.
fn moves(terminal: &mut Terminal, col: u16, row: u32) -> Option<isize> {
    let bytes = terminal.click_prompt(at(col, row))?;
    let text = String::from_utf8(bytes).expect("text");
    let (left, right) = (text.matches("\x1b[D").count(), text.matches("\x1b[C").count());
    assert_eq!(text.len(), (left + right) * 3, "{text:?}");
    assert!(left == 0 || right == 0);
    Some(right as isize - left as isize)
}

#[test]
fn a_click_on_what_is_typed_is_as_many_arrows() {
    let mut terminal = fed(20, 5, &format!("{PROMPT}hello"));
    assert_eq!(moves(&mut terminal, 4, 0), Some(-3));
    assert_eq!(moves(&mut terminal, 2, 0), Some(-5));
    // On the prompt: to the beginning. Past the end, it is there already.
    assert_eq!(moves(&mut terminal, 0, 0), Some(-5));
    assert_eq!(moves(&mut terminal, 15, 0), Some(0));
    assert_eq!(moves(&mut terminal, 3, 4), Some(0));
    terminal.feed(b"\x1b[3G");
    assert_eq!(moves(&mut terminal, 2, 0), Some(0));
    assert_eq!(moves(&mut terminal, 4, 0), Some(2));
    assert_eq!(moves(&mut terminal, 15, 0), Some(5));
    assert_eq!(moves(&mut terminal, 5, 1), Some(5));
    terminal.feed(b"\x1b[?1h");
    assert_eq!(terminal.click_prompt(at(4, 0)).unwrap(), b"\x1bOC\x1bOC");
}

#[test]
fn a_wide_character_is_one_and_so_is_one_with_marks() {
    // Five cells of wide ones, a joined accent, and one that didn't fit.
    let mut terminal = fed(10, 5, &format!("{PROMPT}a日本e\u{301}bc漢d"));
    assert_eq!(terminal.cursor(), at(3, 1));
    // From the end: d, the wide one on this row, then over the gap.
    assert_eq!(moves(&mut terminal, 0, 1), Some(-2));
    assert_eq!(moves(&mut terminal, 1, 1), Some(-2));
    assert_eq!(moves(&mut terminal, 7, 0), Some(-5));
    assert_eq!(moves(&mut terminal, 5, 0), Some(-6));
    assert_eq!(moves(&mut terminal, 6, 0), Some(-6));
    assert_eq!(moves(&mut terminal, 3, 0), Some(-7));
    terminal.feed(b"\x1b[1;4H");
    assert_eq!(moves(&mut terminal, 4, 0), Some(0));
    assert_eq!(moves(&mut terminal, 5, 0), Some(1));
    assert_eq!(moves(&mut terminal, 1, 1), Some(5));
    assert_eq!(moves(&mut terminal, 9, 1), Some(7));
}

#[test]
fn a_prompt_of_several_lines_is_all_the_prompt() {
    let prompt = "\x1b]133;A;cl=line\x07folder\r\n$ \x1b]133;B\x07";
    let mut terminal = fed(20, 6, &format!("out\r\n{prompt}abc"));
    assert_eq!(moves(&mut terminal, 1, 0), None);
    assert_eq!(moves(&mut terminal, 1, 1), Some(-3));
    assert_eq!(moves(&mut terminal, 3, 2), Some(-2));
    // A further line is one of its own, as with Ghostty: the arrows of some
    // shells don't leave it.
    let more = "\r\n\x1b]133;P;k=s\x07> \x1b]133;B\x07";
    terminal.feed(format!("{more}def").as_bytes());
    assert_eq!(moves(&mut terminal, 3, 3), Some(-2));
    assert_eq!(moves(&mut terminal, 3, 2), Some(-3));
    assert_eq!(moves(&mut terminal, 3, 4), Some(0));
}

#[test]
fn what_stands_at_the_right_is_no_place_to_go() {
    let right = "\x1b7\x1b[16G\x1b]133;P;k=r\x07main\x1b]133;B\x07\x1b8";
    let mut terminal = fed(20, 5, &format!("{PROMPT}{right}abc"));
    assert_eq!(moves(&mut terminal, 16, 0), None);
    assert_eq!(moves(&mut terminal, 10, 0), Some(0));
    assert_eq!(moves(&mut terminal, 2, 0), Some(-3));
}

#[test]
fn elsewhere_a_click_is_nothing() {
    // No shell that says it wants them.
    let mut plain = fed(20, 5, "\x1b]133;A\x07$ \x1b]133;B\x07hello");
    assert_eq!(moves(&mut plain, 3, 0), None);
    // While a command runs, and above a prompt that came after.
    let mut terminal = fed(20, 5, &format!("{PROMPT}ls\r\n\x1b]133;C\x07out\r\nput"));
    assert_eq!(moves(&mut terminal, 1, 1), None);
    terminal.feed(format!("\r\n\x1b]133;D\x07{PROMPT}ls").as_bytes());
    assert_eq!(moves(&mut terminal, 1, 1), None);
    assert_eq!(moves(&mut terminal, 2, 0), None);
    assert_eq!(moves(&mut terminal, 2, 3), Some(-2));
    terminal.feed(b"\x1b[?1049hother");
    assert_eq!(moves(&mut terminal, 2, 0), None);
    terminal.feed(b"\x1b[?1049l");
    assert_eq!(moves(&mut terminal, 2, 3), Some(-2));
}

#[test]
fn a_shell_that_takes_clicks_is_told_of_them() {
    let prompt = |events: u8| format!("\x1b]133;A;click_events={events}\x07$ \x1b]133;B\x07");
    let mut terminal = fed(20, 3, &format!("1\r\n2\r\n3\r\n{}hello", prompt(1)));
    assert_eq!(terminal.click_prompt(at(4, 3)).unwrap(), b"\x1b[<0;5;3M");
    assert_eq!(terminal.click_prompt(at(4, 1)), None);
    terminal.feed(format!("\r\n\x1b]133;C\x07\r\n{}hey\r\nyou", prompt(2)).as_bytes());
    let row = terminal.cursor().row;
    assert_eq!(terminal.click_prompt(at(0, row)).unwrap(), b"\x1b[<0;1;2M");
}
