//! What a reading takes on, what it leaves for the next, and what it does
//! while the computer doesn't answer.

use super::*;
use crate::context::{Pane, TabId};
use crate::made::{Bullets, ME, Program, Readings, connection, listener, one_pane};
use crate::snapshot::{Folder, Level, Snapshot};

const TAB: TabId = TabId(1);

fn panes() -> Demand {
    Demand::of([&Level::Panes(None)])
}

fn focus(ids: impl IntoIterator<Item = Id>) -> Demand {
    Demand::of([&Level::Focus(ids.into_iter().collect())])
}

fn millis(count: u64) -> Duration {
    Duration::from_millis(count)
}

fn is_read(snapshot: &Snapshot, id: Id) -> bool {
    snapshot.program(id).is_some_and(|program| program.is_read)
}

fn text(snapshot: &Snapshot, id: Id) -> Option<&str> {
    snapshot.facts.get(&id)?.command().map(Command::text)
}

fn cpu(snapshot: &Snapshot, id: Id) -> Option<f64> {
    snapshot.facts.get(&id)?.rates.map(|rates| rates.cpu)
}

/// Each reads the other's as nothing where only the last reading's are
/// remembered.
#[test]
fn two_tabs_read_in_turn_both_have_their_use() {
    let (computer, mut context) = one_pane(Os::Mac);
    let left = computer.add(Program::new(1_102, 1_101, "node").on(3));
    let root = computer.add(Program::new(1_200, 1_000, "login").root().on(4));
    let right = computer.add(Program::new(1_202, 1_200, "python3").on(4));
    let tab = TabId(2);
    context.panes.push(Pane { tag: "pane-b".into(), tab, root: Some(root), terminal: Some(4) });
    let mut readings = Readings::of(&computer);
    for round in 0..6 {
        let (tab, busy, other) =
            if round % 2 == 0 { (TAB, left, right) } else { (tab, right, left) };
        let demand = Demand::of([&Level::Panes(Some([tab].into()))]);
        let snapshot = readings.next(&demand, &context);
        assert_eq!(cpu(&snapshot, busy), (round > 1).then_some(100.0), "round {round}");
        assert!(!snapshot.facts.contains_key(&other), "round {round}");
        computer.advance(millis(1_000));
        computer.work(left.pid, millis(1_000));
        computer.work(right.pid, millis(1_000));
    }
}

#[test]
fn a_number_taken_again_starts_anew_and_a_gap_is_no_rate() {
    let (computer, context) = one_pane(Os::Mac);
    let first = computer.add(Program::new(2_000, 1, "worker"));
    let mut readings = Readings::of(&computer);
    let demand = focus([first]);
    assert_eq!(cpu(&readings.next(&demand, &context), first), None);
    computer.advance(millis(2_000));
    computer.work(2_000, millis(1_000));
    assert_eq!(cpu(&readings.next(&demand, &context), first), Some(50.0));
    // Ten milliseconds are noise: the last one stands.
    computer.advance(millis(10));
    computer.work(2_000, millis(10));
    assert_eq!(cpu(&readings.next(&demand, &context), first), Some(50.0));
    computer.advance(millis(60_000));
    assert_eq!(cpu(&readings.next(&demand, &context), first), None);
    let mut again = Program::new(2_000, 1, "worker");
    again.process.id.start = 9_000_000;
    let again = computer.add(again);
    computer.advance(millis(1_000));
    let snapshot = readings.next(&focus([first, again]), &context);
    assert!(!snapshot.facts.contains_key(&first));
    assert!(snapshot.facts[&again].usage.is_some() && snapshot.facts[&again].rates.is_none());
}

