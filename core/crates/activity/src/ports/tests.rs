use std::time::Duration;

use super::*;
use crate::column::{PortColumn, Sort};
use crate::context::{Forward, Tunnel};
use crate::list::{Fold, Folds};
use crate::made::{Computer, Program, connection, listener, one_pane, udp};
use crate::page::tests::{Shown, WEB};
use crate::page::{Beside, Page, View};

const CHECKOUT: &str = "/work/shop";

/// The pane's shell runs `acme-server`: on 5173 of both loopback addresses,
/// and on 5353/udp.
struct List {
    shown: Shown,
    beside: Beside,
    view: View,
}

fn with(handle: u64, socket: Socket) -> Socket {
    Socket { handle, ..socket }
}

impl List {
    fn new() -> Self {
        let (computer, mut context) = one_pane(Os::Mac);
        let tab = &mut context.tabs[0];
        tab.checkout = Some(CHECKOUT.into());
        tab.branch = Some("feature-x".into());
        context.checkouts = vec![CHECKOUT.into()];
        let server = Program::new(1_102, 1_101, "acme-server").on(3).group(1_102);
        let server = server.listens("127.0.0.1", 5_173).listens("::1", 5_173);
        computer.add(server.socket(udp("127.0.0.1", 5_353)));
        let shown = Shown::new((computer, context));
        Self { shown, beside: Beside::default(), view: View::default() }
    }

    fn computer(&self) -> &Computer {
        &self.shown.computer
    }

    fn serves(&self, pid: u32, name: &str, address: &str, port: u16) -> Id {
        self.computer().add(Program::new(pid, 1, name).listens(address, port))
    }

    fn page(&mut self) -> Page {
        self.shown.census = None;
        self.shown.next();
        Page::new(self.shown.census.as_ref().unwrap(), &self.view, &self.beside)
    }

    /// The one listener on `port`.
    fn row(&mut self, port: u16) -> PortRow {
        let mut rows = self.rows(port);
        assert_eq!(rows.len(), 1, "{rows:#?}");
        rows.remove(0)
    }

    fn rows(&mut self, port: u16) -> Vec<PortRow> {
        let page = self.page();
        let is_there = |row: &PortRow| row.port == port && row.kind == PortKind::Listener;
        page.ports.into_iter().filter(is_there).collect()
    }

    fn publish(&mut self, container: &str, address: &str, port: u16) {
        self.shown.context.published.push(Published {
            container: container.into(),
            project: Some("shop".into()),
            address: address.into(),
            port,
            protocol: Protocol::Tcp,
        });
        let name = container.to_owned();
        let folder = Some(CHECKOUT.to_owned());
        let project = Some("shop".to_owned());
        let id = name.clone();
        let container = Container { id, name, project, folder, ..Container::default() };
        self.beside.containers.push(container);
    }
}

#[test]
fn both_families_of_a_holder_are_one_row() {
    let mut list = List::new();
    let server = list.row(5_173);
    assert_eq!((server.said_families(), &*server.said_reach()), ("v4 + v6", "This computer"));
    assert_eq!(server.url.as_deref(), Some("http://localhost:5173"));
    assert_eq!((&server.owner, server.owner.word()), (&PortOwner::Pane, "tab"));
    assert_eq!((&*server.owner_text, server.tab), ("“web”", Some(WEB)));
    assert_eq!(server.place, "“web” · shop · feature-x");
    assert!(!server.since_text.unwrap().is_empty());
    let datagram = list.row(5_353);
    assert_eq!((datagram.url, datagram.protocol), (None, Some(Protocol::Udp)));
    assert_eq!(list.page().summary.listening, 2);
}

