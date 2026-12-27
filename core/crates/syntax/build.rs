//! Compiles tree-sitter's grammars and takes Helix's queries, from the sources
//! `grammars/build.zig.zon` pins.
//!
//! - Zig fetches them, checking each against its hash; the machine's C and C++
//!   compiler, which Rust links with anyway, compiles them. Zig's own would
//!   bring its own C++ library, which three of the scanners use.
//! - Always optimised, whatever Cargo's profile: a debug build of the app
//!   would take seconds to colour a long file.
//! - The result is kept in Cargo's home (`$CARGO_HOME/overterm/syntax`), by
//!   what it was built from, as Ghostty's core is (ghostty-vt-sys/build.rs):
//!   the parsers are 200 MB of C, compiled once for every worktree.

use std::collections::BTreeMap;
use std::env;
use std::ffi::OsString;
use std::fmt::Write as _;
use std::fs;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::process::Command;

const PIN: &str = include_str!("grammars/build.zig.zon");
const FETCHER: &str = include_str!("grammars/build.zig");
const LIST: &str = include_str!("grammars/list.txt");
/// Raised when how it is built changes: a build kept from before isn't used.
const RECIPE: u32 = 3;
const LIBRARY: &str = "overterm-grammars";
const FAILED: &str = "the grammars could not be compiled";
const KINDS: [&str; 3] = ["highlights", "injections", "tags"];

struct Grammar {
    name: &'static str,
    package: &'static str,
    folder: &'static str,
    queries: &'static str,
}

fn main() {
    let manifest = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").expect("set by Cargo"));
    let tools = manifest.join("../../../mise.toml");
    println!("cargo::rerun-if-changed=build.rs");
    println!("cargo::rerun-if-changed=grammars");
    println!("cargo::rerun-if-changed={}", tools.display());
    println!("cargo::rerun-if-env-changed=OVERTERM_ZIG");
    println!("cargo::rerun-if-env-changed=CARGO_HOME");

    let target = env::var("TARGET").expect("set by Cargo");
    let zig_version = pinned_zig(&fs::read_to_string(&tools).expect("mise.toml is at the root"));
    let grammars = grammars();

    let mut key = DefaultHasher::new();
    // What the system's own compiler is asked for changes its objects.
    let deployment = env::var_os("MACOSX_DEPLOYMENT_TARGET");
    println!("cargo::rerun-if-env-changed=MACOSX_DEPLOYMENT_TARGET");
    (RECIPE, PIN, LIST, &zig_version, &target, deployment).hash(&mut key);
    let kept = cache().join(format!("{:016x}", key.finish()));
    let finished = kept.join("queries");
    if !finished.exists() {
        build(&kept, &finished, &grammars, &zig_version);
    }
    // Deleted by hand, it is built again.
    println!("cargo::rerun-if-changed={}", finished.display());

    println!("cargo::rustc-link-search=native={}", kept.display());
    println!("cargo::rustc-link-lib=static={LIBRARY}");
    // The C++ library: Microsoft's compiler names its own in the objects.
    if target.contains("apple") {
        println!("cargo::rustc-link-lib=c++");
    } else if !target.contains("msvc") {
        println!("cargo::rustc-link-lib=stdc++");
    }

    let out = PathBuf::from(env::var_os("OUT_DIR").expect("set by Cargo"));
    fs::write(out.join("grammars.rs"), generated(&grammars, &finished)).expect("written");
}

fn grammars() -> Vec<Grammar> {
    LIST.lines()
        .filter(|line| !line.starts_with('#') && !line.is_empty())
        .map(|line| {
            let mut words = line.split(' ');
            let mut word = || words.next();
            let name = word().expect("a name");
            Grammar {
                name,
                package: word().expect("a package"),
                folder: word().expect("a folder"),
                queries: word().unwrap_or(name),
            }
        })
        .collect()
}

