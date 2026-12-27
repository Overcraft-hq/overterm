//! Each rule in turn, on a computer where every name and path is made up.

use super::*;
use crate::context::{Forward, Pane, Tab, Title, Tunnel};
use crate::made::{self, Bullets, Computer, Program, Readings, listener};
use crate::process::User;
use crate::sockets::Protocol;

const APP: u32 = 1_000;
const TTY: u64 = 3;
const CHECKOUT: &str = "/Users/fake/src/acme-shop";
const WEB: TabId = TabId(1);
const K8S: TabId = TabId(2);

fn tab(id: TabId, title: &str) -> Tab {
    let tab = Tab::new(id, Title::masked(title, &Bullets));
    Tab { checkout: Some(CHECKOUT.into()), branch: Some("feature-x".into()), ..tab }
}

fn pane(tag: &str, tab: TabId, root: u32, terminal: u64) -> Pane {
    let root = Some(Id::new(root, u64::from(root) * 1_000));
    Pane { tag: tag.into(), tab, root, terminal: Some(terminal) }
}

/// Overterm with two panes, an agent in one, what left it, apps, an engine,
/// the system's own and somebody else's.
fn mac() -> (Computer, Context) {
    let mac = Computer::new(Os::Mac);
    let xpc = |framework: &str, name: &str| {
        format!(
            "/System/Library/Frameworks/{framework}.framework/Versions/A/XPCServices/{name}.xpc/\
             Contents/MacOS/{name}"
        )
    };
    let app = |name: &str| format!("/Applications/{name}.app/Contents/MacOS/{name}");
    let own = |pid, parent, name: &str| Program::new(pid, parent, name);
    let service = |pid, framework: &str, name: &str, of| {
        own(pid, 1, name).path(&xpc(framework, name)).system().responsible(of)
    };
    for program in [
        own(1, 0, "launchd").path("/sbin/launchd").system().root(),
        own(APP, 1, "Overterm").path("/Applications/Overterm.app/Contents/MacOS/Overterm"),
        own(1010, APP, "git").path("/usr/bin/git").system(),
        own(1011, 1010, "git-remote"),
        own(1020, APP, "kubectl"),
        own(1030, APP, "ssh"),
        own(1100, APP, "login").path("/usr/bin/login").system().root().on(TTY),
        own(1101, 1100, "zsh").path("/bin/zsh").system().on(TTY),
        own(1102, 1101, "acme-server").on(TTY).listens("127.0.0.1", 5173),
        own(1103, 1101, "claude").on(TTY),
        own(1104, 1103, "node").words("node /opt/acme/lib/fake-mcp-server.js").group(1103),
        own(1105, 1103, "zsh").words("/bin/zsh -c pnpm dev").leads_session(),
        own(1106, 1105, "acme-dev").group(1105).listens("127.0.0.1", 3000),
        // What left the pane.
        own(1200, 1, "acme-worker").tag("pane-a").nohup(),
        own(1300, 1, "tmux").tag("pane-a"),
        own(1301, 1300, "zsh").path("/bin/zsh").on(9),
        own(1350, 1, "acme-mux").tag("pane-a"),
        own(1351, 1350, "zsh").path("/bin/zsh").on(8),
        own(1400, 1, "Fake Editor").path(&app("Fake Editor")).tag("pane-a"),
        own(1401, 1400, "fake-helper"),
        // Built in the checkout: the pane's.
        own(1500, 1, "AcmeApp")
            .path(&format!("{CHECKOUT}/build/AcmeApp.app/Contents/MacOS/AcmeApp"))
            .tag("pane-a"),
        own(1600, APP, "login").path("/usr/bin/login").system().root().on(10),
        own(1601, 1600, "zsh").path("/bin/zsh").system().on(10),
        // Apps, an engine, services of theirs.
        own(2000, 1, "Globex Chat").path(&app("Globex Chat")),
        own(2100, 1, "Docker").path(&app("Docker")),
        own(2101, 2100, "com.docker.backend")
            .path("/Applications/Docker.app/Contents/MacOS/com.docker.backend")
            .listens("0.0.0.0", 15_432),
        service(2200, "Virtualization", "com.apple.Virtualization.VirtualMachine", 2100),
        service(2300, "WebKit", "com.apple.WebKit.WebContent", APP),
        service(2301, "WebKit", "com.apple.WebKit.Networking", 2000),
        own(2400, 1, "ControlCenter")
            .path("/System/Library/CoreServices/ControlCenter.app/Contents/MacOS/ControlCenter")
            .system(),
        own(2401, 1, "fakeagentd").path("/usr/libexec/fakeagentd").system(),
        service(2450, "FakeKit", "com.apple.fake.agent", 2400),
        own(300, 1, "globexd").path("/Library/Globex/globexd").root(),
        // Of nobody here.
        own(2500, 1, "perl").path("/usr/bin/perl").system(),
        own(2550, 1, "Fake Terminal").path(&app("Fake Terminal")),
        own(2601, 1, "zsh").path("/bin/zsh").system().on(12).responsible(2550),
        own(2602, 2601, "ssh").path("/usr/bin/ssh").system().on(12).responsible(2550),
        own(2650, 1, "nc").path("/usr/bin/nc").system().nohup().responsible(APP),
    ] {
        mac.add(program);
    }
    let mut context = Context::new(APP);
    context.tabs = vec![tab(WEB, "web"), tab(K8S, "k8s")];
    context.panes = vec![pane("pane-a", WEB, 1100, TTY), pane("pane-b", K8S, 1600, 10)];
    context.checkouts = vec![CHECKOUT.into()];
    context.forwards = vec![Forward {
        pid: Some(1020),
        port: 8_443,
        target: "svc/fake-api".into(),
        tab: Some(K8S),
        https: false,
    }];
    context.tunnels = vec![Tunnel { pid: 1030, port: 6_000, name: "shop".into() }];
    context.published = vec![Published {
        container: "acme-db-1".into(),
        project: Some("acme-shop".into()),
        address: "0.0.0.0".into(),
        port: 15_432,
        protocol: Protocol::Tcp,
    }];
    (mac, context)
}

