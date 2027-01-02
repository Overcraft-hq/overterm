//! A lock that was left behind: what is looked at before it goes.

use std::path::PathBuf;
use std::pin::pin;
use std::task::{Context, Waker};

use futures::executor::block_on;
use overterm_terraform::command;
use overterm_terraform::lock::Lock;
use overterm_terraform::marked::{Answer, Judged, Why};
use overterm_terraform::running::{Process, Running, Selects};
use overterm_terraform_run::{Ask, Does, Held, NotUnlocked, Refused, Terraform};

use crate::desk::{Desk, SECRET, eventually};
use crate::long::File;

const S3: &str =
    "terraform {\n  backend \"s3\" {\n    bucket = \"acme\"\n    key = \"net.tfstate\"\n  }\n}\n";
const PROBE: &str = "state rm -dry-run -lock=true -lock-timeout=0s -no-color \
                     terraform_data.overterm_lock_probe";

fn held(id: &str) -> String {
    format!(
        "\nError: Error acquiring the state lock\n\nError message: operation error S3: PutObject\n\
         Lock Info:\n  ID:        {id}\n  Path:      acme/net.tfstate\n  Operation: \
         OperationTypeApply\n  Who:       ci@globex-runner-7\n  Version:   1.17.1\n\n"
    )
}

/// A root whose state somebody's lock `a-1` holds.
fn desk() -> Desk {
    let desk = Desk::new();
    desk.root("envs/dev", S3);
    desk.says("state-rm.stderr", held("a-1"));
    desk.says("state-rm.exit", "1");
    desk
}

fn lock() -> Lock {
    Lock::in_text(&held("a-1")).unwrap()
}

fn nobody() -> Option<Running> {
    Some(Running::default())
}

fn only(own: Process) -> Option<Running> {
    Some(Running { own: vec![own], ..Running::default() })
}

fn judged(answer: Answer) -> Judged {
    Judged { answer, is_writable: None, has_marks: false }
}

fn unmarked() -> Judged {
    judged(Answer::NotMarked { unseen: Vec::new() })
}

fn look(
    desk: &Desk,
    terraform: &Terraform,
    running: impl Fn() -> Option<Running> + Send + Sync,
) -> Result<Held, NotUnlocked> {
    block_on(terraform.held(&desk.open(), &desk.read("envs/dev"), &lock(), &unmarked, &running))
}

fn lines(desk: &Desk) -> Vec<String> {
    desk.calls().iter().map(|call| call.all("argument").join(" ")).collect()
}

fn other(line: &str, folder: Option<PathBuf>) -> Process {
    let words: Vec<String> = line.split(' ').map(str::to_owned).collect();
    let command = command::of_process(&words).unwrap();
    Process { number: 4242, command, folder, selects: Some(Selects::default()) }
}

#[test]
fn it_is_looked_at_twice_and_goes() {
    let desk = desk();
    let held = look(&desk, &desk.terraform(), nobody).unwrap();
    assert_eq!(held.lock().who.as_deref(), Some("ci@globex-runner-7"));
    assert_eq!((held.workspace(), held.is_any(), held.unsure().len()), ("default", false, 0));
    assert_eq!(lines(&desk), [PROBE], "nothing goes before somebody says so");
    block_on(held.unlock(&desk.read("envs/dev"), "envs/dev", &unmarked, &nobody)).unwrap();
    assert_eq!(lines(&desk), [PROBE, PROBE, "force-unlock -force -no-color a-1"]);
    for call in desk.calls() {
        assert!(call.all("variable").contains(&"AWS_SECRET_ACCESS_KEY"));
        assert_eq!(call.one("TF_WORKSPACE"), "default", "and not the shell's");
    }
}