/// The C functions and the queries' texts, by the languages' names.
fn generated(grammars: &[Grammar], queries: &Path) -> String {
    let mut functions = String::from("unsafe extern \"C\" {\n");
    let mut table = String::from("pub(crate) static GRAMMARS: &[Grammar] = &[\n");
    for Grammar { name, .. } in grammars {
        writeln!(functions, "    fn tree_sitter_{name}() -> *const ();").expect("a string");
        write!(table, "    Grammar {{ name: {name:?}, function: tree_sitter_{name}")
            .expect("a string");
        for kind in KINDS {
            let file = queries.join(format!("{name}.{kind}.scm"));
            write!(table, ", {kind}: include_str!({file:?})").expect("a string");
        }
        table.push_str(" },\n");
    }
    functions + "}\n" + &table + "];\n"
}

fn cache() -> PathBuf {
    env::var_os("CARGO_HOME")
        .map(PathBuf::from)
        .or_else(|| env::home_dir().map(|home| home.join(".cargo")))
        .expect("a home folder, or CARGO_HOME")
        .join("overterm")
        .join("syntax")
}

/// A folder to build in, gone with its 220 MB of sources however the build
/// ends. A short name: Windows opens no path past 260 characters.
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

fn build(kept: &Path, finished: &Path, grammars: &[Grammar], zig_version: &str) {
    let work = Work::new(kept);
    let work = &work.0;
    fs::write(work.join("build.zig.zon"), PIN).expect("written");
    fs::write(work.join("build.zig"), FETCHER).expect("written");
    fetch(work, zig_version);
    // Short names, for the compiler's sake.
    let mut packages = BTreeMap::new();
    for name in grammars.iter().map(|one| one.package).chain(["helix"]) {
        packages.entry(name).or_insert_with(|| {
            let hash = quoted(quoted_after(PIN, &format!(".{name} = ")), ".hash = ");
            let source = work.join(name);
            fs::rename(work.join("zig-pkg").join(hash), &source)
                .expect("Zig fetched the source it was asked for");
            source
        });
    }

    // Each by itself: most look for tree-sitter's header as if it were
    // installed, and must find their own.
    let objects: Vec<PathBuf> = std::thread::scope(|scope| {
        let compiling: Vec<_> = grammars
            .iter()
            .map(|grammar| {
                let folder = packages[grammar.package].join(grammar.folder).join("src");
                scope.spawn(|| compile(work, folder))
            })
            .collect();
        compiling.into_iter().flat_map(|one| one.join().expect(FAILED)).collect()
    });
    compiler(work).objects(objects).try_compile(LIBRARY).expect(FAILED);

    let result = work.join("result");
    fs::create_dir_all(&result).expect("made");
    for name in [format!("lib{LIBRARY}.a"), format!("{LIBRARY}.lib")] {
        let made = work.join("out").join(&name);
        if made.exists() {
            fs::rename(made, result.join(name)).expect("moved");
        }
    }

    let queries = result.join("queries");
    fs::create_dir_all(&queries).expect("made");
    let helix = packages["helix"].join("runtime/queries");
    for grammar in grammars {
        for kind in KINDS {
            let mut text = query(&helix, grammar.queries, kind, 0);
            if kind == "tags" {
                text += &more_tags(&helix, grammar, &packages[grammar.package], !text.is_empty());
            }
            fs::write(queries.join(format!("{}.{kind}.scm", grammar.name)), text).expect("written");
        }
    }
    // Someone else's build may have come first: theirs is as good.
    if let Err(error) = fs::rename(&result, kept)
        && !finished.exists()
    {
        panic!("{} could not be moved to {}: {error}", result.display(), kept.display());
    }
}

fn compile(work: &Path, source: PathBuf) -> Vec<PathBuf> {
    let mut c = compiler(work);
    c.include(&source).file(source.join("parser.c"));
    if source.join("scanner.c").exists() {
        c.file(source.join("scanner.c"));
    }
    let mut objects = c.try_compile_intermediates().expect(FAILED);
    let scanner = source.join("scanner.cc");
    if scanner.exists() {
        let mut cpp = compiler(work);
        cpp.cpp(true).std("c++17").include(&source).file(scanner);
        objects.extend(cpp.try_compile_intermediates().expect(FAILED));
    }
    objects
}