struct Placed {
    snapshot: Snapshot,
    owners: Owners,
}

impl Placed {
    fn of(computer: &Computer, context: &Context) -> Self {
        let snapshot = Readings::of(computer).everything(context);
        let owners = Owners::of(&snapshot, context);
        assert_eq!(owners.len(), snapshot.table.len());
        Self { snapshot, owners }
    }

    fn owner(&self, pid: u32) -> &Owner {
        self.owners.get(self.snapshot.table.with_pid(pid).unwrap().id).unwrap()
    }

    fn reason(&self, pid: u32) -> &str {
        self.owner(pid).reason.as_deref().unwrap_or("")
    }

    fn place(&self, pid: u32) -> &Place {
        &self.owner(pid).place
    }
}

fn a_pane(tag: &str) -> Place {
    Place::Pane(tag.into())
}

fn an_app(name: &str) -> Place {
    Place::App(name.into())
}

#[test]
fn overterm_and_what_it_started_are_its_own() {
    let (mac, mut context) = mac();
    let placed = Placed::of(&mac, &context);
    for (pid, reason) in [
        (APP, "Overterm itself"),
        (1010, "git, started by Overterm"),
        (1011, "git, started by Overterm"),
        (1020, "kubectl port-forward to svc/fake-api Overterm started from “k8s”"),
        (1030, "the database tunnel “shop”"),
    ] {
        assert_eq!((placed.place(pid), placed.reason(pid)), (&Place::Overterm, reason));
    }
    context.registered.insert(Id::new(1010, 1_010_000), "git, for the changes pane".into());
    let placed = Placed::of(&mac, &context);
    assert_eq!(placed.reason(1010), "git, for the changes pane");
}

#[test]
fn a_panes_tree_has_its_roles_and_its_agent() {
    let (mac, context) = mac();
    let placed = Placed::of(&mac, &context);
    for (pid, role, reason) in [
        (1100, PaneRole::Session, "the session of “web”"),
        (1101, PaneRole::Shell, "in “web”"),
        (1102, PaneRole::Foreground, "in “web”"),
        (1103, PaneRole::Agent, "in “web”"),
        (1104, PaneRole::AgentChild, "started by Claude in “web”"),
        (1105, PaneRole::AgentChild, "started by Claude in “web”"),
        (1106, PaneRole::AgentChild, "started by Claude in “web”"),
    ] {
        let owner = placed.owner(pid);
        assert_eq!(owner.pane_role, Some(role), "{pid}");
        assert_eq!(owner.reason.as_deref(), Some(reason));
        assert_eq!((&owner.place, owner.tab), (&a_pane("pane-a"), Some(WEB)));
    }
    let roles = [1102, 1104, 1105, 1106].map(|pid| placed.owner(pid).role);
    assert_eq!(roles, [Role::Server, Role::Mcp, Role::Shell, Role::Server]);
    assert_eq!(placed.owner(1106).agent, Some((Id::new(1103, 1_103_000), Agent::Claude)));
    assert!(placed.owner(1105).marks.setsid);
    assert_eq!((placed.place(1601), placed.owner(1601).agent), (&a_pane("pane-b"), None));
}

