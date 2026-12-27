use jiff::tz::TimeZone;

use super::*;
use crate::context::TabId;
use crate::made::{Computer, Program, Readings, listener, one_pane};
use crate::policy::{Action, words};
use crate::ports::known::known;
use crate::signal::Signal;
use crate::sockets::Socket;

const HOLDER: Id = Id { start: 4_242_000, pid: 4_242 };

fn row(owner: PortOwner) -> PortRow {
    PortRow {
        port: 5_432,
        protocol: Some(Protocol::Tcp),
        address: "127.0.0.1".into(),
        process: "acme-db".into(),
        holder: Some(HOLDER),
        owner,
        ..PortRow::new(PortKind::Listener, "row".into())
    }
}

fn job(label: &str) -> Job {
    Job { label: label.into() }
}

fn step(owner: PortOwner) -> Step {
    row(owner).step(Os::Mac).unwrap()
}

fn nobody() -> Snapshot {
    let (computer, context) = one_pane(Os::Mac);
    Readings::of(&computer).everything(&context)
}

#[test]
fn whoever_holds_a_port_has_a_stop_of_its_own() {
    let container = PortOwner::Container { name: "acme-db".into(), project: Some("shop".into()) };
    let stop = Step::StopContainer { name: "acme-db".into(), project: Some("shop".into()) };
    assert_eq!(step(container), stop);
    assert_eq!(stop.title(5_432), "Stop Container…");
    let target = "svc/acme-api:80".to_owned();
    let forward = Step::StopForward { pid: 4_242, target: target.clone() };
    assert_eq!(step(PortOwner::Forward(target.clone())), forward);
    let name = "acme-staging".to_owned();
    let tunnel = Step::Disconnect { pid: 4_242, name: name.clone() };
    assert_eq!(step(PortOwner::Tunnel(name)), tunnel);
    let service = job("homebrew.mxcl.postgresql@16");
    assert_eq!(step(PortOwner::Service(service.clone())), Step::StopService(service));
    assert_eq!(
        step(PortOwner::Known(known("ControlCenter", 5_000, Os::Mac).unwrap())),
        Step::AirPlay
    );

    let mut others = row(PortOwner::OtherUser(Some("_acme".into())));
    others.user = Some("_acme".into());
    let who = Step::WhoHolds { user: "_acme".into() };
    assert_eq!(others.step(Os::Mac), Some(who.clone()));
    assert_eq!(who.title(5_432), "Who Holds :5432…");

    // One of the person's own.
    let adb = known("adb", 5_037, Os::Mac).unwrap();
    for owner in [
        PortOwner::Pane,
        PortOwner::App("Acme".into()),
        PortOwner::Elsewhere,
        PortOwner::LeftBehind,
        PortOwner::Known(adb),
    ] {
        assert_eq!(step(owner.clone()), Step::Stop(HOLDER), "{owner:?}");
        assert_eq!(row(owner.clone()).refusal(Os::Mac), None);
        // The verb asks.
        assert_eq!(Step::Stop(HOLDER).question(&row(owner), &nobody()), None);
    }
    assert_eq!(Step::Stop(HOLDER).title(5_432), "Free :5432…");
}

#[test]
fn what_nothing_here_frees_says_why() {
    let continuity = known("rapportd", 49_152, Os::Mac).unwrap();
    for (owner, why) in [
        (PortOwner::Bridge, "agent bridge"),
        (PortOwner::Overterm, "Overterm’s own"),
        (PortOwner::AnotherOverterm, "quit it there"),
        (PortOwner::Engine("Docker Desktop"), "holds every container’s ports"),
        (PortOwner::System, "Part of macOS"),
        (PortOwner::Known(continuity), "Part of macOS"),
    ] {
        let said = row(owner).refusal(Os::Mac).unwrap();
        assert!(said.contains(why), "{said}");
    }
    let mut gone = row(PortOwner::Pane);
    gone.holder = None;
    assert!(gone.refusal(Os::Mac).unwrap().starts_with("No process holds it now"));
    let mut restarting = row(PortOwner::Forward("svc/acme".into()));
    restarting.holder = None;
    assert!(restarting.refusal(Os::Mac).unwrap().contains("restarting"));
    let mut connection = row(PortOwner::Pane);
    connection.kind = PortKind::Connection;
    assert_eq!(connection.step(Os::Mac), None);
    assert_eq!(connection.refusal(Os::Mac).unwrap(), "Only a listening port is freed");
    // The system's first process is never sent a signal.
    let mut first = row(PortOwner::OtherUser(Some("root".into())));
    first.holder = Some(Id { start: 0, pid: 1 });
    assert!(first.refusal(Os::Linux).unwrap().contains("first process"));
}

