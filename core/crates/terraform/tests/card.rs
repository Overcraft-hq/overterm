//! What a root's card says of it: as Swift says it, and where that is other or more.

use std::fs;
use std::path::{Path, PathBuf};

use overterm_answers::{load, text};
use overterm_terraform::backend::{Backend, written_down};
use overterm_terraform::card::{Beside, Card, Note, Twin, Weight};
use overterm_terraform::config::{Config, locked};
use overterm_terraform::disk::{Checkout, Root, Workspace};
use overterm_terraform::marked::{Answer, Badge, Judged, Unknown, Why};
use overterm_terraform::version::{OpenTofu, Pin, Tool, Version};
use serde_json::{Value, json};
use tempfile::TempDir;

const FOLDER: &str = "/work/acme/envs/dev";

static NOTHING_MARKED: Judged = Judged {
    answer: Answer::NotMarked { unseen: Vec::new() },
    is_writable: None,
    has_marks: false,
};

fn beside<'a>(folder: &'a Path, twins: &'a [Twin]) -> Beside<'a> {
    Beside {
        folder,
        twins,
        runs: Tool::Terraform,
        version: None,
        judged: &NOTHING_MARKED,
        others: &[],
    }
}

fn card(root: &Root, twins: &[Twin]) -> Card {
    Card::of(root, beside(Path::new(FOLDER), twins))
}

#[test]
fn it_says_what_the_question_says() {
    let of = |answer, has_marks| Judged { answer, is_writable: None, has_marks };
    let unmarked = |names: &[&str], has_marks| {
        let unseen = names.iter().map(|name| (*name).to_owned()).collect();
        of(Answer::NotMarked { unseen }, has_marks)
    };
    let production = of(Answer::Marked(Why::Set), true);
    let may_be = of(Answer::NotKnown(Unknown::Workspace), true);
    let not_read = Judged::not_read();
    let of_judged = |judged: &Judged, others: &[(String, Judged)]| {
        Card::of(&root(""), Beside { judged, others, ..beside(Path::new(FOLDER), &[]) })
    };
    for (judged, badge, starts) in [
        (&production, Some(Badge::Production), Some("Production: set by hand")),
        (&may_be, Some(Badge::MayBeProduction), Some("May be production: which workspace")),
        (&not_read, Some(Badge::MarksNotRead), Some("May be production: what you have marked")),
        (&unmarked(&[], true), None, Some("Not marked as production")),
        (&unmarked(&["backend key"], true), None, Some("Not marked as production by what")),
        // One who marks none is told nothing of marks.
        (&unmarked(&[], false), None, None),
    ] {
        let card = of_judged(judged, &[]);
        assert_eq!(card.badge, badge);
        assert_eq!(card.marks.is_some(), starts.is_some());
        assert!(card.marks.unwrap_or_default().starts_with(starts.unwrap_or_default()));
        assert!(card.notes.is_empty());
    }

    let others = [("live", &production), ("dev", &unmarked(&[], true)), ("eu", &may_be)]
        .map(|(name, judged)| (name.to_owned(), judged.clone()));
    let notes = said(&of_judged(&unmarked(&[], true), &others));
    assert_eq!(notes, ["Another workspace here is production, or may be: live, eu."]);
    assert!(of_judged(&production, &others).notes.is_empty(), "the badge says more");

    let held = Judged { is_writable: Some(false), ..production };
    assert_eq!(of_judged(&held, &[]).notes, [Note::PlansOnly]);
}

fn root(config: &str) -> Root {
    Root { config: Config::read([("main.tf", config.as_bytes())]), ..Root::default() }
}

fn said(card: &Card) -> Vec<String> {
    card.notes.iter().map(Note::to_string).collect()
}

#[test]
fn where_the_state_is() {
    load("terraform", "state-place").check(|input| {
        let mut root = root(text(input, "config"));
        root.workspace = Workspace::Named(text(input, "workspace").to_owned());
        if let Some(record) = input["record"].as_str() {
            root.written_down = written_down(record.as_bytes()).unwrap();
        }
        let workspace = root.workspace.name().unwrap();
        let state = root.backend().and_then(|it| it.identity(workspace, Path::new(FOLDER)));
        json!({
            "said": card(&root, &[]).state,
            // A path is written with the system's separators.
            "state": state.map(|state| state.location.replace('\\', "/")),
            "changed": card(&root, &[]).notes.contains(&Note::BackendChanged),
        })
    });
}

#[test]
fn how_lock_files_differ() {
    load("terraform", "lock-drift").check(|input| {
        let root = Root { locked: input["here"].as_str().map(locked), ..Root::default() };
        let twins = input["others"].as_array().unwrap().iter().map(|other| Twin {
            worktree: text(other, "worktree").to_owned(),
            locked: other["lock"].as_str().map(locked),
            ..Twin::default()
        });
        let notes = said(&card(&root, &twins.collect::<Vec<_>>()));
        notes
            .iter()
            .find_map(|note| note.strip_prefix("Lock file: "))
            .map_or(Value::Null, Into::into)
    });
}

