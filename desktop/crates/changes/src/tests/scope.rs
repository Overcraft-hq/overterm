//! Swift's own cases of `DiffModelTests`, by hand: `DiffModel` can't be built
//! alone, so it records no shared answers.

use overterm_git::program::GitError;
use overterm_git::status::{ChangedFile, Kind};

use crate::scope::*;

fn existing(names: &[&str]) -> Vec<String> {
    names.iter().map(|it| (*it).to_owned()).collect()
}

#[test]
fn the_base_is_the_default_branch_unless_it_is_the_branch_itself() {
    assert_eq!(branch_base(Some("origin/main"), Some("fix"), &[]).as_deref(), Some("origin/main"));
    // A repository pushed from a local init has no origin/HEAD, and its main
    // checkout may be on a feature branch: that branch then gets main.
    let all = existing(&["origin/main", "main"]);
    assert_eq!(branch_base(Some("fix"), Some("fix"), &all).as_deref(), Some("origin/main"));
    assert_eq!(branch_base(None, Some("main"), &all), None);
    assert_eq!(
        branch_base(None, Some("main"), &existing(&["main", "master"])).as_deref(),
        Some("master")
    );
    assert_eq!(branch_base(None, None, &existing(&["master"])).as_deref(), Some("master"));
    assert_eq!(branch_base(Some("origin/main"), Some("main"), &existing(&["origin/main"])), None);
}

#[test]
fn what_is_said_of_the_comparison() {
    assert_eq!(commit_count(0, false), "no commits yet");
    assert_eq!(commit_count(1, false), "1 commit");
    assert_eq!(commit_count(3, false), "3 commits");
    assert_eq!(commit_count(100, true), "100+ commits");
    let since = Comparison::Since { merge_base: "abc".into(), base: "main".into() };
    assert_eq!((since.merge_base(), since.unavailable()), (Some("abc"), None));
    let on = Comparison::OnBase("main".into()).unavailable();
    assert_eq!(on.as_deref(), Some("On main — nothing to compare with"));
    let unrelated = Comparison::Unrelated("main".into()).unavailable();
    assert_eq!(unrelated.as_deref(), Some("No history shared with main — nothing to compare with"));
}

fn file(path: &str, added: Option<i64>, removed: Option<i64>) -> ChangedFile {
    let (staged, unstaged, unmerged) = (false, true, None);
    ChangedFile {
        path: path.into(),
        original: None,
        kind: Kind::Modified,
        staged,
        unstaged,
        added,
        removed,
        unmerged,
    }
}

#[test]
fn the_badge_counts_what_is_uncommitted_else_the_branch() {
    let one = [file("a", Some(3), Some(1)), file("picture", None, None)];
    let two = [file("b", Some(10), Some(0))];
    assert_eq!(Badge::of(&one, &two), Badge::Uncommitted { added: 3, removed: 1 });
    assert_eq!(Badge::of(&[], &two), Badge::Branch { added: 10, removed: 0 });
    assert_eq!(Badge::of(&[], &[]), Badge::Plain);
    assert_eq!(Badge::of(&one, &two).words().as_deref(), Some("+3 −1"));
    assert_eq!((Badge::Plain.words(), Badge::Plain.scope()), (None, None));
}

#[test]
fn terraforms_providers_are_no_change() {
    assert!(is_noise("/w/infra/.terraform/providers/registry/aws"));
    assert!(is_noise("/w/infra/.terragrunt-cache/x"));
    assert!(is_noise("/w/infra/.terragrunt-cache"));
    assert!(!is_noise("/w/infra/.terraform/modules/vpc/"));
    assert!(!is_noise("/w/infra/.terraform/modules"));
    assert!(!is_noise("/w/infra/.terraform"));
    assert!(!is_noise("/w/infra/main.tf"));
}

#[test]
fn only_gits_own_words_say_no_repository() {
    let failed = |status, stderr: &str| GitError::Failed {
        arguments: Vec::new(),
        status,
        stderr: stderr.into(),
    };
    assert!(is_not_a_repository(&failed(
        Some(128),
        "fatal: not a git repository (or any of the parent directories): .git"
    )));
    assert!(is_not_a_repository(&failed(Some(128), "fatal: kein Git-Repository: .git")));
    assert!(!is_not_a_repository(&failed(Some(128), "fatal: Unable to create '.git/index.lock'")));
    assert!(!is_not_a_repository(&GitError::TimedOut { arguments: Vec::new() }));
}
