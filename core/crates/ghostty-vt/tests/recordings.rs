//! What real programs wrote, against what Ghostty's whole surface makes of it.
//!
//! `recordings/*.rec` is the output of vim, less, top, git, a screen drawn like
//! an agent's and one of wide letters (`recordings/record.py`). `*.surface` is
//! what the surface today's app is built on had after each, and again once it
//! was narrower: its text, the same with its styles, its answers to a list of
//! questions, and how many lines it held (`recordings/surface.swift`).
//!
//! Not compared: links and images, a background of the blanks at a line's end
//! where it goes on in another row, shell integration, and anything of how it
//! is drawn. The styles are read by the library itself from what the surface
//! wrote, so what both would get wrong is not seen either.

mod common;

use ghostty_vt::{CellWidth, Options, Rgb, Size, Terminal};
use std::path::PathBuf;

/// Those of `surface.swift`.
fn questions() -> String {
    let modes = [
        1, 5, 6, 7, 9, 12, 25, 45, 47, 66, 69, 1000, 1002, 1003, 1004, 1005, 1006, 1007, 1015,
        1016, 1035, 1036, 1039, 1045, 1047, 1048, 1049, 2004, 2026, 2027, 2031, 2048,
    ];
    let modes: String = modes.iter().map(|mode| format!("\x1b[?{mode}$p")).collect();
    let first = "\x1b[6n\x1b[?6n\x1bP$qm\x1b\\\x1bP$q q\x1b\\\x1bP$qr\x1b\\\x1b[?u";
    format!("{first}{modes}\x1b[4$p\x1b[20$p\x1b[18t\x1b[c\x1b[?9999$p")
}

/// The surface at one size.
struct Reference {
    size: (u16, u16),
    lines: u64,
    answers: String,
    plain: String,
    styled: Vec<u8>,
}

fn references(mut file: &[u8]) -> Vec<Reference> {
    fn line<'a>(file: &mut &'a [u8]) -> Vec<&'a str> {
        let end = file.iter().position(|byte| *byte == b'\n').expect("a line");
        let line = std::str::from_utf8(&file[..end]).expect("text");
        *file = &file[end + 1..];
        line.split(' ').collect()
    }
    fn section(file: &mut &[u8], name: &str) -> Vec<u8> {
        let head = line(file);
        assert_eq!(head[..2], ["==", name]);
        let length: usize = head[2].parse().expect("a length");
        let section = file[..length].to_vec();
        *file = &file[length + 1..];
        section
    }
    let text = |bytes| String::from_utf8(bytes).expect("text");
    let mut all = Vec::new();
    while !file.is_empty() {
        let head = line(&mut file);
        let (cols, rows) = head[2].split_once('x').expect("a size");
        all.push(Reference {
            size: (cols.parse().expect("columns"), rows.parse().expect("rows")),
            lines: head[4].parse().expect("lines"),
            answers: text(section(&mut file, "answers")),
            plain: text(section(&mut file, "plain")),
            styled: section(&mut file, "vt"),
        });
    }
    all
}

/// As the app's settings have it when nobody changed them.
fn terminal((cols, rows): (u16, u16)) -> Terminal {
    let mut options: Options = common::options(cols, rows);
    options.colors.background = Rgb::new(0x28, 0x2c, 0x34);
    options.scrollback_lines = usize::MAX;
    options.terminfo = "xterm-ghostty".into();
    Terminal::new(&options).expect("made")
}

/// The dump's rows, each with what is said of it, without their numbers. Not
/// whether one goes on in the next: the text compared says that. A line's last
/// blanks aren't in the surface's file with styles even when they have a
/// background, so a row of nothing else that a line goes on in is left out.
fn rows(dump: &str) -> Vec<String> {
    let mut rows: Vec<String> = Vec::new();
    let mut goes_on = false;
    let mut left_out = false;
    for line in dump.lines().skip(2) {
        if line.starts_with("      ") {
            if !left_out {
                let row = rows.last_mut().expect("a row");
                row.push('\n');
                row.push_str(line);
            }
            continue;
        }
        let letters = line.trim_start().split_once(' ').expect("a row").1;
        let row = letters.strip_suffix('+');
        let blank = |row: &str| row.trim_matches('"').trim_matches(' ').is_empty();
        left_out = goes_on && blank(row.unwrap_or(letters));
        goes_on = row.is_some();
        if !left_out {
            rows.push(row.unwrap_or(letters).to_owned());
        }
    }
    // Nor does either say anything of empty rows at the end.
    while rows.last().is_some_and(|row| row == "\"\"") {
        rows.pop();
    }
    rows
}

