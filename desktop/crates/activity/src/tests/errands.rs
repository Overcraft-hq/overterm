//! What reaches more than one process, a tab's programs, or what isn't a
//! process at all; and what a quit leaves behind.

use overterm_activity::beside::Sources;
use overterm_activity::context::{Forward, Published, Tunnel};
use overterm_activity::made::Done;
use overterm_activity::policy::Verb;
use overterm_activity::signal::Signal;
use overterm_activity::sockets::Protocol;
use overterm_window::commands::SplitRight;
use overterm_window::{Closes, Losing, Losses, Then};

use super::verbs::{Desk, desk};
use super::*;
use crate::rows::Col;
use crate::verbs::Wish;

fn terminated(pids: &[u32]) -> Vec<Done> {
    pids.iter().map(|it| Done::Sent(*it, Signal::Terminate)).collect()
}

/// The worker, two below it and one of its group that isn't.
fn family(it: &mut Desk) {
    it.add(Program::new(1_310, 1_300, "fetch"));
    it.add(Program::new(1_311, 1_310, "unpack"));
    it.add(Program::new(1_320, 1, "logger").group(1_300));
}

#[gpui::test]
fn a_tree_is_stopped_from_its_top(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    family(&mut it);
    it.wish(Wish::Verb(Verb::StopTree), 1_300);
    let asked = it.question();
    assert!(asked.contains("3 processes"), "{asked}");
    // One more by the time of the yes wasn't asked about, and one is gone.
    it.computer.add(Program::new(1_312, 1_310, "late"));
    it.computer.remove(1_311);
    it.answer("say yes");
    it.until(|it| !it.sent().is_empty());
    it.rest();
    let sent = it.sent();
    assert!(terminated(&[1_300, 1_310]).iter().all(|it| sent.contains(it)), "{sent:?}");
    assert!(!sent.iter().any(|it| matches!(it, Done::Sent(1_311 | 1_312 | 1_320, _))), "{sent:?}");
}

#[gpui::test]
fn a_group_is_stopped_whole(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    family(&mut it);
    it.wish(Wish::Verb(Verb::StopGroup), 1_300);
    let asked = it.question();
    assert!(asked.contains("group"), "{asked}");
    let lines = it.asked().unwrap().lines.join("\n");
    assert!(lines.contains("logger"), "{lines}");
    it.answer("say yes");
    it.until(|it| !it.sent().is_empty());
    it.rest();
    assert_eq!(it.sent(), [Done::SentToGroup(1_300, Signal::Terminate)]);
}

/// Asked about as what the parent is itself.
#[gpui::test]
fn a_parent_is_stopped_alone(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    family(&mut it);
    it.wish(Wish::Verb(Verb::StopParent), 1_310);
    let asked = it.question();
    assert!(asked.contains("“worker” (pid 1300)"), "{asked}");
    it.answer("say yes");
    it.until(|it| !it.sent().is_empty());
    it.rest();
    assert_eq!(it.sent(), terminated(&[1_300]));
}

/// To a process in a long group that is itself in a long one.
#[gpui::test]
fn it_leads_through_every_group_that_is_cut_short(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    for pid in 3_000..3_200 {
        it.computer.add(Program::new(pid, 1, "part"));
    }
    for pid in 4_000..4_200 {
        it.computer.add(Program::new(pid, 3_199, "piece"));
    }
    it.add(Program::new(4_200, 3_199, "piece"));
    for pid in [3_199, 4_200] {
        it.page.update(&mut it.cx, |it, cx| it.reveal(it.census_id(pid), cx));
        it.until(|it| it.read(|it| it.chosen().iter().map(|it| it.pid).eq([pid])));
        assert_eq!(it.said(), None);
    }
}

