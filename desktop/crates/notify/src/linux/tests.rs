//! A made-up desktop service, and what it is told. It is reached over a socket of the
//! test's own, and where there is a `dbus-daemon` over a bus of the test's own too: the
//! session's is never touched.

use std::io::BufRead as _;
use std::os::unix::net::UnixStream;
use std::process::{Child, Command as Program, Stdio};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Instant;

use futures::channel::mpsc::UnboundedReceiver;
use zbus::object_server::SignalEmitter;
use zbus::{Connection, Guid};

use super::*;
use crate::notice::Button;

const APP: Identity = Identity { id: "io.github.example.app", name: "Example" };
const PATH: &str = "/org/freedesktop/Notifications";

/// What `Notify` was called with, as far as it matters.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Told {
    name: String,
    replaces: u32,
    title: String,
    body: String,
    actions: Vec<String>,
    /// `name=value`, in their order.
    hints: Vec<String>,
}

#[derive(Default)]
struct Seen {
    told: Vec<Told>,
    closed: Vec<u32>,
}

/// The made-up service.
struct Fake {
    can: Vec<&'static str>,
    count: u32,
    seen: Arc<Mutex<Seen>>,
}

fn lock<T>(it: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    it.lock().unwrap_or_else(PoisonError::into_inner)
}

#[zbus::interface(name = "org.freedesktop.Notifications")]
impl Fake {
    fn get_capabilities(&self) -> Vec<&str> {
        self.can.clone()
    }

    #[allow(clippy::too_many_arguments, reason = "the specification's")]
    fn notify(
        &mut self,
        app_name: String,
        replaces_id: u32,
        _app_icon: String,
        summary: String,
        body: String,
        actions: Vec<String>,
        hints: HashMap<String, Variant<'_>>,
        _expire_timeout: i32,
    ) -> u32 {
        let mut hints: Vec<_> = hints
            .iter()
            .map(|(name, value)| match value {
                Variant::Str(text) => format!("{name}={text}"),
                Variant::Bool(is) => format!("{name}={is}"),
                other => format!("{name}={other:?}"),
            })
            .collect();
        hints.sort();
        let (name, replaces, title) = (app_name, replaces_id, summary);
        lock(&self.seen).told.push(Told { name, replaces, title, body, actions, hints });
        if replaces_id != 0 {
            return replaces_id;
        }
        self.count += 1;
        self.count
    }

    async fn close_notification(&self, #[zbus(signal_emitter)] to: SignalEmitter<'_>, id: u32) {
        lock(&self.seen).closed.push(id);
        Self::notification_closed(&to, id, 3).await.unwrap();
    }

