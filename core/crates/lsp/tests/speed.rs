//! How long it takes from a key to a server that heard of it, in a large text:
//! `cargo test --release -p overterm-lsp --test speed -- --ignored --nocapture`.

mod support;

use std::time::{Duration, Instant};

use support::{LONG, bench, until};

fn times(what: &str, mut times: Vec<Duration>) {
    times.sort_unstable();
    let last = times.len() - 1;
    let (half, most) = (times[last / 2], times[last * 99 / 100]);
    eprintln!("{what}: half within {half:?}, 99 of 100 within {most:?}, all {:?}", times[last]);
}

#[test]
#[ignore = "run by hand, in release"]
fn a_key_in_a_large_text() {
    for (kind, keys) in [(&["quick"][..], 2_000), (&["quick", "whole"], 20)] {
        let bench = bench(kind).unwrap();
        let line = "    let name = value(\"\u{e9}\", 42); // and so on\n";
        let mut editor = bench.open("repo/a.go", &line.repeat(10 * (1 << 20) / line.len()));
        eprintln!("{} bytes, {kind:?}", editor.buffer.text().len());
        until("running", || editor.is_running());
        until("opened", || bench.methods().len() == 3);
        editor.server.diagnostics();
        while bench.woken.try_recv().is_ok() {}
        let (mut told, mut heard) = (Vec::new(), Vec::new());
        for key in 0..keys {
            // Anywhere in it, a letter at a time.
            let text = editor.buffer.text();
            let mut at = (key * 7_919) % (text.len() / line.len()) * line.len() + 4;
            while !text.is_char_boundary(at) {
                at += 1;
            }
            let begun = Instant::now();
            editor.put(at, "x");
            told.push(begun.elapsed());
            bench.woken.recv_timeout(LONG).unwrap();
            heard.push(begun.elapsed());
            editor.server.diagnostics();
        }
        times("the key's own thread, the buffer's edit with it", told);
        times("until what the server says of it is here", heard);
    }
}
