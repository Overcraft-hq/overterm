//! The checkout's `.apns` files, as Swift's `SimulatorSettingTests` lays
//! them out: bounded, never a link, a dependency or a hidden folder, never
//! the home folder or above it.
#![cfg(unix)]

use std::path::{Path, PathBuf};

use overterm_simulator::push::{Limits, files};

fn names(found: &[PathBuf], checkout: &Path) -> Vec<String> {
    found
        .iter()
        .map(|it| it.strip_prefix(checkout).unwrap().to_string_lossy().into_owned())
        .collect()
}

#[test]
fn the_search_is_bounded_and_never_the_home_folder() {
    let temporary = tempfile::tempdir().unwrap();
    let base = temporary.path().canonicalize().unwrap();
    let home = base.join("home");
    let checkout = home.join("work/shop");
    for path in [
        "push/hello.apns",
        "a.APNS",
        "push/readme.md",
        "node_modules/dep/x.apns",
        ".hidden/y.apns",
        "1/2/3/deep.apns",
    ] {
        let file = checkout.join(path);
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(file, "{}").unwrap();
    }
    std::os::unix::fs::symlink(checkout.join("push"), checkout.join("link")).unwrap();
    let search = |root: &Path, limits: Limits| names(&files(root, &home, limits), &checkout);
    assert_eq!(
        search(&checkout, Limits::default()),
        ["1/2/3/deep.apns", "a.APNS", "push/hello.apns"],
        "no dependencies, hidden folders or links"
    );
    assert_eq!(
        search(&checkout, Limits { depth: 1, ..Limits::default() }),
        ["a.APNS", "push/hello.apns"],
        "no deeper than asked"
    );
    assert_eq!(search(&checkout, Limits { files: 1, ..Limits::default() }).len(), 1);
    assert!(
        search(&checkout, Limits { entries: 1, ..Limits::default() }).is_empty(),
        "an entry budget ends it"
    );
    assert_eq!(
        search(&checkout.join("push/.."), Limits::default()).len(),
        3,
        "a path with `..` in it is the folder it names"
    );
    assert!(files(&home, &home, Limits::default()).is_empty(), "the home folder is no checkout");
    assert!(files(&base, &home, Limits::default()).is_empty(), "nor a folder above it");
    assert!(files(Path::new("/"), &home, Limits::default()).is_empty(), "nor /");
    assert!(
        files(Path::new("work/shop"), &home, Limits::default()).is_empty(),
        "nor a relative path"
    );
}
