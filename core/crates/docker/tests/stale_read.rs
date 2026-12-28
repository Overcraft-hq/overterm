//! A service's image against its build folder's git, and a project's files'
//! stamp — read from folders of the test's own.

use std::path::Path;
use std::process::Command;

use overterm_docker::compose::ComposeProject;
use overterm_docker::{facts, stale};

/// The test's git: the person's own settings left out.
fn git(folder: &Path, arguments: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .args(arguments)
        .current_dir(folder)
        .env("GIT_CONFIG_GLOBAL", if cfg!(windows) { "NUL" } else { "/dev/null" })
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_NAME", "t")
        .env("GIT_AUTHOR_EMAIL", "t@example.invalid")
        .env("GIT_COMMITTER_NAME", "t")
        .env("GIT_COMMITTER_EMAIL", "t@example.invalid")
        .env("GIT_AUTHOR_DATE", "@2000000000 +0000")
        .env("GIT_COMMITTER_DATE", "@2000000000 +0000")
        .output()
        .ok()?;
    output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

#[test]
fn commits_and_edits_newer_than_the_image_are_counted() {
    if git(Path::new("."), &["--version"]).is_none() {
        return;
    }
    let repository = tempfile::tempdir().unwrap();
    let top = repository.path();
    git(top, &["init", "-q"]).unwrap();
    let api = top.join("api");
    std::fs::create_dir(&api).unwrap();
    std::fs::write(api.join("main.go"), "package main\n").unwrap();
    git(top, &["add", "."]).unwrap();
    git(top, &["commit", "-q", "-m", "one"]).unwrap();
    // The commit is at 2_000_000_000: an image made before it is older.
    assert_eq!(stale::read(&api, 1_900_000_000, git), 1);
    assert_eq!(stale::read(&api, 2_100_000_000, git), 0, "made after it");
    // An edit not committed counts by its file's time, now.
    std::fs::write(api.join("new.go"), "package main\n").unwrap();
    assert_eq!(stale::read(&api, 2_100_000_000, git), 0, "the edit is older than 2036");
    assert_eq!(stale::read(&api, 1_000_000_000, git), 2);
    // No repository, no folder: nothing to say.
    let plain = tempfile::tempdir().unwrap();
    assert_eq!(stale::read(plain.path(), 0, git), 0);
    assert_eq!(stale::read(&top.join("gone"), 0, git), 0);
}

fn project(folder: &Path, files: &[&str]) -> ComposeProject {
    ComposeProject {
        name: "shop".into(),
        working_dir: Some(folder.to_string_lossy().into_owned()),
        config_files: files
            .iter()
            .map(|it| folder.join(it).to_string_lossy().into_owned())
            .collect(),
        services: Vec::new(),
        planned: false,
    }
}

#[test]
fn a_projects_stamp_changes_with_its_files() {
    let folder = tempfile::tempdir().unwrap();
    std::fs::write(folder.path().join("compose.yaml"), "services: {}\n").unwrap();
    let shop = project(folder.path(), &["compose.yaml"]);
    let before = facts::stamp(&shop).expect("its file is here");
    assert_eq!(before.files.len(), 2, "the file and its .env");
    assert!(before.files.values().any(|it| it == "-"), "no .env yet");
    std::fs::write(folder.path().join(".env"), "COMPOSE_PROFILES=dev\n").unwrap();
    assert_ne!(facts::stamp(&shop), Some(before), ".env counts");
    // None of its files here: a remote engine's project.
    assert_eq!(facts::stamp(&project(Path::new("/nowhere/at/all"), &["compose.yaml"])), None);
    let planned = ComposeProject { planned: true, ..project(folder.path(), &["compose.yaml"]) };
    assert_eq!(facts::stamp(&planned), None);
}