#[test]
fn a_browser_is_sent_to_an_address_that_answers() {
    let mut list = List::new();
    for (at, address, url, reach) in [
        (0, "127.0.0.1", "http://127.0.0.1", "This computer"),
        (1, "::1", "http://[::1]", "This computer"),
        (2, "0.0.0.0", "http://127.0.0.1", "Network"),
        (3, "192.0.2.7", "http://192.0.2.7", "Network · 192.0.2.7"),
    ] {
        let port = 3_000 + at;
        list.serves(2_000 + u32::from(at), "acme", address, port);
        let row = list.row(port);
        assert_eq!(row.url, Some(format!("{url}:{port}")));
        assert_eq!(row.said_reach(), reach);
        assert_eq!(row.https_url(), Some(format!("https{}:{port}", &url[4..])));
    }
    let both = Socket { families: Families { v4: true, v6: true }, ..listener("::", 3_009) };
    list.computer().add(Program::new(2_009, 1, "acme").socket(both));
    assert_eq!(list.row(3_009).url.as_deref(), Some("http://localhost:3009"));
}

#[test]
fn a_container_is_known_by_all_that_it_publishes() {
    let mut list = List::new();
    let engine = Program::new(3_000, 1, "com.docker.backend");
    let engine = engine.listens("127.0.0.1", 5_432).listens("0.0.0.0", 8_080);
    list.computer().add(engine.listens("0.0.0.0", 9_100));
    list.publish("acme-db", "127.0.0.1", 5_432);
    // The engine's 8080 is on every address, and isn't this one's.
    list.publish("acme-web", "127.0.0.1", 8_080);
    list.publish("acme-cache", "", 6_379);

    let db = list.row(5_432);
    assert_eq!(db.owner_text, "container acme-db · shop · via com.docker.backend");
    assert_eq!((db.owner.word(), db.checkout.as_deref()), ("container", Some("shop")));
    assert_eq!((db.tab, db.url.as_deref()), (Some(WEB), Some("http://127.0.0.1:5432")));
    let web = list.rows(8_080);
    assert_eq!(web.len(), 2);
    assert_eq!(web.iter().filter(|row| row.owner.word() == "container").count(), 2);
    assert!(web.iter().any(|row| row.owner == PortOwner::Engine("Docker")));

    // Nobody is seen to hold it.
    let cache = list.row(6_379);
    assert_eq!((cache.holder, &*cache.said_reach()), (None, "Network"));
    assert_eq!(cache.owner_text, "container acme-cache · shop · via the engine");
    assert_eq!(cache.url.as_deref(), Some("http://localhost:6379"));
    // The engine's own, for a container on the computer's network.
    assert_eq!(list.row(9_100).owner_text, "Docker’s engine — host network");

    for (scope, is_there) in [
        (Scope::Tab(WEB), false),
        (Scope::Checkout(CHECKOUT.into()), true),
        (Scope::AllTabs, true),
        (Scope::Checkout("/work/other".into()), false),
    ] {
        list.view.scope = scope;
        assert_eq!(!list.rows(6_379).is_empty(), is_there, "{:?}", list.view.scope);
    }
}

#[test]
fn a_containers_row_is_bound_as_it_is_published() {
    let mut list = List::new();
    let own = Program::new(1_103, 1_101, "acme-db-dev").on(3).group(1_103);
    list.computer().add(own.listens("127.0.0.1", 5_432));
    list.publish("acme-db", "0.0.0.0", 5_432);
    list.publish("acme-v6", "::", 6_000);
    list.publish("acme-both", "0.0.0.0", 6_001);
    list.publish("acme-both", "::", 6_001);
    list.publish("acme-lan", "192.0.2.4", 6_002);

    let rows = list.rows(5_432);
    assert_eq!(rows.len(), 2);
    for row in &rows {
        assert_eq!(row.collisions, [Collision::WildcardBesideSpecific], "{}", row.process);
    }
    let db = rows.iter().find(|row| row.holder.is_none()).unwrap();
    assert_eq!((db.said_families(), db.url.as_deref()), ("v4", Some("http://127.0.0.1:5432")));
    for (port, families, url) in [
        (6_000, "v6", "http://[::1]:6000"),
        (6_001, "v4 + v6", "http://localhost:6001"),
        (6_002, "v4", "http://192.0.2.4:6002"),
    ] {
        let row = list.row(port);
        assert_eq!((row.said_families(), row.url.as_deref()), (families, Some(url)));
    }
    assert_eq!(list.row(6_002).said_reach(), "Network · 192.0.2.4");
}