    #[zbus(signal)]
    async fn action_invoked(to: &SignalEmitter<'_>, id: u32, key: &str) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn notification_closed(to: &SignalEmitter<'_>, id: u32, why: u32) -> zbus::Result<()>;
    #[zbus(signal)]
    async fn notification_replied(to: &SignalEmitter<'_>, id: u32, text: &str) -> zbus::Result<()>;
}

/// The service's side of the way to it.
enum Way {
    /// A socket between the two.
    Socket,
    /// `dbus-daemon`, everything of it in a folder.
    Bus(Bus),
}

struct Bus {
    child: Child,
    address: String,
    _folder: tempfile::TempDir,
}

impl Bus {
    /// None, said, where there is no `dbus-daemon`; GitHub's machines have it.
    fn open() -> Option<Self> {
        const DAEMON: &str = "/usr/bin/dbus-daemon";
        if !std::path::Path::new(DAEMON).exists() {
            let must = cfg!(target_os = "linux") && std::env::var_os("GITHUB_ACTIONS").is_some();
            assert!(!must, "there is no {DAEMON}");
            eprintln!("not tested over a bus: there is no {DAEMON}");
            return None;
        }
        let folder = tempfile::tempdir().unwrap();
        let at = folder.path().display();
        // Without folders of services: the one that runs is the test's.
        let rules = format!(
            "<busconfig><type>session</type><listen>unix:path={at}/bus</listen>\
             <policy context=\"default\"><allow send_destination=\"*\" eavesdrop=\"true\"/>\
             <allow eavesdrop=\"true\"/><allow own=\"*\"/></policy></busconfig>"
        );
        std::fs::write(folder.path().join("bus.conf"), rules).unwrap();
        let mut child = Program::new(DAEMON)
            .env_clear()
            .env("HOME", folder.path())
            .env("XDG_RUNTIME_DIR", folder.path())
            .current_dir(folder.path())
            .arg(format!("--config-file={at}/bus.conf"))
            .args(["--nofork", "--print-address=1"])
            .stdout(Stdio::piped())
            .spawn()
            .unwrap();
        let mut address = String::new();
        let said = child.stdout.take().unwrap();
        std::io::BufReader::new(said).read_line(&mut address).unwrap();
        let address = address.trim().to_owned();
        assert!(address.contains(&at.to_string()), "its own bus: {address}");
        Some(Self { child, address, _folder: folder })
    }
}

impl Drop for Bus {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

/// The service, and our side of it.
struct Desk {
    linux: Linux,
    heard: UnboundedReceiver<Heard>,
    seen: Arc<Mutex<Seen>>,
    service: Arc<Mutex<Option<Connection>>>,
    _way: Way,
}

impl Desk {
    fn new(way: Way, can: &[&'static str]) -> Self {
        let seen = Arc::<Mutex<Seen>>::default();
        let service = Arc::<Mutex<Option<Connection>>>::default();
        let fake = Fake { can: can.to_vec(), count: 0, seen: seen.clone() };
        let reach: Reach = match &way {
            Way::Socket => {
                let (ours, theirs) = UnixStream::pair().unwrap();
                let (mut ours, serves) = (Some(ours), service.clone());
                std::thread::spawn(move || {
                    let serving = Builder::unix_stream(theirs)
                        .server(Guid::generate())
                        .p2p()
                        .serve_at(PATH, fake)
                        .build();
                    *lock(&serves) = Some(zbus::block_on(serving).unwrap());
                });
                Box::new(move || Builder::unix_stream(ours.take().expect("one")).p2p())
            }
            Way::Bus(bus) => {
                *lock(&service) = Some(serve(&bus.address, fake));
                let address = bus.address.clone();
                Box::new(move || Builder::address(address.as_str()))
            }
        };
        let (tell, heard) = unbounded();
        let linux = Linux::new(APP, tell, reach);
        Self { linux, heard, seen, service, _way: way }
    }

    /// What the service was told, once all of it was.
    fn told(&mut self) -> Vec<Told> {
        self.finished();
        std::mem::take(&mut lock(&self.seen).told)
    }

    fn finished(&mut self) {
        let start = Instant::now();
        self.linux.finish(Duration::from_secs(20));
        assert!(start.elapsed() < Duration::from_secs(20), "it never answered");
    }

    /// The service says something by itself.
    fn says(&self, what: impl AsyncFnOnce(&SignalEmitter<'_>) -> zbus::Result<()>) {
        let service = lock(&self.service).clone().expect("a service");
        let to = SignalEmitter::new(&service, PATH).unwrap();
        zbus::block_on(what(&to)).unwrap();
    }

    #[track_caller]
    fn hears(&mut self) -> Heard {
        let start = Instant::now();
        loop {
            if let Ok(heard) = self.heard.try_recv() {
                return heard;
            }
            assert!(start.elapsed() < Duration::from_secs(20), "nothing was heard");
            std::thread::sleep(Duration::from_millis(5));
        }
    }
}

fn serve(address: &str, fake: Fake) -> Connection {
    let serving = Builder::address(address)
        .serve_at(PATH, fake)
        .name("org.freedesktop.Notifications")
        .build();
    zbus::block_on(serving).unwrap()
}

/// Every way there is on this computer.
fn ways() -> Vec<Way> {
    std::iter::once(Way::Socket).chain(Bus::open().map(Way::Bus)).collect()
}

const ALL: [&str; 5] = ["body", "actions", "body-markup", "inline-reply", "persistence"];

fn notice(number: u64, tag: &str) -> Notice {
    Notice {
        id: NoticeId::new("today", number),
        tag: tag.into(),
        title: "web <1>".into(),
        from: None,
        body: "cat a && b < c\nDo you want to proceed?".into(),
        buttons: vec![
            Button { press: Press::Choice(1), title: "1. Yes".into(), is_no: false },
            Button { press: Press::Choice(2), title: "2. No".into(), is_no: true },
            Button::open(),
        ],
        reply: None,
        sound: Sound::Standard,
        is_for_all: false,
    }
}

fn shows(desk: &mut Desk, notice: Notice) {
    desk.linux.ask(Command::Show(Box::new(notice)));
}

#[test]
fn a_service_is_told_what_it_can_show() {
    for way in ways() {
        let mut desk = Desk::new(way, &ALL);
        shows(&mut desk, notice(1, "tab-1"));
        let expected = Told {
            name: "Example".into(),
            replaces: 0,
            title: "web <1>".into(),
            // It would take the rest for markup.
            body: "cat a &amp;&amp; b &lt; c\nDo you want to proceed?".into(),
            actions: ["default", "Open", "choice-1", "1. Yes", "choice-2", "2. No"]
                .map(str::to_owned)
                .into(),
            hints: [
                "desktop-entry=io.github.example.app",
                "sound-name=message-new-instant",
                "suppress-sound=false",
            ]
            .map(str::to_owned)
            .into(),
        };
        assert_eq!(desk.told(), [expected]);
    }
}

#[test]
fn one_that_can_little_gets_the_words_as_they_are() {
    for way in ways() {
        let mut desk = Desk::new(way, &["body"]);
        let page = Notice {
            from: Some("ci.example".into()),
            reply: Some("Reply to Claude".into()),
            sound: Sound::Silent,
            ..notice(1, "page-1")
        };
        shows(&mut desk, page);
        let told = desk.told().remove(0);
        assert_eq!(told.body, "ci.example\ncat a && b < c\nDo you want to proceed?");
        assert_eq!(told.actions, [""; 0]);
        assert_eq!(told.hints, ["desktop-entry=io.github.example.app", "suppress-sound=true"]);
    }
}

#[test]
fn a_reply_is_offered_where_there_is_a_field_for_it() {
    for way in ways() {
        let mut desk = Desk::new(way, &ALL);
        let reply = Some("Reply to Claude".to_owned());
        shows(&mut desk, Notice { reply, buttons: vec![Button::open()], ..notice(1, "tab-1") });
        let told = desk.told().remove(0);
        assert_eq!(told.actions, ["default", "Open", "inline-reply", "Reply"]);
        assert!(told.hints.contains(&"x-kde-reply-placeholder-text=Reply to Claude".into()));
        desk.says(async |to| Fake::notification_replied(to, 1, "run the tests").await);
        let reply = Press::Reply("run the tests".into());
        assert_eq!(desk.hears(), Heard::Pressed(NoticeId::new("today", 1), reply));
    }
}

#[test]
fn the_next_of_a_tab_takes_the_place_of_its_last_and_what_is_over_goes() {
    for way in ways() {
        let mut desk = Desk::new(way, &ALL);
        for (number, tag) in [(1, "tab-1"), (2, "tab-2"), (3, "tab-1")] {
            shows(&mut desk, notice(number, tag));
        }
        let replaces: Vec<_> = desk.told().iter().map(|it| it.replaces).collect();
        assert_eq!(replaces, [0, 0, 1]);
        // The newest of the two is the one that was pressed.
        desk.says(async |to| Fake::action_invoked(to, 1, "choice-2").await);
        assert_eq!(desk.hears(), Heard::Pressed(NoticeId::new("today", 3), Press::Choice(2)));

        let tags = ["tab-1", "tab-7", "tab-2"].map(str::to_owned).to_vec();
        desk.linux.ask(Command::TakeBack(tags));
        desk.finished();
        assert_eq!(lock(&desk.seen).closed, [1, 2]);
        // It is gone, so the next one is new.
        shows(&mut desk, notice(4, "tab-1"));
        assert_eq!(desk.told()[0].replaces, 0);
    }
}

#[test]
fn a_press_is_heard_and_others_are_not_ours() {
    for way in ways() {
        let mut desk = Desk::new(way, &ALL);
        shows(&mut desk, notice(1, "tab-1"));
        shows(&mut desk, notice(2, "tab-2"));
        desk.finished();
        // Another program's notice, a button that nobody made, and one that has gone by
        // itself: its time was over, and the person may not have seen it.
        desk.says(async |to| {
            Fake::action_invoked(to, 9, "default").await?;
            Fake::action_invoked(to, 1, "reboot").await?;
            Fake::notification_closed(to, 9, 2).await?;
            Fake::notification_closed(to, 1, 1).await?;
            Fake::action_invoked(to, 1, "default").await?;
            Fake::action_invoked(to, 2, "default").await
        });
        let id = NoticeId::new("today", 2);
        assert_eq!(desk.hears(), Heard::Pressed(id.clone(), Press::Open));
        desk.says(async |to| Fake::notification_closed(to, 2, 2).await);
        assert_eq!(desk.hears(), Heard::Pressed(id, Press::Dismiss), "put away");
    }
}

/// A service says that a notice has gone right after the press that it went by.
#[test]
fn a_press_comes_before_the_end_it_brings() {
    for way in ways() {
        let mut desk = Desk::new(way, &ALL);
        for number in 1..=50 {
            shows(&mut desk, notice(number.into(), "tab-1"));
            desk.finished();
            desk.says(async |to| {
                Fake::action_invoked(to, number, "choice-1").await?;
                Fake::notification_closed(to, number, 2).await
            });
            let id = NoticeId::new("today", number.into());
            assert_eq!(desk.hears(), Heard::Pressed(id.clone(), Press::Choice(1)));
            assert_eq!(desk.hears(), Heard::Pressed(id, Press::Dismiss));
        }
    }
}

/// Over ssh, or on a desktop without one.
#[test]
fn without_a_service_nothing_happens() {
    let (tell, mut heard) = unbounded();
    let nowhere = || Builder::address("unix:path=/nonexistent/bus");
    let mut linux = Linux::new(APP, tell, Box::new(nowhere));
    linux.ask(Command::TakeBack(vec!["tab-1".into()]));
    for number in 1..4 {
        linux.ask(Command::Show(Box::new(notice(number, "tab-1"))));
    }
    let start = Instant::now();
    linux.finish(Duration::from_secs(20));
    assert!(start.elapsed() < Duration::from_secs(20));
    assert!(heard.try_recv().is_err(), "nor is anything said of it");
}

/// The desktop was started anew: the numbers are another's now.
#[test]
fn another_service_knows_none_of_the_notices() {
    let Some(bus) = Bus::open() else { return };
    let address = bus.address.clone();
    let mut desk = Desk::new(Way::Bus(bus), &ALL);
    shows(&mut desk, notice(1, "tab-1"));
    desk.finished();
    let before = lock(&desk.service).take().unwrap();
    zbus::block_on(before.close()).unwrap();
    let seen = Arc::<Mutex<Seen>>::default();
    let fake = Fake { can: vec!["body"], count: 0, seen: seen.clone() };
    let _another = serve(&address, fake);
    // The bus says so in its own time.
    let start = Instant::now();
    loop {
        shows(&mut desk, notice(2, "tab-1"));
        desk.finished();
        let told = std::mem::take(&mut lock(&seen).told);
        if told.first().is_some_and(|it| it.replaces == 0 && it.actions.is_empty()) {
            return;
        }
        assert!(start.elapsed() < Duration::from_secs(20), "{told:?}");
        std::thread::sleep(Duration::from_millis(20));
    }
}
