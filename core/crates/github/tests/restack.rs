//! A stack read and restacked by the person's git, in a repository of the
//! test's own under a home folder made for it — never anybody's own.

use std::collections::BTreeMap;
use std::path::PathBuf;

use overterm_git::program::Git;
use overterm_git::push_remote::{self, Choice};
use overterm_git::refs;
use overterm_github::pull_request::{State, Summary};
use overterm_github::stack::{self, RestackOutcome};
use overterm_github::stack_git::{self, StackReader, Trunk};
use overterm_platform::process::warden::Guard;
use overterm_platform::process::{Cancel, Processes};
use overterm_platform::{App, Folder, Platform};

const APP: App = App { id: "overterm.test.restack", name: "Test", folder: "test-restack" };

struct Repository {
    platform: Platform,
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
        let repository = Repository { platform, path, git };
        repository.ok(&["init", "--quiet", "--initial-branch=main"]);
        // The restack's own git (a rebase) needs a person too, and CI's
        // runners have none configured: the repository's own config says it.
        repository.ok(&["config", "user.name", "T"]);
        repository.ok(&["config", "user.email", "t@example.com"]);
        repository.ok(&["config", "commit.gpgsign", "false"]);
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

    fn commit(&self, file: &str, text: &str, message: &str) {
        std::fs::write(self.path.join(file), text).expect("a file");
        self.ok(&["add", "--all"]);
        self.ok(&["commit", "--quiet", "--message", message]);
    }

    fn tip(&self, branch: &str) -> String {
        self.ok(&["rev-parse", branch]).trim().to_owned()
    }
}

fn pr(number: i64, branch: &str, base: &str) -> Summary {
    let mut pr = Summary::new(number, branch, branch, State::Open);
    pr.base = Some(base.to_owned());
    pr.cross_repository = false;
    pr
}

