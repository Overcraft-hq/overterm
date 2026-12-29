//! What a review touches, where its head is, and what of its plans is posted.

use std::collections::BTreeMap;
use std::fs;
use std::path::Path;

use overterm_terraform::disk::Checkout;
use overterm_terraform::review::{
    Candidate, Head, LONGEST, Posted, Tree, Wanted, comment, head, in_order, is_planned,
    is_same_commit, postable, touched,
};
use overterm_terraform::risks::Risk;
use overterm_terraform::roots::{Listing, guess};
use tempfile::TempDir;

const NET: &str = "module \"net\" {\n  source = \"../../modules/net\"\n}\n";

fn made(files: &[(&str, &str)]) -> (TempDir, Checkout) {
    let folder = tempfile::tempdir().unwrap();
    fs::create_dir_all(folder.path().join("home")).unwrap();
    fs::create_dir_all(folder.path().join("repo/.git")).unwrap();
    for (path, text) in files {
        let path = folder.path().join("repo").join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }
    let checkout = Checkout::open(&folder.path().join("repo"), &folder.path().join("home"));
    (folder, checkout.unwrap())
}

fn whys(checkout: &Checkout, listing: &Listing, changed: &[&str]) -> Vec<(String, String)> {
    let read = checkout.read(listing);
    let folders = guess(listing, &read);
    let touched = touched(&folders, &read, changed.iter().copied());
    touched.into_iter().map(|(root, why)| (root, why.to_string())).collect()
}

fn pair(one: &str, other: &str) -> (String, String) {
    (one.to_owned(), other.to_owned())
}

#[test]
fn a_root_is_touched_by_its_files_and_through_modules() {
    let (_folder, checkout) = made(&[
        ("envs/dev/main.tf", NET),
        ("envs/prod/main.tf", NET),
        ("envs/box/main.tf", ""),
        ("modules/net/main.tf", "module \"tags\" {\n  source = \"../tags\"\n}\n"),
        ("modules/tags/main.tf", ""),
    ]);
    let listing = checkout.walk().unwrap();
    let whys = |changed: &[&str]| whys(&checkout, &listing, changed);
    assert_eq!(whys(&["envs/dev/main.tf"]), [pair("envs/dev", "envs/dev/main.tf")]);
    assert_eq!(
        whys(&["modules/tags/main.tf"]),
        [pair("envs/dev", "through modules/tags"), pair("envs/prod", "through modules/tags")]
    );
    assert_eq!(
        whys(&["modules/net/a.tpl", "envs/dev/main.tf", "envs/dev/policy/a.json"]),
        [
            pair("envs/dev", "2 files · through modules/net"),
            pair("envs/prod", "through modules/net")
        ]
    );
    assert!(whys(&["README.md", "modules.md"]).is_empty());
}

#[test]
fn a_root_that_the_review_adds_is_one() {
    let (_folder, checkout) = made(&[("envs/dev/main.tf", "")]);
    let changed = ["envs/new/main.tf", "envs/new/README.md", "a/.terraform/x/main.tf"];
    let listing = checkout.walk().unwrap().with(changed);
    assert_eq!(whys(&checkout, &listing, &changed), [pair("envs/new", "2 files")]);
}

#[test]
fn production_comes_first() {
    let mut roots = [(false, "a"), (true, "z"), (false, "b"), (true, "c")];
    in_order(&mut roots, |it| *it);
    assert_eq!(roots, [(true, "c"), (true, "z"), (false, "a"), (false, "b")]);
}

#[test]
fn what_nobody_committed_and_a_plan_reads() {
    for path in ["envs/dev/a.tf", "a.tf.json", "envs/dev/x.auto.tfvars", "dev.tfvars.json"] {
        assert!(is_planned(path), "{path}");
    }
    for path in ["README.md", "envs/dev/a.tf.bak", "tf"] {
        assert!(!is_planned(path), "{path}");
    }
}

const ONE: &str = "1111111111111111111111111111111111111111";
const TWO: &str = "2222222222222222222222222222222222222222";

fn tree(folder: &str, branch: Option<&str>, commit: &str) -> Tree {
    let (folder, branch) = (folder.into(), branch.map(str::to_owned));
    Tree { folder, branch, commit: Some(commit.to_owned()) }
}