#[test]
fn one_number_on_two_addresses_is_two_containers() {
    let mut list = List::new();
    let engine = Program::new(3_000, 1, "com.docker.backend");
    let engine = engine.socket(with(1, listener("127.0.0.1", 7_001)));
    list.computer().add(engine.socket(with(2, listener("192.0.2.4", 7_001))));
    list.publish("acme-api", "127.0.0.1", 7_001);
    list.publish("globex-api", "192.0.2.4", 7_001);
    let rows = list.rows(7_001);
    let said: Vec<_> = rows.iter().map(|row| (&*row.owner_text, row.url.as_deref())).collect();
    assert_eq!(
        said,
        [
            ("container acme-api · shop · via com.docker.backend", Some("http://127.0.0.1:7001")),
            ("container globex-api · shop · via com.docker.backend", Some("http://192.0.2.4:7001")),
        ]
    );
    assert_ne!(rows[0].id, rows[1].id);
}

#[test]
fn a_forward_a_tunnel_and_the_bridge_are_overterms() {
    let mut list = List::new();
    let below = |pid, name: &str, port| Program::new(pid, 1_000, name).listens("127.0.0.1", port);
    list.computer().add(below(1_001, "kubectl", 31_083));
    list.computer().add(below(1_002, "ssh", 40_001));
    list.computer().update(1_000, |app| {
        app.sockets.insert(3, listener("127.0.0.1", 45_999));
    });
    let context = &mut list.shown.context;
    context.bridge_port = Some(45_999);
    context.forwards = vec![Forward {
        pid: Some(1_001),
        port: 31_083,
        target: "svc/acme-api:80".into(),
        tab: Some(WEB),
        https: true,
    }];
    context.tunnels = vec![Tunnel { pid: 1_002, port: 40_001, name: "acme-staging".into() }];

    let forward = list.row(31_083);
    assert_eq!(forward.owner_text, "port-forward → svc/acme-api:80");
    assert_eq!((forward.tab, &*forward.place), (Some(WEB), "from “web”"));
    assert_eq!(forward.url.as_deref(), Some("https://127.0.0.1:31083"));
    let tunnel = list.row(40_001);
    assert_eq!((&*tunnel.owner_text, tunnel.url), ("the database tunnel “acme-staging”", None));
    let bridge = list.row(45_999);
    assert_eq!((&bridge.owner, bridge.owner.word()), (&PortOwner::Bridge, "overterm"));
    assert_eq!(bridge.owner_text, "Overterm — the agents’ MCP bridge");
}

#[test]
fn a_known_program_and_a_job_are_named() {
    let mut list = List::new();
    let control = "/System/Library/CoreServices/ControlCenter.app/Contents/MacOS/ControlCenter";
    let control = Program::new(2_100, 1, "ControlCenter").path(control).system();
    list.computer().add(control.listens("0.0.0.0", 5_000));
    let service = |pid, name: &str, service: &str, port| {
        let mut program = Program::new(pid, 1, name).listens("127.0.0.1", port);
        program.markers.get_or_insert_default().service = Some(service.into());
        program
    };
    list.computer().add(service(2_101, "fake-db", "homebrew.mxcl.fake-db@16", 5_433));
    list.serves(2_102, "globex-dev", "127.0.0.1", 8_081);
    list.computer().add(service(2_103, "fake", "application.com.example.fake", 8_082));
    // A job of launchd's before a tool that is known: it has its own stop.
    list.computer().add(service(2_104, "ollama", "homebrew.mxcl.ollama", 11_434));
    list.beside.launchd.jobs = vec![JobFile {
        label: "com.example.globex-dev".into(),
        program: "/opt/acme/bin/globex-dev".into(),
    }];
    let air_play = list.row(5_000);
    assert_eq!((&*air_play.owner_text, air_play.owner.word()), ("AirPlay Receiver", "macos"));
    assert!(air_play.note.unwrap().contains("AirDrop & Handoff"));
    for (port, said) in [
        (5_433, "brew service fake-db@16"),
        (8_081, "launchd job com.example.globex-dev"),
        (8_082, "yours elsewhere"),
        (11_434, "brew service ollama"),
    ] {
        assert_eq!(list.row(port).owner_text, said);
    }
    assert_eq!(list.row(5_433).owner.word(), "service");
}

