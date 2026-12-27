//! `overterm`: this pane's Overterm tools from a shell (see the library).

use std::io::{Read as _, Write as _};

use overterm_cli::http::Http;
use overterm_net::Net;

fn main() {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let net = match Net::new() {
        Ok(net) => net,
        Err(error) => {
            eprintln!("overterm: {error}");
            std::process::exit(3);
        }
    };
    let transport = Http(net);
    let environment = |name: &str| std::env::var(name).ok();
    let stdin = || {
        let mut bytes = Vec::new();
        let _ = std::io::stdin().read_to_end(&mut bytes);
        bytes
    };
    let outcome = overterm_cli::run(&words, &environment, &transport, &stdin);
    if !outcome.out.is_empty() {
        let _ = std::io::stdout().write_all(outcome.out.as_bytes());
    }
    if !outcome.err.is_empty() {
        let _ = std::io::stderr().write_all(outcome.err.as_bytes());
    }
    std::process::exit(outcome.code);
}