fn pull(branch: &str, commit: Option<&str>, is_a_forks: bool) -> Wanted {
    let commit = commit.map(str::to_owned);
    Wanted::PullRequest { branch: branch.to_owned(), commit, is_a_forks }
}

#[test]
fn the_head_is_where_its_commit_is() {
    let own = tree("/shop", Some("main"), ONE);
    let other = tree("/wt/fix", Some("fix"), TWO);
    let detached = tree("/wt/pr", None, TWO);
    let found = |wanted: &Wanted, others: &[Tree]| {
        head(wanted, &own, others).map(|Head { tree, behind }| (tree.folder, behind.is_some()))
    };
    let at = |folder: &str, behind| Some((folder.into(), behind));
    assert_eq!(found(&Wanted::Here, std::slice::from_ref(&other)), at("/shop", false));
    // On its branch before any other at the same commit.
    let both = [detached.clone(), other.clone()];
    assert_eq!(found(&pull("fix", Some(TWO), false), &both), at("/wt/fix", false));
    // A commit is enough, whoever's branch it is, cut short too.
    assert_eq!(found(&pull("main", Some(TWO), true), &both), at("/wt/pr", false));
    assert_eq!(found(&Wanted::of(&TWO[..8], None), &both), at("/wt/pr", false));
    assert_eq!(found(&Wanted::of("fix", Some(TWO.into())), &both), at("/wt/fix", false));
    // The person's own `main` isn't a fork's, nor one that nobody could tell.
    assert_eq!(found(&pull("main", Some(TWO), true), &[]), None);
    assert_eq!(found(&pull("main", None, false), &both), None);
    assert_eq!(found(&Wanted::of(TWO, None), &[]), None);
}

#[test]
fn one_that_is_behind_is_said() {
    let own = tree("/shop", Some("main"), ONE);
    let there = head(&pull("main", Some(TWO), false), &own, &[]).unwrap();
    let said = there.behind.unwrap();
    assert!(said.starts_with("main is at 1111111 in /shop, not at the reviewed 2222222"), "{said}");
    assert!(said.contains("nothing is planned or posted"), "{said}");
}

#[test]
fn commits_are_the_same_or_they_arent() {
    assert!(is_same_commit(ONE, &ONE[..7]));
    assert!(is_same_commit("ABCDEF0123", "abcdef0"));
    assert!(!is_same_commit(ONE, &ONE[..6]), "too short to say");
    assert!(!is_same_commit(ONE, TWO));
    assert!(!is_same_commit("", ""));
}

fn candidate(root: &str) -> Candidate {
    Candidate {
        root: root.to_owned(),
        summary: format!("Terraform plan · {root}"),
        commit: Some(ONE.to_owned()),
        is_clean: true,
        part: None,
        was_applied: false,
        age: "5 min ago".to_owned(),
        stale: None,
    }
}

#[test]
fn only_whole_plans_of_the_head_are_posted() {
    let all = vec![
        candidate("envs/dev"),
        Candidate { commit: Some(TWO.to_owned()), ..candidate("envs/old") },
        Candidate { commit: None, ..candidate("envs/agent") },
        Candidate { is_clean: false, ..candidate("envs/edited") },
        Candidate { part: Some("a destroy plan"), ..candidate("envs/gone") },
        Candidate { was_applied: true, ..candidate("envs/done") },
    ];
    let (plans, left) = postable(all, ONE, "fix");
    let planned: Vec<_> = plans.iter().map(|it| (&*it.summary, &*it.planned)).collect();
    assert_eq!(planned, [("Terraform plan · envs/dev", "fix @ 1111111")]);
    let of = |root: &str| left.iter().find(|it| it.starts_with(root)).unwrap();
    assert_eq!(left.len(), 5);
    assert!(of("envs/old").contains("planned at 2222222, not at the pull request’s head 1111111"));
    assert!(of("envs/agent").contains("isn’t known"));
    assert!(of("envs/edited").contains("aren’t as they were committed"));
    assert!(of("envs/gone").contains("a destroy plan"));
    assert!(of("envs/done").contains("was applied"));
}

