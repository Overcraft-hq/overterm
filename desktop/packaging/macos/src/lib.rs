//! The app as a macOS bundle: what was built, the programs it starts beside it,
//! the `overterm` command, the licences and an icon, signed.
//!
//! | Module | What |
//! |---|---|
//! | `plist` | what the bundle says of itself |
//! | `machine` | what a program asks of the system it is to run on |
//! | `icon` | the shipped app's icon, turned to light, as macOS keeps one |
//!
//! It installs nothing and registers nothing: the bundle claims no file, no
//! folder, no link and no service, so that it takes none from the app that
//! people have.

mod icon;
mod machine;
mod plist;

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

pub use machine::{Asks, Version};
use overterm_platform::App;
pub use plist::read as version_of;

/// What the bundle is made for: its names are the app's own.
pub const APP: App = App::PREVIEW;
/// The app's own program.
pub const PROGRAM: &str = "overterm-app";
/// What it reads other people's files with. They are started from its own folder.
pub const READERS: [&str; 3] = ["overterm-model", "overterm-page", "overterm-picture"];
/// A pane's tools from a shell. In a folder of its own, which can be on a `PATH`
/// without the others.
pub const COMMAND: &str = "overterm";
/// DuckDB's library, which the database drivers link by name: carried in the
/// bundle's Frameworks (docs/rust.md, What the packaging must do for DuckDB).
pub const DUCKDB: &str = "libduckdb.dylib";
/// The oldest macOS it is for: the shipped app's. Nobody has tried an older one,
/// and a program of ours that asks for a newer one is refused.
pub const SMALLEST: Version = Version(15, 4, 0);

/// What a bundle is made of.
#[derive(Clone, Debug)]
pub struct Parts {
    /// Where Cargo put the programs.
    pub programs: PathBuf,
    /// Where `make rust-licenses` put them.
    pub licenses: PathBuf,
    /// The shipped app's icon, 1024 by 1024.
    pub icon: PathBuf,
    /// How many commits there are, which grows with every one.
    pub build: String,
    /// Who signs it, as `codesign` knows them. None: nobody (ad hoc), and to
    /// macOS every build is another app then.
    pub identity: Option<String>,
}

/// What was made.
#[derive(Clone, Debug)]
pub struct Made {
    pub bundle: PathBuf,
    /// As the app says it: its name, its version, its commit.
    pub says: String,
    pub bytes: u64,
    pub programs: Vec<(String, Asks)>,
}

