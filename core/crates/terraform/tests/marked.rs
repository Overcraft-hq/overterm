//! What is production, by what the person has marked.

use std::path::Path;

use overterm_terraform::backend::{Backend, Identity};
use overterm_terraform::config::Config;
use overterm_terraform::disk::Root;
use overterm_terraform::marked::{About, Answer, By, Files, Marked, Set, States, Unknown, Why};

/// One that a person might write. There is none by default.
const PATTERN: &str = r"(^|[-_/.])(prod|prd|production|live)\d*([-_/.]|$)";

fn by_pattern() -> Marked {
    Marked::new([], PATTERN, [], [])
}

fn by_path(path: &str) -> Marked {
    let set = Set { is_production: true, is_writable: None };
    Marked::new([(path.to_owned(), set)], "", [], [])
}

fn root(text: &str) -> Root {
    Root { config: Config::read([("main.tf", text.as_bytes())]), ..Root::default() }
}

fn about<'a>(path: &'a str, files: &'a Root) -> About<'a> {
    About {
        checkout: Path::new("/work/acme"),
        root: path,
        workspace: files.workspace.name(),
        files: Files::Of(files),
        var_files: &[],
        profile: None,
        is_terragrunts: false,
        states: &[],
    }
}

fn why(marked: &Marked, about: &About<'_>) -> Option<String> {
    match marked.answer(about) {
        Answer::Marked(why) => Some(why.to_string()),
        Answer::NotMarked { .. } => None,
        Answer::NotKnown(unknown) => panic!("not known: {unknown}"),
    }
}

/// The states that a root's marks make production: where each is, and by which.
fn learnt(marked: &Marked, about: &About<'_>) -> Vec<(String, By)> {
    let mut states = States::default();
    states.learn(marked, about);
    let mut all: Vec<_> =
        states.iter().map(|(it, by)| (it.state.location.clone(), by.clone())).collect();
    all.sort_by(|one, other| one.0.cmp(&other.0));
    all
}

const S3: &str = r#"terraform {
  backend "s3" {
    bucket = "acme-states"
    key    = "net/a.tfstate"
  }
}
"#;

#[test]
fn a_name_makes_nothing_production() {
    let files = root(
        r#"terraform {
          backend "s3" {
            bucket  = "acme-prod"
            profile = "acme-prod-admin"
          }
        }
        provider "google" { project = "globex-prd" }
        resource "a" "b" { arn = "arn:aws:iam::123456789012:role/admin" }
        "#,
    );
    let nothing = Marked::new([], " ", ["  ".to_owned()], []);
    assert!(nothing.is_nothing() && !by_pattern().is_nothing() && !by_path("a").is_nothing());
    for path in ["prod", "infra/envs/prd/eks", "production", "live"] {
        let about = About { profile: Some("acme-prod"), ..about(path, &files) };
        assert_eq!(nothing.answer(&about), Answer::NotMarked { unseen: vec![] }, "{path}");
        assert!(!nothing.mark(&about).is_production);
    }
}

/// A forgotten mark is news to one who marks roots, and to nobody else.
#[test]
fn one_who_marks_nothing_isnt_told_that_this_one_isnt_marked() {
    let files = root("");
    let words = |marked: &Marked| marked.judge(&about("envs/dev", &files)).words();
    assert_eq!(words(&Marked::new([], " ", ["  ".to_owned()], [])), None);
    // Nor of a file that can't be read, which is nothing of a mark's.
    let half = root("resource {");
    let nothing = Marked::default().judge(&about("envs/dev", &half));
    assert!(nothing.words().is_none() && !nothing.mark().is_production);

    let unmarked = Some("Not marked as production".to_owned());
    let set = |set| Marked::new([("envs/other".to_owned(), set)], "", [], []);
    // What a file would say matters only to a mark that goes by it.
    for (marked, goes_by_files) in [
        (by_path("envs/prod"), false),
        (set(Set { is_writable: Some(false), ..Set::default() }), false),
        (by_pattern(), true),
        (Marked::new([], "", ["123456789012".to_owned()], []), true),
        (Marked::new([], "", [], ["acme-prod".to_owned()]), true),
    ] {
        assert_eq!(words(&marked), unmarked);
        let half = marked.judge(&about("envs/dev", &half));
        assert_eq!(half.mark().is_not_known, goes_by_files);
    }
    let odd = Marked::new([], "prod(?!uct)", [], []);
    assert!(words(&odd).unwrap().starts_with("May be production"));
    assert!(odd.judge(&about("envs/dev", &files)).has_marks);
}

