//! Builds libghostty-vt from the source `ghostty/build.zig.zon` pins, with the
//! Zig `mise.toml` pins, and links it.
//!
//! - Always ReleaseFast, whatever Cargo's profile: Zig's Debug build of it is
//!   thousands of times slower, and a debug build of the app would be unusable.
//! - The result is kept in Cargo's home (`$CARGO_HOME/overterm/ghostty-vt`), by
//!   what it was built from: every worktree, profile and `cargo clean` uses the
//!   one build. Built in a folder of its own and renamed into place, so two
//!   builds at once can't see half of one another's.

use std::env;
use std::ffi::OsStr;
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Command;

const PIN: &str = include_str!("ghostty/build.zig.zon");
const FETCHER: &str = include_str!("ghostty/build.zig");
/// Raised when how it is built changes: a build kept from before isn't used.
const RECIPE: u32 = 2;

fn main() {
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("set by Cargo"));
    let tools = manifest.join("../../../mise.toml");
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=ghostty");
    println!("cargo::rerun-if-changed={}", tools.display());
    println!("cargo::rerun-if-env-changed=OVERTERM_ZIG");
    println!("cargo::rerun-if-env-changed=CARGO_HOME");

    let target = env::var("TARGET").expect("set by Cargo");
    let host = env::var("HOST").expect("set by Cargo");
    assert_eq!(target, host, "libghostty-vt is only built for the machine it is built on");
    let zig_version = pinned_zig(&fs::read_to_string(&tools).expect("mise.toml is at the root"));

    let mut key = DefaultHasher::new();
    (RECIPE, PIN, &zig_version, &target).hash(&mut key);
    let kept = cache().join(format!("{:016x}", key.finish()));
    let library = kept.join("lib").join(library_name(&target));
    if !library.exists() {
        build(&kept, &library, &zig_version);
    }
    // Deleted by hand, it is built again.
    println!("cargo::rerun-if-changed={}", library.display());

    println!("cargo::rustc-link-search=native={}", kept.join("lib").display());
    // On Windows by its whole name: `ghostty-vt.lib` is the DLL's.
    if target.contains("windows") {
        println!("cargo::rustc-link-lib=static:+verbatim={}", library_name(&target));
    } else {
        println!("cargo::rustc-link-lib=static=ghostty-vt");
    }
    // For the headers (DEP_GHOSTTY_VT_INCLUDE in a dependent's build script).
    let include = kept.join("include");
    println!("cargo::metadata=include={}", include.display());

    // The checked-in bindings are of these headers and no others. A function
    // whose arguments changed would link all the same, and misread memory.
    println!("cargo::rerun-if-changed=src/bindings.rs");
    let headers = fingerprint(&include);
    if env::var_os("CARGO_FEATURE_GENERATE").is_some() {
        println!("cargo::rustc-env=GHOSTTY_VT_INCLUDE={}", include.display());
        println!("cargo::rustc-env=GHOSTTY_VT_HEADERS={headers}");
    } else {
        let bindings = fs::read_to_string("src/bindings.rs").unwrap_or_default();
        assert!(
            bindings.lines().any(|line| line.strip_prefix("// headers: ") == Some(&headers)),
            "src/bindings.rs is not made from the pinned Ghostty's headers ({headers}). \
             Write it again with `make rust-bindings` and read what changed (docs/rust.md)."
        );
    }
}

/// What the headers say, whatever the platform's line ends: FNV-1a over their
/// names and contents, in order.
fn fingerprint(include: &Path) -> String {
    let mut files = Vec::new();
    let mut folders = vec![include.to_owned()];
    while let Some(folder) = folders.pop() {
        for entry in fs::read_dir(&folder).expect("the headers are there") {
            let path = entry.expect("read").path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|extension| extension == "h") {
                let name = path.strip_prefix(include).expect("inside").to_string_lossy();
                files.push((name.replace('\\', "/"), path));
            }
        }
    }
    files.sort();
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for (name, path) in files {
        let text = fs::read(path).expect("read");
        let bytes = name.bytes().chain(text.into_iter().filter(|byte| *byte != b'\r'));
        for byte in bytes {
            hash = (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    format!("{hash:016x}")
}

fn library_name(target: &str) -> &'static str {
    if target.contains("windows") { "ghostty-vt-static.lib" } else { "libghostty-vt.a" }
}

fn cache() -> PathBuf {
    env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| env::home_dir().map(|home| home.join(".cargo")))
        .expect("a home folder, or CARGO_HOME")
        .join("overterm")
        .join("ghostty-vt")
}

/// A folder to build in, gone with 700 MB of sources and Zig's cache however
/// the build ends. Its name and its folders' are short: Windows runs no
/// program from a path past 260 characters, and Zig's package names are long.
struct Work(PathBuf);

impl Work {
    fn new(beside: &Path) -> Self {
        let folder = beside.with_file_name(std::process::id().to_string());
        // A build that was killed, by the same number.
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).expect("Cargo's home can be written to");
        Self(folder)
    }
}

