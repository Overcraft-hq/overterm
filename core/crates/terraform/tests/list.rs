//! What the panel lists of a checkout.

use overterm_terraform::config::Config;
use overterm_terraform::list::{List, inherited};
use overterm_terraform::roots::{Listing, Read, guess};

const BACKEND: &str = "terraform {\n  backend \"local\" {}\n}\n";

/// Of files with their texts, and those that are changed.
fn list(files: &[(&str, &str)], changed: &[&str]) -> List {
    let listing = Listing::of(files.iter().map(|(path, _)| *path), false);
    let mut read = Read::default();
    for (path, text) in files.iter().filter(|(path, _)| path.ends_with(".tf")) {
        let (folder, name) = path.rsplit_once('/').unwrap_or(("", path));
        read.configs.insert(folder.to_owned(), Config::read([(name, text.as_bytes())]));
    }
    read.units.insert("live/app".to_owned());
    List::of(&guess(&listing, &read), &read, changed.iter().copied(), listing.is_cut)
}

/// The groups, each with the names under it.
fn names(list: &List) -> Vec<(Option<&str>, Vec<&str>)> {
    let mut groups = Vec::new();
    for group in &list.groups {
        groups.push((group.folder.as_deref(), group.roots.iter().map(|row| &*row.name).collect()));
    }
    groups
}

#[test]
fn roots_stand_under_their_top_folder_and_those_in_none_come_first() {
    let list = list(
        &[
            ("envs/prod/main.tf", BACKEND),
            ("envs/dev/main.tf", BACKEND),
            ("envs/eu/dev/main.tf", BACKEND),
            ("apps/web/main.tf", BACKEND),
            ("network/main.tf", BACKEND),
            ("main.tf", BACKEND),
        ],
        &[],
    );
    let wanted = [
        (None, vec![".", "network"]),
        (Some("apps"), vec!["web"]),
        (Some("envs"), vec!["dev", "eu/dev", "prod"]),
    ];
    assert_eq!(names(&list), wanted);
    let paths: Vec<_> = list.roots().map(|row| &*row.path).collect();
    assert_eq!(paths, ["", "network", "apps/web", "envs/dev", "envs/eu/dev", "envs/prod"]);
    assert!(list.roots().all(|row| !row.is_touched) && !list.is_empty());
}

#[test]
fn one_in_no_folder_comes_first_where_the_top_is_no_root() {
    let list = list(&[("network/main.tf", BACKEND), ("apps/web/main.tf", BACKEND)], &[]);
    assert_eq!(names(&list), [(None, vec!["network"]), (Some("apps"), vec!["web"])]);
}

#[test]
fn a_module_says_who_calls_it_and_what_is_changed_reaches_them() {
    let files = [
        ("envs/dev/main.tf", "module \"net\" {\n  source = \"../../modules/net\"\n}\n"),
        ("envs/prod/main.tf", BACKEND),
        ("modules/net/main.tf", "module \"zone\" {\n  source = \"../zone\"\n}\n"),
        ("modules/zone/main.tf", ""),
        ("modules/zone-old/main.tf", ""),
        ("main.tf", "module \"zone\" {\n  source = \"./modules/zone\"\n}\n"),
    ];
    let list = list(&files, &["modules/zone/files/a.json"]);
    let said: Vec<_> =
        list.modules.iter().map(|it| (&*it.path, it.called_by(), it.is_touched)).collect();
    let wanted = [
        ("modules/net", "Called by envs/dev".to_owned(), false),
        ("modules/zone", "Called by ., envs/dev".to_owned(), true),
        ("modules/zone-old", "No root here calls it".to_owned(), false),
    ];
    assert_eq!(said, wanted);
    let touched: Vec<_> = list.roots().filter(|it| it.is_touched).map(|it| &*it.path).collect();
    assert_eq!(touched, ["", "envs/dev"], "through another module too");
    // Nor is one changed by its neighbour, whose name begins with its own.
    let list = self::list(&files, &["modules/zone-old/main.tf"]);
    let touched: Vec<_> = list.modules.iter().filter(|it| it.is_touched).collect();
    assert_eq!(touched.iter().map(|it| &*it.path).collect::<Vec<_>>(), ["modules/zone-old"]);
}

#[test]
fn terragrunts_and_examples_stand_by_themselves() {
    let files =
        [("live/app/terragrunt.hcl", ""), ("live/root.hcl", ""), ("examples/small/main.tf", "")];
    let list = list(&files, &[]);
    assert_eq!(list.units, ["live/app"]);
    assert_eq!(list.settings, ["live"]);
    assert_eq!(list.examples, ["examples/small"]);
    assert!(list.groups.is_empty() && !list.is_empty());
    assert!(List::default().is_empty());
}

#[test]
fn what_the_environment_changes_is_said_and_what_is_empty_isnt() {
    let set = |all: &'static [(&str, &str)]| {
        inherited(|name| all.iter().find(|it| it.0 == name).map(|it| it.1.to_owned()))
    };
    assert!(set(&[("TF_WORKSPACE", ""), ("PATH", "/bin")]).is_empty());
    let all =
        set(&[("AWS_PROFILE", "acme"), ("TF_WORKSPACE", "eu\u{202e}"), ("TF_DATA_DIR", "/secret")]);
    let starts = [
        "Your shell sets TF_WORKSPACE=eu",
        "Your shell sets TF_DATA_DIR:",
        "Your shell sets AWS_PROFILE=acme:",
    ];
    assert!(all.iter().zip(starts).all(|(said, starts)| said.starts_with(starts)));
    assert_eq!(all.len(), 3);
    assert!(!all.concat().contains('\u{202e}') && !all.concat().contains("/secret"));
}
