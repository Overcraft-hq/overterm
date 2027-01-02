//! `make rust-licenses`: writes `target/licenses`. With `--check` it writes
//! nothing and only says what has no licence text (docs/rust.md).

use std::path::Path;
use std::process::ExitCode;

fn main() -> ExitCode {
    let check = match std::env::args().skip(1).collect::<Vec<_>>().as_slice() {
        [] => false,
        [flag] if flag == "--check" => true,
        _ => {
            eprintln!("usage: overterm-licenses [--check]");
            return ExitCode::from(2);
        }
    };
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    match overterm_licenses::run(&root, check) {
        Ok(said) => {
            println!("{said}");
            ExitCode::SUCCESS
        }
        Err(problems) => {
            for problem in problems {
                eprintln!("licenses: {problem}");
            }
            ExitCode::FAILURE
        }
    }
}