/// What reaches many is said yes to by their number.
#[gpui::test]
fn above_fifty_their_number_is_typed(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    for pid in 2_000..2_049 {
        it.computer.add(Program::new(pid, 1_300, "part"));
    }
    it.add(Program::new(2_049, 1_300, "part"));
    it.wish(Wish::Verb(Verb::StopTree), 1_300);
    it.question();
    assert_eq!(it.asked().unwrap().typed.as_deref(), Some("51"));
    it.answer("say yes");
    it.cx.simulate_input("50");
    it.answer("say yes");
    assert_eq!(it.sent(), []);
    assert!(it.asked().is_some(), "it is asked still");
    it.cx.simulate_keystrokes("backspace");
    it.cx.simulate_input("1");
    it.answer("say yes");
    it.until(|it| it.sent().len() == 51);
    it.rest();

    // As many as fifty need none.
    let mut it = desk(cx);
    for pid in 2_000..2_048 {
        it.computer.add(Program::new(pid, 1_300, "part"));
    }
    it.add(Program::new(2_048, 1_300, "part"));
    it.wish(Wish::Verb(Verb::StopTree), 1_300);
    it.question();
    assert_eq!(it.asked().unwrap().typed, None);
}

/// A tab's shell is stopped with its tab, by whoever stops tabs.
#[gpui::test]
fn a_tab_is_suspended_and_resumed_from_the_page(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    it.press(1_100, "p");
    it.until(|it| it.asked().is_some() || !it.rested().is_empty());
    if it.asked().is_some() {
        it.answer("say yes");
    }
    it.until(|it| !it.rested().is_empty());
    it.rest();
    assert_eq!(it.rested(), [("pane-a".to_owned(), true)]);
    // As the app says it from then on.
    let shell = it.read(|it| it.census_id(1_100));
    let page = it.page.clone();
    let sampler = page.read_with(&it.cx, |page, cx| page.reads.readings.read(cx).sampler().clone());
    let mut known = (*sampler.context()).clone();
    known.stopped = [shell].into();
    sampler.set_context(known);
    it.computer.update(1_100, |it| *it = it.clone().stopped());
    let resumes = |it: &ActivityPage| {
        it.offers(shell).iter().any(|it| it.title == "Resume" && it.why.is_none())
    };
    it.until(|it| it.read(resumes));
    it.press(1_100, "p");
    it.until(|it| it.asked().is_some() || it.rested().len() == 2);
    if it.asked().is_some() {
        it.answer("say yes");
    }
    it.until(|it| it.rested().len() == 2);
    it.rest();
    assert_eq!(it.rested()[1], ("pane-a".to_owned(), false));
    assert!(it.done().starts_with("Resumed the tab"), "{}", it.done());
    // None of it by a signal of the page's.
    assert_eq!(it.sent(), []);
}

/// Beside another pane only its own programs are stopped.
#[gpui::test]
fn one_pane_of_a_split_is_suspended_alone(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    it.press(1_100, "g");
    it.cx.dispatch_action(SplitRight);
    it.cx.simulate_keystrokes(super::verbs::OPENS);
    it.until(|it| it.read(|it| !it.items().is_empty()));
    // Its job alone would leave the shell to take the terminal back.
    it.press(1_101, "p");
    it.until(|it| !it.rested().is_empty());
    it.rest();
    assert_eq!(it.rested(), [("pane-a".to_owned(), true)]);
    assert_eq!(it.sent(), []);
}

/// The port of this program is chosen in Listening, and is to be freed.
fn frees(it: &mut Desk, holder: Program, port: &str) -> String {
    it.add(holder);
    it.cx.simulate_keystrokes("2");
    let at = |it: &ActivityPage| {
        let page = &it.made()?.page;
        let row = page.ports.iter().find(|it| it.port.to_string() == port)?;
        Some(At::Port(row.id.as_str().into()))
    };
    it.until(|it| it.read(|it| at(it).is_some()));
    let at = it.read(|it| at(it).unwrap());
    it.page.update(&mut it.cx, |it, cx| {
        it.part_mut().listing.chosen.one(at);
        it.chose_another(cx);
    });
    it.cx.simulate_keystrokes("f");
    it.question()
}

