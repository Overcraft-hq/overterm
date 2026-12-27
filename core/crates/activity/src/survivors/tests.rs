//! What a pane's close leaves, and how it is said.

use super::*;
use crate::made::{Program, Readings, one_pane};
use crate::process::Os;

fn pids(survivors: &[Survivor]) -> Vec<u32> {
    survivors.iter().map(|survivor| survivor.aim.id.pid).collect()
}

fn of(programs: impl IntoIterator<Item = Program>, kept: Option<u32>) -> Survivors {
    let (computer, mut context) = one_pane(Os::Mac);
    context.checkouts.push("/Users/fake/src/acme-shop".to_owned());
    let ids: Vec<Id> = programs.into_iter().map(|program| computer.add(program)).collect();
    context.kept = ids.into_iter().filter(|id| Some(id.pid) == kept).collect();
    let snapshot = Readings::of(&computer).everything(&context);
    assert!(Survivors::of(&["pane-b"], &snapshot, &context).is_empty());
    Survivors::of(&["pane-a"], &snapshot, &context)
}

#[test]
fn what_keeps_running_is_told_from_what_the_shell_decides() {
    let editor = "/Applications/Fake Editor.app/Contents/MacOS/Fake Editor";
    let programs = [
        // It ends with the pane.
        Program::new(1_110, 1_101, "acme-build").on(3),
        Program::new(1_120, 1_101, "acme-watch").on(3).while_in_foreground(1_110),
        Program::new(1_130, 1_101, "acme-daemon").listens("127.0.0.1", 4_000),
        Program::new(1_140, 1_101, "acme-worker").on(3).while_in_foreground(1_110).nohup(),
        Program::new(1_700, 1, "acme-server").tag("pane-a").listens("127.0.0.1", 3_001),
        Program::new(1_300, 1, "tmux").tag("pane-a"),
        Program::new(1_400, 1, "Fake Editor").path(editor).tag("pane-a"),
    ];
    let survivors = of(programs.clone(), None);
    assert_eq!(pids(&survivors.keep_running), [1_130, 1_700, 1_140]);
    assert_eq!(pids(&survivors.shell_decides), [1_120]);
    assert_eq!(survivors.unaffected, ["tmux", "Fake Editor"]);
    assert_eq!(survivors.keep_running[1].label(), "acme-server (pid 1700) :3001");
    assert!(survivors.keep_running[2].ignores_hang_up);
    let said = Survivors::said(&[("web".to_owned(), survivors)]);
    assert!(said.contains("Will keep running: "), "{said}");
    assert!(said.contains("Its shell decides: acme-watch (pid 1120)"), "{said}");
    assert!(said.contains("tmux and Fake Editor, started here, are not affected."), "{said}");
    assert!(said.ends_with(TICK) && !said.contains("In “"), "{said}");
    assert_eq!(pids(&of(programs, Some(1_700)).keep_running), [1_130, 1_140]);
}

#[test]
fn terraform_is_named_and_never_ticked() {
    let apply = Program::new(1_700, 1, "terraform").words("terraform apply").tag("pane-a");
    let survivors = of([apply], None);
    assert_eq!(pids(&survivors.terraform), [1_700]);
    assert!(survivors.all().next().is_none() && survivors.goes_on());
    let said = Survivors::said(&[("web".to_owned(), survivors)]);
    assert!(said.contains("Terraform goes on: terraform (pid 1700)") && !said.contains(TICK));
}

#[test]
fn a_window_lists_each_process_once_under_its_tabs_title() {
    let survivor = |pid: u32, name: &str| Survivor {
        aim: Aim::new(Id::new(pid, 1), None),
        name: name.to_owned(),
        ports: Vec::new(),
        ignores_hang_up: false,
    };
    let tab = |title: &str, keep_running: Vec<Survivor>, shell_decides: Vec<Survivor>| {
        (title.to_owned(), Survivors { keep_running, shell_decides, ..Survivors::default() })
    };
    let (server, watch) = (survivor(1_700, "acme-server"), survivor(1_710, "acme-watch"));
    let tabs = Survivors::of_tabs([
        tab("web", vec![server.clone()], Vec::new()),
        tab("api", vec![server], vec![watch]),
        tab("idle", Vec::new(), Vec::new()),
    ]);
    assert_eq!(tabs.iter().map(|(title, _)| &**title).collect::<Vec<_>>(), ["web", "api"]);
    let said = Survivors::said(&tabs);
    assert!(said.contains("In “web”:\nWill keep running: acme-server (pid 1700)."), "{said}");
    assert!(said.contains("In “api”:\nIts shell decides: acme-watch (pid 1710)"), "{said}");
    assert_eq!(said.matches(TICK).count(), 1);
    assert_eq!(Survivors::said(&[]), "");

    let many = |from: u32| (from..from + 15).map(|pid| survivor(pid, "acme")).collect::<Vec<_>>();
    let tabs =
        Survivors::of_tabs([tab("a", many(2_000), Vec::new()), tab("b", many(3_000), Vec::new())]);
    let ticks: usize = tabs.iter().map(|(_, survivors)| survivors.all().count()).sum();
    assert_eq!(ticks, Survivors::MOST);
}