#[test]
fn a_stack_is_read_and_restacked_all_or_nothing() {
    let repository = Repository::new();
    let cancel = Cancel::new();
    repository.commit("main.txt", "main\n", "Main");
    repository.ok(&["switch", "--quiet", "-c", "feat/a"]);
    repository.commit("a.txt", "a\n", "A");
    repository.ok(&["switch", "--quiet", "-c", "feat/b"]);
    repository.commit("b.txt", "b\n", "B");
    // feat/a amended: feat/b stands on its old commit.
    repository.ok(&["switch", "--quiet", "feat/a"]);
    repository.commit("a.txt", "a, again\n", "A again");
    repository.ok(&["switch", "--quiet", "main"]);

    let trunk = Trunk::read(&repository.git, &repository.path, &cancel).expect("a trunk");
    assert_eq!(trunk, Trunk { name: "main".to_owned(), reference: "refs/heads/main".to_owned() });

    let branches = refs::branches(
        &repository
            .ok(&refs::branch_arguments(true).iter().map(String::as_str).collect::<Vec<_>>()),
    );
    let pull_requests: BTreeMap<String, Summary> =
        [pr(1, "feat/a", "main"), pr(2, "feat/b", "feat/a")]
            .into_iter()
            .map(|it| (it.branch.clone(), it))
            .collect();
    let mut reader = StackReader::default();
    let snapshot =
        reader.read(&repository.git, &repository.path, &branches, &pull_requests, &cancel);
    let stack = snapshot.stack_containing("feat/b").expect("a stack").clone();
    assert_eq!(stack.branches(), ["feat/a", "feat/b"]);
    assert!(stack.row("feat/b").unwrap().needs_restack, "{stack:?}");
    assert!(!stack.row("feat/a").unwrap().needs_restack);

    let tips: BTreeMap<String, String> =
        ["feat/b"].iter().map(|it| ((*it).to_owned(), repository.tip(it))).collect();
    let old_base =
        stack_git::old_base(&repository.git, &repository.path, "feat/b", "feat/a", None, &cancel)
            .expect("a base");
    let old_bases = BTreeMap::from([("feat/b".to_owned(), old_base)]);
    let steps = stack::restack_steps(&stack, &trunk.reference, &tips, &old_bases);
    assert_eq!(steps.len(), 1);
    let scratch = repository.platform.folders().path(Folder::Home).join("scratch");
    std::fs::create_dir_all(&scratch).unwrap();
    let outcome = stack_git::restack(
        &repository.git,
        &repository.path,
        &steps,
        &BTreeMap::new(),
        &scratch,
        &cancel,
    );
    let RestackOutcome::Done(moved) = outcome else { panic!("{outcome:?}") };
    assert_eq!(moved.get("feat/b"), Some(&repository.tip("feat/b")));
    assert!(stack_git::is_ancestor(
        &repository.git,
        &repository.path,
        &repository.tip("feat/a"),
        "feat/b",
        &cancel
    ));
    assert_eq!(std::fs::read_dir(&scratch).unwrap().count(), 0, "the scratch checkout is gone");
    // Read again as Overgit would: the branches' tips moved.
    let branches = refs::branches(
        &repository
            .ok(&refs::branch_arguments(true).iter().map(String::as_str).collect::<Vec<_>>()),
    );
    let after = reader.read(&repository.git, &repository.path, &branches, &pull_requests, &cancel);
    assert!(!after.stack_containing("feat/b").unwrap().needs_restack());

    // A conflict moves nothing.
    repository.ok(&["switch", "--quiet", "feat/a"]);
    repository.commit("b.txt", "a's own b\n", "A takes b.txt");
    repository.ok(&["switch", "--quiet", "main"]);
    let before = repository.tip("feat/b");
    let tips = BTreeMap::from([("feat/b".to_owned(), before.clone())]);
    let old_base =
        stack_git::old_base(&repository.git, &repository.path, "feat/b", "feat/a", None, &cancel)
            .unwrap();
    let steps = stack::restack_steps(
        &after.stack_containing("feat/b").unwrap().clone(),
        &trunk.reference,
        &tips,
        &BTreeMap::from([("feat/b".to_owned(), old_base)]),
    );
    let steps = if steps.is_empty() {
        vec![stack::RestackStep {
            branch: "feat/b".to_owned(),
            onto: "feat/a".to_owned(),
            onto_ref: "refs/heads/feat/a".to_owned(),
            old_base: repository.ok(&["merge-base", "feat/a~1", "feat/b"]).trim().to_owned(),
            tip: before.clone(),
        }]
    } else {
        steps
    };
    let outcome = stack_git::restack(
        &repository.git,
        &repository.path,
        &steps,
        &BTreeMap::new(),
        &scratch,
        &cancel,
    );
    let RestackOutcome::Conflict { branch, files, .. } = outcome else { panic!("{outcome:?}") };
    assert_eq!((branch.as_str(), files), ("feat/b", vec!["b.txt".to_owned()]));
    assert_eq!(repository.tip("feat/b"), before, "nothing moved");
}

#[test]
fn a_push_goes_where_git_says() {
    let repository = Repository::new();
    let cancel = Cancel::new();
    repository.commit("a.txt", "a\n", "A");
    assert_eq!(
        push_remote::read(&repository.git, &repository.path, Some("main"), &cancel),
        Choice::None
    );
    repository.ok(&["remote", "add", "origin", "https://example.invalid/acme/shop.git"]);
    repository.ok(&["remote", "add", "fork", "https://example.invalid/me/shop.git"]);
    assert_eq!(
        push_remote::read(&repository.git, &repository.path, Some("main"), &cancel),
        Choice::Ask {
            remotes: vec!["fork".to_owned(), "origin".to_owned()],
            suggested: Some("origin".to_owned())
        }
    );
    repository.ok(&["config", "remote.pushDefault", "fork"]);
    assert_eq!(
        push_remote::read(&repository.git, &repository.path, Some("main"), &cancel),
        Choice::Remote("fork".to_owned())
    );
}