/// The dump's text, wrapped rows joined.
fn text(terminal: &mut Terminal) -> String {
    let mut text = String::new();
    let total = terminal.scroll_position().total;
    let mut at = 0;
    while at < total {
        terminal.scroll(ghostty_vt::Scroll::To(at));
        let frame = terminal.frame();
        let skip = usize::try_from(at - frame.scroll.first).expect("few");
        for row in &frame.rows[skip..] {
            // With the blanks at its end, which are the line's when it goes on.
            for (col, cell) in row.content.cells.iter().enumerate() {
                match cell.width {
                    CellWidth::Tail | CellWidth::Gap => {}
                    _ if cell.clustered => {
                        text.push_str(row.content.cluster(col as u16).expect("a cluster"));
                    }
                    _ => text.push(cell.char),
                }
            }
            if !row.content.wrapped {
                text.push('\n');
            }
            at += 1;
        }
    }
    text
}

fn trimmed(text: &str) -> Vec<&str> {
    let mut lines: Vec<&str> = text.lines().map(|line| line.trim_end_matches(' ')).collect();
    while lines.last().is_some_and(|line| line.is_empty()) {
        lines.pop();
    }
    lines
}

/// What is answered otherwise, ours and the surface's.
const OTHERWISE: [(&str, &str); 4] = [
    // Who has the keyboard is said by the pane.
    ("\x1b[I", "\x1b[I"),
    // The terminal's own number, of which the surface says nothing.
    ("\x1bP!|00000000\x1b\\", ""),
    // Dark, as nobody told the surface.
    ("\x1b[?997;1n", "\x1b[?997;2n"),
    // A file that isn't there: we don't look.
    ("EINVAL: unsupported medium", "EINVAL: invalid data"),
];

fn compare(name: &str) {
    let folder = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/recordings");
    let read = |end: &str| std::fs::read(folder.join(format!("{name}.{end}"))).expect("a file");
    let references = references(&read("surface"));
    let mut ours = terminal(references[0].size);
    ours.feed(b"\x1bc");
    ours.feed(&read("rec"));
    for (index, reference) in references.iter().enumerate() {
        let at = format!("{name} at {:?}", reference.size);
        if index > 0 {
            let (cols, rows) = reference.size;
            ours.resize(Size { cols, rows, cell_width: 10, cell_height: 20 }).expect("resized");
            ours.take_output();
        }
        ours.feed(questions().as_bytes());
        let mut answers = String::from_utf8(ours.take_output().replies).expect("text");
        let mut theirs = reference.answers.clone();
        for (one, other) in OTHERWISE {
            answers = answers.replace(one, "");
            theirs = theirs.replace(other, "");
        }
        assert_eq!(answers.escape_debug().to_string(), theirs.escape_debug().to_string(), "{at}");
        assert_eq!(ours.scroll_position().total, reference.lines, "{at}");
        assert_eq!(trimmed(&text(&mut ours)), trimmed(&reference.plain), "{at}");
        // The styles, read again from what the surface wrote of them, by one
        // so high that nothing scrolls: a new row would take the background.
        let lines = u16::try_from(reference.lines).expect("few") + 1;
        let mut again = terminal((reference.size.0, lines));
        again.feed(&reference.styled);
        let (ours, theirs) = (ours.dump(), again.dump());
        for (ours, theirs) in rows(&ours).iter().zip(&rows(&theirs)) {
            assert_eq!(ours, theirs, "{at}");
        }
        assert_eq!(rows(&ours).len(), rows(&theirs).len(), "{at}");
    }
}

#[test]
fn vim() {
    compare("vim");
}

#[test]
fn less() {
    compare("less");
}

#[test]
fn top() {
    compare("top");
}

#[test]
fn git() {
    compare("git");
    compare("git-pager");
}

#[test]
fn an_agents_screen() {
    compare("agent");
}

#[test]
fn a_program_that_asks() {
    compare("asks");
}

#[test]
fn wide_letters() {
    compare("wide");
}
