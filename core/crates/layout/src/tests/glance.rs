use std::time::{Duration, Instant};

use crate::*;

const MINUTE: Duration = Duration::from_secs(60);
const HOUR: Duration = Duration::from_secs(3600);

fn wants(title: &str, mark: Mark) -> Wanted {
    let title = title.into();
    Wanted { tab: TabId::new(), title, mark, note: None, since: None, agent: None, window: None }
}

fn known(now: Instant) -> Known {
    let limit = |agent: &str, used: Option<(&str, f64)>, age| Limit {
        agent: agent.into(),
        used: used.map(|(window, used)| (window.into(), used)),
        age: Some(age),
        resets: used.map(|_| "resets in 2 h".into()),
    };
    let since = Some(now - 4 * MINUTE);
    let api =
        Wanted { since, agent: Some("Claude"), window: Some(2), ..wants("api", Mark::Waiting) };
    Known {
        wanted: vec![api, wants("web", Mark::Failed)],
        cpu: Some(0.234),
        memory: Some((14 << 30, 32 << 30)),
        pressure: None,
        rooms: vec![
            Room {
                name: "Macintosh HD".into(),
                free: 110_000_000_000,
                total: 500_000_000_000,
                is_low: false,
            },
            Room {
                name: "Scratch".into(),
                free: 4_000_000_000,
                total: 100_000_000_000,
                is_low: true,
            },
        ],
        working: 2,
        waiting: 1,
        limits: vec![
            limit("Claude", Some(("5-hour", 61.6)), 10 * MINUTE),
            limit("Codex", None, 8 * HOUR),
        ],
    }
}

const ALL: Shows = Shows {
    presence: Presence::Always,
    cpu: true,
    memory: true,
    disk: true,
    limit: true,
    working: true,
};

fn texts(known: &Known, shows: Shows) -> String {
    let texts = figures(known, shows).into_iter().map(|it| it.text);
    texts.collect::<Vec<_>>().join(" · ")
}

fn titles(rows: &Rows) -> Vec<&str> {
    rows.rows.iter().map(|it| it.title.as_str()).collect()
}

#[test]
fn the_first_to_ask_is_the_first_in_the_list() {
    let now = Instant::now();
    let since = |title, ago| Wanted { since: Some(now - ago), ..wants(title, Mark::Waiting) };
    let mut all = [
        wants("done", Mark::Done),
        since("late", MINUTE),
        wants("failed", Mark::Failed),
        since("early", HOUR),
        wants("done too", Mark::Done),
    ];
    wanted_first(&mut all);
    let order: Vec<&str> = all.iter().map(|it| it.title.as_str()).collect();
    assert_eq!(order, ["early", "late", "failed", "done", "done too"]);
    assert_eq!(wanted_words(&all), "2 waiting · 1 failed · 2 finished");
    assert_eq!(wanted_words(&[]), "");
}

#[test]
fn the_docks_menu_says_who_and_what() {
    assert_eq!(dock_menu(&[]), []);
    let said =
        |title, note: &str| Wanted { note: Some(note.into()), ..wants(title, Mark::Waiting) };
    let all = [
        said("api", "May I run\nthe tests?"),
        said("web", ""),
        wants("build", Mark::Failed),
        said(&"n".repeat(50), &"w ".repeat(50)),
    ];
    let rows = dock_menu(&all);
    let titles: Vec<&str> = rows.iter().map(|it| it.title.as_str()).collect();
    let long = format!("{}… — {}…", "n".repeat(39), "w ".repeat(30).trim_end());
    let words = ["4 need you", "api — May I run the tests?", "web", "build — Failed", &long];
    assert_eq!(titles, words);
    assert_eq!((rows[0].does, rows[1].does), (None, Some(Does::GoTo(all[0].tab))));

    let many: Vec<Wanted> = (0..15).map(|_| wants("tab", Mark::Done)).collect();
    let rows = dock_menu(&many);
    assert_eq!((rows.len(), rows[13].title.as_str(), rows[13].does), (14, "and 3 more", None));
    assert_eq!(dock_menu(&many[..1])[0].title, "1 needs you");
    assert_eq!(dock_menu(&many[..12]).len(), 13);
}

#[test]
fn it_says_nothing_new_unless_asked_to() {
    let now = Instant::now();
    let shows = Shows::read(|_| None, |_| false);
    assert_eq!((shows, shows.reads_meters()), (Shows::default(), false));
    assert!(shows.is_there(2) && !shows.is_there(0));
    assert_eq!(texts(&known(now), shows), "2");
    assert_eq!(texts(&Known { wanted: Vec::new(), ..known(now) }, shows), "");
    let read = |presence: &str| {
        let text = |key: &str| (key == "general.menuBarItem").then(|| presence.to_owned());
        Shows::read(text, |key| key.starts_with("general.menuBar"))
    };
    assert_eq!(read("always"), ALL);
    assert!(read("always").is_there(0) && read("always").reads_meters());
    assert!(!read("never").is_there(5));
    assert_eq!((item_symbol(0), item_symbol(1)), ("tray", "tray.full"));
}