#[test]
fn the_persons_pattern_is_looked_for_in_all_that_a_root_names() {
    let marked = by_pattern();
    let plain = root(S3);
    for path in ["acme-api/prod", "envs/PRD/eks", "prod1", "envs/production2", "envs/prod2-eu"] {
        let expected = format!("path {path}");
        assert_eq!(why(&marked, &about(path, &plain)), Some(expected));
    }
    for path in ["product-catalog", "delivery", "envs/staging", "reproduce", "envs/dev", ""] {
        assert_eq!(why(&marked, &about(path, &plain)), None, "{path}");
    }
    let workspace = About { workspace: Some("prod"), ..about("envs/x", &plain) };
    assert_eq!(why(&marked, &workspace).unwrap(), "workspace prod");
    let profile = About { profile: Some("acme-prod-admin"), ..about("envs/x", &plain) };
    assert_eq!(why(&marked, &profile).unwrap(), "AWS_PROFILE acme-prod-admin");
    let files = Root { var_files: vec!["prod.auto.tfvars".into()], ..plain.clone() };
    assert_eq!(why(&marked, &about("envs/x", &files)).unwrap(), "var file prod.auto.tfvars");
    let chosen = ["prod.tfvars".to_owned()];
    let run = About { var_files: &chosen, ..about("envs/x", &plain) };
    assert_eq!(why(&marked, &run).unwrap(), "var file prod.tfvars");
    for (text, expected) in [
        (r#"provider "google" { project = "globex-prd" }"#, "provider google project globex-prd"),
        (
            r#"provider "aws" {
              assume_role { role_arn = "arn:aws:iam::1:role/prod/admin" }
            }"#,
            "provider aws role_arn arn:aws:iam::1:role/prod/admin",
        ),
        (
            r#"terraform { cloud {
              organization = "globex"
              hostname     = "tfe.prod.globex.example"
            } }"#,
            "backend hostname tfe.prod.globex.example",
        ),
        (
            r#"terraform { cloud {
              organization = "globex"
              workspaces { name = "net-prod" }
            } }"#,
            "backend workspace net-prod",
        ),
        (
            r#"terraform { backend "remote" {
              organization = "globex"
              workspaces { prefix = "prod-" }
            } }"#,
            "backend workspaces prod-*",
        ),
    ] {
        assert_eq!(why(&marked, &about("envs/x", &root(text))).as_deref(), Some(expected));
    }
}

/// `init` was given a bucket that no file names, or the files name another by now: one of
/// them is what the next run reaches.
#[test]
fn both_backends_count() {
    let mut there = Backend::new("s3");
    there.settings.insert("bucket", "acme-prod".into());
    let (here, there) = (root(S3), Some(there));
    let other = Root { written_down: there.clone(), ..here.clone() };
    assert_eq!(why(&by_pattern(), &about("x", &other)).unwrap(), "backend bucket acme-prod");
    let files = Root { config: Config { backend: there, ..Config::default() }, ..here.clone() };
    let files = Root { written_down: here.config.backend.clone(), ..files };
    assert_eq!(why(&by_pattern(), &about("x", &files)).unwrap(), "backend bucket acme-prod");
}

#[test]
fn terragrunts_live_is_no_name() {
    let (marked, files) = (by_pattern(), root(""));
    let at = |path, is_terragrunts| About { is_terragrunts, ..about(path, &files) };
    assert_eq!(why(&marked, &at("live/acme-dev/net", true)), None);
    assert_eq!(why(&marked, &at("live", true)), None);
    assert!(why(&marked, &at("live/acme-dev/net", false)).is_some());
    assert!(why(&marked, &at("live/acme-prod/net", true)).is_some());
    assert!(why(&marked, &at("live-eu/net", true)).is_some(), "another folder's name");
}