/// The page over what isn't a test's Overterm, as far as the system's own
/// things go. launchd is made up as well.
fn as_in_the_app(it: &mut Desk, job: Option<(&str, u32)>) {
    let platform = Platform::isolated(App::PREVIEW).unwrap();
    let mut sources = Sources::new(&platform, &Processes::new(Guard::Nobody).unwrap());
    if let Some((label, pid)) = job {
        sources = sources.with_job(label, pid);
    }
    it.page.update(&mut it.cx, |it, _| {
        it.reads.sources = Arc::new(sources);
        it.reads.is_isolated = false;
    });
}

fn service(pid: u32, label: &str) -> Program {
    let mut program = Program::new(pid, 1, "acme-db").listens("127.0.0.1", 5_432);
    program.markers.get_or_insert_default().service = Some(label.to_owned());
    program
}

/// launchd would start it again: its own stop is typed and run in a tab, where
/// the person sees it, and nothing is sent.
#[gpui::test]
fn a_launchd_service_is_stopped_by_its_command(cx: &mut TestAppContext) {
    const LABEL: &str = "com.example.db";
    let mut it = desk(cx);
    as_in_the_app(&mut it, Some((LABEL, 1_500)));
    let asked = frees(&mut it, service(1_500, LABEL), "5432");
    assert!(asked.contains(LABEL), "{asked}");
    it.answer("say no");
    it.rest();
    assert!(it.hands.typed.borrow().is_empty());
    it.cx.simulate_keystrokes("f");
    it.question();
    it.answer("say yes");
    it.until(|it| !it.hands.typed.borrow().is_empty());
    let line = format!("launchctl bootout gui/501/{LABEL}");
    assert_eq!(*it.hands.typed.borrow(), [(line, true)]);
    assert_eq!(it.sent(), []);
}

/// It says of itself that it is a job, and launchd knows of none: then it is a
/// program like another.
#[gpui::test]
fn a_service_that_launchd_doesnt_know_is_a_program(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    as_in_the_app(&mut it, None);
    frees(&mut it, service(1_500, "com.example.db"), "5432");
    it.answer("say yes");
    it.until(|it| !it.sent().is_empty());
    it.rest();
    assert_eq!(it.sent(), terminated(&[1_500]));
    assert!(it.hands.typed.borrow().is_empty());
}

/// It would be started again, were its process stopped: whoever keeps it stops it.
#[gpui::test]
fn a_forward_is_stopped_by_who_started_it(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    it.reads.readings.read_with(&it.cx, |it, _| {
        let mut context = it.sampler().context().as_ref().clone();
        let target = "svc/web".to_owned();
        let forward = Forward { pid: Some(1_500), port: 8_181, target, tab: None, https: false };
        context.forwards.push(forward);
        it.sampler().set_context(context);
    });
    let kubectl = Program::new(1_500, 1, "kubectl").listens("127.0.0.1", 8_181);
    assert_eq!(frees(&mut it, kubectl, "8181"), "Stop the forward to svc/web?");
    it.answer("say no");
    it.rest();
    assert!(it.hands.stopped.borrow().is_empty());
    it.cx.simulate_keystrokes("f");
    it.question();
    it.answer("say yes");
    it.until(|it| !it.hands.stopped.borrow().is_empty());
    it.rest();
    assert_eq!(*it.hands.stopped.borrow(), [1_500]);
    assert_eq!(it.sent(), []);
}

fn container(name: &str, folder: Option<&str>) -> Container {
    let project = folder.map(|_| "shop".to_owned());
    let folder = folder.map(str::to_owned);
    let name = name.to_owned();
    Container { id: name.clone(), name, project, folder, cpu: Some(12.0), memory: Some(64 << 20) }
}