/// The person's own `sshd` isn't macOS's.
#[test]
fn a_program_with_a_daemons_name_is_the_systems_only_by_its_file() {
    let mut list = List::new();
    list.serves(2_200, "sshd", "127.0.0.1", 2_222);
    let systems = Program::new(2_201, 1, "sshd").path("/usr/sbin/sshd").system();
    list.computer().add(systems.listens("127.0.0.1", 2_223));
    let own = list.row(2_222);
    assert_eq!((own.owner.word(), &*own.owner_text), ("elsewhere", "yours elsewhere"));
    let systems = list.row(2_223);
    assert_eq!((systems.owner.word(), &*systems.owner_text), ("macos", "Remote Login"));
}

#[test]
fn processes_with_one_socket_are_one_row() {
    let mut list = List::new();
    for (pid, parent, name) in
        [(2_200, 1, "acme-master"), (2_201, 2_200, "acme-worker"), (2_202, 2_200, "acme-worker")]
    {
        let program = Program::new(pid, parent, name).socket(with(50, listener("0.0.0.0", 9_000)));
        list.computer().add(program);
    }
    let row = list.row(9_000);
    assert_eq!((&*row.process, &*row.said_process()), ("acme-master", "acme-master +2 holders"));
    assert!(row.collisions.is_empty());
}

#[test]
fn a_connection_is_one_line_with_both_its_ends() {
    let mut list = List::new();
    let (server, client) = (("127.0.0.1", 5_173), ("127.0.0.1", 50_001));
    list.computer().update(1_102, |program| {
        program.sockets.insert(10, with(60, connection(server, client)));
    });
    let out = |port| connection(("192.0.2.5", port), ("198.51.100.9", 443));
    let browser =
        Program::new(2_300, 1, "fake-browser").socket(with(61, connection(client, server)));
    list.computer().add(browser.socket(with(62, out(50_002))).socket(with(63, out(50_003))));
    // A child has its parent's socket, which is one connection still.
    let child = Program::new(2_301, 2_300, "fake-browser");
    list.computer().add(child.socket(with(61, connection(client, server))));

    let off = list.page();
    assert!(off.ports.iter().all(|row| row.kind == PortKind::Listener));
    assert_eq!(list.row(5_173).clients, 1);
    list.view.connections = true;
    let on = list.page();
    let lines: Vec<&PortRow> =
        on.ports.iter().filter(|row| row.kind == PortKind::Connection).collect();
    assert_eq!(lines.len(), 2);
    let paired = lines.iter().find(|row| row.port == 5_173).unwrap();
    assert_eq!(paired.process, "fake-browser → acme-server :5173");
    assert_eq!(paired.owner_text, "acme-server in “web”");
    let remote = lines.iter().find(|row| row.port == 443).unwrap();
    assert_eq!(remote.process, "fake-browser → 198.51.100.9:443 ×2");
    assert!(!remote.id.contains("198.51"));
    assert_eq!(on.summary.listening, 2);

    list.view.connections = false;
    list.view.port_filter = "state:established".into();
    assert_eq!(list.page().ports.len(), 2);
}

#[test]
fn a_tunnel_makes_a_port_reachable() {
    let mut list = List::new();
    let ends = [("cloudflared", 50_010), ("ssh", 50_011)];
    list.computer().update(1_102, |program| {
        for (at, (_, port)) in ends.into_iter().enumerate() {
            let socket = connection(("127.0.0.1", 5_173), ("127.0.0.1", port));
            program.sockets.insert(10 + at as i32, with(70 + at as u64, socket));
        }
    });
    let client = |name: &str, port| {
        let socket = connection(("127.0.0.1", port), ("127.0.0.1", 5_173));
        Program::new(u32::from(port), 1, name).socket(with(port.into(), socket))
    };
    list.computer().add(client("cloudflared", 50_010));
    let row = list.row(5_173);
    assert_eq!(row.said_reach(), "published by cloudflared (pid 50010)");
    assert!(row.is_exposed());
    assert_eq!(list.page().summary.exposed, 1);
    list.computer().remove(50_010);
    let words = "ssh -N -R 8080:localhost:5173 relay.acme";
    list.computer().add(client("ssh", 50_011).words(words));
    let said = "published by ssh -R to relay.acme:8080 (pid 50011)";
    assert_eq!(list.row(5_173).said_reach(), said);
}