fn posted(summary: &str) -> Posted {
    let (summary, planned) = (summary.to_owned(), "fix @ 1111111".to_owned());
    Posted { summary, planned, age: "just now".to_owned(), stale: None }
}

#[test]
fn no_text_of_a_plan_gets_out_of_its_fence() {
    let text = comment(&[posted("a[\"```\"]\n@acme/all\n````")]);
    assert!(text.contains("\n\n`````text\na[\"```\"]\n@acme/all\n````\n`````"), "{text}");
    let text = comment(&[posted("plain")]);
    assert!(text.ends_with("\n\nPlanned just now at fix @\u{200B} 1111111\n\n```text\nplain\n```"));
    let mut odd = posted("plain");
    odd.planned = "@acme/#1_[x](y)\n# `x` @ 1111111".to_owned();
    odd.stale = Some("its state was *written*".to_owned());
    let text = comment(&[odd]);
    let line = text.lines().find(|it| it.starts_with("Planned")).unwrap();
    assert!(
        line.contains("@\u{200B}acme/#\u{200B}1\\_\\[x\\](y)\\\\u{000A}#\u{200B} \\`x\\`"),
        "{line}"
    );
    assert!(line.ends_with("stale: its state was \\*written\\*"), "{line}");
}

#[test]
fn a_comment_is_no_longer_than_github_takes() {
    let long = |lines: usize| vec!["ğ".repeat(99); lines].join("\n");
    let text = comment(&[posted(&long(1_000)), posted(&long(10))]);
    assert!(text.chars().count() <= LONGEST, "{}", text.chars().count());
    assert!(text.contains("more lines of this plan than a comment holds"), "{text}");
    assert!(text.ends_with("… 1 more plan not posted: the comment is at GitHub’s size."), "{text}");
    // Whole ones as long as there is room, and one that is cut is still in its fence.
    let text = comment(&[posted(&long(400)), posted(&long(400)), posted("small")]);
    assert!(text.contains("… 2 more plans not posted"), "{text}");
    assert_eq!(text.matches("```").count(), 2);
    let one_line = "`".repeat(70_000);
    let text = comment(&[posted(&one_line)]);
    assert!(text.chars().count() <= LONGEST, "a fence of its length has no room either");
}

#[test]
fn a_plans_risks_are_said_with_where_they_are() {
    let (folder, checkout) = made(&[
        ("envs/dev/main.tf", NET),
        ("envs/dev/.terraform.lock.hcl", "provider \"registry.terraform.io/acme/acme\" {}\n"),
        (
            "modules/net/main.tf",
            "data \"external\" \"ip\" {}\nmodule \"gone\" {\n  source = \"../gone\"\n}\n",
        ),
        ("envs/dev/.terraform/modules/far/main.tf", "data \"http\" \"a\" {}\n"),
        (
            "envs/dev/.terraform/modules/modules.json",
            r#"{"Modules":[{"Key":"","Source":"","Dir":"."},{"Key":"far","Source":"registry.terraform.io/acme/far/acme","Version":"1.0.0","Dir":".terraform/modules/far"}]}"#,
        ),
    ]);
    let risks = |root: &Path| checkout.risks_by_place(root).unwrap();
    let found = risks(&checkout.top().join("envs/dev"));
    let external = Risk::Runs("data.external".to_owned());
    let http = Risk::Fetches("data.http".to_owned());
    let own = &found[""];
    assert!(own.iter().any(|it| matches!(it, Risk::Provider(it) if it.contains("acme"))));
    assert_eq!(own.len(), 1, "{own:?}");
    let far = "envs/dev/.terraform/modules/far";
    let modules: BTreeMap<_, _> = found.iter().filter(|(path, _)| !path.is_empty()).collect();
    assert_eq!(modules.keys().map(|it| &***it).collect::<Vec<_>>(), [far, "modules/net"]);
    assert_eq!(found[far], [http].into());
    let gone = Risk::Unread("../gone".to_owned());
    assert_eq!(found["modules/net"], [external, gone].into());
    // Out of the checkout nothing is read.
    assert!(checkout.risks_by_place(folder.path()).is_none());
}