#[test]
fn a_shell_may_be_all_there_is_above() {
    let linux = Computer::new(Os::Linux);
    linux.add(Program::new(APP, 1, "overterm"));
    linux.add(Program::new(1101, APP, "bash").on(TTY));
    linux.add(Program::new(1102, 1101, "vim").on(TTY));
    let mut context = Context::new(APP);
    context.tabs = vec![tab(WEB, "web")];
    context.panes = vec![pane("pane-a", WEB, 1101, TTY)];
    let placed = Placed::of(&linux, &context);
    assert_eq!(placed.owner(1101).pane_role, Some(PaneRole::Shell));
    assert_eq!(placed.owner(1102).pane_role, Some(PaneRole::Foreground));
    context.panes.push(pane("pane-b", WEB, 1, 4));
    assert_eq!(Placed::of(&linux, &context).reason(1102), "in pane 1 of “web”");
}

#[test]
fn what_left_the_pane_is_told_apart() {
    let (mac, context) = mac();
    let placed = Placed::of(&mac, &context);
    let worker = placed.owner(1200);
    assert_eq!(worker.place, a_pane("pane-a"));
    assert!(worker.marks.left_terminal && worker.marks.nohup);
    let left = "carries “web”’s tag: it left its terminal (nohup, disown)";
    assert_eq!(placed.reason(1200), left);
    // tmux, a session of its, and something that gives terminals as tmux does.
    for (pid, name) in [(1300, "tmux"), (1301, "zsh"), (1350, "acme-mux"), (1351, "zsh")] {
        assert!(placed.owner(pid).marks.detached, "{pid}");
        let reason = format!("{name}, detached on purpose, started in “web”");
        if pid != 1351 {
            assert_eq!(placed.reason(pid), reason);
        }
    }
    let editor = placed.owner(1400);
    assert_eq!((&editor.place, editor.tab), (&an_app("Fake Editor"), Some(WEB)));
    assert_eq!(placed.reason(1400), "Fake Editor, started from “web”");
    assert!(editor.marks.from_pane);
    assert_eq!(*placed.place(1401), an_app("Fake Editor"), "its helper with it");
    assert_eq!(*placed.place(1500), a_pane("pane-a"));

    let slice = placed.snapshot.pane("pane-a").unwrap();
    let set = PaneSet::of(slice, &placed.snapshot, Some(TTY), &context.checkouts);
    let pids: Vec<u32> = set.members.iter().map(|id| id.pid).collect();
    assert_eq!(pids, [1101, 1102, 1103, 1104, 1105, 1106, 1500]);
    let left_out: Vec<(u32, Exclusion)> =
        set.left_out.iter().map(|(id, why)| (id.pid, *why)).collect();
    assert_eq!(
        left_out,
        [
            (1200, Exclusion::IgnoresHangUp),
            (1300, Exclusion::Detached),
            (1301, Exclusion::Below),
            (1350, Exclusion::Detached),
            (1351, Exclusion::Below),
            (1400, Exclusion::App),
            (1401, Exclusion::Below),
        ]
    );
}

#[test]
fn an_engine_holds_its_containers_ports() {
    let (mac, context) = mac();
    let placed = Placed::of(&mac, &context);
    assert_eq!(*placed.place(2101), Place::Engine("Docker"));
    assert_eq!(placed.reason(2101), "holds the published ports of 1 container");
    assert_eq!(*placed.place(2200), Place::Engine("Docker"));
    assert_eq!(placed.reason(2200), "Docker’s Linux VM — containers run inside it");
}

#[test]
fn a_published_port_is_one_at_its_address() {
    let mut published = mac().1.published.remove(0);
    let at = |address| listener(address, 15_432);
    assert!(is_published(&at("0.0.0.0"), &published) && is_published(&at("::"), &published));
    assert!(!is_published(&at("127.0.0.1"), &published));
    published.address = "127.0.0.1".into();
    assert!(is_published(&at("127.0.0.1"), &published));
    assert!(!is_published(&at("0.0.0.0"), &published));
    assert!(!is_published(&made::udp("127.0.0.1", 15_432), &published));
    assert!(!is_published(&listener("127.0.0.1", 15_433), &published));
}

