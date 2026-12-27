//! What a cluster says, looked up in a checkout and given to git: a throwaway one,
//! with nobody's git configuration.

use std::fs;
use std::path::Path;
use std::process::Command;

use overterm_kube_gitops::git::{self, Commit, Found, Ref};
use overterm_kube_gitops::path::{Inside, Place};
use proptest::prelude::*;
use tempfile::TempDir;

const COMMIT: &str = "a77b0d1e2f3a4b5c6d7e8f9a0b1c2d3e4f5a6b7c";

/// `apps/web`, `deploy/fake-dev` and a file, in a folder of its own.
fn checkout() -> (TempDir, std::path::PathBuf) {
    let folder = tempfile::tempdir().unwrap();
    let root = folder.path().join("shop");
    fs::create_dir_all(root.join("apps/web")).unwrap();
    fs::create_dir_all(root.join("deploy/fake-dev")).unwrap();
    fs::write(root.join("x"), "x").unwrap();
    fs::write(root.join("apps/web/a.yaml"), "w").unwrap();
    fs::write(root.with_file_name("gitconfig"), "").unwrap();
    (folder, root)
}

fn inside(path: &str, root: &Path) -> Inside {
    match Place::of(path, root) {
        Place::There(inside) => inside,
        other => panic!("{path}: {other:?}"),
    }
}

#[track_caller]
fn is(place: Place, said: &str) {
    assert_eq!(place.to_string(), said, "{place:?}");
}

#[test]
fn a_path_is_where_it_really_is() {
    let (_folder, root) = checkout();
    let of = |path| Place::of(path, &root);
    assert_eq!(inside("./deploy/fake-dev/", &root).path(), "deploy/fake-dev");
    assert_eq!(inside(" apps//./web ", &root).path(), "apps/web");
    assert_eq!(inside("apps/web/a.yaml", &root).path(), "apps/web/a.yaml");
    for top in ["", ".", "./", "apps/.."] {
        assert_eq!(inside(top, &root).path(), "", "{top:?}");
        is(of(top), "the repository's root");
    }
    assert_eq!(of("apps/cron"), Place::Missing("apps/cron".into()));
    is(of("apps/cron"), "path apps/cron is not on this branch");
    is(of("apps/cron/deep/../x"), "path apps/cron/x is not on this branch");
    is(of("x/y"), "path x/y is not on this branch");
    assert_eq!(inside("nothing/../apps/web", &root).path(), "apps/web");
    // Where a disk takes one for the other, it is called as git has it.
    if root.join("APPS").exists() {
        assert_eq!(inside("APPS/Web", &root).path(), "apps/web");
    }
}

#[test]
fn a_path_that_leaves_the_checkout_is_refused() {
    let (folder, root) = checkout();
    let of = |path| Place::of(path, &root);
    fs::create_dir(folder.path().join("shop-evil")).unwrap();
    for path in
        ["..", "../outside", "apps/../../outside", "../shop-evil", "../shop", "nothing/../.."]
    {
        is(of(path), &format!("outside the checkout: {path}"));
    }
    is(of("/etc"), "an absolute path: /etc");
    is(of("  /etc"), "an absolute path: /etc");
    is(of("apps\0/web"), "no path: apps\\0/web");
    is(Place::of("x", &folder.path().join("none")), "no checkout to look in: x");
    let long = Place::of(&format!("../{}", "x\n".repeat(5_000)), &root).to_string();
    assert!(long.len() < 1_000 && !long.contains('\n'), "{long}");
}

#[cfg(unix)]
#[test]
fn a_link_is_followed_and_never_out() {
    use std::os::unix::fs::symlink;
    let (folder, root) = checkout();
    let evil = folder.path().join("evil");
    fs::create_dir_all(evil.join("deep")).unwrap();
    symlink(&evil, root.join("escape")).unwrap();
    symlink(folder.path().join("nothing"), root.join("dangling")).unwrap();
    symlink("round", root.join("round")).unwrap();
    symlink("apps/web", root.join("web")).unwrap();
    symlink("../..", root.join("apps/up")).unwrap();
    let of = |path| Place::of(path, &root);
    assert_eq!(inside("web", &root).path(), "apps/web");
    // As the system goes up from a link: from where it leads.
    assert_eq!(inside("web/..", &root).path(), "apps");
    for path in ["escape", "escape/deep", "escape/../shop/x", "apps/up/shop"] {
        is(of(path), &format!("outside the checkout: {path}"));
    }
    for path in ["dangling", "dangling/x", "round", "round/x"] {
        is(of(path), &format!("a path that can't be followed: {path}"));
    }
}

#[cfg(windows)]
#[test]
fn a_name_that_is_a_path_on_windows_is_none() {
    let (_folder, root) = checkout();
    for path in ["C:", "C:x", r"apps\web", r"..\x", r"C:\Windows", "x:stream", r"\\server\share"] {
        let place = Place::of(path, &root);
        assert!(matches!(place, Place::Refused(_)), "{path}: {place:?}");
    }
}

