//! What of five processes each errand reaches.

use super::*;
use crate::left_behind::tests::one_closed;
use crate::made::{Program, Readings};

const SERVER: u32 = 1_800;
const APPLY: u32 = 1_801;
const NOHUP: u32 = 1_802;
const KEPT_ONE: u32 = 1_803;
const GONE: u32 = 1_899;

fn check(errand: Errand, os: Os) -> Checked {
    let (computer, mut context) = one_closed(os);
    let left = |pid, name: &str| Program::new(pid, 1, name).tag("pane-gone");
    computer.add(left(SERVER, "acme-server"));
    computer.add(left(APPLY, "terraform").words("terraform apply"));
    computer.add(left(NOHUP, "acme-worker").nohup());
    context.kept.insert(computer.add(left(KEPT_ONE, "acme-keep")));
    let snapshot = Readings::of(&computer).everything(&context);
    let owners = Owners::of(&snapshot, &context);
    let aims = [SERVER, APPLY, NOHUP, KEPT_ONE, GONE]
        .map(|pid| Aim::new(Id::new(pid, u64::from(pid) * 1_000), None));
    Checked::of(errand, &aims, &snapshot, &owners, &context, &Known::default())
}

fn sent(checked: &Checked) -> Vec<u32> {
    checked.send.iter().map(|aim| aim.id.pid).collect()
}

fn why(checked: &Checked, pid: u32) -> &str {
    let refused = checked.refused.iter().find(|refused| refused.aim.id.pid == pid);
    &refused.unwrap_or_else(|| panic!("{pid} is sent to")).why
}

#[test]
fn a_bulk_stop_leaves_what_was_kept_and_what_outlives_its_terminal() {
    for pick in [Pick::Bulk, Pick::Certain] {
        let checked = check(Errand::Stop(pick), Os::Mac);
        assert_eq!(sent(&checked), [SERVER], "{pick:?}");
        assert!(why(&checked, APPLY).contains("terraform"));
        assert!(why(&checked, NOHUP).contains("outlive its terminal"));
        assert_eq!(why(&checked, KEPT_ONE), KEPT);
        assert_eq!(why(&checked, GONE), ENDED);
    }
}

#[test]
fn what_the_person_picked_goes_but_never_a_terraform_write() {
    for errand in [Errand::Stop(Pick::Picked), Errand::ForceQuit, Errand::Suspend] {
        let checked = check(errand, Os::Mac);
        assert_eq!(sent(&checked), [SERVER, NOHUP, KEPT_ONE], "{errand:?}");
        assert!(why(&checked, APPLY).to_lowercase().contains("terraform"), "{errand:?}");
    }
    // Windows can only end them.
    let checked = check(Errand::Stop(Pick::Picked), Os::Windows);
    assert_eq!(sent(&checked), [SERVER, NOHUP, KEPT_ONE]);
}

#[test]
fn one_question_names_who_goes_and_who_doesnt() {
    let (errand, checked) =
        (Errand::Stop(Pick::Picked), check(Errand::Stop(Pick::Picked), Os::Mac));
    let names = [(SERVER, "acme-server"), (NOHUP, "acme-worker"), (KEPT_ONE, "acme-keep")]
        .map(|(pid, name)| (Id::new(pid, u64::from(pid) * 1_000), name.to_owned()));
    let told = Told { names: HashMap::from(names), ..Told::default() };
    let asked = checked.question(errand, Os::Mac, &told).unwrap();
    assert_eq!((&*asked.title, &*asked.button), ("Stop 3 processes?", "Stop 3 Processes"));
    assert!(!asked.is_critical && asked.typed_count.is_none());
    for text in [
        "acme-server (pid 1800)",
        "Left alone:\nterraform (pid 1801): ",
        "kill -TERM 1800 1802 1803",
    ] {
        assert!(asked.detail.contains(text), "{text:?} isn't in\n{}", asked.detail);
    }
    assert!(checked.question(Errand::ForceQuit, Os::Mac, &told).unwrap().is_critical);
    let nobody = Checked { send: Vec::new(), ..checked };
    assert_eq!(nobody.question(errand, Os::Mac, &told), None);
}

#[test]
fn many_are_typed_and_the_rest_counted() {
    let send = (1..=51).map(|pid| Aim::new(Id::new(pid + 100, 1), None)).collect();
    let checked = Checked { send, refused: Vec::new() };
    let asked = checked.question(Errand::Suspend, Os::Mac, &Told::default()).unwrap();
    assert!(asked.is_critical);
    assert_eq!(asked.typed_count, Some(51));
    assert!(asked.detail.contains("…and 31 more"));
    assert!(asked.detail.ends_with("119 120 …"), "{}", asked.detail);
}

#[test]
fn at_the_button_only_what_was_shown_goes() {
    let asked = check(Errand::Stop(Pick::Picked), Os::Mac);
    let aim = |pid: u32| Aim::new(Id::new(pid, u64::from(pid) * 1_000), None);
    let ended = |pid| Refused { aim: aim(pid), name: "acme".to_owned(), why: ENDED.to_owned() };
    let now =
        Checked { send: vec![aim(SERVER), aim(APPLY)], refused: vec![ended(NOHUP), ended(GONE)] };
    let checked = asked.at_button(now);
    assert_eq!(sent(&checked), [SERVER]);
    assert_eq!(checked.refused, [ended(NOHUP)]);
}