#[test]
fn too_many_connections_are_counted() {
    let mut list = List::new();
    let mut crawler = Program::new(1_050, 1, "fake-crawler");
    for at in 0..connections::MOST as u16 + 3 {
        let remote = format!("198.51.100.{}", at % 250 + 1);
        let socket = connection(("192.0.2.5", 20_000 + at), (&remote, 1_000 + at));
        crawler = crawler.socket(with(10_000 + u64::from(at), socket));
    }
    list.computer().add(crawler);
    list.computer().update(1_102, |program| {
        let socket = connection(("127.0.0.1", 5_173), ("127.0.0.1", 50_030));
        program.sockets.insert(10, with(140, socket));
    });
    let socket = connection(("127.0.0.1", 50_030), ("127.0.0.1", 5_173));
    list.computer().add(Program::new(2_800, 1, "cloudflared").socket(with(141, socket)));
    list.view.connections = true;
    let page = list.page();
    let lines = page.ports.iter().filter(|row| row.kind == PortKind::Connection);
    assert_eq!((lines.count(), page.dropped), (connections::MOST, 4));
    // What is counted comes from all of them.
    let row = list.row(5_173);
    assert_eq!((&*row.said_reach(), row.clients), ("published by cloudflared (pid 2800)", 1));
}

#[test]
fn what_apps_open_by_the_dozen_is_folded() {
    let mut list = List::new();
    let app = |pid, name: &str| {
        let path = format!("/Applications/{name}.app/Contents/MacOS/{name}");
        Program::new(pid, 1, name).path(&path)
    };
    list.computer().add(app(2_500, "Fake").socket(udp("0.0.0.0", 52_000)));
    list.computer().add(app(2_501, "Fake2").listens("127.0.0.1", 52_001));
    list.serves(2_502, "globex-server", "127.0.0.1", 52_003);
    list.computer().update(1_102, |program| {
        program.sockets.insert(10, udp("127.0.0.1", 52_002));
    });
    let page = list.page();
    let ports: Vec<u16> = page.ports.iter().map(|row| row.port).collect();
    // A tab's own never is, nor a server that the person started elsewhere.
    assert_eq!(ports, [5_173, 5_353, 52_002, 52_003]);
    assert_eq!((page.summary.listening, page.listeners.len()), (6, 6));
    assert_eq!(page.port_folds, [(PortFold::Apps, 2, true)]);
    assert_eq!(PortFold::Apps.title(2), "2 ephemeral listeners of your apps");
    assert_eq!(PortFold::Others.title(1), "1 ephemeral listener of the system and other users");

    list.view.folds = Folds::from([(Fold::Ports(PortFold::Apps), false)]);
    let page = list.page();
    assert_eq!((page.ports.len(), &page.port_folds[..]), (6, &[(PortFold::Apps, 2, false)][..]));
    list.view.folds.clear();
    list.view.port_filter = "52000".into();
    let page = list.page();
    assert_eq!((page.ports.len(), page.port_folds.len()), (1, 0));
}

#[test]
fn a_forward_typed_in_a_pane_says_where_it_leads() {
    let mut list = List::new();
    let words = "kubectl port-forward -n acme --context=fake-dev svc/acme-web 18080:80 18443:443";
    let forward = Program::new(1_103, 1_101, "kubectl").words(words).on(3).group(1_103);
    list.computer().add(forward.listens("127.0.0.1", 18_080));
    let row = list.row(18_080);
    let target = "port-forward → svc/acme-web:80 · namespace acme, context fake-dev";
    assert_eq!(row.target.as_deref(), Some(target));
    assert_eq!((&row.owner, row.owner_text), (&PortOwner::Pane, format!("“web” · {target}")));
}

