//! Which commit the app is built from, for what it says of itself: of the
//! folder it is built in, or as whoever builds it without one says.

use std::process::Command;

const SAID: &str = "OVERTERM_COMMIT";

fn git(what: &[&str]) -> Option<String> {
    let said = Command::new("git").args(what).output().ok().filter(|it| it.status.success())?;
    let said = String::from_utf8(said.stdout).ok()?;
    Some(said.trim().to_owned()).filter(|it| !it.is_empty())
}

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-env-changed={SAID}");
    // Written at every commit, and when it is another branch's.
    if let Some(log) = git(&["rev-parse", "--git-path", "logs/HEAD"]) {
        println!("cargo:rerun-if-changed={log}");
    }
    let said = std::env::var(SAID).ok().filter(|it| !it.is_empty());
    let commit = said.or_else(|| git(&["rev-parse", "--short", "HEAD"]));
    println!("cargo:rustc-env={SAID}={}", commit.unwrap_or_else(|| "unknown".to_owned()));
    duckdb();
}

/// DuckDB's library, which the database drivers link by name: a debug build's
/// programs find it where the build left it, also when one is started again
/// without Cargo's search path (a test that runs itself from a shell, whose
/// `DYLD_*` macOS takes away). A release build is given no such path: a package
/// carries the library beside it (docs/rust.md, What the packaging must do for
/// DuckDB).
fn duckdb() {
    let Ok(folder) = std::env::var("DEP_DUCKDB_LIB") else { return };
    let is_debug = std::env::var("PROFILE").is_ok_and(|it| it == "debug");
    let target = std::env::var("TARGET").unwrap_or_default();
    if is_debug && !target.contains("windows") {
        println!("cargo:rustc-link-arg=-Wl,-rpath,{folder}");
    }
}