/// Whoever holds it and whatever the root is: a lock isn't taken away by one press.
#[test]
fn the_roots_name_is_typed_whatever_its_class() {
    let desk = desk();
    let terraform = desk.terraform();
    let now = "2026-12-28T12:00:00[UTC]".parse().unwrap();
    let root = desk.read("envs/dev");
    let (checkout, marked) = (desk.open(), || judged(Answer::Marked(Why::Set)));
    let marks: [&(dyn Fn() -> Judged + Send + Sync); 2] = [&unmarked, &marked];
    for (count, marks) in marks.into_iter().enumerate() {
        let look = || block_on(terraform.held(&checkout, &root, &lock(), marks, &nobody)).unwrap();
        let question = look().question(&now);
        assert_eq!(question.typed.as_deref(), Some("envs/dev"));
        assert!(question.is_destructive && question.moves.is_none());
        assert_eq!(question.is_production, count == 1);
        assert_eq!(question.scope.starts_with("PRODUCTION · "), count == 1);
        assert!(question.scope.ends_with("envs/dev · default · s3 acme/net.tfstate"));
        let lines = question.lines.join("\n");
        for said in [
            "Locked by ci@globex-runner-7 (an apply, version 1.17.1).",
            "Its ID is a-1",
            "None of your terraforms",
            "terraform force-unlock -force -no-color a-1",
        ] {
            assert!(lines.contains(said), "{said}: {lines}");
        }
        assert!(!lines.contains("told no ID"));
        for typed in ["", "envs/de", "dev", "envs/dev@default"] {
            let refused = block_on(look().unlock(&root, typed, marks, &nobody)).unwrap_err();
            assert!(matches!(refused, NotUnlocked::NotTyped(_)), "{typed}: {refused}");
        }
    }
    // By another workspace's name where it is another's lock.
    desk.has("envs/dev/.terraform/environment", "eu");
    desk.says("workspace-list.stdout", "  default\n* eu\n");
    let held = look(&desk, &terraform, nobody).unwrap();
    assert_eq!(held.question(&now).typed.as_deref(), Some("envs/dev@eu"));
    let is_unlocked = lines(&desk).iter().any(|line| line.starts_with("force-unlock"));
    assert!(!is_unlocked);
}

#[test]
fn a_root_that_is_only_planned_keeps_its_lock() {
    let desk = desk();
    let terraform = desk.terraform();
    let only_planned = || Judged { is_writable: Some(false), ..unmarked() };
    let root = desk.read("envs/dev");
    let held = block_on(terraform.held(&desk.open(), &root, &lock(), &only_planned, &nobody));
    assert!(matches!(held, Err(NotUnlocked::PlanOnly)));
    assert!(desk.calls().is_empty());
    // Marked so while it was asked.
    let held = look(&desk, &terraform, nobody).unwrap();
    let refused = block_on(held.unlock(&root, "envs/dev", &only_planned, &nobody)).unwrap_err();
    assert!(matches!(refused, NotUnlocked::PlanOnly), "{refused}");
    assert_eq!(lines(&desk), [PROBE]);
}

#[test]
fn one_that_is_no_longer_there_or_somebody_elses_stays() {
    let desk = desk();
    let terraform = desk.terraform();
    let root = desk.read("envs/dev");
    let nothing = "No state file was found!\n\nState management commands require one.\n";
    for (stderr, exit) in [("", "0"), (nothing, "1")] {
        let held = look(&desk, &terraform, nobody).unwrap();
        desk.says("state-rm.stderr", stderr);
        desk.says("state-rm.exit", exit);
        let gone = block_on(held.unlock(&root, "envs/dev", &unmarked, &nobody)).unwrap_err();
        assert!(matches!(gone, NotUnlocked::Released), "{gone}");
        let gone = look(&desk, &terraform, nobody).unwrap_err();
        assert!(matches!(gone, NotUnlocked::Released), "{gone}");
        desk.says("state-rm.stderr", self::held("a-1"));
        desk.says("state-rm.exit", "1");
    }

    let held = look(&desk, &terraform, nobody).unwrap();
    desk.says("state-rm.stderr", self::held("a-2"));
    let another = block_on(held.unlock(&root, "envs/dev", &unmarked, &nobody)).unwrap_err();
    assert!(matches!(&another, NotUnlocked::Another(lock) if lock.id == "a-2"), "{another}");
    assert!(another.to_string().contains("ci@globex-runner-7"), "{another}");

    desk.says("state-rm.stderr", format!("Error: No credentials\n\n  key = \"{SECRET}\"\n"));
    let error = look(&desk, &terraform, nobody).unwrap_err();
    assert!(matches!(error, NotUnlocked::Unchecked(_)));
    assert!(error.to_string().ends_with(": No credentials"), "{error}");
    assert!(!format!("{error:?}").contains(SECRET));
    assert!(lines(&desk).iter().all(|line| line == PROBE));
}

