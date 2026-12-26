//! Output meant to break something, and several threads at once.

mod common;

use common::{fed, options, same, terminal};
use ghostty_vt::{Options, Scroll, SharedTerminal, Size, Terminal, TextFormat};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

/// Marsaglia's xorshift: the same bytes every time.
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    fn below(&mut self, limit: usize) -> usize {
        (self.next() % limit as u64) as usize
    }
}

/// Bytes a terminal has to think about: sequences whole, cut and nonsense,
/// between text and noise.
fn noise(random: &mut Random, length: usize) -> Vec<u8> {
    let starts: &[&[u8]] = &[
        b"\x1b[",
        b"\x1b[?",
        b"\x1b[>",
        b"\x1b]",
        b"\x1b]8;;",
        b"\x1b]133;",
        b"\x1b]52;c;",
        b"\x1b]4;",
        b"\x1b_G",
        b"\x1bP",
        b"\x1bP+q",
        b"\x1b]5522;",
        b"\x1b]7501;",
        b"\x1b",
        b"\x9b",
        b"\x1b[38;2;",
        b"\x1b[48:5:",
    ];
    let ends = b"ABCDEFGHJKLMPSTXZ@`abcdefghlmnpqrstuxy\x07\\\x1b";
    let texts = [
        "plain text ",
        "\u{15f}\u{131}\u{11f}",
        "\u{633}\u{64e}\u{644}",
        "\u{65e5}\u{672c}",
        "\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}",
        "\u{1f1f9}\u{1f1f7}",
        "e\u{301}\u{301}",
        "\u{fe0f}",
        "\u{200d}",
        "\r\n",
        "\t",
        "\x08",
        "\x0e",
        "\x0f",
    ];
    let mut bytes = Vec::with_capacity(length + 64);
    while bytes.len() < length {
        match random.below(10) {
            0..5 => bytes.extend(texts[random.below(texts.len())].as_bytes()),
            5..9 => {
                bytes.extend(starts[random.below(starts.len())]);
                for _ in 0..random.below(4) {
                    let number = match random.below(20) {
                        0 => random.below(100_000),
                        1..8 => random.below(30),
                        _ => random.below(5),
                    };
                    bytes.extend(number.to_string().bytes());
                    bytes.push(b";:=,"[random.below(4)]);
                }
                bytes.push(ends[random.below(ends.len())]);
            }
            _ => bytes.extend((0..random.below(12)).map(|_| random.next() as u8)),
        }
    }
    bytes
}

#[test]
fn random_bytes_do_no_harm() {
    let seconds = if cfg!(debug_assertions) { 5 } else { 10 };
    let end = Instant::now() + Duration::from_secs(seconds);
    let mut random = Random(0x9e37_79b9_7f4a_7c15);
    let mut terminal =
        Terminal::new(&Options { scrollback_lines: 2000, ..options(80, 24) }).expect("made");
    let mut rounds = 0_u32;
    while Instant::now() < end && rounds < 20_000 {
        rounds += 1;
        let length = 1 + random.below(4000);
        let bytes = noise(&mut random, length);
        let start = Instant::now();
        terminal.feed(&bytes);
        assert!(start.elapsed() < Duration::from_secs(5), "round {rounds}");
        let frame = terminal.frame();
        for row in &frame.rows {
            assert_eq!(row.content.cells.len(), usize::from(frame.cols));
            for (col, cell) in row.content.cells.iter().enumerate() {
                assert!(usize::from(cell.style) < row.content.styles.len());
                assert_eq!(cell.clustered, row.content.cluster(col as u16).is_some());
            }
        }
        match random.below(12) {
            0 => {
                let size = Size {
                    cols: 1 + random.below(200) as u16,
                    rows: 1 + random.below(60) as u16,
                    cell_width: 1 + random.below(20) as u32,
                    cell_height: 1 + random.below(40) as u32,
                };
                terminal.resize(size).expect("resized");
            }
            1 => terminal.scroll(Scroll::Lines(random.below(200) as isize - 100)),
            2 => {
                let place =
                    ghostty_vt::Point::new(random.below(90) as u16, random.below(99) as u32);
                let word = terminal.word_at(place);
                terminal.select(word).expect("selected");
                terminal.line_at(place);
                terminal.command_output_at(place);
                terminal.link_at(place);
            }
            3 => {
                terminal.find(["a", "te", "\u{15f}"][random.below(3)]).expect("searched");
                terminal.find_more();
                terminal.choose_older();
            }
            4 => {
                terminal.compress();
            }
            5 => {
                if let Some(all) = terminal.all() {
                    terminal.text(&all, TextFormat::Html);
                }
            }
            _ => {}
        }
        terminal.take_output();
    }
    assert!(rounds > 20, "only {rounds} rounds");
}