#[test]
fn an_account_is_found_wherever_an_arn_names_it() {
    for written in ["123456789012", "1234-5678-9012", " 1234 5678 9012 "] {
        let marked = Marked::new([], "", [written.to_owned()], []);
        let arn = r#"resource "a" "b" { role = "arn:aws:iam::123456789012:role/admin" }"#;
        assert_eq!(why(&marked, &about("x", &root(arn))).unwrap(), "account 123456789012");
        let mut there = Backend::new("s3");
        there.settings.insert("role_arn", "arn:aws:iam::123456789012:role/states".into());
        let files = Root { written_down: Some(there), ..Root::default() };
        assert_eq!(why(&marked, &about("x", &files)).unwrap(), "account 123456789012");
        let another = root(&arn.replace("9012", "9013"));
        assert_eq!(why(&marked, &about("x", &another)), None);
    }
}

#[test]
fn a_context_that_is_production_in_kubernetes_is_here_too() {
    let marked = Marked::new([], "", [], ["globex-main".to_owned()]);
    let provider = root(r#"provider "kubernetes" { config_context = "globex-main" }"#);
    assert_eq!(
        why(&marked, &about("x", &provider)).unwrap(),
        "provider kubernetes config_context globex-main, a Kubernetes context marked production"
    );
    let backend = root(
        r#"terraform { backend "kubernetes" {
          secret_suffix  = "net"
          config_context = "globex-main"
        } }"#,
    );
    assert!(why(&marked, &about("x", &backend)).unwrap().starts_with("backend config_context"));
    let another = root(r#"provider "kubernetes" { config_context = "globex" }"#);
    assert_eq!(why(&marked, &about("x", &another)), None);
}

#[test]
fn a_root_that_is_set_by_hand() {
    let files = root("");
    let set = Set { is_production: true, is_writable: Some(false) };
    for top in ["", "."] {
        let marked = Marked::new([(top.to_owned(), set)], "", [], []);
        let mark = marked.mark(&about("", &files));
        assert!(mark.is_production && !mark.is_not_known && mark.is_writable == Some(false));
        assert!(!marked.mark(&about("envs", &files)).is_production);
    }
    for written in ["envs/prod", "envs/prod/", "./envs/prod", " envs//prod "] {
        assert_eq!(
            why(&by_path(written), &about("envs/prod", &files)).as_deref(),
            Some("set by hand in terraform.roots")
        );
        assert_eq!(why(&by_path(written), &about("envs", &files)), None, "{written}");
    }
    // Two for one root: what holds back more counts.
    let free = Set { is_production: false, is_writable: Some(true) };
    for both in [[("", set), (".", free)], [("", free), (".", set)]] {
        let marked = Marked::new(both.map(|(path, set)| (path.to_owned(), set)), "", [], []);
        let mark = marked.mark(&about("", &files));
        assert!(mark.is_production && mark.is_writable == Some(false));
    }
    // A class only raises: what else says so still does.
    let remote = Set { is_production: false, is_writable: Some(true) };
    let marked = Marked::new([("envs/prod".to_owned(), remote)], PATTERN, [], []);
    let mark = marked.mark(&about("envs/prod", &files));
    assert!(mark.is_production && mark.is_writable == Some(true));
    // Plan only, and no production.
    let still = Set { is_production: false, is_writable: Some(false) };
    let marked = Marked::new([("x".to_owned(), still)], "", [], []);
    assert!(marked.is_nothing());
    let mark = marked.mark(&about("x", &files));
    assert!(!mark.is_production && mark.is_writable == Some(false));
}

/// The folder has another name, or was copied, and what it reaches is the same.
#[test]
fn a_state_that_is_production_is_so_by_any_root() {
    let files = root(S3);
    let marked = by_path("envs/net");
    let mut states = States::default();
    states.learn(&marked, &about("envs/dev", &root("")));
    assert_eq!(states.under(&marked), [], "nobody has marked that one");
    states.learn(&marked, &about("envs/net", &files));
    let known = states.under(&marked);
    let copy = About { states: &known, ..about("scratch/net", &files) };
    assert_eq!(
        why(&marked, &copy).unwrap(),
        "its state is one you marked production in another root or worktree (s3)"
    );
    let mut others = States::default();
    others.learn(&marked, &copy);
    assert_eq!(others, States::default(), "the mark is another root's");
    // Another workspace has another state.
    let other = About { workspace: Some("dev"), ..copy };
    assert_eq!(why(&marked, &other), None);
    assert_eq!(why(&marked, &about("scratch/net", &files)), None, "nobody has said so");
    // No longer than the mark stands.
    assert_eq!(states.under(&by_path("envs/other")), []);
    assert_eq!(states.under(&marked).len(), 1);
}