fn compiler(work: &Path) -> cc::Build {
    let out = work.join("out");
    fs::create_dir_all(&out).expect("made");
    let mut compiler = cc::Build::new();
    compiler.out_dir(out).opt_level(2).debug(false).warnings(false).cargo_metadata(false);
    compiler.flag_if_supported("/utf-8");
    compiler
}

/// A query, with each `; inherits: ecma,_jsx` line replaced by those files
/// where the line is: what comes after it is later, and later patterns win.
/// Empty where Helix has none.
fn query(folder: &Path, name: &str, kind: &str, depth: usize) -> String {
    assert!(depth < 5, "{name}'s {kind} inherit from one another");
    let Ok(text) = fs::read_to_string(folder.join(name).join(format!("{kind}.scm"))) else {
        return String::new();
    };
    let mut whole = String::new();
    for line in text.lines() {
        let inherited = line.trim().strip_prefix(';').and_then(|rest| rest.split_once("inherits:"));
        if let Some((_, parents)) = inherited {
            for parent in parents.split(',') {
                whole += &query(folder, parent.trim(), kind, depth + 1);
            }
        } else {
            whole += line;
        }
        whole.push('\n');
    }
    whole
}

/// What Helix's queries for a text's definitions leave out. TypeScript's have
/// only what JavaScript has not; and where it has none at all, those who wrote
/// the grammar may have some.
fn more_tags(helix: &Path, grammar: &Grammar, package: &Path, has_some: bool) -> String {
    if grammar.package == "typescript" {
        return query(helix, "_javascript", "tags", 0);
    }
    let own = package.join("queries").join("tags.scm");
    if has_some { String::new() } else { fs::read_to_string(own).unwrap_or_default() }
}

/// The text after `name`.
fn quoted_after<'a>(text: &'a str, name: &str) -> &'a str {
    text.split_once(name).unwrap_or_else(|| panic!("no {name}")).1
}

/// The first quoted text after `name`.
fn quoted<'a>(text: &'a str, name: &str) -> &'a str {
    quoted_after(text, name).split('"').nth(1).unwrap_or_else(|| panic!("no {name}\"…\""))
}

/// mise.toml's `zig = "…"`.
fn pinned_zig(tools: &str) -> String {
    let line = tools.lines().find(|line| line.starts_with("zig = ")).expect("mise.toml pins zig");
    quoted(line, "zig = ").to_owned()
}

/// The sources into zig-pkg/<hash>, by the pinned Zig: OVERTERM_ZIG, the one
/// on PATH, or mise's, which installs it the first time.
fn fetch(folder: &Path, version: &str) {
    let pinned = format!("zig@{version}");
    let candidates: [Vec<OsString>; 3] = [
        env::var_os("OVERTERM_ZIG").into_iter().collect(),
        vec!["zig".into()],
        ["mise", "exec", &pinned, "--", "zig"].map(Into::into).to_vec(),
    ];
    for words in candidates.iter().filter(|words| !words.is_empty()) {
        let command = || {
            let mut command = Command::new(&words[0]);
            command.args(&words[1..]);
            command
        };
        // Not in the repository, where mise.toml may not be trusted yet.
        let answer = command().arg("version").current_dir(env::temp_dir()).output();
        if answer.is_ok_and(|out| String::from_utf8_lossy(&out.stdout).trim() == version) {
            let status = command().args(["build", "--fetch"]).current_dir(folder).status();
            assert!(
                status.is_ok_and(|status| status.success()),
                "Zig could not fetch the grammars core/crates/syntax/grammars pins"
            );
            return;
        }
    }
    panic!(
        "Zig {version} was not found: not in OVERTERM_ZIG, not on PATH, and not through mise.\n\
         Install mise (https://mise.jdx.dev), or Zig {version} itself \
         (https://ziglang.org/download), and build again (docs/rust.md)."
    );
}
