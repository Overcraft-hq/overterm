//! How fast output is parsed, what a frame costs, and how long one waits while
//! output pours in. `cargo run --release -p ghostty-vt --example measure`

use ghostty_vt::{Options, SharedTerminal, Size, Terminal};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

fn options() -> Options {
    let size = Size { cols: 200, rows: 60, cell_width: 9, cell_height: 18 };
    Options { size, ..Options::default() }
}

fn repeated(text: &str) -> Vec<u8> {
    text.repeat((8 << 20) / text.len()).into_bytes()
}

fn dense() -> Vec<(&'static str, Vec<u8>)> {
    let plain = "The quick brown fox jumps over the lazy dog, and then once more, ".repeat(3);
    vec![
        ("plain lines", repeated(&format!("{plain}\r\n"))),
        (
            "colours every word",
            repeated(
                "\x1b[31mred\x1b[0m \x1b[1;38;5;208mbold\x1b[0m \x1b[48;2;1;2;3mdeep\x1b[0m\r\n",
            ),
        ),
        (
            "Japanese, Turkish, emoji",
            repeated(
                "\u{65e5}\u{672c}\u{8a9e} \u{15f}\u{131}\u{11f} \u{1f468}\u{200d}\u{1f469}\u{200d}\u{1f467} e\u{301}\r\n",
            ),
        ),
        ("full screens", repeated(&format!("\x1b[H\x1b[2J{plain}\x1b[30;1H{plain}"))),
    ]
}

fn said(name: &str, mut times: Vec<Duration>) {
    times.sort();
    let at = |part: usize| times[(times.len() - 1) * part / 100].as_secs_f64() * 1000.0;
    println!(
        "{name:<44} median {:8.4} ms, 99% {:8.4} ms, longest {:8.4} ms ({})",
        at(50),
        at(99),
        at(100),
        times.len()
    );
}

/// Frames of a terminal that `change`s before each.
fn frames(name: &str, mut change: impl FnMut(&mut Terminal, usize)) {
    let mut terminal = Terminal::new(&options()).expect("made");
    for row in 1..=60 {
        terminal.feed(format!("\x1b[{row};1H\x1b[3{}m{}", row % 8, "words ".repeat(33)).as_bytes());
    }
    let mut times = Vec::new();
    for round in 0..2000 {
        change(&mut terminal, round);
        let start = Instant::now();
        std::hint::black_box(terminal.frame());
        times.push(start.elapsed());
    }
    said(name, times);
}

/// Frames taken sixty times a second while a thread parses.
fn waits(name: &str, output: &[u8]) {
    let terminal = SharedTerminal::new(&options()).expect("made");
    let done = AtomicBool::new(false);
    let mut times = Vec::new();
    let mut parsed = 0;
    let start = Instant::now();
    std::thread::scope(|scope| {
        let parser = scope.spawn(|| {
            let mut parsed = 0;
            for piece in output.chunks(64 << 10).cycle() {
                if done.load(Ordering::Relaxed) {
                    break;
                }
                terminal.feed(piece);
                parsed += piece.len();
            }
            parsed
        });
        while start.elapsed() < Duration::from_secs(3) {
            std::thread::sleep(Duration::from_millis(16));
            let start = Instant::now();
            std::hint::black_box(terminal.frame());
            times.push(start.elapsed());
        }
        done.store(true, Ordering::Relaxed);
        parsed = parser.join().expect("parsed");
    });
    let speed = parsed as f64 / 1e6 / start.elapsed().as_secs_f64();
    said(&format!("{name} ({speed:.1} MB/s)"), times);
}

fn main() {
    println!("Parsing at 200x60, in pieces of 64 KB");
    for (name, output) in dense() {
        let mut terminal = Terminal::new(&options()).expect("made");
        let start = Instant::now();
        for _ in 0..4 {
            for piece in output.chunks(64 << 10) {
                terminal.feed(piece);
            }
        }
        let speed = 4.0 * output.len() as f64 / 1e6 / start.elapsed().as_secs_f64();
        println!("{name:<44} {speed:8.1} MB/s");
    }

    println!("\nA frame at 200x60");
    frames("nothing changed", |_, _| {});
    frames("the cursor moved", |terminal, round| {
        terminal.feed(format!("\x1b[5;{}H", round % 100 + 1).as_bytes());
    });
    frames("one row changed", |terminal, round| {
        terminal.feed(format!("\x1b[30;1H{round:>6}").as_bytes());
    });
    frames("one line scrolled in", |terminal, round| {
        terminal.feed(format!("\x1b[60;1H\r\nline {round}").as_bytes());
    });
    frames("every row changed", |terminal, round| {
        for row in 1..=60 {
            terminal.feed(format!("\x1b[{row};1H{round:>6}").as_bytes());
        }
    });
    frames("every row changed, twenty styles each", |terminal, round| {
        for row in 1..=60 {
            terminal.feed(format!("\x1b[{row};1H").as_bytes());
            for word in 0..20 {
                terminal.feed(format!("\x1b[38;5;{}m{:<9}", (word + round) % 256, word).as_bytes());
            }
        }
    });

    println!("\nA frame every 16 ms while a thread parses, the wait in it");
    for (name, output) in dense() {
        waits(name, &output);
    }
    waits(
        "much asked in few bytes",
        &"a\x1b[65535b\x1b[65535L\x1b[65535@".repeat(1000).into_bytes(),
    );
    waits(
        "marks",
        &"\x1b]133;A\x07$ \x1b]133;C\x07x\r\n\x1b]133;D;0\x07".repeat(4000).into_bytes(),
    );
}