#[test]
fn a_reading_has_what_was_asked_and_no_more() {
    let (computer, mut context) = one_pane(Os::Mac);
    let server = Program::new(1_102, 1_101, "node")
        .words("node server.js --token hunter2")
        .on(3)
        .folder("/tmp/acme-checkout")
        .socket(listener("127.0.0.1", 5_173))
        .socket(connection(("127.0.0.1", 50_000), ("127.0.0.1", 5_432)));
    let server = computer.add(server);
    let helper = computer.add(Program::new(1_500, 1_000, "kubectl"));
    let below = computer.add(Program::new(1_501, 1_500, "kubectl-helper"));
    let elsewhere = computer.add(Program::new(4_000, 1, "elsewhere").tag("pane-b"));
    let daemon = computer.add(Program::new(300, 1, "acmed").root());
    let other = computer.add(Program::new(1_200, 1_000, "zsh").on(4));
    let pane = Pane { tag: "pane-b".into(), tab: TabId(2), root: Some(other), terminal: Some(4) };
    context.panes.push(pane);
    let mut readings = Readings::of(&computer);
    let demand = Demand::of([&Level::Panes(Some([TAB].into()))]);
    let snapshot = readings.next(&demand, &context);
    let shell = Id::new(1_101, 1_101_000);
    assert_eq!(snapshot.helpers, [helper, below]);
    assert_eq!(snapshot.pane("pane-a").unwrap().tree, [shell, server]);
    assert!(snapshot.pane("pane-b").is_none() && !snapshot.facts.contains_key(&other));
    assert!(!snapshot.facts.contains_key(&elsewhere));
    assert_eq!(text(&snapshot, server), Some("node server.js --token ••••••"));
    let ports = |snapshot: &Snapshot| {
        let sockets = snapshot.facts[&server].sockets.as_ref().unwrap();
        sockets.all.iter().map(|socket| socket.local_port).collect::<Vec<_>>()
    };
    assert_eq!(ports(&snapshot), [5_173]);

    let snapshot = readings.settled(&focus([server]), &context);
    assert_eq!(ports(&snapshot), [5_173, 50_000]);
    let folder = Folder::Path("/tmp/acme-checkout".into());
    assert_eq!(snapshot.facts[&server].folder, Some(folder));

    let snapshot = readings.everything(&context);
    assert_eq!(snapshot.facts.len(), snapshot.table.len());
    assert_eq!(snapshot.name(daemon), "acmed");
    assert!(snapshot.facts[&daemon].usage.is_none());
    assert_eq!(snapshot.facts[&elsewhere].markers().unwrap().tab.as_deref(), Some("pane-b"));
    assert_eq!(snapshot.panes.len(), 2);
}

#[test]
fn what_carries_a_panes_tag_is_read_before_strangers() {
    let (computer, context) = one_pane(Os::Mac);
    let mut server = Program::new(1_300, 1, "python3").words("python3 -m http.server");
    server.process.id.start = 2_000;
    let server = computer.add(server.tag("pane-a"));
    let mut child = Program::new(1_301, 1_300, "worker");
    child.process.id.start = 3_000;
    let child = computer.add(child);
    let in_tree = computer.add(Program::new(1_102, 1_101, "make").on(3).tag("pane-a"));
    for pid in 5_000..5_450 {
        computer.add(Program::new(pid, 1, "job"));
    }
    let mut readings = Readings::of(&computer);
    readings.next(&panes(), &context);
    let snapshot = readings.next(&panes(), &context);
    assert!(snapshot.unread > 0);
    assert_eq!(text(&snapshot, server), Some("python3 -m http.server"));
    assert!(is_read(&snapshot, child));
    let pane = snapshot.pane("pane-a").unwrap();
    assert_eq!(pane.tagged, [server, child]);
    // Its tree says whose it is: its environment isn't looked at.
    assert!(snapshot.facts[&in_tree].markers().is_none());
}

#[test]
fn an_agent_and_the_folder_it_moves_to_are_known() {
    let (computer, context) = one_pane(Os::Mac);
    let agent = Program::new(1_102, 1_101, "node").words("claude --continue").folder("/tmp/acme");
    let agent = computer.add(agent.on(3));
    let mut readings = Readings::of(&computer);
    let folder = |snapshot: &Snapshot| snapshot.facts[&agent].folder.clone();
    let path = |path: &str| Some(Folder::Path(path.into()));
    let snapshot = readings.settled(&panes(), &context);
    assert_eq!(snapshot.pane("pane-a").unwrap().agent, Some((agent, Agent::Claude)));
    assert_eq!(folder(&snapshot), path("/tmp/acme"));
    computer.update(1_102, |program| program.folder = Some("/tmp/acme-feature".to_owned()));
    readings.wait_for_folders();
    assert_eq!(folder(&readings.settled(&panes(), &context)), path("/tmp/acme-feature"));
}

