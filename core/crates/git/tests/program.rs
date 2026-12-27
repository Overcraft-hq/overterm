//! The person's git, run in a repository of the test's own, in a home folder
//! made for it; what it prints read by the readers.

use std::path::PathBuf;

use overterm_git::program::{Git, GitError, environment_for_git};
use overterm_git::{log, refs, status};
use overterm_platform::process::warden::Guard;
use overterm_platform::process::{Cancel, Environment, Processes};
use overterm_platform::{App, Folder, Platform};

const APP: App = App { id: "overterm.test.git", name: "Test", folder: "test-git" };

struct Repository {
    _platform: Platform,
    path: PathBuf,
    git: Git,
}

impl Repository {
    fn new() -> Repository {
        let platform = Platform::isolated(APP).expect("an isolated platform");
        let processes = Processes::new(Guard::Nobody).expect("processes");
        let git = Git::new(&processes, &platform.environment()).expect("git is installed");
        let path = platform.folders().path(Folder::Home).join("code/shop");
        std::fs::create_dir_all(&path).expect("the folder");
        let repository = Repository { _platform: platform, path, git };
        repository.ok(&["init", "--quiet", "--initial-branch=main"]);
        repository
    }

    fn ok(&self, arguments: &[&str]) -> String {
        let person =
            ["-c", "user.name=T", "-c", "user.email=t@example.com", "-c", "commit.gpgsign=false"];
        let all: Vec<&str> = person.iter().chain(arguments).copied().collect();
        self.git
            .run(&self.path, &all, &Cancel::new())
            .unwrap_or_else(|error| panic!("git {arguments:?}: {error}"))
            .text
    }

    fn write(&self, name: &str, text: &str) {
        std::fs::write(self.path.join(name), text).expect("a file");
    }
}

#[test]
fn what_git_prints_is_read() {
    let repository = Repository::new();
    repository.write("a.txt", "one\n");
    repository.write("file10.txt", "ten\n");
    repository.write("file2.txt", "two\n");
    repository.ok(&["add", "--all"]);
    repository.ok(&["commit", "--quiet", "--message", "First\n\nThe body."]);
    repository.ok(&["tag", "v1"]);
    repository.write("a.txt", "one\nmore\n");
    repository.write("new.txt", "new\n");

    let changed = status::porcelain(&repository.ok(&["status", "--porcelain=v1", "-z"]));
    let paths: Vec<&str> = changed.iter().map(|file| file.path.as_str()).collect();
    assert_eq!(paths, ["a.txt", "new.txt"]);
    assert_eq!(changed[1].kind, status::Kind::Untracked);

    let counts = status::numstat(&repository.ok(&["diff", "--numstat", "-z", "HEAD"]));
    assert_eq!(counts["a.txt"], (Some(1), Some(0)));

    let arguments = log::arguments(10, false, 0);
    let commits =
        log::parse(&repository.ok(&arguments.iter().map(String::as_str).collect::<Vec<_>>()));
    assert_eq!(commits.len(), 1);
    assert_eq!(commits[0].subject, "First");
    assert_eq!(commits[0].body, "The body.");
    assert!(commits[0].refs.iter().any(|it| it.name == "main" && it.head), "{:?}", commits[0].refs);
    assert!(
        commits[0].refs.iter().any(|it| it.name == "v1" && it.kind == log::RefKind::Tag),
        "{:?}",
        commits[0].refs
    );

    let branches = refs::branches(
        &repository
            .ok(&refs::branch_arguments(true).iter().map(String::as_str).collect::<Vec<_>>()),
    );
    assert_eq!(branches.iter().map(|it| it.name.as_str()).collect::<Vec<_>>(), ["main"]);
}

#[test]
fn a_failure_says_git_s_own_words() {
    let repository = Repository::new();
    let error = repository
        .git
        .run(&repository.path, &["show", "no-such-ref"], &Cancel::new())
        .expect_err("an unknown ref");
    match &error {
        GitError::Failed { status, stderr, .. } => {
            assert_eq!(*status, Some(128));
            assert!(stderr.contains("no-such-ref"), "{stderr}");
        }
        other => panic!("{other:?}"),
    }
    assert!(error.to_string().contains("no-such-ref"));
}

#[test]
fn another_repositorys_variables_are_left_out() {
    let inherited = Environment::empty()
        .with("GIT_DIR", "/elsewhere/.git")
        .with("git_work_tree", "/elsewhere")
        .with("PATH", "/usr/bin");
    let environment = environment_for_git(&inherited);
    assert_eq!(environment.get("GIT_DIR"), None);
    assert_eq!(environment.get("git_work_tree"), None);
    assert_eq!(environment.get("PATH").and_then(|it| it.to_str()), Some("/usr/bin"));
    assert_eq!(environment.get("GIT_TERMINAL_PROMPT").and_then(|it| it.to_str()), Some("0"));
    assert_eq!(environment.get("GIT_OPTIONAL_LOCKS").and_then(|it| it.to_str()), Some("0"));
}

/// As `git --literal-pathspecs` leaves them to what it starts.
#[test]
fn a_path_means_what_we_wrote() {
    let repository = Repository::new();
    repository.write("Notes.txt", "one\n");
    repository.ok(&["add", "--all"]);
    let processes = Processes::new(Guard::Nobody).expect("processes");
    for name in ["LITERAL", "GLOB", "NOGLOB", "ICASE"] {
        let inherited = repository._platform.environment();
        let inherited = inherited.with(format!("GIT_{name}_PATHSPECS"), "1");
        let git = Git::new(&processes, &inherited).expect("git is installed");
        let listed = |path| {
            let listed = git.run(&repository.path, &["ls-files", "--", path], &Cancel::new());
            listed.unwrap_or_else(|error| panic!("{name}: {error}")).text
        };
        assert_eq!(listed(":(icase)notes*"), "Notes.txt\n", "{name}");
        assert_eq!(listed("notes*"), "", "{name}");
    }
}

#[test]
fn a_cancelled_read_answers_nothing() {
    let repository = Repository::new();
    let cancel = Cancel::new();
    cancel.cancel();
    assert!(repository.git.run(&repository.path, &["status"], &cancel).is_err());
}