#[test]
fn a_label_that_a_shell_would_act_on_is_never_typed() {
    let snapshot = nobody();
    let typed = |label: &str| {
        Step::StopService(job(label)).command(&row(PortOwner::Service(job(label))), &snapshot)
    };
    assert_eq!(typed("homebrew.mxcl.postgresql@16").unwrap(), "brew services stop postgresql@16");
    assert_eq!(typed("com.acme.dev").unwrap(), "launchctl bootout gui/501/com.acme.dev");
    assert!(typed("com.acme.dev-agent+1_x").is_some());
    for label in [
        "com.acme.dev; touch /tmp/x",
        "a\u{3}touch /tmp/x;#",
        "acme\rtouch /tmp/x",
        "acme\u{1B}[200~x",
        "acme\u{15}x",
        "acme dev",
        "acme.dév",
        "homebrew.mxcl.acme\u{3}x",
        "",
    ] {
        assert_eq!(typed(label), None, "{label:?}");
        let why = row(PortOwner::Service(job(label))).refusal(Os::Mac).unwrap();
        assert!(why.contains("characters a shell would act on"));
    }
}

#[test]
fn the_command_that_says_who_it_is_isnt_run() {
    let mut snapshot = nobody();
    let who = Step::WhoHolds { user: "_acme".into() };
    let mut row = row(PortOwner::OtherUser(Some("_acme".into())));
    let mut typed = |os, protocol| {
        snapshot.os = os;
        row.protocol = Some(protocol);
        who.command(&row, &snapshot).unwrap()
    };
    assert_eq!(typed(Os::Mac, Protocol::Tcp), "sudo lsof -nP -iTCP:5432 -sTCP:LISTEN");
    assert_eq!(typed(Os::Mac, Protocol::Udp), "sudo lsof -nP -iUDP:5432");
    assert_eq!(typed(Os::Linux, Protocol::Tcp), "sudo ss -ltnp sport = :5432");
    assert_eq!(typed(Os::Windows, Protocol::Tcp), "netstat -ano | findstr :5432");
    assert!(!who.is_run() && Step::StopService(job("com.acme.dev")).is_run());
}