/// Makes the bundle in `folder`, in the place of the one before. That one stays
/// until the new one is whole.
pub fn make(parts: &Parts, folder: &Path) -> Result<Made, String> {
    let bundle = folder.join(format!("{}.app", APP.name));
    let new = folder.join(format!("{}.app.new", APP.name));
    for old in [&bundle, &new] {
        ours(old)?;
    }
    let mut programs = Vec::new();
    let mut duckdb = None;
    for name in [PROGRAM].iter().chain(&READERS).chain([&COMMAND]) {
        let program = parts.programs.join(name);
        let bytes = fs::read(&program)
            .map_err(|error| format!("{} isn't there to pack: {error}", program.display()))?;
        let asks = Asks::of(&bytes).map_err(|error| format!("{name}: {error}"))?;
        let wants_duckdb = asks.libraries.iter().any(|it| *it == format!("@rpath/{DUCKDB}"));
        if wants_duckdb && duckdb.is_none() {
            duckdb = Some(built_duckdb(&parts.programs)?);
        }
        let carried: &[&str] = if wants_duckdb { &[DUCKDB] } else { &[] };
        asks.refusal_carrying(SMALLEST, carried)
            .map_or(Ok(()), |why| Err(format!("{name} {why}")))?;
        programs.push(((*name).to_owned(), asks));
    }
    let says = version_beside(&parts.programs.join(PROGRAM), duckdb.as_deref())?;
    let (number, commit) = plist::read(&says, APP.name)
        .ok_or_else(|| format!("{PROGRAM} says {says:?} for its version"))?;

    remove(&new)?;
    let contents = new.join("Contents");
    let (own, helpers) = (contents.join("MacOS"), contents.join("Helpers"));
    let resources = contents.join("Resources");
    for one in [&own, &helpers, &resources] {
        fs::create_dir_all(one).map_err(at(one))?;
    }
    for name in [PROGRAM].iter().chain(&READERS) {
        copy(&parts.programs.join(name), &own.join(name))?;
    }
    copy(&parts.programs.join(COMMAND), &helpers.join(COMMAND))?;
    let frameworks = contents.join("Frameworks");
    if let Some(library) = &duckdb {
        fs::create_dir_all(&frameworks).map_err(at(&frameworks))?;
        copy(library, &frameworks.join(DUCKDB))?;
        for name in [PROGRAM].iter().chain(&READERS) {
            let program = own.join(name);
            if fs::read(&program).is_ok_and(|bytes| {
                Asks::of(&bytes).is_ok_and(|it| it.libraries.iter().any(|l| l.ends_with(DUCKDB)))
            }) {
                let rpath = ["-add_rpath", "@executable_path/../Frameworks"];
                run(Command::new("/usr/bin/install_name_tool").args(rpath).arg(&program))?;
            }
        }
    }
    copy_all(&parts.licenses, &resources.join("licenses"))?;
    let drawn = fs::read(&parts.icon).map_err(at(&parts.icon))?;
    let drawn = icon::of(&drawn).map_err(|error| format!("the icon: {error}"))?;
    write(&resources.join(format!("{}.icns", plist::ICON)), &drawn)?;
    let said = plist::text(&APP, PROGRAM, number, &parts.build, commit, SMALLEST);
    write(&contents.join("Info.plist"), said.as_bytes())?;

    let carried = duckdb.is_some().then(|| frameworks.join(DUCKDB));
    sign(&new, &own, &helpers, carried.as_deref(), parts.identity.as_deref())?;
    // It loads from where it lies now, and is what was built.
    let now = version(&own.join(PROGRAM))?;
    if now != says {
        return Err(format!("in the bundle it says {now:?}, and not {says:?}"));
    }
    let bytes = size(&new).map_err(at(&new))?;
    remove(&bundle)?;
    fs::rename(&new, &bundle).map_err(at(&bundle))?;
    Ok(Made { bundle, says, bytes, programs })
}

/// What is removed for the new one is an app of this name, and nothing else that
/// lies there.
fn ours(bundle: &Path) -> Result<(), String> {
    let Ok(what) = fs::symlink_metadata(bundle) else { return Ok(()) };
    let said = fs::read_to_string(bundle.join("Contents/Info.plist")).unwrap_or_default();
    // One that was left half done says nothing yet.
    let is_begun = bundle.extension().is_some_and(|it| it == "new");
    match what.is_dir() && (is_begun || said.contains(&format!("<string>{}</string>", APP.id))) {
        true => Ok(()),
        false => Err(format!("{} is there, and no app of ours", bundle.display())),
    }
}

fn remove(bundle: &Path) -> Result<(), String> {
    match fs::remove_dir_all(bundle) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(at(bundle)(error)),
        _ => Ok(()),
    }
}

/// The libraries and programs first: what signs the app covers them. DuckDB's
/// own signature is another team's, which the hardened runtime refuses in an
/// app of ours: signed again.
fn sign(
    bundle: &Path,
    own: &Path,
    helpers: &Path,
    carried: Option<&Path>,
    identity: Option<&str>,
) -> Result<(), String> {
    let identity = identity.unwrap_or("-");
    let programs = READERS.iter().map(|it| own.join(it)).chain([helpers.join(COMMAND)]);
    let libraries = carried.map(Path::to_owned);
    for one in libraries.into_iter().chain(programs).chain([bundle.to_owned()]) {
        // No timestamp: that would ask a server.
        let signs = ["--force", "--timestamp=none", "--sign", identity];
        run(Command::new("/usr/bin/codesign").args(signs).arg(&one))?;
    }
    let checks = ["--verify", "--deep", "--strict"];
    run(Command::new("/usr/bin/codesign").args(checks).arg(bundle)).map(drop)
}