/// An engine's program has the socket: neither it nor a signal frees a container's port.
#[gpui::test]
fn a_containers_port_is_freed_by_its_engine(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    let publishes = |it: &mut Desk, name: &str| {
        it.reads.readings.read_with(&it.cx, |it, _| {
            let mut context = it.sampler().context().as_ref().clone();
            context.published = vec![Published {
                container: name.to_owned(),
                project: Some("shop".to_owned()),
                address: "127.0.0.1".to_owned(),
                port: 5_432,
                protocol: Protocol::Tcp,
            }];
            it.sampler().set_context(context);
        });
    };
    publishes(&mut it, "kept");
    *it.hands.containers.borrow_mut() = vec![container("db", None), container("kept", None)];
    let engine = Program::new(1_500, 1, "com.docker.backend").listens("127.0.0.1", 5_432);
    it.add(engine);
    it.cx.simulate_keystrokes("2");
    it.until(|it| it.read(|it| it.made().is_some_and(|it| !it.page.ports.is_empty())));
    let chooses = |it: &mut Desk, name: &str| {
        let is_its = |port: &overterm_activity::ports::PortRow| matches!(&port.owner, PortOwner::Container { name: it, .. } if it == name);
        it.until(|it| it.read(|it| it.made().is_some_and(|it| it.page.ports.iter().any(is_its))));
        it.page.update(&mut it.cx, |it, cx| {
            let port = it.made().unwrap().page.ports.iter().find(|it| is_its(it)).unwrap();
            let at = At::Port(port.id.as_str().into());
            it.part_mut().listing.chosen.one(at);
            it.chose_another(cx);
        });
    };
    chooses(&mut it, "kept");
    it.cx.simulate_keystrokes("f");
    it.until(|it| it.read(|it| it.said.is_some()));
    assert_eq!(it.read(|it| it.said.clone()).as_deref(), Some("prod is read-only"));
    publishes(&mut it, "db");
    chooses(&mut it, "db");
    it.cx.simulate_keystrokes("f");
    assert_eq!(it.question(), "Stop container “db”?");
    let scope = it.asked().unwrap().scope.unwrap();
    assert_eq!(scope.as_ref(), "PRODUCTION prod · compose project shop");
    it.answer("say yes");
    it.until(|it| it.hands.containers.borrow().len() == 1);
    it.rest();
    assert_eq!(it.sent(), []);
}

#[gpui::test]
fn a_tunnel_is_closed_with_its_connection(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    it.reads.readings.read_with(&it.cx, |it, _| {
        let mut context = it.sampler().context().as_ref().clone();
        context.tunnels.push(Tunnel { pid: 1_500, port: 15_432, name: "orders".to_owned() });
        it.sampler().set_context(context);
    });
    let ssh = Program::new(1_500, 1, "ssh").listens("127.0.0.1", 15_432);
    assert_eq!(frees(&mut it, ssh, "15432"), "Disconnect “orders”?");
    it.answer("say yes");
    it.until(|it| !it.hands.stopped.borrow().is_empty());
    assert_eq!(*it.hands.stopped.borrow(), [1_500]);
    assert_eq!(it.sent(), []);
}

/// Hundreds on a busy computer: only for who wants them.
#[gpui::test]
fn a_socket_that_is_a_file_is_listed_for_who_wants_it(cx: &mut TestAppContext) {
    use overterm_activity::ports::PortKind;
    use overterm_activity::sockets::{Kind, Socket, TcpState};
    let mut it = desk(cx);
    let path = "/tmp/.s.ACME.5432";
    let state = Some(TcpState::Listen);
    let socket = Socket { handle: 50, path: Some(path.into()), state, ..Socket::new(Kind::Unix) };
    let database = Program::new(1_500, 1, "acme-db").listens("127.0.0.1", 5_432);
    it.add(database.socket(socket));
    it.cx.simulate_keystrokes("2");
    let ports = |it: &mut Desk| {
        let of = |it: &ActivityPage| {
            let ports = it.made().map(|it| it.page.ports.clone()).unwrap_or_default();
            ports
                .iter()
                .map(|it| (it.kind == PortKind::Unix, it.address.to_string()))
                .collect::<Vec<_>>()
        };
        it.read(of)
    };
    let has = |all: &Vec<(bool, String)>| all.contains(&(true, path.to_owned()));
    it.until(|it| ports(it).len() >= 3);
    assert!(!has(&ports(&mut it)));
    it.page.update(&mut it.cx, |it, cx| {
        it.wishes = Rc::new(|_| Wishes { unix: true, ..Wishes::default() });
        it.set_shown(false, cx);
        it.set_shown(true, cx);
    });
    it.until(|it| has(&ports(it)));
}