#[test]
fn another_overterm_is_known_by_its_run() {
    let (mac, mut context) = mac();
    let overterm = "/Applications/Overterm Dev.app/Contents/MacOS/Overterm";
    mac.add(Program::new(3_000, 1, "Overterm").path(overterm));
    mac.add(Program::new(3_100, 1, "acme-server").run("dev.3000.3000000"));
    mac.add(Program::new(3_200, 1300, "zsh").run("dev.4321.99"));
    mac.add(Program::new(3_300, 1, "acme-tool").run("release.1000.1000000"));
    context.run = "release.1000.1000000".parse().ok();
    let placed = Placed::of(&mac, &context);
    assert_eq!(
        (placed.place(3_000), placed.reason(3_000)),
        (&Place::AnotherOverterm, "Overterm Dev")
    );
    assert_eq!(*placed.place(3_100), Place::AnotherOverterm);
    assert_eq!(placed.reason(3_100), "a tab of another Overterm");
    assert_ne!(*placed.place(3_200), Place::AnotherOverterm, "that one is gone");
    assert_eq!(*placed.place(3_300), Place::Elsewhere, "of this one");
}

#[test]
fn apps_are_known_by_path_and_their_services_by_whose_they_are() {
    let (mac, mut context) = mac();
    mac.add(Program { path: None, ..Program::new(3_300, 1, "Globex Notes") });
    context.running_apps.insert(3_300, "/Applications/Globex Notes.app".into());
    let placed = Placed::of(&mac, &context);
    assert_eq!(*placed.place(2000), an_app("Globex Chat"));
    assert_eq!(*placed.place(3_300), an_app("Globex Notes"), "its file is gone");
    assert_eq!(*placed.place(2300), Place::Overterm);
    assert_eq!(placed.reason(2300), "WebKit content of Overterm’s browser column");
    assert_eq!(*placed.place(2301), an_app("Globex Chat"));
    assert_eq!(placed.reason(2301), "WebKit content of Globex Chat");
}

#[test]
fn whose_service_it_is_may_be_unknown_and_then_its_not_the_systems() {
    let (mac, mut context) = mac();
    context.app_services = false;
    let placed = Placed::of(&mac, &context);
    assert_eq!(mac.asked("responsible"), 0);
    for pid in [2200, 2300, 2301, 2450] {
        assert_ne!(*placed.place(pid), Place::System, "{pid}");
        assert_ne!(*placed.place(pid), Place::Engine("Docker"), "{pid}");
    }
    assert_eq!(*placed.place(2401), Place::System, "no service");
}

#[test]
fn a_responsible_ones_number_taken_again_names_nobody() {
    let (mac, context) = mac();
    let mut readings = Readings::of(&mac);
    let machine = Id::new(2200, 2_200_000);
    let first = readings.everything(&context);
    assert_eq!(first.facts[&machine].responsible, Responsible::By(Id::new(2100, 2_100_000)));
    mac.remove(2101);
    mac.remove(2100);
    let notes = "/Applications/Globex Notes.app/Contents/MacOS/Globex Notes";
    let mut notes = Program::new(2100, 1, "Globex Notes").path(notes);
    notes.process.id.start = 9_000_000;
    mac.add(notes);
    let second = readings.everything(&context);
    assert_eq!(second.facts[&machine].responsible, Responsible::Unread);
    let owners = Owners::of(&second, &context);
    let place = &owners.get(machine).unwrap().place;
    assert!(*place != an_app("Globex Notes") && *place != Place::System);
}

#[test]
fn little_is_the_systems() {
    let (mac, context) = mac();
    let placed = Placed::of(&mac, &context);
    for (pid, reason) in [
        (1, "launchd"),
        (2400, "AirPlay Receiver (ControlCenter)"),
        (2401, ""),
        (2450, "a service of AirPlay Receiver (ControlCenter)"),
    ] {
        assert_eq!((placed.place(pid), placed.reason(pid)), (&Place::System, reason));
    }
    assert_eq!((placed.place(300), placed.reason(300)), (&Place::OtherUser, "root"));
    for (pid, reason) in [
        (2500, "no terminal, parent launchd"),
        (2601, "in another terminal (ttys012)"),
        (2602, "in another terminal (ttys012)"),
        (2650, "no terminal, parent launchd"),
    ] {
        assert_eq!((placed.place(pid), placed.reason(pid)), (&Place::Elsewhere, reason));
    }
}