/// Two servers of one's own may each have a bucket of that name, with that key in it.
#[test]
fn a_mark_stays_with_the_store_that_it_is_of() {
    let on = |more: &str| root(&S3.replace("\"acme-states\"", &format!("\"acme-states\"\n{more}")));
    let one = on("endpoint = \"http://one.acme.test:9000\"");
    let marked = by_path("envs/net");
    let mut states = States::default();
    states.learn(&marked, &about("envs/net", &one));
    let known = states.under(&marked);
    let is_marked = |files: &Root| {
        why(&marked, &About { states: &known, ..about("scratch/net", files) }).is_some()
    };
    assert!(is_marked(&on("endpoints = {\n s3 = \"http://one.acme.test:9000/\"\n}")), "the same");
    assert!(!is_marked(&on("endpoints = { s3 = \"http://two.acme.test:9000\" }")));
    assert!(!is_marked(&inited(on(""), None)), "Amazon's");
}

/// Its files as they are, and what its `init` wrote down with this server given to it alone.
fn inited(mut files: Root, server: Option<&str>) -> Root {
    let mut backend = files.config.backend.clone().unwrap();
    backend.settings.extend(server.map(|server| ("endpoint", server.to_owned())));
    files.written_down = Some(backend);
    files
}

/// The server is often given to `init` alone: before that nobody can say whose bucket the
/// files mean.
#[test]
fn a_bucket_whose_store_isnt_known_yet_may_be_the_marked_one() {
    const ONE: &str = "http://one.acme.test:9000";
    let marked = by_path("envs/net");
    let awaits = || root(S3);
    let amazons = || inited(root(S3), None);
    let named = || root(&S3.replace("key ", &format!("endpoint = \"{ONE}\"\nkey ")));
    let (one, two) =
        (|| inited(root(S3), Some(ONE)), || inited(root(S3), Some("http://two.acme.test")));
    let is_one = |states: &States, files: &Root, workspace| {
        let states = states.under(&marked);
        let about =
            About { states: &states, workspace: Some(workspace), ..about("scratch/net", files) };
        marked.mark(&about).is_production
    };
    let of = |files: &Root| {
        let mut states = States::default();
        states.learn(&marked, &about("envs/net", files));
        states
    };
    for (known, which) in [(one(), "one"), (named(), "named"), (amazons(), "amazons")] {
        let states = of(&known);
        assert!(is_one(&states, &known, "default") && is_one(&states, &awaits(), "default"));
        assert!(!is_one(&states, &awaits(), "dev"), "that is another state");
        // Its files name no store, so its next init may go to Amazon's.
        assert_eq!(is_one(&states, &two(), "default"), which == "amazons", "{which}");
        // Amazon's own is under no other store's mark.
        assert_eq!(is_one(&states, &amazons(), "default"), which == "amazons", "{which}");
    }
    let mut states = of(&awaits());
    for files in [awaits(), one(), two(), amazons(), named()] {
        assert!(is_one(&states, &files, "default"));
    }
    let other = root(&S3.replace("a.tfstate", "b.tfstate"));
    assert!(!is_one(&states, &other, "default"), "another key");
    // Once its init has said whose it is, it is no other's any more.
    states.learn(&marked, &about("envs/net", &one()));
    assert!(is_one(&states, &one(), "default") && is_one(&states, &awaits(), "default"));
    assert!(!is_one(&states, &amazons(), "default") && !is_one(&states, &two(), "default"));
    // Of another root nobody knows it still.
    let mut states = of(&awaits());
    let files = one();
    let elsewhere = About { checkout: Path::new("/work/other"), ..about("envs/net", &files) };
    states.learn(&marked, &elsewhere);
    assert!(is_one(&states, &two(), "default"));
}