#[test]
fn every_step_asks_first() {
    let snapshot = nobody();
    let asked = |step: Step, row: &PortRow| step.question(row, &snapshot).unwrap();
    let project = Some("shop".to_owned());
    let mut container =
        row(PortOwner::Container { name: "acme-db".into(), project: project.clone() });
    container.checkout = Some("acme-shop".into());
    let stop = asked(Step::StopContainer { name: "acme-db".into(), project }, &container);
    assert_eq!((&*stop.title, &*stop.button), ("Stop container “acme-db”?", "Stop Container"));
    assert_eq!(stop.scope.as_deref(), Some("compose project shop · checkout acme-shop"));

    let target = "svc/acme-api:80".to_owned();
    let mut forward = row(PortOwner::Forward(target.clone()));
    forward.title = Some(crate::context::Title::masked("web", &crate::made::Bullets));
    let stop = asked(Step::StopForward { pid: 4_242, target }, &forward);
    assert!(stop.detail.contains("(pid 4242) holds :5432"));
    assert_eq!((&*stop.button, stop.scope.as_deref()), ("Stop Forward", Some("from tab “web”")));

    let name = "acme-staging".to_owned();
    let tunnel = row(PortOwner::Tunnel(name.clone()));
    let stop = asked(Step::Disconnect { pid: 4_242, name }, &tunnel);
    assert_eq!(stop.title, "Disconnect “acme-staging”?");

    let brew = job("homebrew.mxcl.postgresql@16");
    let stop = asked(Step::StopService(brew.clone()), &row(PortOwner::Service(brew)));
    assert!(stop.detail.ends_with("brew services stop postgresql@16"));
    assert_eq!(stop.scope.as_deref(), Some("acme-db (pid 4242)"));

    let who = asked(Step::WhoHolds { user: "_acme".into() }, &row(PortOwner::System));
    assert_eq!(who.title, "Owned by _acme: Overterm doesn’t signal it");
    assert!(who.detail.ends_with("sudo lsof -nP -iTCP:5432 -sTCP:LISTEN"));
    let settings = asked(Step::AirPlay, &row(PortOwner::System));
    assert_eq!(settings.title, "AirPlay Receiver holds :5432");
    let refused = Step::Refused("no".into());
    assert_eq!(refused.question(&row(PortOwner::Bridge), &snapshot), None);

    let odd = job("com.acme.\u{202E}ved");
    let stop = asked(Step::StopService(odd.clone()), &row(PortOwner::Service(odd)));
    assert!(!stop.title.contains('\u{202E}'));
}

#[test]
fn a_port_that_changed_hands_is_said_and_not_asked_about() {
    let (computer, context) = one_pane(Os::Mac);
    let other = Program::new(5_150, 1, "globex-server").listens("127.0.0.1", 5_432);
    let other = computer.add(other);
    let snapshot = Readings::of(&computer).everything(&context);
    let service = row(PortOwner::Service(job("com.acme.db")));
    let step = service.step(Os::Mac).unwrap();
    assert_eq!(changed(&service, &step, &[HOLDER, other], &snapshot), None);
    let said = ":5432 is now held by globex-server (pid 5150): nothing was asked — free it again \
                to be asked about what it is now.";
    assert_eq!(changed(&service, &step, &[other], &snapshot).as_deref(), Some(said));
    assert_eq!(changed(&service, &Step::AirPlay, &[other], &snapshot).as_deref(), Some(said));
    let free = ":5432 is free now: nothing was asked, nothing done.";
    assert_eq!(changed(&service, &step, &[], &snapshot).as_deref(), Some(free));
    // An engine's isn't among them, and neither is another user's.
    let stop = Step::StopContainer { name: "acme-db".into(), project: None };
    assert_eq!(changed(&service, &stop, &[], &snapshot), None);
    let who = Step::WhoHolds { user: "_acme".into() };
    assert_eq!(changed(&service, &who, &[], &snapshot), None);
}

/// The pane “web”, with what a test adds to it.
struct Own {
    computer: Computer,
    context: Context,
}

impl Own {
    fn new() -> Self {
        let (computer, context) = one_pane(Os::Mac);
        Self { computer, context }
    }

    /// A job of the pane, `foreground` the group that has the keyboard.
    fn job(&self, pid: u32, parent: u32, group: u32, foreground: u32, words: &str) -> Program {
        let name = words.split(' ').next().unwrap();
        let program = Program::new(pid, parent, name).words(words).on(3).group(group);
        program.while_in_foreground(foreground)
    }

    fn plan(&self, port: u16, holder: Id) -> Plan {
        let snapshot = Readings::of(&self.computer).everything(&self.context);
        let owners = Owners::of(&snapshot, &self.context);
        let row = PortRow { port, holder: Some(holder), ..row(PortOwner::Pane) };
        let holders: Vec<Id> = crate::ports::holders(Protocol::Tcp, port, &snapshot)
            .iter()
            .map(|port| port.holder)
            .collect();
        let known = Known::default();
        Plan::new(&row, &holders, &snapshot, &owners, &self.context, &known).unwrap()
    }
}

