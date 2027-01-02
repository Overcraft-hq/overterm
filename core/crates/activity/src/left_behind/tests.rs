//! What each sign finds, on a computer with one pane open and one closed.

use super::*;
use crate::made::{Computer, Program, Readings, one_pane};
use crate::process::Os;
use crate::snapshot::Demand;

pub(crate) const CHECKOUT: &str = "/Users/fake/src/acme-shop";

/// The pane “web” is open in the checkout; “api”, where Claude ran, was
/// closed.
pub(crate) fn one_closed(os: Os) -> (Computer, Context) {
    let (computer, mut context) = one_pane(os);
    context.tabs[0].checkout = Some(CHECKOUT.to_owned());
    context.checkouts.push(CHECKOUT.to_owned());
    context.run = Some(Run { kind: RunKind::Release, id: Id::new(1_000, 1_000_000) });
    context.retired.push(Retired {
        tag: "pane-gone".into(),
        tab: TabId(9),
        title: Title::masked("api", &crate::made::Bullets),
        checkout: Some(CHECKOUT.to_owned()),
        agent: Some(Agent::Claude),
        unknown: crate::context::Unknown::default(),
        closed: Timestamp::constant(1_700_000_000, 0),
    });
    (computer, context)
}

fn read(computer: &Computer, context: &Context) -> (Snapshot, Owners) {
    let snapshot = Readings::of(computer).everything(context);
    let owners = Owners::of(&snapshot, context);
    (snapshot, owners)
}

const GAP: Duration = AgentRuns::GAP;

#[test]
fn what_an_agent_left_when_it_ended_is_told_with_its_ports() {
    let (computer, mut context) = one_closed(Os::Mac);
    // The person's own, from before the agent.
    let before = computer.add(Program::new(1_050, 1, "acme-worker").tag("pane-a"));
    computer.add(Program::new(1_103, 1_101, "claude").on(3));
    let mut ledger = Ledger::default();
    let mut readings = Readings::of(&computer);
    assert!(ledger.observe(&readings.everything(&context), Duration::ZERO).is_empty());
    assert!(ledger.may_have_ended("pane-a"));
    let server = Program::new(1_700, 1, "acme-server").tag("pane-a").listens("127.0.0.1", 5_173);
    let server = computer.add(server);
    let child = computer.add(Program::new(1_701, 1_700, "acme-child").tag("pane-a"));
    computer.remove(1_103);
    let snapshot = readings.everything(&context);
    let ended = ledger.observe(&snapshot, Duration::ZERO);
    assert_eq!(ended.iter().map(|run| run.id.pid).collect::<Vec<_>>(), [1_103]);
    assert!(!ledger.may_have_ended("pane-a"));
    ledger.fill(&mut context);
    let owners = Owners::of(&snapshot, &context);
    let left = owners.get(server).unwrap();
    assert_eq!((&left.place, left.certainty), (&Place::LeftBehind, Certainty::Certain));
    let reason = left.reason.as_deref().unwrap();
    assert!(reason.starts_with("left by Claude in “web”, which exited at "), "{reason}");
    assert_eq!(owners.get(child).unwrap().place, Place::LeftBehind);
    assert_eq!(owners.get(before).unwrap().place, Place::Pane("pane-a".into()));

    let items = ledger.settled(&ended[0], &snapshot, &context);
    assert_eq!(items.iter().map(|item| item.id).collect::<Vec<_>>(), [server, child]);
    assert_eq!(
        note(Agent::Claude, &items),
        "Claude finished — left acme-server :5173 and 1 more running"
    );
    assert_eq!(note(Agent::Codex, &[]), "Codex finished");
    assert_eq!(ledger.count(TabId(1), Some(&snapshot)), 2);
    // A later run that left nothing takes none of them away.
    computer.remove(1_701);
    context.kept.insert(server);
    let snapshot = readings.everything(&context);
    assert!(ledger.settled(&ended[0], &snapshot, &context).is_empty());
    assert_eq!(ledger.count(TabId(1), Some(&snapshot)), 1);
}

#[test]
fn an_agent_that_shared_its_terminal_is_only_probably_the_one() {
    let (computer, mut context) = one_closed(Os::Mac);
    computer.add(Program::new(1_103, 1_101, "codex").on(3).while_in_foreground(1_101));
    let mut runs = AgentRuns::default();
    let mut readings = Readings::of(&computer);
    runs.observe(&readings.everything(&context), GAP);
    let server = computer.add(Program::new(1_700, 1, "acme-server").tag("pane-a"));
    computer.remove(1_103);
    let snapshot = readings.everything(&context);
    runs.observe(&snapshot, GAP);
    context.agent_runs = runs.ended().to_vec();
    let owners = Owners::of(&snapshot, &context);
    let owner = owners.get(server).unwrap();
    assert_eq!((&owner.place, owner.certainty), (&Place::LeftBehind, Certainty::Probably));
}