#[test]
fn a_state_is_remembered_by_the_mark_that_made_it_production() {
    let account = "arn:aws:iam::123456789012:role/x";
    let text =
        format!("{S3}provider \"kubernetes\" {{ config_context = \"globex\" }}\n# {account}");
    let files = root(&text);
    let by_account = Marked::new([], "", ["1234-5678-9012".to_owned()], []);
    let by_context = Marked::new([], "", [], ["globex".to_owned()]);
    let all = [
        (by_path("x"), By::Root("x".into())),
        (by_pattern(), By::Pattern(PATTERN.into())),
        (by_account, By::Account("123456789012".into())),
        (by_context, By::Context("globex".into())),
    ];
    for (at, (marked, by)) in all.iter().enumerate() {
        let workspace = if at == 1 { "prod" } else { "default" };
        let about = About { workspace: Some(workspace), ..about("x", &files) };
        let known = learnt(marked, &about);
        assert_eq!(known.iter().map(|(_, by)| by).collect::<Vec<_>>(), [by]);
        for (other, (marked, _)) in all.iter().enumerate() {
            assert_eq!(marked.stands(by), at == other, "{by:?} under {marked:?}");
        }
    }
    // An `export` in one shell marks no state for good.
    let profile = About { profile: Some("acme-prod"), ..about("x", &files) };
    assert!(matches!(by_pattern().answer(&profile), Answer::Marked(Why::Profile(_))));
    assert_eq!(learnt(&by_pattern(), &profile), []);
}

/// The files name another state by now than the one that terraform still reads.
#[test]
fn both_states_of_a_root_that_awaits_its_init_count() {
    let s3 = |key: &str| {
        let mut backend = Backend::new("s3");
        backend.settings.extend([("bucket", "acme".to_owned()), ("key", key.to_owned())]);
        backend
    };
    let moves = |from: &str, to: &str| {
        let mut files = root("");
        (files.written_down, files.config.backend) = (Some(s3(from)), Some(s3(to)));
        files
    };
    let marked = by_path("envs/net");
    let mut states = States::default();
    states.learn(&marked, &about("envs/net", &moves("net", "net")));
    let known = states.under(&marked);
    assert_eq!(known.len(), 1);
    for (from, to, is_one) in [("a", "net", true), ("net", "a", true), ("a", "b", false)] {
        let files = moves(from, to);
        let about = About { states: &known, ..about("x", &files) };
        assert_eq!(marked.mark(&about).is_production, is_one, "{from} to {to}");
    }
    // The root's own mark is one for both of them. What one is called is said of that alone.
    let files = moves("dev", "prod");
    let by = By::Root("envs/net".into());
    assert_eq!(
        learnt(&marked, &about("envs/net", &files)),
        [("acme/dev".to_owned(), by.clone()), ("acme/prod".to_owned(), by)]
    );
    assert_eq!(
        learnt(&by_pattern(), &about("envs/net", &files)),
        [("acme/prod".to_owned(), By::Pattern(PATTERN.into()))]
    );
    // It named one, and names none: a file in the root's own folder is next.
    let mut files = moves("net", "net");
    files.config.backend = None;
    assert_eq!(learnt(&marked, &about("envs/net", &files)).len(), 2);
}

#[test]
fn the_server_of_a_bucket_may_be_named_as_production() {
    let mut files = root(S3);
    let backend = files.config.backend.as_mut().unwrap();
    backend.settings.insert("endpoint", "https://s3.prod.globex.example".to_owned());
    let why = why(&by_pattern(), &about("x", &files));
    assert_eq!(why.unwrap(), "backend endpoint https://s3.prod.globex.example");
}