#[test]
fn the_figures_have_their_order_and_their_words() {
    let now = Instant::now();
    let all = figures(&known(now), ALL);
    assert_eq!(texts(&known(now), ALL), "2 · 23% · 14G · 110G · 62% · 2");
    let symbols: Vec<_> = all.iter().map(|it| it.symbol.unwrap_or("-")).collect();
    let wanted = ["-", "cpu", "memorychip", "internaldrive", "gauge.with.needle", "hammer"];
    assert_eq!(symbols, wanted);
    assert_eq!(
        item_label("Overterm", &all),
        "Overterm: 2 tabs need you, CPU 23 percent, memory used 14 gigabytes, \
         disk available 110 gigabytes, Claude 5-hour limit 62 percent used, as of 10 min ago, \
         2 agents working"
    );
    assert_eq!(
        item_tip("Overterm", &all),
        "Overterm\n1 waiting · 1 failed\nCPU 23%\nMemory used 14G\nDisk available 110G\n\
         Claude 5-hour 62% used, as of 10 min ago\n2 agents working"
    );
    assert_eq!(item_label("Overterm", &[]), "Overterm");
}

#[test]
fn what_isnt_known_is_a_dash_and_never_a_zero() {
    let shows = Shows { working: false, ..ALL };
    let all = figures(&Known::default(), shows);
    // No agent wrote a limit down: nothing is said of one.
    assert_eq!(texts(&Known::default(), shows), "— · — · —");
    assert_eq!(all[0].spoken, "CPU not measured yet");
    let menu = item_menu(&Known::default(), Instant::now());
    assert_eq!(titles(&menu[1]), ["CPU —", "Memory —", "Disk —"]);
}

#[test]
fn a_limit_says_its_age_and_nothing_once_it_rolled_over() {
    let limit = |used: Option<f64>, age| {
        let used = used.map(|it| ("5-hour".into(), it));
        let limits = vec![Limit { agent: "Codex".into(), used, age: Some(age), resets: None }];
        let known = Known { limits, ..Known::default() };
        figures(&known, Shows { limit: true, ..Shows::default() }).remove(0)
    };
    assert_eq!(limit(Some(40.0), 30 * MINUTE).text, "40%");
    let old = limit(Some(40.0), 3 * HOUR + MINUTE);
    assert_eq!(old.text, "40% 3h");
    assert!(old.spoken.ends_with("as of 3 h ago"));
    assert_eq!(limit(Some(40.0), 26 * HOUR).text, "40% 1d");
    assert!(limit(Some(40.0), Duration::ZERO).label.ends_with("as of just now"));
    let over = limit(None, 9 * HOUR);
    assert_eq!((&*over.text, over.spoken.contains("percent")), ("—", false));
}

#[test]
fn the_menu_says_who_needs_you_and_how_the_computer_is() {
    let now = Instant::now();
    let known = known(now);
    let menu = item_menu(&known, now);
    let heads: Vec<_> = menu.iter().map(|it| it.title.as_deref().unwrap_or("-")).collect();
    assert_eq!(heads, ["Needs You — 1 waiting · 1 failed", "This Mac", "Agents", "-"]);
    let needs = &menu[0].rows;
    assert_eq!(titles(&menu[0]), ["api", "web", "Open Inbox"]);
    assert_eq!(needs[2].does, Some(Does::Inbox));
    assert_eq!(needs[0].detail.as_deref(), Some("Claude · Window 2 · waiting 4 min"));
    assert_eq!(needs[0].does, Some(Does::GoTo(known.wanted[0].tab)));
    assert_eq!(needs[1].detail.as_deref(), Some("failed"));
    let mac = ["CPU 23%", "Memory 14G used of 32G"];
    let disks = ["Macintosh HD: 110G available", "Scratch: 4.0G available"];
    assert_eq!(titles(&menu[1]), [mac, disks].concat());
    assert_eq!(menu[1].rows[3].detail.as_deref(), Some("Low"));
    let agents = ["2 working · 1 waiting", "Claude — 5-hour 62% used", "Codex — rolled over"];
    assert_eq!(titles(&menu[2]), agents);
    assert_eq!(menu[2].rows[1].detail.as_deref(), Some("as of 10 min ago · resets in 2 h"));
    let over = "every window has started again since its figures · as of 8 h ago";
    assert_eq!(menu[2].rows[2].detail.as_deref(), Some(over));
    assert_eq!(menu[3].rows[0].does, Some(Does::NewWindow));

    let quiet = item_menu(&Known::default(), now);
    assert_eq!(quiet[0].title.as_deref(), Some("Needs You"));
    assert_eq!((titles(&quiet[0]), quiet[0].rows[0].does), (vec!["Nothing needs you"], None));
    let many = (0..11).map(|_| wants("tab", Mark::Done)).collect();
    let many = item_menu(&Known { wanted: many, ..Known::default() }, now);
    assert_eq!((many[0].rows.len(), &*many[0].rows[8].title), (10, "and 3 more"));
}