#[test]
fn a_pane_that_wasnt_read_says_nothing_of_its_agent() {
    let (computer, context) = one_closed(Os::Mac);
    computer.add(Program::new(1_103, 1_101, "claude").on(3));
    let mut runs = AgentRuns::default();
    runs.observe(&read(&computer, &context).0, GAP);
    computer.remove(1_103);
    let unread = Context { panes: Vec::new(), ..context };
    assert!(runs.observe(&read(&computer, &unread).0, GAP).is_empty());
    assert!(runs.is_running("pane-a"));
    runs.forget("pane-a");
    assert!(!runs.is_running("pane-a"));
}

#[test]
fn an_agent_found_gone_long_after_is_only_probably_the_one() {
    let (computer, context) = one_closed(Os::Mac);
    computer.add(Program::new(1_103, 1_101, "claude").on(3));
    let mut runs = AgentRuns::default();
    let mut readings = Readings::of(&computer);
    runs.observe(&readings.everything(&context), GAP);
    computer.remove(1_103);
    computer.advance(Duration::from_secs(3_600));
    let ended = runs.observe(&readings.everything(&context), GAP);
    let mut sign = Sign::AgentRun(ended[0].clone(), Title::default());
    assert_eq!(sign.certainty(), Certainty::Probably);
    assert!(sign.reason().contains("which exited by "), "{}", sign.reason());
    let Sign::AgentRun(run, _) = &mut sign else { unreachable!() };
    run.is_exact = true;
    assert_eq!(sign.certainty(), Certainty::Certain);
}

#[test]
fn a_closed_panes_tag_says_who_left_it() {
    let (computer, context) = one_closed(Os::Mac);
    let server = computer.add(Program::new(1_800, 1, "acme-server").tag("pane-gone"));
    let owners = read(&computer, &context).1;
    let owner = owners.get(server).unwrap();
    assert_eq!(owner.place, Place::LeftBehind);
    let closed = clock(Timestamp::constant(1_700_000_000, 0));
    let reason = format!("left by Claude in “api”, closed at {closed}");
    assert_eq!(owner.reason.as_deref(), Some(&*reason));
    assert_eq!(owner.left_behind.as_ref().unwrap().checkout(), Some(CHECKOUT));
}

#[test]
fn what_goes_on_by_design_is_never_left_behind() {
    let (computer, context) = one_closed(Os::Mac);
    let editor = "/Applications/Fake Editor.app/Contents/MacOS/Fake Editor";
    let mut service = Program::new(1_803, 1, "acme-agentd").tag("pane-gone");
    service.markers.as_mut().unwrap().service = Some("homebrew.mxcl.acme".to_owned());
    let all = [
        computer.add(Program::new(1_801, 1, "tmux").tag("pane-gone")),
        computer.add(Program::new(1_802, 1, "Fake Editor").path(editor).tag("pane-gone")),
        computer.add(service),
    ];
    let owners = read(&computer, &context).1;
    for id in all {
        let owner = owners.get(id).unwrap();
        assert!(owner.place != Place::LeftBehind && owner.left_behind.is_none(), "{}", id.pid);
    }
}

#[test]
fn what_was_kept_and_what_it_started_are_the_persons() {
    let (computer, mut context) = one_closed(Os::Mac);
    let server = computer.add(Program::new(1_800, 1, "acme-server").tag("pane-gone"));
    let worker = computer.add(Program::new(1_801, 1_800, "acme-worker").tag("pane-gone"));
    let mut ledger = Ledger::default();
    ledger.keep([server]);
    context.kept.clone_from(ledger.kept());
    let (snapshot, owners) = read(&computer, &context);
    for id in [server, worker] {
        let owner = owners.get(id).unwrap();
        assert!(owner.is_kept && owner.place == Place::Elsewhere, "{}", id.pid);
    }
    let reason = owners.get(server).unwrap().reason.as_deref().unwrap();
    assert!(reason.starts_with("kept running — left by Claude in “api”, closed at"), "{reason}");
    // It ended: its number may be anybody's.
    ledger.observe(&snapshot, Duration::ZERO);
    assert_eq!(ledger.kept().len(), 1);
    computer.remove(1_800);
    computer.advance(Duration::from_secs(61));
    ledger.observe(&read(&computer, &context).0, Duration::ZERO);
    assert!(ledger.kept().is_empty());
}