/// They are followed only while the page shows, and what they use only on the list that
/// says it; and each leads to its own page.
#[gpui::test]
fn containers_are_listed_with_their_checkout(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    *it.hands.containers.borrow_mut() = vec![container("shop-db-1", Some("/home/ann/work/shop"))];
    it.reads.readings.read_with(&it.cx, |it, _| {
        let mut context = it.sampler().context().as_ref().clone();
        context.checkouts = context.tabs.iter().filter_map(|it| it.checkout.clone()).collect();
        it.sampler().set_context(context);
    });
    assert_eq!(it.hands.follows.get(), (true, true));
    let place = |it: &ActivityPage| it.items().iter().position(|it| name(it) == "shop-db-1");
    it.until(|it| it.read(|it| place(it).is_some()));
    let names = it.read(|it| it.items().iter().map(name).collect::<Vec<_>>());
    let at = |of: &str| names.iter().position(|it| it.starts_with(of)).unwrap();
    assert!((at("- shop")..at("- ledger")).contains(&at("shop-db-1")), "{names:?}");
    let way = it.page.update(&mut it.cx, |page, _| {
        let at = At::Item(page.items()[place(page).unwrap()].name());
        page.part_mut().listing.chosen.one(at);
        page.way_to_owner()
    });
    let project = Some("shop".to_owned());
    let owner = PortOwner::Container { name: "shop-db-1".to_owned(), project };
    assert_eq!(way, Some(("Show on the Docker Page", owner)));
    it.cx.simulate_keystrokes("2");
    assert_eq!(it.hands.follows.get(), (true, false));
    it.cx.simulate_keystrokes("shift-z");
    assert_eq!(it.hands.follows.get(), (false, false));
}

/// Its switch is in the system's settings, which open; nothing is changed.
#[gpui::test]
fn air_play_is_turned_off_in_the_settings(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    as_in_the_app(&mut it, None);
    let center = Program::new(1_600, 1, "ControlCenter").system().listens("0.0.0.0", 7_000);
    let asked = frees(&mut it, center, "7000");
    assert_eq!(asked, "AirPlay Receiver holds :7000");
    assert_eq!(it.cx.opened_url(), None);
    it.answer("say yes");
    it.until(|it| it.cx.opened_url().is_some());
    let settings = overterm_activity::ports::AIR_PLAY_SETTINGS;
    assert_eq!(it.cx.opened_url().as_deref(), Some(settings));
    assert_eq!((it.sent(), it.hands.typed.borrow().len()), (vec![], 0));
}

/// A test's Overterm leaves the system's own alone, whatever is asked of it.
#[gpui::test]
fn a_tests_page_changes_nothing_of_the_systems(cx: &mut TestAppContext) {
    let mut it = desk(cx);
    let center = Program::new(1_600, 1, "ControlCenter").system().listens("0.0.0.0", 7_000);
    it.add(center);
    let row = {
        it.cx.simulate_keystrokes("2");
        it.until(|it| it.read(|it| it.made().is_some_and(|it| it.page.ports.len() > 2)));
        it.read(|it| it.page().unwrap().ports.iter().find(|it| it.port == 7_000).unwrap().clone())
    };
    it.page.update_in(&mut it.cx, |it, window, cx| it.free(row, window, cx));
    it.until(|it| it.said().is_some());
    assert!(it.said().unwrap().starts_with("A test’s Overterm"));
    assert_eq!(it.cx.opened_url(), None);
}

// Quitting.

const STOPS: Done = Done::Sent(1_300, Signal::Stop);
const GOES_ON: Done = Done::Sent(1_300, Signal::Continue);