#[test]
fn it_is_another_question_once_the_root_is_another() {
    let desk = desk();
    let held = look(&desk, &desk.terraform(), nobody).unwrap();
    let root = desk.root("envs/dev", &S3.replace("net.tfstate", "db.tfstate"));
    let moved = block_on(held.unlock(&root, "envs/dev", &unmarked, &nobody)).unwrap_err();
    assert!(matches!(moved, NotUnlocked::Moved), "{moved}");
    assert_eq!(lines(&desk), [PROBE]);
}

#[test]
fn some_locks_are_never_terraforms_to_unlock() {
    let desk = desk();
    let terraform = desk.terraform();
    let refused = |config: &str| {
        desk.root("envs/dev", config);
        look(&desk, &terraform, nobody).unwrap_err()
    };
    let cloud = "terraform {\n  cloud {\n    organization = \"acme\"\n  }\n}\n";
    assert!(matches!(refused(cloud), NotUnlocked::Hcps));
    assert!(matches!(refused(""), NotUnlocked::Systems));
    desk.has("envs/dev/big.tf", &"#".repeat(300 << 10));
    assert!(matches!(refused(""), NotUnlocked::Unread));
    std::fs::remove_file(desk.folder().join("big.tf")).unwrap();

    desk.root("envs/dev", S3);
    let (checkout, root) = (desk.open(), desk.read("envs/dev"));
    for id in ["-force", "a b", "", "5b1d••••••"] {
        let lock = Lock { id: id.to_owned(), ..lock() };
        let refused =
            block_on(terraform.held(&checkout, &root, &lock, &unmarked, &nobody)).unwrap_err();
        assert!(matches!(refused, NotUnlocked::NoId), "{id}");
    }
    let init = r#"{"version":3,"backend":{"type":"s3","config":{"bucket":"acme","key":"a"}}}"#;
    desk.has("envs/dev/.terraform/terraform.tfstate", init);
    let changed = look(&desk, &terraform, nobody).unwrap_err();
    assert!(matches!(changed, NotUnlocked::Refused(Refused::BackendChanged)), "{changed}");
    assert!(desk.calls().is_empty());
}

#[test]
fn a_backend_that_is_told_no_id_loses_whichever_lock_is_there() {
    let desk = desk();
    desk.root("envs/dev", &S3.replace("\"s3\"", "\"http\"").replace("bucket", "address"));
    let held = look(&desk, &desk.terraform(), nobody).unwrap();
    let lines = held.question(&"2026-12-28T12:00:00[UTC]".parse().unwrap()).lines.join("\n");
    assert!(held.is_any() && lines.contains("told no ID"), "{lines}");
}