#[test]
fn a_socket_of_the_file_system_is_listed_when_asked_for() {
    let mut list = List::new();
    let unix = |handle, path: Option<&str>, state| Socket {
        handle,
        path: path.map(Into::into),
        state,
        ..Socket::new(crate::sockets::Kind::Unix)
    };
    let listens = Some(crate::sockets::TcpState::Listen);
    let path = "/tmp/.s.ACME.5432";
    let database = Program::new(1_107, 1_101, "acme-db").on(3).group(1_107);
    let database = database.socket(unix(50, Some(path), listens)).socket(unix(51, None, None));
    list.computer().add(database);
    let worker = Program::new(1_108, 1_107, "acme-db-worker").on(3).group(1_107);
    list.computer().add(worker.socket(unix(50, Some(path), listens)));
    assert!(!list.page().ports.iter().any(|row| row.kind == PortKind::Unix));

    list.view.unix = true;
    let page = list.page();
    let rows: Vec<&PortRow> = page.ports.iter().filter(|row| row.kind == PortKind::Unix).collect();
    assert_eq!(rows.len(), 1);
    let row = rows[0];
    assert_eq!((&*row.address, row.pid(), row.sharing.len()), (path, Some(1_107), 1));
    assert_eq!((row.tab, &row.owner, &row.url), (Some(WEB), &PortOwner::Pane, &None));
    assert_eq!(row.said_reach(), "This computer · socket file");
    assert_eq!(row.step(Os::Mac), None);
    assert!(row.spoken().starts_with("unix socket /tmp/.s.ACME.5432"));
}

const NETTOP_SAID: &str = "\
,state,
launchd.1,,
tcp4 127.0.0.1:8021<->*:*,Listen,
tcp6 ::1.8021<->*.*,Listen,
tcp4 127.0.0.1:9090<->*:*,Listen,
launchd.1,,
tcp4 127.0.0.1:8080<->*:*,Listen,
mDNSResponder.300,,
udp4 *:5353<->*:*,,
udp4 *:50001<->*:*,,
globex-agent.400,,
tcp4 *:7777<->*:*,Listen,
acme-server.1102,,
tcp4 127.0.0.1:5173<->*:*,Listen,
gone.4999,,
tcp4 *:6000<->*:*,Listen,
";

/// macOS's Bonjour and another user's agent beside them.
fn with_others(at: Duration) -> List {
    let mut list = List::new();
    list.computer().update(1, |launchd| launchd.name = Some("launchd".into()));
    let bonjour = Program::new(300, 1, "mDNSResponder").root().path("/usr/sbin/mDNSResponder");
    list.computer().add(bonjour.system());
    list.computer().add(Program::new(400, 1, "globex-agent").root());
    let held = |label: &str, port, domain| HeldSocket {
        label: label.into(),
        port,
        protocol: Protocol::Tcp,
        domain,
        shared_with: None,
    };
    list.beside.launchd.sockets = vec![
        held("com.acme.fake-proxy", 8_021, Domain::System),
        held("com.globex.dev", 8_080, Domain::Mine),
    ];
    let census = list.shown.next();
    let expected = expected(&census.snapshot, None);
    let began = census.snapshot.now.wall_of(0);
    let asked = Asked::new(Ok(NETTOP_SAID), began + at, expected);
    list.beside.others = Others::Asked { asked, every: Duration::from_secs(10) };
    list
}