#[test]
fn a_root_of_tofus() {
    load("terraform", "tofu").check(|input| {
        let pin = |file| OpenTofu::Pinned(Pin { version: "1.9.0".to_owned(), file });
        let sign = match text(input, "sign") {
            "lock" => OpenTofu::Locked,
            "files" => OpenTofu::Files,
            ".opentofu-version" => pin(".opentofu-version"),
            ".tool-versions" => pin(".tool-versions"),
            "mise.toml" => pin("mise.toml"),
            other => panic!("{other}"),
        };
        let runs = match text(input, "runs") {
            "tofu" => Tool::OpenTofu,
            _ => Tool::Terraform,
        };
        let root = Root { tofu: Some(sign), ..Root::default() };
        let card = Card::of(&root, Beside { runs, ..beside(Path::new(FOLDER), &[]) });
        said(&card).concat().into()
    });
}

/// Two worktrees of a repository.
struct Made(TempDir);

impl Made {
    fn new(files: &[(&str, &str)]) -> Self {
        let made = Self(tempfile::tempdir().unwrap());
        for folder in ["home", "here", "main"] {
            fs::create_dir_all(made.path(folder)).unwrap();
        }
        files.iter().for_each(|(path, text)| made.write(path, text));
        made
    }

    fn path(&self, path: &str) -> PathBuf {
        self.0.path().join(path)
    }

