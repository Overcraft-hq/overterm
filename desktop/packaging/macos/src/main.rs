//! `make rust-app`: the bundle, in the folder it is told (docs/rust.md, The
//! Mac's bundle). Paths are taken from where it is started. The licences are beside the
//! programs' folder, wherever Cargo's own is.

use std::path::Path;
use std::process::{Command, ExitCode};

use overterm_bundle::{Parts, SMALLEST, make};

fn main() -> ExitCode {
    let words: Vec<String> = std::env::args().skip(1).collect();
    let words: Vec<&str> = words.iter().map(String::as_str).collect();
    let (programs, folder) = match words.as_slice() {
        [programs, folder] => (Path::new(programs), Path::new(folder)),
        // The tests pack this program in the place of the app's.
        ["--version"] => {
            println!("{} 0.0.0 (none)", overterm_bundle::APP.name);
            return ExitCode::SUCCESS;
        }
        _ => {
            eprintln!("usage: overterm-bundle <the programs' folder> <where the bundle goes>");
            return ExitCode::from(2);
        }
    };
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
    let mut git = Command::new("git");
    let count = git.arg("-C").arg(&root).args(["rev-list", "--count", "HEAD"]).output().ok();
    let count = count.filter(|it| it.status.success());
    let count = count.map(|it| String::from_utf8_lossy(&it.stdout).trim().to_owned());
    let identity = std::env::var("SIGN_IDENTITY").ok().filter(|it| !it.trim().is_empty());
    let parts = Parts {
        programs: programs.to_owned(),
        licenses: programs.join("../licenses"),
        icon: root.join("Resources/AppIcon.png"),
        build: count.unwrap_or_else(|| "1".to_owned()),
        identity,
    };
    match make(&parts, folder) {
        Ok(made) => {
            println!("{}", made.says);
            for (name, asks) in &made.programs {
                println!("  {name}: linked for macOS {} and later", asks.smallest);
            }
            let megabytes = made.bytes.div_ceil(1_000_000);
            println!("{}: {megabytes} MB, for macOS {SMALLEST} and later", made.bundle.display());
            ExitCode::SUCCESS
        }
        Err(why) => {
            eprintln!("rust-app: {why}");
            ExitCode::FAILURE
        }
    }
}