#[test]
fn a_path_is_written_as_the_system_has_it() {
    let files = root("");
    let marked = by_path(r"envs\prod\");
    let is_one = marked.mark(&about("envs/prod", &files)).is_production;
    // Elsewhere it is a letter of a name.
    assert_eq!(is_one, cfg!(windows));
    assert!(cfg!(windows) || marked.mark(&about(r"envs\prod\", &files)).is_production);
}

/// The disk says so and no rule of ours, for one computer may have disks of both kinds.
#[test]
fn other_letters_are_the_same_folder_where_the_disk_says_so() {
    let checkout = tempfile::tempdir().unwrap();
    let top = checkout.path();
    std::fs::create_dir_all(top.join("envs/prod")).unwrap();
    std::fs::create_dir_all(top.join("envs/dev")).unwrap();
    let is_one_there = top.join("Envs/Prod").exists();
    let files = root("");
    let here = |path| About { checkout: top, ..about(path, &files) };
    let marked = by_path("Envs/Prod");
    assert_eq!(marked.mark(&here("envs/prod")).is_production, is_one_there);
    assert!(!marked.mark(&here("envs/dev")).is_production);
    if is_one_there {
        assert_eq!(marked.unmet(top), <[&str; 0]>::default());
        let by = By::Root("Envs/Prod".into());
        assert_eq!(learnt(&marked, &here("envs/prod"))[0].1, by);
        assert!(marked.stands(&by));
    } else {
        assert_eq!(marked.unmet(top), ["Envs/Prod"]);
        std::fs::create_dir_all(top.join("Envs/Prod")).unwrap();
        assert!(!marked.mark(&here("envs/prod")).is_production, "that is another folder");
    }
    // By a way around, and what holds back of it.
    let still = Set { is_production: false, is_writable: Some(false) };
    let marked = Marked::new([("envs/dev/../prod".to_owned(), still)], "", [], []);
    assert_eq!(marked.mark(&here("envs/prod")).is_writable, Some(false));
}

#[test]
fn a_path_that_leads_to_no_folder_is_said() {
    let checkout = tempfile::tempdir().unwrap();
    let top = checkout.path();
    std::fs::create_dir_all(top.join("envs/prod")).unwrap();
    std::fs::write(top.join("notes"), "").unwrap();
    let set = Set { is_production: true, is_writable: None };
    let paths = [".", "envs/prod", "envs/prodd", "notes", "notes/x"];
    let marked = Marked::new(paths.map(|path| (path.to_owned(), set)), "", [], []);
    assert_eq!(marked.unmet(top), ["envs/prodd", "notes", "notes/x"]);
    // He has them for another repository, or for another branch: it changes no answer.
    let files = root("");
    let marked = by_path("envs/prodd");
    let about = About { checkout: top, ..about("envs/prod", &files) };
    assert_eq!(marked.answer(&about), Answer::NotMarked { unseen: vec![] });
}

/// `modules` may be on another branch only: the disk leads nowhere then, and it is meant all
/// the same.
#[test]
fn a_way_up_from_a_folder_that_isnt_there_is_followed_as_it_is_written() {
    let checkout = tempfile::tempdir().unwrap();
    let top = checkout.path();
    std::fs::create_dir_all(top.join("envs/prod")).unwrap();
    let files = root("");
    let here = About { checkout: top, ..about("envs/prod", &files) };
    for path in ["gone/../envs/prod", "envs/gone/../prod", "./envs/a/b/../../prod/"] {
        let marked = by_path(path);
        assert_eq!(marked.answer(&here), Answer::Marked(Why::Set), "{path}");
        assert_eq!(marked.unmet(top), <[&str; 0]>::default(), "{path} is met");
        let known = learnt(&marked, &here);
        assert!(known.iter().all(|(_, by)| marked.stands(by)) && !known.is_empty(), "{path}");
    }
    let still = Set { is_production: false, is_writable: Some(false) };
    let marked = Marked::new([("gone/../envs/prod".to_owned(), still)], "", [], []);
    assert_eq!(marked.mark(&here).is_writable, Some(false));
    // Out of the checkout and in again is no way that the text says anything of.
    for path in ["../envs/prod", "gone/../../envs/prod", "envs/prod/gone/.."] {
        let is_it = path.ends_with("..");
        assert_eq!(by_path(path).mark(&here).is_production, is_it, "{path}");
    }
}

#[cfg(unix)]
#[test]
fn a_folder_that_the_disk_says_nothing_of_may_be_the_one_that_is_marked() {
    use std::os::unix::fs::PermissionsExt as _;
    let checkout = tempfile::tempdir().unwrap();
    let top = checkout.path();
    let shut = top.join("shut");
    std::fs::create_dir_all(shut.join("prod")).unwrap();
    std::fs::create_dir_all(top.join("envs")).unwrap();
    std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o000)).unwrap();
    let files = root("");
    let about = About { checkout: top, ..about("envs", &files) };
    let answer = by_path("shut/prod").answer(&about);
    let free = Set { is_production: false, is_writable: Some(true) };
    let of_no_matter = Marked::new([("shut/prod".to_owned(), free)], "", [], []);
    let other = of_no_matter.answer(&about);
    let is_shut = std::fs::read_dir(&shut).is_err();
    std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o700)).unwrap();
    // The administrator goes in everywhere.
    if is_shut {
        assert_eq!(answer, Answer::NotKnown(Unknown::Folder("shut/prod".into())));
        assert_eq!(other, Answer::NotMarked { unseen: vec![] });
    }
}