/// The app's own word. It opens no window for that.
fn version(program: &Path) -> Result<String, String> {
    version_beside(program, None)
}

/// The same, before it is in the bundle: DuckDB's library found where Cargo
/// left it.
fn version_beside(program: &Path, duckdb: Option<&Path>) -> Result<String, String> {
    let mut command = Command::new(program);
    if let Some(folder) = duckdb.and_then(Path::parent) {
        command.env("DYLD_LIBRARY_PATH", folder);
    }
    run(command.arg("--version")).map(|it| it.trim().to_owned())
}

/// The DuckDB library the build linked: `database-duckdb`'s build script puts
/// it in its OUT_DIR, beside the programs' folder. The newest, where several
/// builds left one.
fn built_duckdb(programs: &Path) -> Result<PathBuf, String> {
    let build = programs.join("build");
    let mut found: Vec<(std::time::SystemTime, PathBuf)> = Vec::new();
    // `build/<crate>-<hash>/out`, or Cargo's newer `build/<crate>/<hash>/out`.
    let mut outs = Vec::new();
    for one in fs::read_dir(&build).map_err(at(&build))?.flatten() {
        let name = one.file_name().to_string_lossy().into_owned();
        if name.starts_with("overterm-database-duckdb-") {
            outs.push(one.path().join("out"));
        } else if name == "overterm-database-duckdb" {
            let hashes = fs::read_dir(one.path()).map_err(at(&one.path()))?.flatten();
            outs.extend(hashes.map(|it| it.path().join("out")));
        }
    }
    for out in outs {
        let library = out.join("duckdb").join(DUCKDB);
        if let Ok(when) = fs::metadata(&library).and_then(|it| it.modified()) {
            found.push((when, library));
        }
    }
    found.sort();
    found.pop().map(|it| it.1).ok_or_else(|| {
        format!("{PROGRAM} links {DUCKDB}, and no build of it is under {}", build.display())
    })
}

fn run(command: &mut Command) -> Result<String, String> {
    let name = command.get_program().to_string_lossy().into_owned();
    let said = command.output().map_err(|error| format!("{name}: {error}"))?;
    if said.status.success() {
        return Ok(String::from_utf8_lossy(&said.stdout).into_owned());
    }
    Err(format!("{name}: {}, {}", said.status, String::from_utf8_lossy(&said.stderr).trim()))
}

fn at(path: &Path) -> impl Fn(io::Error) -> String {
    let path = path.display().to_string();
    move |error| format!("{path}: {error}")
}

fn write(to: &Path, bytes: &[u8]) -> Result<(), String> {
    fs::write(to, bytes).map_err(at(to))
}

fn copy(from: &Path, to: &Path) -> Result<(), String> {
    fs::copy(from, to).map(drop).map_err(at(from))
}

fn copy_all(from: &Path, to: &Path) -> Result<(), String> {
    fs::create_dir_all(to).map_err(at(to))?;
    let mut count = 0;
    for one in fs::read_dir(from).map_err(at(from))? {
        let one = one.map_err(at(from))?;
        let to = to.join(one.file_name());
        match one.file_type().map_err(at(from))?.is_dir() {
            true => copy_all(&one.path(), &to)?,
            false => copy(&one.path(), &to)?,
        }
        count += 1;
    }
    (count > 0).then_some(()).ok_or_else(|| format!("{} is empty", from.display()))
}

fn size(folder: &Path) -> io::Result<u64> {
    let mut all = 0;
    for one in fs::read_dir(folder)? {
        let one = one?;
        let what = one.metadata()?;
        all += if what.is_dir() { size(&one.path())? } else { what.len() };
    }
    Ok(all)
}