#[test]
fn linux_and_windows_say_what_they_know() {
    let linux = Computer::new(Os::Linux);
    for program in [
        Program::new(1, 0, "systemd").root(),
        Program::new(2, 0, "kthreadd").root(),
        Program::new(3, 2, "kworker/0:0").root(),
        Program::new(4, 1, "dockerd").root(),
        Program::new(5, 1, "systemd"),
        Program::new(6, 5, "acme-server"),
        Program::new(7, 6, "acme-worker"),
    ] {
        linux.add(program);
    }
    let placed = Placed::of(&linux, &Context::new(APP));
    assert_eq!((placed.place(2), placed.place(3)), (&Place::System, &Place::System));
    assert_eq!(*placed.place(4), Place::Engine("Docker"));
    assert_eq!(placed.reason(6), "no terminal, its parent has ended", "its session took it in");
    assert_eq!(placed.reason(7), "no terminal, parent acme-server");
    let windows = Computer::new(Os::Windows);
    windows.add(Program::new(20, 4, "acme.exe"));
    windows.add(Program::new(24, 20, "tool.exe"));
    let placed = Placed::of(&windows, &Context::new(APP));
    assert_eq!((placed.reason(20), placed.reason(24)), ("its parent has ended", "parent acme.exe"));
}

/// Git's bash on Windows: each program is started by a process that is gone by
/// then, whose number may be a stranger's since.
#[test]
fn a_pane_on_windows_has_what_its_shell_no_longer_leads_to() {
    let windows = Computer::new(Os::Windows);
    let stranger = 1_150;
    for program in [
        Program::new(APP, 4, "Overterm.exe"),
        Program::new(1_101, APP, "bash.exe"),
        Program::new(1_120, 1_110, "sleep.exe").tag("pane-a"),
        Program::new(1_130, stranger, "node.exe").tag("pane-a").listens("127.0.0.1", 3_000),
        Program::new(stranger, 4, "globex.exe"),
        Program::new(1_160, stranger, "globex-helper.exe"),
        Program::new(1_170, 1_111, "acme-old.exe").tag("pane-gone"),
    ] {
        windows.add(program);
    }
    let mut context = Context::new(APP);
    context.tabs = vec![tab(WEB, "web")];
    context.panes = vec![Pane { terminal: None, ..pane("pane-a", WEB, 1_101, 0) }];
    let placed = Placed::of(&windows, &context);
    for pid in [1_120, 1_130] {
        assert_eq!(*placed.place(pid), a_pane("pane-a"));
        assert_eq!(placed.reason(pid), "carries “web”’s tag: what started it has ended");
        assert!(!placed.owner(pid).marks.left_terminal);
    }
    // Strangers, though one has the number of what started one of them, and one
    // a tag that this Overterm knows nothing of.
    for pid in [stranger, 1_160, 1_170] {
        assert_eq!(*placed.place(pid), Place::Elsewhere, "{pid}");
    }
}

#[test]
fn a_program_that_becomes_another_is_placed_by_the_new_one() {
    let (mac, context) = mac();
    let mut readings = Readings::of(&mac);
    let id = mac.add(Program::new(2_700, 1, "acme-tool"));
    let mut place = || {
        let snapshot = readings.everything(&context);
        Owners::of(&snapshot, &context).get(id).unwrap().place.clone()
    };
    assert_eq!(place(), Place::Elsewhere);
    mac.update(2_700, |program| {
        program.path = Some("/Applications/Globex Mail.app/Contents/MacOS/Globex Mail".into());
        program.process.short_name = "Globex Mail".into();
    });
    assert_eq!(place(), an_app("Globex Mail"));
}

#[test]
fn another_users_process_says_little() {
    let (mac, context) = mac();
    let mut theirs = Program::new(400, 1, "their-tool").tag("pane-a");
    theirs.process.users = crate::process::Users::all(User(777));
    mac.add(theirs);
    let placed = Placed::of(&mac, &context);
    assert_eq!((placed.place(400), placed.reason(400)), (&Place::OtherUser, "user 777"));
    let facts = &placed.snapshot.facts[&Id::new(400, 400_000)];
    assert!(facts.command().is_none() && facts.markers().is_none() && facts.usage.is_none());
}