#[test]
fn what_others_listen_on_is_shown_once_it_is_checked() {
    let mut list = with_others(Duration::from_secs(60));
    let proxy = list.row(8_021);
    assert_eq!((proxy.pid(), proxy.said_families()), (Some(1), "v4 + v6"));
    assert_eq!(proxy.owner_text, "launchd — com.acme.fake-proxy");
    assert_eq!((proxy.owner.word(), proxy.user.as_deref()), ("system", Some("root")));
    assert!(matches!(proxy.step(Os::Mac), Some(Step::Refused(why)) if why.contains("fake-proxy")));

    // launchd has it for a job of the person's.
    let mine = list.row(8_080);
    let job = Job { label: "com.globex.dev".into() };
    assert_eq!(mine.owner, PortOwner::Service(job.clone()));
    assert_eq!(mine.step(Os::Mac), Some(Step::StopService(job)));

    let unnamed = list.row(9_090);
    assert!(matches!(unnamed.owner, PortOwner::Known(_)));
    assert!(matches!(unnamed.step(Os::Mac), Some(Step::Refused(_))));
    let rows = list.rows(5_353);
    let bonjour = rows.iter().find(|row| row.user.is_some()).unwrap();
    assert_eq!((&*bonjour.owner_text, bonjour.owner.word()), ("Bonjour", "macos"));
    let other = list.row(7_777);
    let user: Arc<str> = "root".into();
    assert_eq!(other.owner, PortOwner::OtherUser(Some(user.clone())));
    assert_eq!(other.step(Os::Mac), Some(Step::WhoHolds { user: user.to_string() }));
    // The person's own stay as they were read, and one that is gone isn't.
    assert_eq!((list.rows(5_173).len(), list.rows(6_000).len()), (1, 0));
    assert_eq!(list.page().port_folds, [(PortFold::Others, 1, true)]);

    list.view.scope = Scope::AllTabs;
    assert!(list.rows(8_021).is_empty());
    list.view.scope = Scope::Computer;
    list.view.everyone = false;
    assert!(list.rows(8_021).is_empty());
}

#[test]
fn a_number_that_was_taken_since_is_another_process() {
    // After launchd and the one that is 300, and before the one that is 400.
    let mut list = with_others(Duration::from_millis(350));
    assert!(list.rows(7_777).is_empty());
    assert_eq!(list.rows(8_021).len(), 1);
}

#[test]
fn an_answer_that_lacks_the_persons_own_is_no_answer() {
    let mut list = with_others(Duration::from_secs(60));
    let said = ",state,\nlaunchd.1,,\ntcp4 127.0.0.1:8021<->*:*,Listen,\n";
    let snapshot = list.shown.next().snapshot.clone();
    let asked = Asked::new(Ok(said), snapshot.now.wall, expected(&snapshot, None));
    assert_eq!(asked.outcome, Outcome::Blind(1));
    list.beside.others = Others::Asked { asked, every: Duration::from_secs(10) };
    assert!(list.rows(8_021).is_empty());
}

/// Linux says whose a socket is, and not which process has it.
#[test]
fn a_listener_with_no_process_is_said_to_have_none() {
    let mut list = List::new();
    list.beside.others = Others::Known { with_process: false };
    let mut snapshot = (*list.shown.next().snapshot).clone();
    snapshot.os = Os::Linux;
    snapshot.foreign = vec![Foreign {
        socket: listener("0.0.0.0", 5_432),
        pid: None,
        name: None,
        user: Some(crate::process::User(114)),
    }];
    let census = list.shown.show(Arc::new(snapshot));
    let page = Page::new(census, &View::default(), &list.beside);
    let row = page.ports.iter().find(|row| row.port == 5_432).unwrap();
    assert_eq!((row.pid(), &*row.said_process(), &*row.owner_text), (None, "—", "114"));
    assert!(row.spoken().contains("a process the system doesn’t name"));
    assert_eq!(row.step(Os::Linux), Some(Step::WhoHolds { user: "114".into() }));
}

#[test]
fn a_port_is_read_as_it_is_typed() {
    for (text, port, protocol) in [
        ("3000", 3_000, Protocol::Tcp),
        (" :8080 ", 8_080, Protocol::Tcp),
        ("5353/UDP", 5_353, Protocol::Udp),
    ] {
        assert_eq!(typed(text), Some((port, protocol)), "{text}");
    }
    for text in
        ["", "0", "65536", "3000x", "-1", "+1", "３０００", "1e3", "localhost:3000", ":", "80/sctp"]
    {
        assert_eq!(typed(text), None, "{text}");
    }
}

#[test]
fn what_is_missing_is_sorted_last() {
    let mut list = List::new();
    list.serves(2_000, "acme", "127.0.0.1", 3_000);
    list.publish("acme-cache", "", 6_379);
    list.view.port_sort = Sort::down(PortColumn::Pid);
    let ports: Vec<u16> = list.page().ports.iter().map(|row| row.port).collect();
    assert_eq!(ports, [3_000, 5_173, 5_353, 6_379]);
}