#[test]
fn a_path_an_application_looks_at() {
    let (_folder, root) = checkout();
    let of = |path| Place::of_generate_path(path, "apps/web", &root).to_string();
    assert_eq!(of("/deploy"), "deploy", "from the top of the repository");
    assert_eq!(of("/"), "the repository's root");
    assert_eq!(of("."), "apps/web");
    assert_eq!(of("../../deploy"), "deploy");
    assert_eq!(of("../../../x"), "outside the checkout: apps/web/../../../x");
    assert_eq!(of("/../x"), "outside the checkout: /../x");
    let odd = Place::of_generate_path(".", "/etc", &root);
    assert_eq!(odd.to_string(), "an absolute path: /etc");
}

#[test]
fn a_commit_is_hexadecimal_and_nothing_else() {
    assert_eq!(Commit::of(" A77B0D1\n").unwrap().to_string(), "a77b0d1");
    assert_eq!(Commit::of(COMMIT).unwrap().to_string(), COMMIT);
    let long = format!("{COMMIT}0");
    for text in
        ["", "main", "--all", "HEAD~1", "a77b0d", "a77b0d1^{tree}", "a..b", "a77b0dż", &long]
    {
        assert_eq!(Commit::of(text), None, "{text:?}");
    }
}

#[test]
fn a_ref_is_one_git_would_make() {
    assert_eq!(Ref::of("refs/heads/fix/orders").unwrap().to_string(), "refs/heads/fix/orders");
    assert!(Ref::of("refs/tags/v1.2.3").is_some() && Ref::of("refs/remotes/origin/main").is_some());
    let of = |name: &str| Ref::of_remote("origin", name).map(|name| name.to_string());
    assert_eq!(of("fix/orders").as_deref(), Some("refs/remotes/origin/fix/orders"));
    for name in [
        "-x",
        "--output=f",
        "a/-x",
        "a..b",
        "main@{1}",
        "has space",
        "a\0b",
        "a\nb",
        "x~1",
        "x^",
        "a:b",
        "*",
        "x?",
        "x[1]",
        r"a\b",
        "/main",
        "main/",
        "main.lock",
        "a.lock/b",
        ".hidden",
        "a/.b",
        "main.",
        "a//b",
        "@",
        "",
        "a\u{a0}b",
    ] {
        assert_eq!(of(name), None, "{name:?}");
        assert_eq!(Ref::of(&format!("refs/heads/{name}")), None, "{name:?}");
    }
    for whole in ["main", "refs/heads", "HEAD", "refs/stash", "--refs/heads/x", "refs/notes/x"] {
        assert_eq!(Ref::of(whole), None, "{whole}");
    }
    for remote in ["-o", "--upload-pack=x", "a/b", "", "a b"] {
        assert_eq!(Ref::of_remote(remote, "main"), None, "{remote:?}");
    }
}

#[test]
fn what_git_is_given() {
    let (_folder, root) = checkout();
    let (short, whole) = (Commit::of("a77b0d1").unwrap(), Commit::of(COMMIT).unwrap());
    let web = inside("apps/web", &root);
    let all = [inside("", &root), web.clone(), inside("./apps/web", &root)];
    let range = format!("a77b0d1..{COMMIT}");
    let literal = "--literal-pathspecs";
    assert_eq!(
        short.verify(),
        [literal, "rev-parse", "--verify", "--end-of-options", "a77b0d1^{commit}"]
    );
    assert_eq!(
        git::count(&short, &whole, &[web]).unwrap(),
        [literal, "rev-list", "--count", "--end-of-options", &range, "--", "apps/web"]
    );
    let changed = git::changed(&short, &all).unwrap();
    assert_eq!(changed[changed.len() - 3..], ["--", ".", "apps/web"], "each once");
    assert_eq!((git::count(&short, &whole, &[]), git::changed(&short, &[])), (None, None));
}

/// Runs git as nobody in particular.
fn git_in(root: &Path, words: &[impl AsRef<std::ffi::OsStr>]) -> (bool, String, String) {
    let done = Command::new("git")
        .args(["-c", "user.name=Acme", "-c", "user.email=dev@acme.example"])
        .args(["-c", "commit.gpgsign=false", "-c", "core.autocrlf=false"])
        .args(words)
        .current_dir(root)
        .env("GIT_CONFIG_GLOBAL", root.with_file_name("gitconfig"))
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("LC_ALL", "C")
        .env_remove("GIT_DIR")
        .env_remove("GIT_WORK_TREE")
        .env_remove("GIT_INDEX_FILE")
        .output()
        .expect("git");
    let text = |bytes: Vec<u8>| String::from_utf8(bytes).unwrap().trim_end_matches('\n').to_owned();
    (done.status.success(), text(done.stdout), text(done.stderr))
}