/// How full each is, and when that is a worry.
#[test]
fn a_line_has_a_bar_where_its_figure_has_a_whole() {
    let now = Instant::now();
    let bars = |known: &Known| {
        let menu = item_menu(known, now);
        let rows = menu[1].rows.iter().chain(&menu[2].rows);
        rows.map(|it| it.meter.map(|it| (it.percent, it.worry))).collect::<Vec<_>>()
    };
    let is = |percent, worry| Some((percent, worry));
    use Worry::{Critical, Warning};
    let all = known(now);
    let wanted = [
        is(23, Worry::None),
        is(44, Worry::None),
        is(78, Worry::None),
        is(96, Critical),
        None,
        is(62, Worry::None),
        None,
    ];
    assert_eq!(bars(&all), wanted);
    assert_eq!(bars(&Known::default()), [None; 4]);
    let busy = |cpu, used, pressure| {
        let limits = vec![Limit { used: Some(("5-hour".into(), used)), ..all.limits[0].clone() }];
        let bars = bars(&Known { cpu: Some(cpu), pressure, limits, ..all.clone() });
        [bars[0], bars[1], bars[5]].map(|it| it.unwrap().1)
    };
    assert_eq!(busy(0.69, 74.0, None), [Worry::None; 3]);
    assert_eq!(busy(0.7, 75.0, Some("warning")), [Warning; 3]);
    assert_eq!(busy(0.9, 90.0, Some("critical")), [Critical; 3]);
    // Memory is a worry by the system's word alone.
    assert_eq!(busy(0.1, 1.0, None)[1], Worry::None);

    let pressed = item_menu(&Known { pressure: Some("warning"), ..all.clone() }, now);
    let mac = &pressed[1].rows;
    assert_eq!([&mac[0], &mac[1], &mac[2], &mac[3]].map(|it| it.warns), [false, true, false, true]);
    assert_eq!(mac[1].spoken(), "Memory 14G used of 32G, Memory pressure: warning, 44 percent");
    assert_eq!(pressed[0].rows[2].count, Some(2));
    assert_eq!(pressed[0].rows[2].symbol, Some("tray.full"));
}

/// What a program said of itself is there once.
#[test]
fn a_note_that_says_how_it_is_isnt_said_twice() {
    let now = Instant::now();
    let detail = |mark, note: &str| {
        let wanted = vec![Wanted { note: Some(note.into()), ..wants("tab", mark) }];
        let menu = item_menu(&Known { wanted, ..Known::default() }, now);
        menu[0].rows[0].detail.clone().unwrap()
    };
    assert_eq!(detail(Mark::Failed, "Failed"), "failed");
    assert_eq!(detail(Mark::Failed, "Command failed (exit 2)"), "failed · Command failed (exit 2)");
    assert_eq!(detail(Mark::Waiting, "May I\nrun it?"), "waiting · May I run it?");
}

/// Its figures come one after the other while it is open.
#[test]
fn an_open_menu_keeps_its_lines_as_figures_move() {
    let now = Instant::now();
    let menu = |known: &Known| item_menu(known, now);
    let first = Known { cpu: None, memory: None, rooms: Vec::new(), ..known(now) };
    let rooms = known(now).rooms[..1].to_vec();
    let then = Known { cpu: Some(0.9), rooms, ..first.clone() };
    assert!(is_same_shape(&menu(&first), &menu(&then)));
    assert_ne!(menu(&first), menu(&then));
    let fewer = Known { wanted: first.wanted[..1].to_vec(), ..first.clone() };
    assert!(!is_same_shape(&menu(&first), &menu(&fewer)));
}

#[test]
fn sizes_are_short() {
    let free = |free| {
        let rooms = vec![Room { name: "Disk".into(), free, total: free, is_low: false }];
        texts(&Known { rooms, ..Known::default() }, Shows { disk: true, ..Shows::default() })
    };
    let sizes = [820_000_000, 4_200_000_000, 110_000_000_000, 1_200_000_000_000, 0];
    assert_eq!(sizes.map(free), ["820M", "4.2G", "110G", "1.2T", "0M"]);
}
