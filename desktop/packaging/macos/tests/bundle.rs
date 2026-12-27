//! A bundle is made of stand-ins, each this package's own program, and macOS is
//! asked about it. No app is started.

#![cfg(target_os = "macos")]

use std::fs;
use std::path::Path;
use std::process::Command;

use overterm_bundle::{APP, COMMAND, PROGRAM, Parts, READERS, SMALLEST, make};

/// What Cargo and `make rust-licenses` would have left.
fn parts(built: &Path) -> Parts {
    let programs = built.join("programs");
    let licenses = built.join("licenses");
    fs::create_dir_all(&programs).unwrap();
    fs::create_dir_all(licenses.join("texts")).unwrap();
    for name in [PROGRAM].iter().chain(&READERS).chain([&COMMAND]) {
        fs::copy(env!("CARGO_BIN_EXE_overterm-bundle"), programs.join(name)).unwrap();
    }
    fs::write(licenses.join("index.json"), "[]").unwrap();
    fs::write(licenses.join("texts/mit.txt"), "MIT").unwrap();
    let icon = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../../Resources/AppIcon.png");
    Parts { programs, licenses, icon, build: "45".into(), identity: None }
}

fn said(program: &str, arguments: &[&str], of: &Path) -> Option<String> {
    let said = Command::new(program).args(arguments).arg(of).output().unwrap();
    said.status.success().then(|| String::from_utf8(said.stdout).unwrap().trim().to_owned())
}

#[test]
fn a_bundle_is_whole_and_signed() {
    let (built, folder) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let parts = parts(built.path());
    let made = make(&parts, folder.path()).unwrap();
    let bundle = folder.path().join("Overterm Preview.app");
    assert_eq!(
        (made.bundle.as_path(), made.says.as_str()),
        (bundle.as_path(), "Overterm Preview 0.0.0 (none)")
    );
    let info = bundle.join("Contents/Info.plist");
    assert!(said("/usr/bin/plutil", &["-lint"], &info).is_some());
    let value = |key| said("/usr/bin/plutil", &["-extract", key, "raw", "-o", "-"], &info);
    for (key, expected) in [
        ("CFBundleIdentifier", APP.id),
        ("CFBundleName", APP.name),
        ("CFBundleExecutable", PROGRAM),
        ("CFBundleShortVersionString", "0.0.0"),
        ("CFBundleVersion", "45"),
        ("OvertermCommit", "none"),
        ("LSMinimumSystemVersion", &SMALLEST.to_string()),
    ] {
        assert_eq!(value(key).as_deref(), Some(expected), "{key}");
    }
    assert!(value("NSMicrophoneUsageDescription").unwrap().contains("Overterm Preview"));
    // Every program lies where it is looked for, and starts from there.
    let own = READERS.iter().chain([&PROGRAM]).map(|it| bundle.join("Contents/MacOS").join(it));
    for program in own.chain([bundle.join("Contents/Helpers").join(COMMAND)]) {
        assert!(Command::new(&program).arg("--version").output().unwrap().status.success());
        assert!(said("/usr/bin/codesign", &["--verify", "--strict"], &program).is_some());
    }
    assert!(said("/usr/bin/codesign", &["--verify", "--deep", "--strict"], &bundle).is_some());
    let resources = bundle.join("Contents/Resources");
    assert!(resources.join("licenses/texts/mit.txt").is_file());
    assert_eq!(&fs::read(resources.join("AppIcon.icns")).unwrap()[..4], b"icns");
    // Another takes its place, with nothing of it left.
    fs::write(resources.join("old"), "").unwrap();
    make(&parts, folder.path()).unwrap();
    assert!(!resources.join("old").exists());
    assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
}

/// As `make rust-app` calls it, with Cargo's folder anywhere else than the checkout.
#[test]
fn the_licences_are_taken_from_beside_the_programs() {
    let (built, folder) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let parts = parts(built.path());
    let mut packs = Command::new(env!("CARGO_BIN_EXE_overterm-bundle"));
    packs.arg(&parts.programs).arg(folder.path()).env_remove("SIGN_IDENTITY");
    let made = packs.output().unwrap();
    assert!(made.status.success(), "{}", String::from_utf8_lossy(&made.stderr));
    let resources = folder.path().join("Overterm Preview.app/Contents/Resources");
    assert_eq!(fs::read_to_string(resources.join("licenses/texts/mit.txt")).unwrap(), "MIT");
}

#[test]
fn what_is_missing_or_strange_leaves_the_old_one() {
    let (built, folder) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let parts = parts(built.path());
    make(&parts, folder.path()).unwrap();
    let bundle = folder.path().join("Overterm Preview.app");
    fs::remove_file(parts.programs.join(READERS[1])).unwrap();
    let why = make(&parts, folder.path()).unwrap_err();
    assert!(why.contains(READERS[1]), "{why}");
    fs::write(parts.programs.join(READERS[1]), "#!/bin/sh\n").unwrap();
    assert!(make(&parts, folder.path()).unwrap_err().contains("no program"));
    assert!(said("/usr/bin/codesign", &["--verify", "--deep"], &bundle).is_some());
    // What is no app of ours isn't removed for one.
    let folder = tempfile::tempdir().unwrap();
    let theirs = folder.path().join("Overterm Preview.app");
    fs::create_dir(&theirs).unwrap();
    fs::write(theirs.join("notes.txt"), "mine").unwrap();
    assert!(make(&parts, folder.path()).unwrap_err().contains("no app of ours"));
    assert_eq!(fs::read_to_string(theirs.join("notes.txt")).unwrap(), "mine");
}
