use super::*;
use crate::made::{Program, one_pane};
use crate::page::View;
use crate::page::tests::Shown;
use crate::process::{Os, Status};

fn shown() -> Shown {
    Shown::new(one_pane(Os::Mac))
}

fn detail(shown: &mut Shown, view: &View, pid: u32) -> Detail {
    let page = shown.page(view);
    let census = shown.census.as_ref().unwrap();
    let id = census.snapshot.table.with_pid(pid).unwrap().id;
    Detail::of(id, census, &page).unwrap()
}

fn pids(relatives: &[Relative]) -> Vec<u32> {
    relatives.iter().map(|relative| relative.id.pid).collect()
}

#[test]
fn a_process_has_what_it_runs_under_and_what_it_runs() {
    let mut shown = shown();
    for pid in 2_000..2_060 {
        shown.computer.add(Program::new(pid, 1_101, "acme-worker"));
    }
    let detail = detail(&mut shown, &View::default(), 1_101);
    assert_eq!(pids(&detail.ancestors), [1_100, 1_000, 1]);
    assert_eq!((detail.children.len(), detail.more_children), (50, 10));
    assert_eq!(
        detail.children[0],
        Relative { id: Id::new(2_000, 2_000_000), name: "acme-worker".into() }
    );
    // A child that isn't listed isn't said, nor is what is above it.
    let own = View { everyone: false, ..View::default() };
    let detail = self::detail(&mut shown, &own, 1_101);
    assert!(detail.ancestors.is_empty());
}

#[test]
fn a_folder_that_isnt_known_says_why() {
    let mut shown = shown();
    shown.computer.add(Program::new(2_000, 1, "acme").folder("/work/shop"));
    let mut at = |pid| detail(&mut shown, &View::default(), pid);
    assert_eq!(at(1_100).folder(), Err("Another user’s: its folder isn’t read"));
    let mut acme = at(2_000);
    let mut with = |folder: Option<Folder>| {
        let row = Arc::make_mut(&mut acme.row);
        Arc::make_mut(row.facts.as_mut().unwrap()).folder = folder;
        acme.folder().map(str::to_owned)
    };
    assert_eq!(with(Some(Folder::Path("/work/shop".into()))), Ok("/work/shop".into()));
    assert_eq!(with(Some(Folder::Unknown)), Err("Its folder can’t be read"));
    assert_eq!(with(None), Err("Its folder isn’t read yet"));
}

#[test]
fn a_zombie_says_who_should_take_note_of_its_end() {
    let mut shown = shown();
    let mut zombie = Program::new(2_000, 1_101, "acme");
    zombie.process.status = Status::Zombie;
    zombie.usage = None;
    shown.computer.add(zombie);
    let detail = detail(&mut shown, &View::default(), 2_000);
    let said = "pid 2000 · user 501 · ended; its parent (pid 1101) hasn’t collected it · started ";
    assert!(detail.subtitle().starts_with(said), "{}", detail.subtitle());
    assert_eq!(detail.usage()[1], ("Memory", "—".to_owned()));
}