#[test]
fn another_program_in_the_same_process_is_read_anew() {
    let (computer, context) = one_pane(Os::Mac);
    let id = computer.add(Program::new(2_200, 1, "sh").words("sh -c exec acme-server"));
    let mut readings = Readings::of(&computer);
    assert_eq!(text(&readings.everything(&context), id), Some("sh -c exec acme-server"));
    computer.add(Program::new(2_200, 1, "acme-server").words("acme-server --port 8080"));
    let snapshot = readings.everything(&context);
    assert_eq!(text(&snapshot, id), Some("acme-server --port 8080"));
    assert_eq!(snapshot.name(id), "acme-server");
}

/// Looked at in the moment it takes the place of a program that the system
/// protects, it is protected as that one was. That doesn't last.
#[test]
fn what_had_only_just_begun_is_asked_once_more() {
    let (computer, context) = one_pane(Os::Mac);
    let nohup = computer.add(Program::new(1_300, 1, "nohup").system());
    let mut readings = Readings::of(&computer);
    readings.everything(&context);
    let server = || Program::new(1_300, 1, "acme-server").tag("pane-a");
    let mut protected = server();
    protected.signing = Some(crate::process::Signing { system: true, restricted: true });
    computer.add(protected);
    let tagged = |readings: &mut Readings| readings.everything(&context).panes[0].tagged.clone();
    assert_eq!(tagged(&mut readings), []);
    computer.add(server());
    // Not at every reading: most that say nothing never will.
    computer.advance(Duration::from_secs(1));
    assert_eq!(tagged(&mut readings), []);
    computer.advance(Duration::from_secs(1));
    assert_eq!(tagged(&mut readings), [nohup]);
    // One that goes on saying nothing is asked only that once.
    let mut other = Program::new(1_400, 1, "guarded");
    // As the next reading comes.
    other.process.id.start = readings.everything(&context).now.clock + 2_000_000;
    other.signing = Some(crate::process::Signing { system: true, restricted: true });
    computer.add(other);
    let cost = |readings: &mut Readings| {
        computer.advance(Duration::from_secs(2));
        readings.everything(&context).cost.programs
    };
    assert_eq!([(); 4].map(|()| cost(&mut readings)), [1, 1, 0, 0]);
}

#[test]
fn a_crowd_is_read_over_several_readings_the_panes_first() {
    let (computer, context) = one_pane(Os::Mac);
    let mut newest = Program::new(1_102, 1_101, "acme-dev").on(3);
    newest.process.id.start = 9_000_000_000;
    let newest = computer.add(newest);
    let crowd: Vec<Id> =
        (5_000..5_450).map(|pid| computer.add(Program::new(pid, 1, "job"))).collect();
    let mut readings = Readings::of(&computer);
    let snapshot = readings.everything(&context);
    assert_eq!(snapshot.cost.programs, 200);
    assert!(is_read(&snapshot, newest));
    let read = crowd.iter().take_while(|id| is_read(&snapshot, **id)).count();
    assert_eq!(read, crowd.iter().filter(|id| is_read(&snapshot, **id)).count());
    assert_eq!(snapshot.name(crowd[449]), "job");
    readings.everything(&context);
    assert_eq!(readings.everything(&context).unread, 0);

    // A millisecond each: after 24 of them the rest waits.
    for pid in 7_000..7_100 {
        computer.add(Program::new(pid, 1, "late"));
    }
    computer.set_takes("arguments", millis(1));
    let snapshot = readings.everything(&context);
    assert_eq!((snapshot.cost.commands, snapshot.unread), (25, 75));
}