#[test]
fn a_mark_that_nobody_understands_may_mean_any_root() {
    let files = root("");
    let pattern = Marked::new([], "prod(?!uct)", [], []);
    let account = Marked::new([], "", ["live-account".to_owned(), "123456789012".to_owned()], []);
    for (marked, unknown) in
        [(pattern, Unknown::Pattern), (account, Unknown::Account("live-account".into()))]
    {
        assert_eq!(marked.misread(), Some(unknown.clone()));
        assert!(!marked.is_nothing());
        assert_eq!(marked.answer(&about("envs/dev", &files)), Answer::NotKnown(unknown));
        let mark = marked.mark(&about("envs/dev", &files));
        assert!(mark.is_production && mark.is_not_known);
    }
    // What is said plainly beside it is known.
    let set = Set { is_production: true, is_writable: None };
    let marked = Marked::new([("x".to_owned(), set)], "(", [], []);
    assert_eq!(marked.answer(&about("x", &files)), Answer::Marked(Why::Set));
}

#[test]
fn what_cannot_be_read_may_be_what_is_marked() {
    let read = |files: [(&str, &str); 2]| {
        let config = Config::read(files.map(|(name, text)| (name, text.as_bytes())));
        Root { config, ..Root::default() }
    };
    let half = read([("main.tf", S3), ("new.tf", "provider \"aws\" {\n  profile = \"ac")]);
    assert!(!half.config.half_read.is_empty(), "{:?}", half.config);
    let expected = Answer::NotKnown(Unknown::Files(vec!["new.tf".into()]));
    assert_eq!(expected.to_string(), "may be production: new.tf can't be read, or not all of it");
    assert_eq!(by_pattern().answer(&about("x", &half)), expected);
    // What is found is found, whatever else can't be read.
    let profile = About { profile: Some("acme-prod"), ..about("x", &half) };
    assert!(
        why(&by_pattern(), &profile).is_some()
            && why(&by_pattern(), &about("prod", &half)).is_some()
    );
    // Of a mark by its path alone no file says anything.
    assert_eq!(why(&by_path("y"), &about("x", &half)), None);
    // Nor where nothing is marked at all.
    assert_eq!(why(&Marked::default(), &about("x", &half)), None);

    let gone = About { files: Files::NotRead, ..about("x", &half) };
    assert_eq!(by_pattern().answer(&gone), Answer::NotKnown(Unknown::Files(vec![])));
    assert_eq!(why(&by_path("y"), &gone), None);
    let module = About { files: Files::NoRoot, ..about("modules/net", &half) };
    assert_eq!(why(&by_pattern(), &module), None);
    let module = About { root: "modules/prod", ..module };
    assert!(why(&by_pattern(), &module).is_some());

    // Which state it reaches can't be told, and one is production.
    let unread = Root { unread: vec![".terraform/terraform.tfstate"], ..root(S3) };
    let states = [Identity { backend: "s3".into(), location: "acme/a".into() }.into()];
    let copy = About { states: &states, ..about("x", &unread) };
    let expected = Unknown::Files(vec![".terraform/terraform.tfstate".into()]);
    assert_eq!(by_path("y").answer(&copy), Answer::NotKnown(expected));

    let plain = root(S3);
    let odd = About { workspace: None, ..about("x", &plain) };
    assert_eq!(by_pattern().answer(&odd), Answer::NotKnown(Unknown::Workspace));
    assert_eq!(why(&by_path("y"), &odd), None);
}

#[test]
fn what_terraform_works_out_is_said_to_be_unseen() {
    let files = root(
        r#"provider "aws" {
          profile = var.profile
          region  = var.region
        }
        provider "google" { project = local.project }"#,
    );
    let unseen = vec!["provider aws profile".to_owned(), "provider google project".to_owned()];
    let answer = by_pattern().answer(&about("x", &files));
    assert_eq!(answer, Answer::NotMarked { unseen });
    assert_eq!(
        answer.to_string(),
        "not marked as production by what can be read; only terraform knows what this says: \
         provider aws profile, provider google project"
    );
    assert_eq!(by_path("y").answer(&about("x", &files)), Answer::NotMarked { unseen: vec![] });
}

#[test]
fn no_control_character_comes_out_of_a_name() {
    let files = Root { var_files: vec!["prod.\u{1b}[2J.tfvars".into()], ..root("") };
    let said = why(&by_pattern(), &about("x", &files)).unwrap();
    assert!(!said.contains('\u{1b}'), "{said:?}");
}
