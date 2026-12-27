//! A log line's `file:line` on the disk: a container's path through its
//! mounts, else looked for in the checkout (its tail at the top, then a
//! bounded walk down), never outside it.
//!
//! Unix only for now: the paths are read as a container writes them and as a
//! Mac or Linux checkout has them, `/`-separated and rooted at `/`. A Windows
//! checkout's (`C:\…`, `\\?\` from canonicalize) is not matched yet.
#![cfg(unix)]

use std::fs;
use std::path::{Path, PathBuf};

use overterm_logs::file_links::{self, LogLinkPlace, Mount};

struct Root {
    _folder: tempfile::TempDir,
    path: PathBuf,
}

fn root() -> Root {
    let folder = tempfile::tempdir().expect("a folder");
    let path = fs::canonicalize(folder.path()).expect("its real path");
    for file in [
        "shop/src/orders/handler.ts",
        "shop/lib/util.py",
        "shop/node_modules/x/handler.ts",
        "mounted/app.rb",
    ] {
        let file = path.join(file);
        fs::create_dir_all(file.parent().expect("a parent")).expect("folders");
        fs::write(&file, "x\n").expect("a file");
    }
    Root { _folder: folder, path }
}

fn text(path: &Path) -> String {
    path.to_str().expect("a path").to_owned()
}

fn resolved(token: &str, place: &LogLinkPlace, home: &str) -> Option<String> {
    file_links::resolve(token, place, home).map(|link| link.path)
}

#[test]
fn resolved_through_a_mount_the_tail_or_the_walk() {
    let root = root();
    let home = "/nowhere/home";
    let shop = text(&root.path.join("shop"));
    let mounted = LogLinkPlace::new(
        Some(&shop),
        true,
        vec![Mount::new("/srv", &text(&root.path.join("mounted")))],
        home,
    );
    let link = file_links::resolve("/srv/app.rb:3", &mounted, home).expect("found");
    assert_eq!(link.path, text(&root.path.join("mounted/app.rb")));
    assert_eq!(link.line, Some(3));
    let place = LogLinkPlace::new(Some(&shop), true, Vec::new(), home);
    let handler = format!("{shop}/src/orders/handler.ts");
    // The tail at the checkout's top: /app/src/... is src/... here.
    assert_eq!(resolved("/app/src/orders/handler.ts:42", &place, home), Some(handler.clone()));
    // The walk: only the name and one folder match; node_modules never.
    assert_eq!(resolved("/build/orders/handler.ts:1", &place, home), Some(handler));
    assert_eq!(resolved("util.py:9", &place, home), Some(format!("{shop}/lib/util.py")));
    assert_eq!(resolved("missing.ts:1", &place, home), None);
    assert_eq!(
        resolved("util.py:9", &LogLinkPlace::new(None, true, Vec::new(), home), home),
        None,
        "nowhere to look"
    );
    assert_eq!(file_links::search("handler.ts", &shop, 1, 12), None, "bounded");
}

/// A container's working-folder label is looked in only inside a git
/// checkout, never the home folder; a known checkout as it is.
#[test]
fn a_containers_label_only_inside_a_git_checkout() {
    let root = root();
    let shop = text(&root.path.join("shop"));
    let home = text(&root.path);
    let label = |checkout: &str| LogLinkPlace::new(Some(checkout), false, Vec::new(), &home);
    assert_eq!(file_links::usable_checkout(&label(&shop), &home), None, "no .git");
    let known = LogLinkPlace::new(Some(&shop), true, Vec::new(), &home);
    assert_eq!(file_links::usable_checkout(&known, &home), Some(shop.clone()), "a known checkout");
    assert_eq!(resolved("util.py:9", &label(&shop), &home), None);
    fs::create_dir_all(root.path.join("shop/.git")).expect("a .git");
    let src = format!("{shop}/src");
    assert_eq!(file_links::usable_checkout(&label(&src), &home), Some(src));
    assert!(resolved("util.py:9", &label(&shop), &home).is_some());
    assert_eq!(file_links::usable_checkout(&label(&home), &home), None, "never home itself");
    assert_eq!(file_links::usable_checkout(&label("/"), &home), None);
}

/// Only a regular file whose real path is inside a root: a link out of the
/// checkout, or a folder, is never opened.
#[cfg(unix)]
#[test]
fn a_link_out_of_the_checkout_is_not_opened() {
    let root = root();
    let shop = root.path.join("shop");
    let outside = root.path.join("secret.txt");
    fs::write(&outside, "s\n").expect("a file");
    std::os::unix::fs::symlink(&outside, shop.join("leak.txt")).expect("a link");
    let home = "/nowhere/home";
    let place = LogLinkPlace::new(Some(&text(&shop)), true, Vec::new(), home);
    assert_eq!(resolved("leak.txt:1", &place, home), None);
    assert_eq!(resolved("lib:1", &place, home), None, "a folder");
    std::os::unix::fs::symlink(shop.join("lib/util.py"), shop.join("util-link.py"))
        .expect("a link");
    assert_eq!(
        resolved("util-link.py:2", &place, home),
        Some(text(&shop.join("lib/util.py"))),
        "a link inside it, opened as its target"
    );
}

#[test]
fn a_tilde_is_the_home_folder() {
    let root = root();
    let shop = text(&root.path.join("shop"));
    let home = text(&root.path);
    let place = LogLinkPlace::new(Some(&shop), true, Vec::new(), &home);
    assert_eq!(
        resolved("~/shop/lib/util.py:1", &place, &home),
        Some(format!("{shop}/lib/util.py"))
    );
}
