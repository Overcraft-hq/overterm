//! Links DuckDB's own library, as its release ships it, from a folder
//! `Scripts/fetch-duckdb.sh --rust` filled: `OVERTERM_DUCKDB_DIR`, else
//! `$CARGO_HOME/overterm/duckdb/<version>-<system>`, the version read from the
//! script's pin. Nothing is fetched here: a build never reaches the network.
//!
//! Without the library the crate is built all the same, its driver saying so
//! when it connects (and its tests skipping), so a checkout that never fetched
//! it still builds; `OVERTERM_DUCKDB_REQUIRED=1` (CI, a release) makes that a
//! failure instead.
//!
//! The library is linked from a hard link to it (else a copy) in OUT_DIR:
//! Cargo puts a search folder inside the target folder on the loader's path
//! when it runs a test or a program (DYLD_FALLBACK_LIBRARY_PATH, LD_LIBRARY_PATH,
//! PATH), for every crate above this one too. A shipped app carries the
//! library beside it (docs/rust.md, DuckDB).

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

const SCRIPT: &str = include_str!("../../../Scripts/fetch-duckdb.sh");

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=../../../Scripts/fetch-duckdb.sh");
    println!("cargo::rerun-if-env-changed=OVERTERM_DUCKDB_DIR");
    println!("cargo::rerun-if-env-changed=OVERTERM_DUCKDB_REQUIRED");
    println!("cargo::rerun-if-env-changed=CARGO_HOME");
    println!("cargo::rustc-check-cfg=cfg(duckdb_linked)");

    let version = pinned_version(SCRIPT);
    let target = env::var("TARGET").expect("set by Cargo");
    println!("cargo::rustc-env=OVERTERM_DUCKDB_VERSION={version}");
    let folder = match env::var_os("OVERTERM_DUCKDB_DIR") {
        Some(dir) => PathBuf::from(dir),
        None => match system(&target) {
            Some(system) => {
                cargo_home().join("overterm/duckdb").join(format!("{version}-{system}"))
            }
            None => return missing(&format!("no DuckDB archive is pinned for {target}")),
        },
    };
    let names: &[&str] = if target.contains("windows") {
        &["duckdb.dll", "duckdb.lib"]
    } else if target.contains("apple") {
        &["libduckdb.dylib"]
    } else {
        &["libduckdb.so"]
    };
    // Fetched again or deleted by hand, it is linked again or left out.
    println!("cargo::rerun-if-changed={}", folder.join("version").display());
    for name in names {
        println!("cargo::rerun-if-changed={}", folder.join(name).display());
    }
    if let Some(absent) = names.iter().find(|name| !folder.join(name).is_file()) {
        return missing(&format!("{absent} isn't in {}", folder.display()));
    }

    let out = PathBuf::from(env::var_os("OUT_DIR").expect("set by Cargo")).join("duckdb");
    fs::create_dir_all(&out).expect("OUT_DIR can be written");
    for name in names {
        place(&folder.join(name), &out.join(name));
    }
    println!("cargo::rustc-link-search=native={}", out.display());
    println!("cargo::rustc-link-lib=dylib=duckdb");
    println!("cargo::metadata=lib={}", out.display());
    println!("cargo::rustc-cfg=duckdb_linked");
}

/// Built without the library: said, or refused where it is required.
fn missing(why: &str) {
    let fix = "Scripts/fetch-duckdb.sh --rust fetches it (pinned, SHA-checked)";
    if env::var_os("OVERTERM_DUCKDB_REQUIRED").is_some_and(|it| it == "1") {
        panic!("DuckDB's library is required and {why}. {fix}.");
    }
    println!(
        "cargo::warning=DuckDB's library: {why}, so the DuckDB driver is built without it. {fix}."
    );
}

/// `DUCKDB_VERSION="2.0.1"` in the script.
fn pinned_version(script: &str) -> String {
    script
        .lines()
        .find_map(|line| line.strip_prefix("DUCKDB_VERSION=\"")?.strip_suffix('"'))
        .expect("Scripts/fetch-duckdb.sh pins DUCKDB_VERSION")
        .to_owned()
}

/// The release's name for the system, as the script names its folder.
fn system(target: &str) -> Option<&'static str> {
    let arm = target.starts_with("aarch64");
    Some(if target.contains("apple-darwin") {
        "osx-universal"
    } else if target.contains("linux-gnu") {
        if arm { "linux-arm64" } else { "linux-amd64" }
    } else if target.contains("windows-msvc") {
        if arm { "windows-arm64" } else { "windows-amd64" }
    } else {
        return None;
    })
}

fn cargo_home() -> PathBuf {
    env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| env::home_dir().map(|home| home.join(".cargo")))
        .expect("a home folder, or CARGO_HOME")
}

/// `from` at `to`: a hard link where they share a volume, else a copy.
fn place(from: &Path, to: &Path) {
    let same = |a: &Path, b: &Path| {
        fs::metadata(a)
            .ok()
            .zip(fs::metadata(b).ok())
            .is_some_and(|(a, b)| a.len() == b.len() && a.modified().ok() == b.modified().ok())
    };
    if same(from, to) {
        return;
    }
    let _ = fs::remove_file(to);
    if fs::hard_link(from, to).is_err() {
        fs::copy(from, to).unwrap_or_else(|error| {
            panic!("couldn't copy {} to {}: {error}", from.display(), to.display())
        });
    }
}