#[test]
fn git_does_as_it_is_asked() {
    let (_folder, root) = checkout();
    let run = |words: &[&str]| {
        let (is_well, output, errors) = git_in(&root, words);
        assert!(is_well, "{words:?}: {errors}");
        output
    };
    run(&["init", "-q", "-b", "main"]);
    run(&["add", "."]);
    run(&["commit", "-qm", "first"]);
    let first = Commit::of(&run(&["rev-parse", "HEAD"])).unwrap();
    fs::write(root.join("apps/web/ż \"b\".yaml"), "b").unwrap_or_else(|_| {
        // No quotes in a name on Windows.
        fs::write(root.join("apps/web/ż b.yaml"), "b").unwrap();
    });
    fs::write(root.join("x"), "y").unwrap();
    run(&["add", "."]);
    run(&["commit", "-qm", "second"]);
    let second = Commit::of(&run(&["rev-parse", "HEAD"])).unwrap();

    let find = |words: Vec<String>| {
        let (is_well, output, errors) = git_in(&root, &words);
        Found::of(is_well, &output, &errors)
    };
    let short = Commit::of(&second.to_string()[..7]).unwrap();
    assert_eq!(find(short.verify()), Found::One(second.clone()));
    assert_eq!(find(Ref::of("refs/heads/main").unwrap().verify()), Found::One(second.clone()));
    assert_eq!(find(Ref::of("refs/heads/none").unwrap().verify()), Found::None);
    assert_eq!(find(Commit::of(&"0123456789".repeat(4)).unwrap().verify()), Found::None);
    let tree = Commit::of(&run(&["rev-parse", "HEAD^{tree}"])).unwrap();
    assert_eq!(find(tree.verify()), Found::None, "a tree is no commit");
    assert_eq!(find(git::merge_base(&first)), Found::One(first.clone()));

    let output = |words: Vec<String>| {
        let (is_well, output, errors) = git_in(&root, &words);
        assert!(is_well, "{words:?}: {errors}");
        output
    };
    let (web, top) = ([inside("apps/web", &root)], [inside("", &root)]);
    assert_eq!(output(git::count(&first, &second, &web).unwrap()), "1");
    assert_eq!(output(git::count(&second, &second, &web).unwrap()), "0");
    let deploy = [inside("deploy", &root)];
    assert_eq!(output(git::count(&first, &second, &deploy).unwrap()), "0");
    let changed = output(git::changed(&first, &web).unwrap());
    let files: Vec<&str> = git::files(&changed).collect();
    assert!(files.len() == 1 && files[0].starts_with("apps/web/ż"), "{files:?}");
    assert_eq!(git::files(&output(git::changed(&first, &top).unwrap())).count(), 2);
    assert!(git_in(&root, &git::is_ancestor(&first, &second)).0);
    assert!(!git_in(&root, &git::is_ancestor(&second, &first)).0);
    let log = output(git::log(&first, &second, 5));
    assert!(log.ends_with(" second") && log.lines().count() == 1, "{log}");

    // What git would take for a pattern is a name.
    fs::create_dir(root.join("apps/[a-z]*")).unwrap_or_default();
    if let Place::There(odd) = Place::of("apps/[a-z]*", &root) {
        assert_eq!(output(git::count(&first, &second, &[odd]).unwrap()), "0");
    }
}

#[test]
fn a_prefix_of_several_commits_is_none_of_them() {
    let said = "error: short object ID a77b0d1 is ambiguous\nhint: The candidates are:\n\
                hint:   a77b0d1e2 commit 2026-11-01 - one\nfatal: Needed a single revision";
    assert_eq!(Found::of(false, "", said), Found::Several);
    assert_eq!(Found::of(false, "", "fatal: Needed a single revision"), Found::None);
    assert_eq!(Found::of(true, "", ""), Found::None);
    assert_eq!(Found::of(true, "a77b0d1", ""), Found::None, "git says it in full");
}

proptest! {
    #[test]
    fn whatever_is_looked_up_is_inside(path in "([a-z]{1,3}|\\.\\.|\\.|/|apps|web|\\PC){0,8}(/(\\.\\.|web|\\PC{0,4})){0,4}") {
        let (_folder, root) = checkout();
        let real = fs::canonicalize(&root).unwrap();
        for place in [Place::of(&path, &root), Place::of_generate_path(&path, "apps/web", &root)] {
            if let Place::There(inside) = &place {
                let there = fs::canonicalize(root.join(inside.path())).unwrap();
                prop_assert!(there.starts_with(&real) && !inside.path().starts_with(['/', '-']));
            }
            prop_assert!(!place.to_string().is_empty());
        }
    }
}