/// The worker is stopped from the page, and quitting asks about that; then about
/// something else that would be lost, for as long as that says so.
fn holds(cx: &mut TestAppContext) -> (Desk, Reads, Rc<Cell<bool>>) {
    let mut it = desk(cx);
    it.press(1_300, "p");
    it.until(|it| it.done().starts_with("Suspended") || it.asked().is_some());
    if it.asked().is_some() {
        it.answer("say yes");
    }
    it.rest();
    it.computer.update(1_300, |it| *it = it.clone().stopped());
    assert_eq!(it.sent(), [STOPS]);
    let reads = it.read(|it| it.reads.clone());
    let another = Rc::new(Cell::new(false));
    let loses = another.clone();
    it.cx.update(|_, cx| {
        reads.asks_before_a_quit(cx);
        let looks = move |going: &overterm_window::Going, _: &mut gpui::App| {
            assert!(going.closes == Closes::App);
            let answers = vec![("Lose It".into(), Then::Goes), ("Cancel".into(), Then::Stays)];
            let losing = Losing {
                title: "Another?".into(),
                detail: String::new(),
                answers,
                is_destructive: false,
            };
            let there = loses.get().then(|| ("another".to_owned(), 0)).into_iter().collect();
            let asks = move |_: &std::collections::BTreeSet<String>| Some(losing);
            gpui::Task::ready(Some(Losses { there, asks: Box::new(asks) }))
        };
        overterm_window::would_lose(looks, cx);
    });
    (it, reads, another)
}

/// Quits, up to the question about what is stopped.
fn quits(it: &mut Desk) {
    it.cx.update(|_, cx| cx.defer(overterm_window::quit));
    assert_eq!(it.told().0, "Quit Overterm and close 2 tabs?");
    it.cx.simulate_prompt_answer("Quit");
    let (title, detail) = it.told();
    assert_eq!(title, "A process you suspended from Activity is still stopped");
    assert!(detail.contains("Resume and Quit"), "{detail}");
}

/// Once the app is gone nobody lets a stopped process go on.
#[gpui::test]
fn what_is_suspended_goes_on_before_the_app_quits(cx: &mut TestAppContext) {
    let (mut it, reads, _) = holds(cx);
    quits(&mut it);
    assert_eq!(it.sent(), [STOPS]);
    it.cx.simulate_prompt_answer("Resume and Quit");
    it.until(|it| it.sent().len() == 2);
    assert_eq!(it.sent(), [STOPS, GOES_ON]);
    it.until(|it| !it.cx.has_pending_prompt());
    // Nothing is held any more, so the end itself sends nothing.
    it.cx.update(|_, cx| reads.quits(cx));
    assert_eq!(it.sent(), [STOPS, GOES_ON]);
}

/// By the person's word they stay; and that word is for that quit alone.
#[gpui::test]
fn what_stays_stopped_is_asked_about_again_after_a_cancelled_quit(cx: &mut TestAppContext) {
    let (mut it, reads, another) = holds(cx);
    quits(&mut it);
    it.cx.simulate_prompt_answer("Quit");
    it.cx.run_until_parked();
    assert!(!it.cx.has_pending_prompt());
    it.cx.update(|_, cx| reads.quits(cx));
    assert_eq!(it.sent(), [STOPS], "it stays, as he said");

    // The app would be gone by now. This time he takes it back, at what is asked next.
    another.set(true);
    quits(&mut it);
    it.cx.simulate_prompt_answer("Quit");
    assert_eq!(it.told().0, "Another?");
    it.cx.simulate_prompt_answer("Cancel");
    it.cx.run_until_parked();
    // It may end without a word: a shell's own exit in the last tab.
    it.cx.update(|_, cx| reads.quits(cx));
    assert_eq!(it.sent(), [STOPS, GOES_ON]);
}