#[test]
fn nothing_goes_while_a_terraform_here_may_have_it() {
    let desk = desk();
    let terraform = desk.terraform();
    // The same state under another name, and another state.
    desk.has("envs/copy/main.tf", S3);
    desk.has("envs/else/main.tf", &S3.replace("net.tfstate", "db.tfstate"));
    desk.has("envs/mine/main.tf", "");
    let elsewhere = desk.home().join("acme-2/envs/dev");
    std::fs::create_dir_all(&elsewhere).unwrap();
    let folder = |path: &str| Some(desk.checkout().join(path));
    for (line, folder) in [
        ("terraform apply", folder("envs/dev")),
        ("tofu plan -out=a", folder("envs/dev")),
        ("terraform -chdir=envs/dev destroy", folder("")),
        ("terraform state push a.tfstate", folder("envs/copy")),
        ("terraform apply", Some(elsewhere)),
        ("terragrunt run --all apply", folder("envs")),
        ("bash /work/bin/terraform something-new", folder("envs/dev")),
    ] {
        let other = other(line, folder);
        let refused = look(&desk, &terraform, || only(other.clone())).unwrap_err();
        assert!(matches!(&refused, NotUnlocked::Theirs(it) if **it == other), "{line}: {refused}");
        assert!(refused.to_string().contains("(process 4242)"), "{refused}");
    }
    assert!(desk.calls().is_empty());

    for (line, folder) in [
        ("terraform validate -json", folder("envs/dev")),
        ("terraform state list", folder("envs/dev")),
        ("terraform show -json", None),
        ("terraform apply", folder("envs/else")),
        ("terraform apply", folder("envs/mine")),
        ("terragrunt apply", folder("envs")),
    ] {
        let held = look(&desk, &terraform, || only(other(line, folder.clone()))).unwrap();
        assert!(held.unsure().is_empty(), "{line}");
    }
    // Its variable takes it to another workspace, and so to another state.
    let selects = Selects { workspace: Some("x".to_owned()), data_dir: None };
    let live = Process { selects: Some(selects), ..other("terraform apply", folder("envs/copy")) };
    let held = look(&desk, &terraform, || only(live.clone())).unwrap();
    assert!(held.unsure().is_empty());

    let unseen = look(&desk, &terraform, || None).unwrap_err();
    assert!(matches!(unseen, NotUnlocked::Unseen), "{unseen}");
}

#[test]
fn what_cant_be_told_of_a_terraform_is_said() {
    let desk = desk();
    let terraform = desk.terraform();
    desk.has("envs/copy/main.tf", S3);
    // Selected by now. It may have begun with the other.
    desk.has("envs/copy/.terraform/environment", "live");
    desk.has("envs/worked-out/main.tf", &S3.replace("\"net.tfstate\"", "var.key"));
    desk.has("envs/large/main.tf", &"#".repeat(300 << 10));
    for path in ["envs/copy", "envs/worked-out", "envs/large", "envs/gone"] {
        let one = other("terraform apply", Some(desk.checkout().join(path)));
        let held = look(&desk, &terraform, || only(one.clone())).unwrap();
        assert_eq!(held.unsure(), [one], "{path}");
        let said = held.not_known().unwrap();
        assert!(said.contains("Which state it is on can't be known"), "{said}");
    }
    // What its init wrote down is in another folder than `.terraform`.
    desk.has("envs/else/main.tf", &S3.replace("net.tfstate", "db.tfstate"));
    let selects = Selects { workspace: None, data_dir: Some("/work/data".to_owned()) };
    let apply = other("terraform apply", Some(desk.checkout().join("envs/else")));
    let one = Process { selects: Some(selects), ..apply };
    let held = look(&desk, &terraform, || only(one.clone())).unwrap();
    assert_eq!(held.unsure(), [one]);
}

#[test]
fn another_users_are_told_of_and_nobody_is_said_to_have_none() {
    let desk = desk();
    let terraform = desk.terraform();
    assert_eq!(look(&desk, &terraform, nobody).unwrap().not_known(), None);
    let of = |count: u32| {
        let running = Running { of_others: (1..=count).collect(), ..Running::default() };
        let held = look(&desk, &terraform, || Some(running.clone())).unwrap();
        assert_eq!(held.of_others().len(), count as usize);
        held.not_known().unwrap()
    };
    assert!(of(1).starts_with("A terraform of another user's") && of(1).contains("may be the one"));
    assert!(of(2).starts_with("2 terraforms of other users'"));
}