impl Drop for Work {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0) {
            println!("cargo::warning={} was not removed: {error}", self.0.display());
        }
    }
}

fn build(kept: &Path, library: &Path, zig_version: &str) {
    let zig = Zig::find(zig_version);
    let work = Work::new(kept);
    let work = &work.0;
    fs::write(work.join("build.zig.zon"), PIN).expect("written");
    fs::write(work.join("build.zig"), FETCHER).expect("written");

    // The source, checked against its hash, into zig-pkg/<hash>; and what it
    // depends on, some from codeberg.org, which now and then refuses a fetch
    // ("unable to discover remote git server capabilities"): CI's macOS jobs
    // failed on it twice in a row. Asked three times, a while apart.
    zig.run_retried(work, ["build", "--fetch"], &[10, 30]);
    let source = work.join("src");
    fs::rename(work.join("zig-pkg").join(quoted(PIN, ".hash = ")), &source)
        .expect("Zig fetched the source it was asked for");

    let install = work.join("install");
    zig.run(
        &source,
        [
            OsStr::new("build"),
            OsStr::new("-Demit-lib-vt=true"),
            OsStr::new("-Demit-xcframework=false"),
            OsStr::new("-Dapp-runtime=none"),
            OsStr::new("-Doptimize=ReleaseFast"),
            // For any machine of this kind, not for this one's processor.
            OsStr::new("-Dcpu=baseline"),
            // Else it asks git, which answers for whatever repository is around.
            OsStr::new("-Dversion-string=1.4.0"),
            OsStr::new("--prefix"),
            install.as_os_str(),
        ],
    );

    // The archive and the headers alone: with the shared library beside it,
    // macOS's linker takes that one.
    let finished = work.join("finished");
    let name = library.file_name().expect("a name");
    fs::create_dir_all(finished.join("lib")).expect("made");
    fs::rename(install.join("lib").join(name), finished.join("lib").join(name))
        .expect("Ghostty's build made the archive");
    fs::rename(install.join("include"), finished.join("include"))
        .expect("Ghostty's build installed its headers");
    // Someone else's build may have come first: theirs is as good.
    if let Err(error) = fs::rename(&finished, kept)
        && !library.exists()
    {
        panic!("{} could not be moved to {}: {error}", finished.display(), kept.display());
    }
}

/// The first quoted text after `name`.
fn quoted<'a>(text: &'a str, name: &str) -> &'a str {
    text.split_once(name)
        .and_then(|(_, rest)| rest.split('"').nth(1))
        .unwrap_or_else(|| panic!("no {name}\"…\""))
}

/// mise.toml's `zig = "…"`.
fn pinned_zig(tools: &str) -> String {
    let line = tools.lines().find(|line| line.starts_with("zig = ")).expect("mise.toml pins zig");
    quoted(line, "zig = ").to_owned()
}

/// The pinned Zig, as the words that run it.
struct Zig(Vec<std::ffi::OsString>);

impl Zig {
    fn find(version: &str) -> Self {
        let mut candidates = Vec::new();
        if let Some(path) = env::var_os("OVERTERM_ZIG") {
            candidates.push(vec![path]);
        }
        candidates.push(vec!["zig".into()]);
        // mise installs it, the first time.
        candidates.push(
            ["mise", "exec", &format!("zig@{version}"), "--", "zig"].map(Into::into).to_vec(),
        );
        for words in candidates {
            let answer = Command::new(&words[0])
                .args(&words[1..])
                .arg("version")
                // Not in the repository, where mise.toml may not be trusted yet.
                .current_dir(env::temp_dir())
                .output();
            if answer.is_ok_and(|out| String::from_utf8_lossy(&out.stdout).trim() == version) {
                return Self(words);
            }
        }
        panic!(
            "Zig {version} was not found: not in OVERTERM_ZIG, not on PATH, and not through mise.\n\
             Install mise (https://mise.jdx.dev), or Zig {version} itself \
             (https://ziglang.org/download), and build again (docs/rust.md)."
        );
    }

    /// As [`Zig::run`], tried again after each of `waits` seconds while it fails:
    /// for what reaches the network. What a failed try left is Zig's own to
    /// redo (its cache keeps only what it checked).
    fn run_retried<S: AsRef<OsStr>>(&self, folder: &Path, arguments: [S; 2], waits: &[u64]) {
        for wait in waits {
            let mut command = Command::new(&self.0[0]);
            command.args(&self.0[1..]).args(&arguments).current_dir(folder);
            if command.status().expect("Zig starts").success() {
                return;
            }
            println!("cargo:warning=Zig's fetch failed; again in {wait} s");
            std::thread::sleep(std::time::Duration::from_secs(*wait));
        }
        self.run(folder, arguments);
    }

    fn run<S: AsRef<OsStr>>(&self, folder: &Path, arguments: impl IntoIterator<Item = S>) {
        let mut command = Command::new(&self.0[0]);
        command.args(&self.0[1..]).args(arguments).current_dir(folder);
        let status = command.status().expect("Zig starts");
        assert!(status.success(), "{command:?} in {} ended with {status}", folder.display());
    }
}
