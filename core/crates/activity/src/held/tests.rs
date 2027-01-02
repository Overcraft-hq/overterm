//! What was stopped is held by who it is, until it goes on or ends.

use super::*;
use crate::made::process;
use crate::process::Status;
use crate::signal::Refusal;

const ROOT: Id = Id { start: 500_000, pid: 500 };
const CHILD: Id = Id { start: 501_000, pid: 501 };
const OTHER: Id = Id { start: 600_000, pid: 600 };
const AT: u64 = 1_000_000_000;

fn member(id: Id, name: &str) -> (Aim, String) {
    (Aim::new(id, Some(format!("/opt/acme/bin/{name}"))), name.to_owned())
}

fn held() -> Held {
    let mut held = Held::default();
    held.suspended(vec![member(ROOT, "acme-runner"), member(CHILD, "acme-worker")], AT);
    held.suspended(vec![member(OTHER, "globex-batch")], AT);
    held
}

fn table(processes: &[(Id, Status)]) -> Table {
    let process = |(id, status): &(Id, Status)| {
        let mut process = process(id.pid, id.start, 1);
        process.status = *status;
        process
    };
    Table::new(processes.iter().map(process).collect())
}

fn ids(members: &[(Aim, String)]) -> Vec<Id> {
    members.iter().map(|(aim, _)| aim.id).collect()
}

#[test]
fn a_root_goes_on_with_all_that_was_stopped_with_it() {
    let mut held = held();
    assert_eq!(held.stopped(), HashSet::from([ROOT, CHILD, OTHER]));
    assert_eq!(ids(&held.to_resume(ROOT)), [ROOT, CHILD]);
    assert_eq!(ids(&held.to_resume(CHILD)), [CHILD]);
    assert!(held.to_resume(Id::new(500, 9)).is_empty());
    held.resumed(&HashSet::from([CHILD]), AT);
    assert_eq!(ids(&held.to_resume(ROOT)), [ROOT]);
    assert!(held.went_on(CHILD, AT + 1_000_000) && !held.went_on(CHILD, AT + 3_000_000));
    held.resumed(&HashSet::from([ROOT]), AT);
    assert_eq!(held.suspensions().len(), 1);
    // Stopped once more: one record of it.
    held.suspended(vec![member(OTHER, "globex-batch")], AT);
    assert_eq!(held.suspensions().len(), 1);
}

#[test]
fn a_resumes_button_reaches_only_what_is_held_still() {
    let mut held = held();
    let listed = [ROOT, CHILD].map(|id| Aim::new(id, None));
    held.resumed(&HashSet::from([CHILD]), AT);
    assert_eq!(held.still_held(&listed), [Aim::new(ROOT, None)]);
}

#[test]
fn only_a_later_reading_can_say_that_it_runs() {
    let mut held = held();
    let running = table(&[(ROOT, Status::Stopped), (CHILD, Status::Alive)]);
    held.observe(&running, AT + 1_000_000);
    assert_eq!(held.stopped().len(), 3);
    held.observe(&running, AT + 3_000_000);
    assert_eq!(held.stopped(), HashSet::from([ROOT]));
    // Somebody else's number by now.
    held.observe(&table(&[(Id::new(500, 77), Status::Stopped)]), AT + 4_000_000);
    assert!(held.suspensions().is_empty());

    held.put_in_background(ROOT, AT);
    held.observe(&running, AT + 4_000_000);
    assert_eq!(held.background(), HashSet::from([ROOT]));
    held.observe(&table(&[]), AT + 4_000_000);
    assert!(held.background().is_empty());
}

#[test]
fn what_couldnt_be_continued_is_held_and_asked_about_again() {
    let mut held = held();
    let aim = |id| Aim::new(id, None);
    let answers = [
        (aim(CHILD), Answer::Sent { pinned: true }),
        (aim(ROOT), Answer::Refused(Refusal::Unpinned)),
        (aim(OTHER), Answer::Ended { now: None }),
    ];
    let failed = held.answered(&answers, AT);
    assert_eq!(failed, [answers[1].clone()]);
    assert_eq!(held.stopped(), HashSet::from([ROOT]));
    let failed = |count: usize| vec![(501, "acme-worker".to_owned(), "refused".to_owned()); count];
    let asked = Held::not_resumed(&failed(3)).unwrap();
    assert_eq!(asked.title, "3 processes you suspended couldn’t be resumed");
    assert!(asked.detail.contains("pid 501 acme-worker: refused"), "{}", asked.detail);
    assert_eq!(asked.buttons, ["Don’t Quit", "Quit Anyway"]);
    let one = Held::not_resumed(&failed(1)).unwrap();
    assert_eq!(one.title, "A process you suspended couldn’t be resumed");
    assert_eq!(Held::not_resumed(&[]), None);
}

#[test]
fn quitting_asks_while_something_is_stopped() {
    let asked = Held::at_quit(2).unwrap();
    assert_eq!(asked.title, "2 processes you suspended from Activity are still stopped");
    assert!(asked.detail.contains("Resume and Quit continues each first"));
    let one = Held::at_quit(1).unwrap();
    assert_eq!(one.title, "A process you suspended from Activity is still stopped");
    assert_eq!(Held::at_quit(0), None);
}