#[test]
fn most_of_a_builds_burst_ends_before_it_is_read() {
    let (computer, context) = one_pane(Os::Mac);
    let mut readings = Readings::of(&computer);
    readings.next(&panes(), &context);
    let burst = |from: u32| -> Vec<Id> {
        (from..from + 40).map(|pid| computer.add(Program::new(pid, 1_101, "cc").on(3))).collect()
    };
    let all = |snapshot: &Snapshot, ids: &[Id]| ids.iter().all(|id| is_read(snapshot, *id));
    // Its own group has the keyboard, it is a shell, or an agent: at once.
    let first = burst(4_000);
    for id in &first {
        computer.update(id.pid, |program| program.process.terminal_group = Some(1_101));
    }
    let job = computer.add(Program::new(4_100, 1_101, "acme-job").on(3));
    let shell = Program::new(4_101, 1_101, "zsh").leads_session();
    let shell = computer.add(shell);
    let agent = computer.add(Program::new(4_102, 1_101, "claude"));
    let snapshot = readings.next(&panes(), &context);
    assert_eq!((snapshot.cost.commands, snapshot.unread), (19, 24));
    assert!(all(&snapshot, &first[..16]) && all(&snapshot, &[job, shell, agent]));
    assert!(!is_read(&snapshot, first[39]) && snapshot.facts[&first[39]].usage.is_some());
    let pane = snapshot.pane("pane-a").unwrap();
    assert!(pane.tree.contains(&first[39]));
    assert_eq!(pane.waiting, 24);
    for id in &first[30..] {
        computer.remove(id.pid);
    }
    let snapshot = readings.next(&panes(), &context);
    assert_eq!((snapshot.cost.commands, snapshot.unread), (14, 0));

    // Whoever waits for it gets all of it, and so does a look after a while.
    let quiet = |ids: &[Id]| {
        for id in ids {
            computer.update(id.pid, |program| program.process.terminal_group = Some(1_101));
        }
    };
    let second = burst(4_200);
    quiet(&second);
    assert!(all(&readings.look_up(&panes(), &context), &second));
    let third = burst(4_300);
    quiet(&third);
    computer.advance(Rates::MOST + millis(1_000));
    assert!(all(&readings.next(&panes(), &context), &third));
}

#[test]
fn not_read_yet_isnt_refused() {
    let (computer, context) = one_pane(Os::Mac);
    let early = computer.add(Program::new(3_000, 1, "acme-early"));
    let late = computer.add(Program::new(3_001, 1, "acme-late"));
    let mut refused = Program::new(3_002, 1, "acme-refused");
    refused.words = None;
    let refused = computer.add(refused);
    let limits = Limits { programs: 3, ..Limits::default() };
    let mut readings = Readings::within(&computer, limits);
    // The shell, Overterm, and one more.
    let snapshot = readings.next(&Demand::everything(), &context);
    assert!(is_read(&snapshot, early) && !is_read(&snapshot, late));
    assert_eq!(snapshot.name(late), "acme-late");
    let snapshot = readings.next(&Demand::everything(), &context);
    assert_eq!(text(&snapshot, late), Some("acme-late"));
    assert!(is_read(&snapshot, refused) && text(&snapshot, refused).is_none());
}

#[test]
fn what_was_wanted_last_is_remembered_longest() {
    let (computer, context) = one_pane(Os::Mac);
    let members: Vec<Id> =
        (1_110..1_115).map(|pid| computer.add(Program::new(pid, 1_101, "member").on(3))).collect();
    for pid in 5_000..5_030 {
        computer.add(Program::new(pid, 1, "job"));
    }
    let limits = Limits { known: 12, ..Limits::default() };
    let mut reader = Reader::new(Arc::new(computer.clone()), Arc::new(Bullets), limits);
    reader.read(&panes(), &context, false).unwrap();
    assert_eq!(reader.known.len(), 12);
    assert!(members.iter().all(|id| reader.known.contains_key(id)));
    // Those that there is no room for aren't read again at each reading.
    computer.asked("identity");
    let snapshot = reader.read(&Demand::everything(), &context, false).unwrap();
    assert_eq!((snapshot.unread, computer.asked("identity")), (0, 0));
    // One that ended is forgotten, however much room there is.
    computer.remove(1_110);
    reader.read(&panes(), &context, false).unwrap();
    assert!(!reader.known.contains_key(&members[0]));
}