#[test]
fn it_is_the_same_however_it_is_cut() {
    // At every place, a text with something of everything in it.
    let text = "a\u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467}b\x1b[1;38;2;1;2;3mc\u{65e5}e\u{301}\
                \x1b]2;t\u{15f}\x07\x1b]8;;http://x\x1b\\link\x1b]8;;\x07\x1b[6n\x1b]133;A\x07$ \
                \x1b_Ga=T,f=24,s=1,v=1,i=1;AQID\x1b\\\r\n\x1b[?2004h\x1bP+q544e\x1b\\\x1b[3;3Hz";
    let mut whole = fed(30, 5, text);
    let (expected, said) = (whole.frame(), whole.take_output());
    for cut in 0..=text.len() {
        let mut parts = terminal(30, 5);
        parts.feed(&text.as_bytes()[..cut]);
        parts.frame();
        parts.feed(&text.as_bytes()[cut..]);
        assert!(same(&parts.frame(), &expected), "cut at {cut}");
        assert_eq!(parts.frame().images.len(), expected.images.len(), "cut at {cut}");
        let output = parts.take_output();
        assert_eq!(output.replies, said.replies, "cut at {cut}");
        assert_eq!(output.events.len(), said.events.len(), "cut at {cut}");
    }
    // And byte by byte, with noise.
    let mut random = Random(0x2545_f491_4f6c_dd1d);
    for round in 0..40 {
        let bytes = noise(&mut random, 1500);
        let (mut whole, mut parts) = (terminal(60, 15), terminal(60, 15));
        whole.feed(&bytes);
        for byte in &bytes {
            parts.feed(&[*byte]);
        }
        assert_eq!(whole.take_output().replies, parts.take_output().replies, "round {round}");
        // A hold on the screen may have begun and ended at other moments.
        whole.feed(b"\x1b[?2026l");
        parts.feed(b"\x1b[?2026l");
        assert!(same(&whole.frame(), &parts.frame()), "round {round}");
    }
}

#[test]
fn what_never_ends_does_not_grow() {
    for start in [
        "\x1b]2;",
        "\x1b]52;c;",
        "\x1b]8;;",
        "\x1b]133;C;cmdline=",
        "\x1bP",
        "\x1b_G",
        "\x1b_Ga=t,i=1,f=100;",
        "\x1b[",
        "\x1b^",
        "\x1b]5522;type=wdata:mime=dGV4dC9wbGFpbg==;",
    ] {
        let mut terminal = terminal(80, 24);
        terminal.feed(b"\x1b]5522;type=write\x1b\\");
        terminal.feed(start.as_bytes());
        let more = [b'1'; 1 << 16];
        let before = memory();
        for _ in 0..1600 {
            terminal.feed(&more);
        }
        let grown = memory().saturating_sub(before);
        assert!(grown < 64 << 20, "{start:?} took {} MB of 100", grown >> 20);
        terminal.feed(b"\x07\x1b\\\x1b[2J\x1b[Hok");
        assert!(terminal.frame().text().starts_with("ok"), "{start:?}");
    }
    // A cell takes combining characters without end.
    let mut terminal = terminal(80, 24);
    let before = memory();
    for _ in 0..200 {
        terminal.feed("\u{301}".repeat(10_000).as_bytes());
        terminal.feed(b"a");
    }
    terminal.frame();
    assert!(memory().saturating_sub(before) < 64 << 20);
}