fn ask(plan: &Plan) -> Option<Question> {
    let questions = Questions { os: Os::Mac, zone: TimeZone::UTC };
    plan.question(&questions, Some("Tab “web”".into()), Closes::Tab("web"))
}

fn allowed(action: Action, is_critical: bool) -> Rule {
    Rule::Allowed { action, asks: true, is_critical }
}

const STOP: Action = Action::Signal(Signal::Terminate);

#[test]
fn each_kind_of_holder_has_its_own_plan() {
    let mut own = Own::new();
    let add = |program: Program, port| own.computer.add(program.listens("127.0.0.1", port));
    let front = add(own.job(1_102, 1_101, 1_102, 1_102, "acme-dev"), 3_000);
    let back = add(own.job(1_103, 1_101, 1_103, 1_102, "acme-api"), 3_001);
    let elsewhere = add(Program::new(2_000, 1, "globex-server"), 3_003);
    let nohup = add(Program::new(2_001, 1, "acme-daemon").nohup(), 3_006);
    let app = add(Program::new(2_100, 1, "Acme"), 3_004);
    own.computer.update(1_101, |shell| {
        shell.sockets.insert(3, listener("127.0.0.1", 3_005));
    });
    own.context.running_apps = [(2_100, "/Applications/Acme.app".to_owned())].into();

    let plan = own.plan(3_000, front);
    assert_eq!(plan.rule, allowed(Action::InterruptPane, false));
    let asked = ask(&plan).unwrap();
    assert_eq!(asked.title, "Interrupt “acme-dev” (pid 1102)?");
    assert!(asked.detail.starts_with("It holds :3000.\n⌃C is typed into"), "{}", asked.detail);
    assert!(asked.detail.ends_with("The command it equals: ⌃C in the pane"), "{}", asked.detail);

    let plan = own.plan(3_001, back);
    assert_eq!(plan.rule, allowed(STOP, false));
    let asked = ask(&plan).unwrap();
    assert_eq!((&*asked.title, &*asked.button), ("Stop “acme-api” (pid 1103)?", "Stop Process"));
    assert!(asked.detail.ends_with("The command it equals: kill -TERM 1103"));

    assert_eq!(own.plan(3_003, elsewhere).rule, allowed(STOP, false));
    let plan = own.plan(3_006, nohup);
    assert_eq!((plan.rule, plan.subject.target.is_detached), (allowed(STOP, false), true));
    let plan = own.plan(3_004, app);
    assert_eq!(plan.rule, allowed(Action::QuitApp, false));
    assert_eq!(ask(&plan).unwrap().button, "Quit");

    // The pane's shell is closed with its pane.
    let shell = Id { start: 1_101_000, pid: 1_101 };
    let plan = own.plan(3_005, shell);
    assert!(matches!(&plan.rule, Rule::Refused(why) if why == words::PANE_SESSION));
    assert_eq!(ask(&plan), None);
}

/// ⌃C would reach the agent too.
#[test]
fn an_agents_child_is_stopped_and_never_interrupted() {
    let own = Own::new();
    let agent = own.job(1_110, 1_101, 1_110, 1_110, "claude").listens("127.0.0.1", 3_002);
    let agent = own.computer.add(agent);
    let child = own.job(1_111, 1_110, 1_110, 1_110, "node").listens("127.0.0.1", 5_150);
    let child = own.computer.add(child);
    let plan = own.plan(3_002, agent);
    assert_eq!(plan.rule, allowed(STOP, true));
    let asked = ask(&plan).unwrap();
    assert!(asked.title == "Stop Claude (pid 1110)?" && asked.is_critical);
    let plan = own.plan(5_150, child);
    assert!(plan.subject.target.in_foreground);
    assert_eq!(plan.rule, allowed(STOP, false));
    let asked = ask(&plan).unwrap();
    assert!(asked.title == "Stop “node” (pid 1111)?" && !asked.detail.contains("⌃C"));
}