/// The last window's close is a quit too.
#[gpui::test]
fn the_last_window_asks_about_what_is_stopped(cx: &mut TestAppContext) {
    let (mut it, reads, _) = holds(cx);
    it.window.update(&mut it.cx, |it, window, cx| it.close_window(window, cx)).unwrap();
    assert_eq!(it.told().0, "Close the window and its 2 tabs?");
    it.cx.simulate_prompt_answer("Close Window");
    assert!(it.told().0.starts_with("A process you suspended"));
    it.cx.simulate_prompt_answer("Cancel");
    it.cx.run_until_parked();
    assert_eq!((it.tabs(), it.sent()), (2, vec![STOPS]));
    it.cx.update(|_, cx| reads.quits(cx));
    assert_eq!(it.sent(), [STOPS, GOES_ON]);
}

/// Its number is another's by now: that is said, and the app stays until he says so.
#[gpui::test]
fn what_couldnt_be_resumed_is_said_before_the_app_goes(cx: &mut TestAppContext) {
    let (mut it, reads, _) = holds(cx);
    quits(&mut it);
    it.computer.refuse_handles(true);
    it.computer.update(1_300, |it| {
        it.process.users =
            overterm_activity::process::Users::all(overterm_activity::process::User::ROOT)
    });
    // Return says no as Escape does: nobody would let it go on any more.
    for key in ["enter", "escape"] {
        it.cx.simulate_prompt_answer("Resume and Quit");
        assert_eq!(it.question(), "A process you suspended couldn’t be resumed");
        let asked = it.asked().unwrap();
        assert!(asked.lines[0].contains("pid 1300 worker"), "{asked:?}");
        assert_eq!((&*asked.button, asked.refusal.as_deref()), ("Quit Anyway", Some("Don’t Quit")));
        it.cx.simulate_keystrokes(key);
        it.cx.run_until_parked();
        assert!(it.asked().is_none() && !it.cx.has_pending_prompt());
        assert_eq!((it.tabs(), it.sent()), (2, vec![STOPS]));
        // The app stays: it is all asked again from the start.
        quits(&mut it);
    }
    drop(reads);
}

// How the page was looked at.

/// Another window's page has the lists as the person left them in this one; a
/// tab is this start's, and isn't kept.
#[gpui::test]
fn the_next_page_looks_as_this_one_was_left(cx: &mut TestAppContext) {
    use overterm_activity::list::{Grouping, Scope};
    use overterm_resource_list::Sort;

    let mut it = desk(cx);
    it.page.update(&mut it.cx, |it, cx| {
        it.set_grouping(Grouping::App, cx);
        it.set_scope(Scope::AllTabs, cx);
        let listing = &mut it.part_mut().listing;
        let column = Col::Process(overterm_activity::column::Column::Pid);
        listing.sort = Some(Sort { column, is_descending: true });
        listing.columns.set_width(&column, 123.0);
        it.go(Section::Listening, cx);
        it.set_scope(Scope::Tab(overterm_activity::context::TabId(7)), cx);
        it.detail.wanted = Some(400.0);
        cx.notify();
    });
    it.cx.run_until_parked();
    let reads = it.read(|it| it.reads.clone());
    let next = it.cx.update(|window, cx| {
        let wishes = Rc::new(|_: &gpui::App| Wishes::default());
        cx.new(|cx| ActivityPage::new(reads, WeakEntity::new_invalid(), wishes, window, cx))
    });
    next.update(&mut it.cx, |it, cx| {
        assert_eq!((it.section, it.grouping), (Section::Listening, Grouping::App));
        assert_eq!((it.part().scope.clone(), it.detail.wanted), (Scope::Computer, Some(400.0)));
        it.go(Section::Processes, cx);
        assert_eq!(it.part().scope, Scope::AllTabs);
        let listing = &it.part().listing;
        let column = Col::Process(overterm_activity::column::Column::Pid);
        assert_eq!(listing.sort, Some(Sort { column, is_descending: true }));
        assert_eq!(listing.columns.width(&column), 123.0);
        // As the page comes by itself again: nothing is kept of it.
        it.set_grouping(Grouping::default(), cx);
        it.set_scope(Scope::Computer, cx);
    });
    it.cx.run_until_parked();
    let arranged = it
        .cx
        .update(|_, cx| overterm_window::look::<serde::de::IgnoredAny>("activity", "arranged", cx));
    assert!(arranged.is_none());
}