#[test]
fn a_disk_that_doesnt_answer_holds_nobody_up() {
    let (computer, context) = one_pane(Os::Mac);
    let id = computer.add(Program::new(2_300, 1, "worker").folder("/Volumes/acme-share/work"));
    let demand = focus([id]);
    let mut readings = Readings::of(&computer);
    let mut folder = |after: Duration| {
        computer.advance(after);
        readings.next(&demand, &context).facts[&id].folder.clone()
    };
    computer.hold_folders(true);
    assert_eq!(folder(Duration::ZERO), None);
    while computer.asked("asked for a folder") == 0 {
        std::thread::yield_now();
    }
    assert_eq!(folder(millis(100)), None);
    assert_eq!(folder(millis(150)), Some(Folder::NotAnswering));
    computer.hold_folders(false);
    readings.wait_for_folders();
    let known = Folder::Path("/Volumes/acme-share/work".into());
    computer.advance(millis(61_000));
    assert_eq!(readings.settled(&demand, &context).facts[&id].folder, Some(known));
}

#[test]
fn a_reading_asks_for_few_folders_the_agents_first() {
    let (computer, context) = one_pane(Os::Mac);
    let agent = Program::new(1_102, 1_101, "node").words("claude").folder("/tmp/agent");
    let agent = computer.add(agent.on(3));
    let workers: Vec<Id> = (2_600..2_603)
        .map(|pid| computer.add(Program::new(pid, 1, "worker").folder("/tmp/worker")))
        .collect();
    let limits = Limits { folders: 2, ..Limits::default() };
    let mut readings = Readings::within(&computer, limits);
    let demand =
        Demand::of([&Level::Panes(None), &Level::Focus(workers.iter().copied().collect())]);
    for known in 0..3 {
        let snapshot = readings.next(&demand, &context);
        let has = |id: &&Id| snapshot.facts[*id].folder.is_some();
        assert_eq!(workers.iter().filter(has).count(), known);
        assert_eq!(snapshot.facts[&agent].folder.is_some(), known > 0);
        readings.wait_for_folders();
    }
}

#[test]
fn a_busy_computer_is_read_less_often() {
    let mut pace = Pace::default();
    let record = |pace: &mut Pace, cost: u64, everything, processes, now: u64| {
        pace.record(millis(cost), everything, processes, now * 1_000_000_000);
        pace.is_slowed
    };
    assert!(!record(&mut pace, 17, false, 0, 0));
    assert!(!record(&mut pace, 17, false, 0, 1));
    assert!(!record(&mut pace, 9, false, 0, 2), "it isn't three in a row");
    assert!(!record(&mut pace, 17, false, 0, 3));
    assert!(!record(&mut pace, 17, false, 0, 4));
    assert!(record(&mut pace, 17, false, 0, 5));
    assert!(record(&mut pace, 1, false, 0, 64));
    assert!(!record(&mut pace, 1, false, 0, 65));
    // The more there is to read, the longer it may take.
    for now in 0..5 {
        assert!(!record(&mut pace, 26, false, 300, now));
        assert!(!record(&mut pace, 47, true, 300, now));
    }
    let slowed: Vec<bool> = (0..3).map(|now| record(&mut pace, 29, false, 300, now)).collect();
    assert_eq!(slowed, [false, false, true]);
}

#[test]
fn whose_a_process_is_is_asked_for_once_and_dies_with_that_one() {
    let (computer, context) = one_pane(Os::Mac);
    let app = computer.add(Program::new(1_600, 1, "Acme"));
    let service = computer.add(Program::new(1_601, 1, "acme-service").responsible(1_600));
    let mut readings = Readings::of(&computer);
    let mut of = || readings.everything(&context).facts[&service].responsible.id();
    assert_eq!(of(), Some(app));
    computer.asked("responsible");
    assert_eq!(of(), Some(app));
    assert_eq!(computer.asked("responsible"), 0);
    computer.remove(1_600);
    let mut other = Program::new(1_600, 1, "globex");
    other.process.id.start = 9_000_000;
    computer.add(other);
    assert_eq!(of(), None);
    assert_eq!(computer.user(), ME);
}