#[test]
fn every_holder_is_named_and_only_one_is_stopped() {
    let own = Own::new();
    let shared = Socket { handle: 77, ..listener("127.0.0.1", 4_000) };
    let add = |pid, parent, words: &str, socket: Option<Socket>| {
        let program = own.job(pid, parent, 1_130, 1_101, words);
        own.computer.add(match socket {
            Some(socket) => program.socket(socket),
            None => program,
        })
    };
    add(1_130, 1_101, "acme-supervisor", None);
    let server = add(1_131, 1_130, "acme-server", Some(shared.clone()));
    add(1_132, 1_131, "acme-worker", Some(shared));
    let stranger = Socket { handle: 78, ..listener("127.0.0.1", 4_000) };
    own.computer.add(Program::new(2_300, 1, "globex-server").socket(stranger));
    let plan = own.plan(4_000, server);
    let others: Vec<_> =
        plan.others.iter().map(|other| (other.id.pid, other.shares_socket)).collect();
    assert_eq!(others, [(1_132, true), (2_300, false)]);
    let detail = ask(&plan).unwrap().detail;
    for said in [
        "Also holding :4000 — a Free ends none of them",
        "  pid 1132 acme-worker — the same socket, inherited",
        "  pid 2300 globex-server — a socket of its own",
        "“acme-supervisor” (pid 1130), its parent, may start it again",
    ] {
        assert!(detail.contains(said), "{said}\n{detail}");
    }
    assert!(detail.ends_with("The command it equals: kill -TERM 1131"));
}

/// A provider listens for terraform, which has locked its state.
#[test]
fn a_write_is_interrupted_and_what_it_runs_left_alone() {
    let own = Own::new();
    let plugin = |pid, parent, foreground, words: &str, port| {
        let program = own.job(pid, parent, parent, foreground, words);
        own.computer.add(program.listens("127.0.0.1", port))
    };
    own.computer.add(own.job(1_120, 1_101, 1_120, 1_120, "terraform apply"));
    let provider = plugin(1_121, 1_120, 1_120, "terraform-provider-acme", 3_010);
    let plan = own.plan(3_010, provider);
    assert_eq!((plan.subject.aim.id.pid, plan.holder), (1_120, provider));
    assert_eq!(plan.rule, allowed(Action::InterruptPane, false));
    let detail = ask(&plan).unwrap().detail;
    let first = "It runs “terraform-provider-acme” (pid 1121), which holds :3010";
    assert!(detail.starts_with(first), "{detail}");
    assert!(detail.contains("SIGTERM or SIGKILL could leave its state locked"), "{detail}");

    own.computer.add(own.job(1_140, 1_101, 1_140, 1_120, "helm upgrade acme"));
    let helm = plugin(1_141, 1_140, 1_120, "acme-plugin", 3_011);
    let plan = own.plan(3_011, helm);
    assert_eq!((plan.subject.aim.id, plan.rule), (helm, allowed(STOP, true)));
}

#[test]
fn a_plan_is_made_again_when_it_is_answered() {
    let own = Own::new();
    let server = |foreground| {
        let program = own.job(1_103, 1_101, 1_103, foreground, "acme-api");
        own.computer.add(program.listens("127.0.0.1", 3_001))
    };
    let id = server(1_101);
    let asked = own.plan(3_001, id);
    assert_eq!(asked.changed(Some(&asked), &[id]), None);
    let gone = "What held :3001 ended or let it go while you were asked: nothing was sent.";
    assert_eq!(asked.changed(None, &[]).as_deref(), Some(gone));
    assert_eq!(asked.changed(Some(&asked), &[]).as_deref(), Some(gone));
    // It has the keyboard now, so it would be ⌃C and not what was asked.
    server(1_103);
    let now = own.plan(3_001, id);
    assert_eq!(now.rule, allowed(Action::InterruptPane, false));
    let said = asked.changed(Some(&now), &[id]).unwrap();
    assert!(said.starts_with("What holds :3001 changed while you were asked: nothing was sent"));
    assert_eq!(own.context.tabs[0].id, TabId(1));
}