    fn write(&self, path: &str, text: &str) {
        let path = self.path(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    fn open(&self, worktree: &str) -> Checkout {
        Checkout::open(&self.path(worktree), &self.path("home")).unwrap()
    }

    /// The card of `envs/dev` in the one, beside the other.
    fn card(&self) -> Card {
        let here = self.open("here");
        let root = here.root("envs/dev").unwrap();
        let twin = self.open("main").twin("main", "envs/dev", root.workspace.name());
        let folder = here.top().join("envs/dev");
        Card::of(&root, beside(&folder, twin.as_slice()))
    }
}

const S3: &str =
    "terraform {\n  backend \"s3\" {\n    bucket = \"acme\"\n    key = \"net\"\n  }\n}\n";
const STATE: &str = "here/envs/dev/terraform.tfstate";

#[test]
fn a_state_in_another_worktree_is_said_first() {
    let made = Made::new(&[
        ("here/envs/dev/main.tf", "resource \"acme_disk\" \"a\" {}\n"),
        ("here/.tool-versions", "opentofu 1.9.0\n"),
        ("main/envs/dev/main.tf", ""),
        ("main/envs/dev/terraform.tfstate", "acme-hunter2, which nobody reads"),
    ]);
    let card = made.card();
    assert_eq!(card.notes[0], Note::StateElsewhere("main".to_owned()));
    assert_eq!(card.notes[0].weight(), Weight::Danger);
    assert!(card.notes.len() == 2 && card.notes[1].weight() == Weight::Careful);
    assert!(said(&card)[0].contains("in main's checkout. A plan here would create everything"));
    assert_eq!(card.state, "local · terraform.tfstate", "said once");

    // Nor is another workspace's state this one's.
    made.write("here/envs/dev/.terraform/environment", "stage");
    let card = made.card();
    assert_eq!(card.state, "local · terraform.tfstate.d/stage/terraform.tfstate · no state yet");
    assert_eq!(card.workspaces, ["default", "stage"]);
    made.write("main/envs/dev/terraform.tfstate.d/stage/terraform.tfstate", "");
    assert_eq!(made.card().notes[0], Note::StateElsewhere("main".to_owned()));

    made.write("here/envs/dev/.terraform/environment", "default");
    made.write(STATE, "");
    let card = made.card();
    assert_eq!((card.notes.len(), &*card.state), (1, "local · terraform.tfstate"));
}

#[test]
fn whoever_has_the_same_state_is_named() {
    let made = Made::new(&[("here/envs/dev/main.tf", S3), ("main/envs/dev/main.tf", S3)]);
    let same = "Same state as main: an apply here changes what it deploys.";
    assert_eq!(said(&made.card()), [same]);
    // Each by the workspace that is selected there.
    made.write("main/envs/dev/.terraform/environment", "stage");
    assert!(made.card().notes.is_empty());
    made.write("here/envs/dev/.terraform/environment", "stage");
    assert_eq!(said(&made.card()), [same]);
    // And by the backend that init wrote down there.
    let written = r#"{"backend":{"type":"s3","config":{"bucket":"acme","key":"other"}}}"#;
    made.write("main/envs/dev/.terraform/terraform.tfstate", written);
    assert!(made.card().notes.is_empty());
    made.write("main/envs/dev/.terraform/terraform.tfstate", "{");
    assert!(made.card().notes.is_empty(), "nobody can say what it has");

    let state = made.open("here").root("envs/dev").unwrap();
    let twin = |name: &str| Twin {
        worktree: name.to_owned(),
        state: state.backend().unwrap().identity("stage", Path::new(FOLDER)),
        ..Twin::default()
    };
    let both = said(&card(&state, &[twin("main"), twin("bump-eks")]));
    assert_eq!(
        both,
        ["Same state as main, bump-eks: an apply here changes what each of them deploys."]
    );
    fs::remove_dir_all(made.path("main/envs")).unwrap();
    assert!(made.open("main").twin("main", "envs/dev", None).is_none());
}

#[test]
fn what_cannot_be_read_is_no_answer() {
    let lock = "provider \"registry.terraform.io/hashicorp/aws\" {\n  version = \"5.80.0\"\n}\n";
    let made = Made::new(&[
        ("here/envs/dev/main.tf", S3),
        ("here/envs/dev/.terraform/environment", "../up"),
        ("main/envs/dev/main.tf", S3),
        ("main/envs/dev/.terraform.lock.hcl", lock),
    ]);
    let card = made.card();
    assert_eq!((card.workspace, &*card.state), (None, "s3"));
    assert_eq!(card.notes[0], Note::OddWorkspace);
    assert!(
        card.notes[1].to_string().starts_with("Lock file: no lock file here; main's locks aws")
    );

    // One that is there isn't called missing.
    made.write("here/envs/dev/.terraform.lock.hcl", &"#".repeat(2 << 20));
    made.write("here/envs/dev/.terraform/terraform.tfstate", "{");
    let card = made.card();
    assert_eq!(card.state, "where its state is can't be told");
    let unread = [".terraform.lock.hcl", ".terraform/terraform.tfstate"].map(str::to_owned);
    assert_eq!(card.notes, [Note::Unread(unread.into()), Note::OddWorkspace]);
    made.write("here/envs/dev/main.tf", "resource {");
    let Note::Unread(files) = &made.card().notes[0] else { panic!("it is half read") };
    assert_eq!(files[0], "main.tf");
}

#[test]
fn an_init_that_is_missing_is_said() {
    let needs = "terraform {\n  required_version = \"~> 1.9.0\"\n  required_providers {\n    \
                 aws = \"5\"\n    tls = \"4\"\n  }\n}\n";
    let lock = "provider \"registry.terraform.io/hashicorp/aws\" {\n  version = \"5.80.0\"\n}\n";
    let made = Made::new(&[("here/envs/dev/main.tf", needs), (STATE, "")]);
    let notes = |version: Option<&str>| {
        let here = made.open("here");
        let root = here.root("envs/dev").unwrap();
        let version = version.map(|version| Version::parse(version).unwrap());
        let folder = here.top().join("envs/dev");
        said(&Card::of(&root, Beside { version: version.as_ref(), ..beside(&folder, &[]) }))
    };
    let not_yet = "Not initialised here yet: Init… fetches its providers.";
    assert_eq!(notes(None), [not_yet]);
    assert_eq!(notes(Some("1.9.4")), [not_yet]);
    assert_eq!(notes(Some("1.17.1")), ["1.17.1 ≠ required ~> 1.9.0", not_yet]);
    made.write("here/envs/dev/.terraform.lock.hcl", lock);
    assert!(notes(None)[0].starts_with("Needs init: tls isn't in its lock file"));
    made.write("here/envs/dev/.terraform.lock.hcl", "");
    assert!(notes(None)[0].starts_with("Needs init: aws, tls aren't in its lock file"));
}

/// The name of a branch, a version and a file's come from the repository.
#[test]
fn nothing_unseen_comes_out_of_a_name() {
    let odd = "a\u{202E}b\nc";
    let lock =
        format!("provider \"registry.terraform.io/globex/acme\" {{\n  version = \"{odd}\"\n}}\n")
            .replace("\nc", "c");
    let mut root = root("");
    root.has_local_state = Some(false);
    root.written_down = Some(Backend::new("local"));
    root.lacks_init = true;
    root.config.unread.push(odd.to_owned());
    let twin = Twin {
        worktree: odd.to_owned(),
        has_state: true,
        locked: Some(locked(&lock)),
        state: root.backend().and_then(|it| it.identity("default", Path::new(FOLDER))),
    };
    let card = card(&root, &[twin]);
    assert!(card.notes.is_sorted_by_key(Note::weight), "what holds back most is first");
    let notes = said(&card);
    assert_eq!(notes.len(), 5, "{notes:?}");
    assert!(notes.iter().all(|note| !note.contains(['\u{202E}', '\n'])), "{notes:?}");
}