#[test]
fn one_that_nobody_can_place_is_told_of() {
    let desk = desk();
    let terraform = desk.terraform();
    let root = desk.read("envs/dev");
    let lost = other("terraform apply", None);
    let running = || only(lost.clone());
    let held = look(&desk, &terraform, running).unwrap();
    assert_eq!(held.unsure(), std::slice::from_ref(&lost));
    let said = held.not_known().unwrap();
    let expected = "terraform apply (process 4242) runs on this computer. Where it works can't be \
                    known here, so it may be the one that has the lock.";
    assert_eq!(said, expected);
    block_on(held.unlock(&root, "envs/dev", &unmarked, &running)).unwrap();

    // One that came after the person was asked.
    let held = look(&desk, &terraform, nobody).unwrap();
    let refused = block_on(held.unlock(&root, "envs/dev", &unmarked, &running)).unwrap_err();
    assert!(matches!(refused, NotUnlocked::Theirs(_)), "{refused}");
    // And one that is known to be here by now.
    let held = look(&desk, &terraform, nobody).unwrap();
    let here = || only(other("terraform apply", Some(desk.folder())));
    let refused = block_on(held.unlock(&root, "envs/dev", &unmarked, &here)).unwrap_err();
    assert!(matches!(refused, NotUnlocked::Theirs(_)), "{refused}");
    let unlocks = lines(&desk).into_iter().filter(|line| line.starts_with("force"));
    assert_eq!(unlocks.count(), 1);
}

#[test]
fn overterms_own_run_has_its_own_lock() {
    let desk = desk();
    let terraform = desk.terraform();
    desk.says("plan.hangs", "");
    let (root, ask) = (desk.read("envs/dev"), Ask::default());
    let going =
        block_on(async { terraform.plan(&root, &ask, File::new(&desk)).await.unwrap().await });
    let refused = look(&desk, &terraform, nobody).unwrap_err();
    assert!(matches!(&refused, NotUnlocked::Ours(who) if who.does == Does::Plan), "{refused}");
    drop(going);
    eventually("the plan is gone", || look(&desk, &terraform, nobody).is_ok());
}

#[test]
fn a_probe_nobody_waits_for_ends_by_itself_and_has_the_state_until_then() {
    let desk = desk();
    let terraform = desk.terraform();
    desk.says("state-rm.then", "");
    {
        let (checkout, root, lock) = (desk.open(), desk.read("envs/dev"), lock());
        let mut looking = pin!(terraform.held(&checkout, &root, &lock, &unmarked, &nobody));
        let mut context = Context::from_waker(Waker::noop());
        assert!(looking.as_mut().poll(&mut context).is_pending());
        eventually("it is started", || !desk.calls().is_empty());
    }
    let refused = look(&desk, &terraform, nobody).unwrap_err();
    assert!(matches!(&refused, NotUnlocked::Ours(who) if who.does == Does::Unlock), "{refused}");
    desk.says("state-rm.go", "");
    eventually("it ends", || look(&desk, &terraform, nobody).is_ok());
}

#[test]
fn what_terraform_says_to_it() {
    let desk = desk();
    let terraform = desk.terraform();
    let root = desk.read("envs/dev");
    let unlock = || {
        block_on(
            look(&desk, &terraform, nobody).unwrap().unlock(&root, "envs/dev", &unmarked, &nobody),
        )
    };
    desk.says("force-unlock.exit", "1");
    desk.says("force-unlock.stderr", format!("Failed to unlock state: no\n  {SECRET}\n"));
    let failed = unlock().unwrap_err();
    assert!(matches!(failed, NotUnlocked::Failed(_)));
    assert!(failed.to_string().ends_with("Failed to unlock state: no"), "{failed}");
    assert!(!format!("{failed:?}").contains(SECRET));
    // As one that was killed.
    desk.says("force-unlock.exit", "137");
    let unknown = unlock().unwrap_err();
    assert!(matches!(unknown, NotUnlocked::Unknown), "{unknown}");
}
