//! How much of a program's output comes through the system's terminal in a
//! second, and where the rest of the time goes:
//! `cargo run --release -p overterm-terminal --example through`
//!
//! The same program writes into a pipe, into a terminal whose bytes are thrown
//! away, into one that is parsed as a pane's is, and into that one while
//! frames are taken of it as a fast display does. `-- <megabytes> <kind>` for
//! another amount than 16, and only one kind of output (`KINDS`).

use ghostty_vt::{Options, SharedTerminal, Size};
use overterm_platform::process::warden::Guard;
use overterm_platform::process::{Command, Environment, Processes, PtySize, Stream};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const COLUMNS: u16 = 200;
const ROWS: u16 = 60;

/// What the program writes, over and over.
fn text(kind: &str) -> String {
    let words = "The quick brown fox jumps over the lazy dog, and then once more. ";
    match kind {
        "short lines" => "a line of a log, not long\r\n".to_owned(),
        "lines" => format!("{}\r\n", words.repeat(2)),
        "colours" => {
            "\x1b[31mred\x1b[0m \x1b[1;38;5;208mbold\x1b[0m \x1b[48;2;1;2;3mdeep\x1b[0m\r\n"
                .repeat(4)
        }
        "Unicode" => "\u{65e5}\u{672c}\u{8a9e} \u{15f}\u{131}\u{11f} \u{1f600} e\u{301}\r\n".into(),
        _ => {
            let row = |row: u16| format!("\x1b[{row};1H\x1b[3{}m{words}{words}", row % 8);
            format!("\x1b[H{}", (1..ROWS).map(row).collect::<String>())
        }
    }
}

const KINDS: [&str; 5] = ["short lines", "lines", "colours", "Unicode", "whole screens"];

/// The program: `megabytes` of `kind`, `piece` bytes to a write.
fn write_out(kind: &str, megabytes: usize, piece: usize) {
    console_takes_escapes();
    let one = text(kind);
    let block = one.repeat((1 << 20) / one.len() + 1);
    let mut left = megabytes << 20;
    let mut out = std::io::stdout().lock();
    while left > 0 {
        let now = &block.as_bytes()[..block.len().min(left)];
        // Not in the middle of a character, which a console refuses.
        let mut rest = std::str::from_utf8(now).unwrap_or_else(|error| {
            std::str::from_utf8(&now[..error.valid_up_to()]).unwrap_or_default()
        });
        left -= now.len();
        while !rest.is_empty() {
            let mut at = rest.len().min(piece);
            while !rest.is_char_boundary(at) {
                at += 1;
            }
            if out.write_all(&rest.as_bytes()[..at]).and_then(|()| out.flush()).is_err() {
                return;
            }
            rest = &rest[at..];
        }
    }
}

/// A Windows console prints escapes until it is told what they are.
#[cfg(windows)]
#[allow(unsafe_code, reason = "a console's modes have no other way")]
fn console_takes_escapes() {
    use windows::Win32::System::Console::{
        CONSOLE_MODE, ENABLE_VIRTUAL_TERMINAL_PROCESSING, GetConsoleMode, GetStdHandle,
        STD_OUTPUT_HANDLE, SetConsoleMode, SetConsoleOutputCP,
    };
    // SAFETY: this program's own console; a pipe is an error and stays one.
    unsafe {
        let Ok(out) = GetStdHandle(STD_OUTPUT_HANDLE) else { return };
        let mut mode = CONSOLE_MODE::default();
        if GetConsoleMode(out, &raw mut mode).is_ok() {
            let _ = SetConsoleMode(out, mode | ENABLE_VIRTUAL_TERMINAL_PROCESSING);
            let _ = SetConsoleOutputCP(65001);
        }
    }
}

#[cfg(not(windows))]
fn console_takes_escapes() {}

struct Passed {
    took: Duration,
    /// What came, which on Windows isn't what was written.
    came: usize,
    reads: usize,
    /// Of `took`, in `take`.
    ours: Duration,
}

fn pass(mut reader: impl Read, mut take: impl FnMut(&[u8])) -> Passed {
    let mut buffer = vec![0; 64 << 10];
    let start = Instant::now();
    let mut passed = Passed { took: Duration::ZERO, came: 0, reads: 0, ours: Duration::ZERO };
    while let Ok(count @ 1..) = reader.read(&mut buffer) {
        let begun = Instant::now();
        take(&buffer[..count]);
        passed.ours += begun.elapsed();
        passed.came += count;
        passed.reads += 1;
    }
    passed.took = start.elapsed();
    passed
}

fn main() {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if let [word, kind, megabytes, piece] = &arguments[..]
        && word == "write"
    {
        let number = |text: &str| text.parse().expect("a number");
        return write_out(kind, number(megabytes), number(piece));
    }
    let megabytes = arguments.first().and_then(|word| word.parse().ok()).unwrap_or(16);
    let me = std::env::current_exe().expect("this program");
    let processes = Processes::new(Guard::Nobody).expect("processes");
    let environment: Environment = std::env::vars_os().collect();
    let command = |kind: &str, piece: usize| {
        let arguments = ["write", kind, &megabytes.to_string(), &piece.to_string()];
        Command::new(&me, environment.clone()).args(arguments)
    };
    let size = PtySize::cells(ROWS, COLUMNS);
    let options = Options {
        size: Size { cols: COLUMNS, rows: ROWS, cell_width: 9, cell_height: 18 },
        ..Options::default()
    };
    let said = |name: &str, passed: &Passed| {
        let speed = (megabytes << 20) as f64 / 1e6 / passed.took.as_secs_f64();
        println!(
            "  {name:<28} {speed:8.1} MB/s   came {:6.1} MB, {:6} a read, {:3.0}% of the time ours",
            passed.came as f64 / 1e6,
            passed.came / passed.reads.max(1),
            100.0 * passed.ours.as_secs_f64() / passed.took.as_secs_f64(),
        );
    };
    println!("{megabytes} MB at {COLUMNS}x{ROWS}; MB/s of what the program wrote");
    let only = arguments.get(1);
    for kind in KINDS.into_iter().filter(|kind| only.is_none_or(|only| only == kind)) {
        for piece in [64, 4 << 10, 64 << 10] {
            println!("{kind}, {piece} bytes a write");
            let mut child =
                processes.spawn(command(kind, piece).stdout(Stream::Piped)).expect("started");
            let out = child.take_stdout().expect("piped");
            said("a pipe", &pass(out, |_| {}));

            let pty = processes.open_pty(command(kind, piece), size).expect("a terminal");
            said("a terminal", &pass(pty.reader(), |_| {}));

            let terminal = SharedTerminal::new(&options).expect("made");
            let pty = processes.open_pty(command(kind, piece), size).expect("a terminal");
            said("a terminal, parsed", &pass(pty.reader(), |bytes| drop(terminal.feed(bytes))));

            let terminal = SharedTerminal::new(&options).expect("made");
            let pty = processes.open_pty(command(kind, piece), size).expect("a terminal");
            let done = AtomicBool::new(false);
            let passed = std::thread::scope(|scope| {
                scope.spawn(|| {
                    while !done.load(Ordering::Relaxed) {
                        std::hint::black_box(terminal.frame());
                        std::thread::sleep(Duration::from_millis(4));
                    }
                });
                let passed = pass(pty.reader(), |bytes| drop(terminal.feed(bytes)));
                done.store(true, Ordering::Relaxed);
                passed
            });
            said("the same, and frames taken", &passed);
        }
    }
}