#[test]
fn an_earlier_run_is_known_by_what_its_helpers_carry() {
    let (computer, context) = one_closed(Os::Mac);
    let scratch = "/private/var/folders/x/T/overterm-e2e-6E9D3A0B-6C1B-4C53-9A61-0F2E9A2B7C11";
    let stand_in = format!("/usr/bin/perl {scratch}/stand-in-bin/port-forward.pl");
    let own = crate::origin::kube_folder(501, Id::new(1_000, 1_000_000));
    let proxy = |pid, folder: &str| {
        Program::new(pid, 1, "kubectl")
            .words(&format!("kubectl proxy --unix-socket=/tmp/{folder}/proxy.sock"))
    };
    for program in [
        Program::new(1_900, 1, "acme-server").run("release.77.123"),
        Program::new(1_901, 1, "acme-server").run("isolated.78.456"),
        proxy(1_902, "ot-kube-501-79-abc"),
        Program::new(1_903, 1, "perl").words(&stand_in),
        // This run's, a live run's, and a stand-in whose test runs.
        proxy(1_904, &own),
        Program::new(1_905, 1, "acme-server").run("dev.1101.1101000"),
        Program::new(1_906, 1_101, "perl").words(&stand_in),
    ] {
        computer.add(program);
    }
    let owners = read(&computer, &context).1;
    let sign = |pid: u32| {
        owners.get(Id::new(pid, u64::from(pid) * 1_000)).unwrap().left_behind.as_deref().cloned()
    };
    assert_eq!(sign(1_900), Some(Sign::EarlierRun(Some(RunKind::Release))));
    assert_eq!(sign(1_900).unwrap().reason(), "left by Overterm’s earlier run");
    assert_eq!(sign(1_901), Some(Sign::TestRun));
    assert_eq!(sign(1_902), Some(Sign::EarlierRun(None)));
    assert_eq!(sign(1_903), Some(Sign::TestRun));
    for pid in [1_904, 1_905, 1_906] {
        assert_eq!(sign(pid), None, "{pid}");
    }
}

#[test]
fn an_orphan_whose_groups_leader_died_is_probably_left_where_no_tab_looks() {
    let (computer, mut context) = one_closed(Os::Mac);
    let folder = format!("{CHECKOUT}/web");
    let orphan = Program::new(2_000, 1, "acme-watch").group(1_990).folder(&folder);
    let orphan = computer.add(orphan);
    let sign = |context: &Context| {
        let snapshot = Readings::of(&computer).settled(&Demand::everything(), context);
        Signs::new(&snapshot, context).of(snapshot.table.get(orphan).unwrap())
    };
    assert_eq!(sign(&context), None);
    context.tabs[0].checkout = None;
    let found = sign(&context).unwrap();
    assert_eq!(found, Sign::DeadLeader(CHECKOUT.to_owned()));
    assert_eq!(found.certainty(), Certainty::Probably);
    computer.update(2_000, |program| program.folder = Some("/Users/fake/elsewhere".to_owned()));
    assert_eq!(sign(&context), None);
}

#[test]
fn the_launch_tells_an_earlier_run_from_a_test() {
    let (computer, context) = one_closed(Os::Mac);
    for pid in 1_900..1_903 {
        computer.add(Program::new(pid, 1, "kubectl").run("release.77.123"));
    }
    computer.add(Program::new(1_903, 1, "acme-worker").run("release.77.123").nohup());
    computer.add(Program::new(1_904, 1, "terraform").run("release.77.123"));
    computer.add(Program::new(1_905, 1, "acme-stand-in").run("isolated.78.456"));
    let (snapshot, owners) = read(&computer, &context);
    let found = AtLaunch::of(&snapshot, &owners);
    let title = "Overterm’s earlier run left 3 kubectl, 1 acme-worker, 1 terraform";
    assert_eq!(found.title(), title);
    let detail = found.detail();
    assert!(detail.contains("Left by a test run: 1 acme-stand-in."), "{detail}");
    assert!(detail.contains("Not in Stop All"), "{detail}");
    let stops = found.earlier.iter().filter(|found| found.stops).count();
    assert_eq!((stops, found.earlier.len()), (3, 5));
    let one = found.earlier[0].id;
    let less = found.clone().without(|it| it == one);
    assert_eq!(less.all().count(), found.all().count() - 1);
    assert!(found.without(|_| true).is_empty());
}
