//! `gh` as Overterm runs it, against a stand-in of the test's own: a script
//! that writes down what it was asked and answers with what Swift's answers
//! give the readers. Never the real `gh`, never GitHub.
#![cfg(unix)]

use std::path::{Path, PathBuf};

use overterm_answers::load;
use overterm_github::program::{Gh, GhError, STAND_IN};
use overterm_github::pull_request::{LIST_FIELDS, Summary};
use overterm_platform::process::warden::Guard;
use overterm_platform::process::{Cancel, Processes};
use overterm_platform::{App, Platform};

const APP: App = App { id: "overterm.test.github", name: "Test", folder: "test-github" };

const SCRIPT: &str = r#"#!/bin/sh
here=$(dirname "$0")
printf '%s|%s|%s|%s\n' "$*" "${GIT_DIR-unset}" "$GIT_TERMINAL_PROMPT" "$(pwd -P)" >> "$here/asked"
case "$*" in
  "pr list"*) cat "$here/list"; exit 0;;
  "pr view"*) echo 'To get started with GitHub CLI, please run:  gh auth login' >&2; exit 4;;
  quiet) exit 1;;
esac
echo "unknown: $*" >&2
exit 64
"#;

struct World {
    folder: PathBuf,
    gh: Gh,
    _platform: Platform,
    _temporary: tempfile::TempDir,
}

impl World {
    fn new() -> World {
        use std::os::unix::fs::PermissionsExt;
        let temporary = tempfile::tempdir().unwrap();
        let folder = temporary.path().canonicalize().unwrap();
        let program = folder.join("gh");
        std::fs::write(&program, SCRIPT).unwrap();
        std::fs::set_permissions(&program, PermissionsExt::from_mode(0o755)).unwrap();
        let list = load("github", "pull-request-list").cases()[0].input["output"]
            .as_str()
            .unwrap()
            .to_owned();
        std::fs::write(folder.join("list"), list).unwrap();
        let platform = Platform::isolated(APP).unwrap();
        let processes = Processes::new(Guard::Nobody).unwrap();
        let environment = platform.environment().with("GIT_DIR", "/elsewhere/.git");
        let gh = Gh::at(&processes, &program, &environment);
        World { folder, gh, _platform: platform, _temporary: temporary }
    }

    fn run(&self, words: &[&str]) -> Result<String, GhError> {
        let words: Vec<String> = words.iter().map(|it| (*it).to_owned()).collect();
        self.gh.run(&self.folder, &words, &Cancel::new())
    }

    fn asked(&self) -> Vec<String> {
        std::fs::read_to_string(self.folder.join("asked"))
            .unwrap()
            .lines()
            .map(str::to_owned)
            .collect()
    }
}

#[test]
fn a_list_is_read_from_what_gh_prints() {
    let world = World::new();
    let output = world.run(&["pr", "list", "--json", LIST_FIELDS]).unwrap();
    let list = Summary::parse_list(output.as_bytes()).unwrap();
    assert_eq!(list.iter().map(|it| it.number).collect::<Vec<_>>(), [12, 11, 9, 8, 7]);
    let folder = world.folder.to_string_lossy().into_owned();
    assert_eq!(
        world.asked(),
        [format!("pr list --json {LIST_FIELDS}|unset|0|{folder}")],
        "no other repository named, nothing asked"
    );
}

#[test]
fn a_failure_is_said_plainly() {
    let world = World::new();
    assert_eq!(
        world.run(&["pr", "view", "12"]),
        Err(GhError::Failed("Not logged in to GitHub — run gh auth login.".to_owned()))
    );
    assert_eq!(world.run(&["quiet"]), Err(GhError::Failed("gh failed.".to_owned())));
}

#[test]
fn a_missing_program_is_said_as_that() {
    let world = World::new();
    let processes = Processes::new(Guard::Nobody).unwrap();
    let gone = Gh::at(&processes, Path::new("/nonexistent/gh"), &world._platform.environment());
    let answer = gone.run(&world.folder, &["pr".to_owned()], &Cancel::new());
    assert!(matches!(answer, Err(GhError::Failed(_))), "{answer:?}");
}

#[cfg(not(target_os = "macos"))]
#[test]
fn gh_is_found_on_the_path() {
    let world = World::new();
    let processes = Processes::new(Guard::Nobody).unwrap();
    let environment =
        world._platform.environment().with("PATH", world.folder.to_string_lossy().as_ref());
    assert_eq!(
        Gh::find(&processes, &environment).map(|it| it.program().to_owned()),
        Some(world.folder.join("gh"))
    );
}

/// An isolated run handed a stand-in runs it, wherever a gh is installed; the person's run
/// never reads the name.
#[test]
fn an_isolated_run_runs_the_stand_in_it_was_handed() {
    let world = World::new();
    let processes = Processes::new(Guard::Nobody).unwrap();
    let stand_in = world.folder.join("gh");
    let isolated =
        world._platform.environment().with(STAND_IN, stand_in.to_string_lossy().as_ref());
    let found = Gh::find(&processes, &isolated).map(|it| it.program().to_owned());
    assert_eq!(found, Some(stand_in.clone()));
    // A relative name, or a file that isn't there, is no gh at all.
    let relative = world._platform.environment().with(STAND_IN, "gh");
    assert!(Gh::find(&processes, &relative).is_none());
    let persons = overterm_platform::process::Environment::empty()
        .with(STAND_IN, stand_in.to_string_lossy().as_ref())
        .with("PATH", "/nonexistent");
    let found = Gh::find(&processes, &persons).map(|it| it.program().to_owned());
    assert_ne!(found, Some(stand_in), "the person's run never reads it");
}