#[test]
fn questions_and_events_nobody_reads_are_let_go() {
    let mut terminal = terminal(80, 24);
    let before = memory();
    for _ in 0..200 {
        terminal.feed("\x1b[c\x1b]2;a title\x07\x1b]133;A\x07".repeat(1000).as_bytes());
    }
    let output = terminal.take_output();
    assert!(output.replies.len() <= 4 << 20);
    assert!(output.events.len() <= 10_000);
    assert!(memory().saturating_sub(before) < 64 << 20);
}

/// The process's memory, as a command says it.
fn memory() -> usize {
    let pid = std::process::id().to_string();
    if cfg!(windows) {
        // "hostile.exe","1234","Console","1","12.345 K": the last, however the
        // person's language parts its thousands.
        let mut list = std::process::Command::new("tasklist");
        list.args(["/fo", "csv", "/nh", "/fi", &format!("pid eq {pid}")]);
        let out = list.output().expect("tasklist").stdout;
        let out = String::from_utf8_lossy(&out);
        let last = out.trim().rsplit(",\"").next().expect("a line");
        let number: String = last.chars().filter(char::is_ascii_digit).collect();
        return number.parse::<usize>().expect("a number") * 1024;
    }
    let out = std::process::Command::new("ps").args(["-o", "rss=", "-p", &pid]).output();
    let out = String::from_utf8(out.expect("ps").stdout).expect("text");
    out.trim().parse::<usize>().expect("a number") * 1024
}

#[test]
fn a_terminal_gives_its_memory_back() {
    let use_one = || {
        let mut terminal = terminal(200, 50);
        let mut random = Random(42);
        terminal.feed(&noise(&mut random, 20_000));
        terminal.feed("a line of the scrollback\r\n".repeat(2000).as_bytes());
        terminal.feed(b"\x1b_Ga=T,f=24,s=1,v=1,i=1;AQID\x1b\\\x1b]133;A\x07\x1b]2;t\x07");
        terminal.find("line").expect("searched");
        terminal.find_more();
        terminal.choose_older();
        terminal.mark(ghostty_vt::Point::new(0, 0));
        let _ = terminal.paste("text\n", true);
        terminal.frame()
    };
    for _ in 0..20 {
        use_one();
    }
    let before = memory();
    for _ in 0..200 {
        use_one();
    }
    let grown = memory().saturating_sub(before);
    assert!(grown < 16 << 20, "{} KB in 200 terminals", grown >> 10);
}

#[test]
fn a_frame_does_not_wait_for_the_output() {
    let options = options(200, 60);
    let terminal = SharedTerminal::new(&options).expect("made");
    let done = AtomicBool::new(false);
    // Dense text, and sequences that ask for much in few bytes.
    let dense = "\x1b[31mword \x1b[0;1mbold\x1b[0m \u{65e5}\u{672c} plain text\r\n".repeat(20_000);
    let costly = "a\x1b[65535b\x1b[65535L\x1b[65535@".repeat(300);
    let mut waits = Vec::new();
    std::thread::scope(|scope| {
        scope.spawn(|| {
            for _ in 0..4 {
                terminal.feed(dense.as_bytes());
                terminal.feed(costly.as_bytes());
            }
            done.store(true, Ordering::Release);
        });
        while !done.load(Ordering::Acquire) {
            let start = Instant::now();
            assert_eq!(terminal.frame().rows.len(), 60);
            terminal.with(|terminal| terminal.cursor());
            waits.push(start.elapsed());
            std::thread::sleep(Duration::from_millis(2));
        }
    });
    waits.sort();
    let middle = waits[waits.len() / 2];
    assert!(waits.len() > 5, "{} frames", waits.len());
    // Generous: other tests run beside it, unoptimised.
    assert!(middle < Duration::from_millis(50), "{middle:?} in the middle of {}", waits.len());
}

#[test]
fn a_shared_terminal_is_the_same_as_one_alone() {
    let mut random = Random(7);
    let bytes = noise(&mut random, 100_000);
    let mut alone = terminal(80, 24);
    alone.feed(&bytes);
    alone.feed(b"\x1b[?2026l");
    let shared = SharedTerminal::new(&options(80, 24)).expect("made");
    let output = shared.feed(&bytes);
    shared.feed(b"\x1b[?2026l");
    assert_eq!(output.replies, alone.take_output().replies);
    assert!(same(&shared.frame(), &alone.frame()));
}
