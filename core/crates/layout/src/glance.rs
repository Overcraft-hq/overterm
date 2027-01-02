//! What is said of the app where none of its windows is looked at: in the
//! Dock's menu, and by the item in a Mac's menu bar with the menu behind it.
//! Words and their order alone; whoever shows them fills in what it knows.

use std::cmp::Reverse;
use std::time::{Duration, Instant};

use crate::activity::Mark;
use crate::hover::lasting;
use crate::ids::TabId;

/// A tab that wants you.
#[derive(Clone, Debug, PartialEq)]
pub struct Wanted {
    pub tab: TabId,
    pub title: String,
    pub mark: Mark,
    /// What it said, when it said something specific.
    pub note: Option<String>,
    /// Since when it waits.
    pub since: Option<Instant>,
    /// The agent in it, by name.
    pub agent: Option<&'static str>,
    /// Which window it is in, from 1, where there are several.
    pub window: Option<usize>,
}

/// What waits before what is only over, and of those that wait the first to
/// have asked; else as they stand.
pub fn wanted_first(all: &mut [Wanted]) {
    all.sort_by_key(|it| (Reverse(it.mark), it.since));
}

/// "2 waiting · 1 failed", in the order they are dealt with.
pub fn wanted_words(all: &[Wanted]) -> String {
    let parts = [(Mark::Waiting, "waiting"), (Mark::Failed, "failed"), (Mark::Done, "finished")];
    let parts = parts.map(|(mark, says)| (all.iter().filter(|it| it.mark == mark).count(), says));
    let parts = parts.iter().filter(|it| it.0 > 0).map(|(count, says)| format!("{count} {says}"));
    parts.collect::<Vec<_>>().join(" · ")
}

/// How worried a figure looks.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Worry {
    None,
    Warning,
    Critical,
}

/// How full something is, for a bar under its line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Meter {
    /// 0 to 100.
    pub percent: u32,
    pub worry: Worry,
}

impl Meter {
    /// A share that is a worry by itself, from these percentages on.
    fn of(percent: u32, warning: u32, critical: u32) -> Self {
        let worry = match percent {
            _ if percent >= critical => Worry::Critical,
            _ if percent >= warning => Worry::Warning,
            _ => Worry::None,
        };
        Self { percent, worry }
    }
}

/// A line of a menu.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Row {
    /// The same while it says the same thing: an open menu changes it in place.
    pub id: String,
    pub title: String,
    /// Smaller, under it.
    pub detail: Option<String>,
    /// A Mac's symbol, by its name.
    pub symbol: Option<&'static str>,
    pub meter: Option<Meter>,
    /// The smaller line is a warning, in the colour of the bar.
    pub warns: bool,
    /// How many there are behind it.
    pub count: Option<usize>,
    /// None for one that only says something.
    pub does: Option<Does>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Does {
    GoTo(TabId),
    /// The list of all that waits.
    Inbox,
    NewWindow,
}

impl Row {
    fn says(id: impl Into<String>, title: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            title: title.into(),
            detail: None,
            symbol: None,
            meter: None,
            warns: false,
            count: None,
            does: None,
        }
    }

    /// All of it, aloud: "CPU 62%, 62 percent".
    pub fn spoken(&self) -> String {
        let meter = self.meter.map(|it| format!("{} percent", it.percent));
        let parts = [Some(self.title.clone()), self.detail.clone(), meter];
        parts.into_iter().flatten().collect::<Vec<_>>().join(", ")
    }
}

/// One line of at most so many characters: an agent's words can be a paragraph.
fn one_line(text: &str, most: usize) -> String {
    let line = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match line.char_indices().nth(most) {
        Some(_) => line.chars().take(most - 1).collect::<String>().trim_end().to_owned() + "…",
        None => line,
    }
}

/// What the Dock shows without scrolling on a small screen.
const MOST_IN_DOCK: usize = 12;

/// The menu of the app's picture in the Dock. Empty with nothing that wants
/// you: the Dock's own lines alone.
pub fn dock_menu(wanted: &[Wanted]) -> Vec<Row> {
    if wanted.is_empty() {
        return Vec::new();
    }
    let need = if wanted.len() == 1 { "needs" } else { "need" };
    let mut rows = vec![Row::says("count", format!("{} {need} you", wanted.len()))];
    rows.extend(wanted.iter().take(MOST_IN_DOCK).map(|it| {
        let said = it.note.as_deref().unwrap_or(match it.mark {
            Mark::Waiting => "Waiting for you",
            Mark::Failed => "Failed",
            Mark::Done => "Finished",
            Mark::None => "",
        });
        let (title, said) = (one_line(&it.title, 40), one_line(said, 60));
        let title = if said.is_empty() { title } else { format!("{title} — {said}") };
        Row { does: Some(Does::GoTo(it.tab)), ..Row::says(tab_id(it), title) }
    }));
    rows.extend(more(wanted.len(), MOST_IN_DOCK));
    rows
}

fn tab_id(it: &Wanted) -> String {
    format!("tab {}", it.tab.number())
}

fn more(all: usize, shown: usize) -> Option<Row> {
    let more = all.checked_sub(shown).filter(|it| *it > 0)?;
    Some(Row::says("more", format!("and {more} more")))
}

/// When the item is in the menu bar: `general.menuBarItem`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Presence {
    #[default]
    WhileNeeded,
    Always,
    Never,
}

/// What the item says beside its picture. Nothing but how many tabs want you,
/// unless the person asks for more.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Shows {
    pub presence: Presence,
    pub cpu: bool,
    pub memory: bool,
    pub disk: bool,
    pub limit: bool,
    pub working: bool,
}

impl Shows {
    /// `text` and `is_on` say what the settings hold by a key.
    pub fn read(text: impl Fn(&str) -> Option<String>, is_on: impl Fn(&str) -> bool) -> Self {
        Self {
            presence: match text("general.menuBarItem").as_deref() {
                Some("always") => Presence::Always,
                Some("never") => Presence::Never,
                _ => Presence::WhileNeeded,
            },
            cpu: is_on("general.menuBarCPU"),
            memory: is_on("general.menuBarMemory"),
            disk: is_on("general.menuBarDisk"),
            limit: is_on("general.menuBarUsage"),
            working: is_on("general.menuBarWorking"),
        }
    }

    pub fn is_there(self, wanted: usize) -> bool {
        match self.presence {
            Presence::WhileNeeded => wanted > 0,
            Presence::Always => true,
            Presence::Never => false,
        }
    }

    /// Whether the computer has to be read for it.
    pub fn reads_meters(self) -> bool {
        self.cpu || self.memory
    }
}

/// How much of an agent's limit is used, by its own word and as old as that.
#[derive(Clone, Debug, PartialEq)]
pub struct Limit {
    /// "Claude", "Codex".
    pub agent: String,
    /// "5-hour" and percent. None when every window has begun again since: what
    /// was used of the last one says nothing of this one.
    pub used: Option<(String, f64)>,
    /// How old that is, where it isn't from just now.
    pub age: Option<Duration>,
    /// "resets in 2 h 14 m", where it is known.
    pub resets: Option<String>,
}

/// A disk's free space.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Room {
    pub name: String,
    pub free: u64,
    pub total: u64,
    pub is_low: bool,
}

/// What is known when it is said. None is what isn't known (yet).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Known {
    /// In their order ([`wanted_first`]).
    pub wanted: Vec<Wanted>,
    /// The whole processor's busy share, 0 to 1.
    pub cpu: Option<f64>,
    /// In use, and all there is.
    pub memory: Option<(u64, u64)>,
    /// "warning", "critical"; None while it is normal too.
    pub pressure: Option<&'static str>,
    /// The home's first.
    pub rooms: Vec<Room>,
    /// The agents' tabs at work, and those that wait for you.
    pub working: usize,
    pub waiting: usize,
    /// The tightest first: that is the one beside the picture.
    pub limits: Vec<Limit>,
}

/// A figure beside the item's picture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Figure {
    /// None for how many tabs want you: that goes with the picture itself.
    pub symbol: Option<&'static str>,
    /// "23%", "14G". A dash for what isn't known yet, never a zero.
    pub text: String,
    /// Under the pointer: "CPU 23%".
    pub label: String,
    /// Aloud: "CPU 23 percent".
    pub spoken: String,
}

impl Figure {
    fn new(symbol: &'static str, text: String, label: String, spoken: String) -> Self {
        Self { symbol: Some(symbol), text, label, spoken }
    }

    fn unknown(symbol: &'static str, label: &str, spoken: &str) -> Self {
        Self::new(symbol, "—".into(), format!("{label} —"), spoken.into())
    }
}

/// The item's picture: the tray, full while something wants you.
pub fn item_symbol(wanted: usize) -> &'static str {
    if wanted > 0 { "tray.full" } else { "tray" }
}

pub fn figures(known: &Known, shows: Shows) -> Vec<Figure> {
    let mut all = Vec::new();
    let count = known.wanted.len();
    if count > 0 {
        let spoken = match count {
            1 => "1 tab needs you".to_owned(),
            _ => format!("{count} tabs need you"),
        };
        let label = wanted_words(&known.wanted);
        all.push(Figure { symbol: None, text: count.to_string(), label, spoken });
    }
    if shows.cpu {
        all.push(match known.cpu.map(percent) {
            Some(cpu) => Figure::new(
                "cpu",
                format!("{cpu}%"),
                format!("CPU {cpu}%"),
                format!("CPU {cpu} percent"),
            ),
            None => Figure::unknown("cpu", "CPU", "CPU not measured yet"),
        });
    }
    if shows.memory {
        all.push(match known.memory {
            Some((used, _)) => {
                let (size, said) = (short(used, BINARY), aloud(used, BINARY));
                let label = format!("Memory used {size}");
                Figure::new("memorychip", size, label, format!("memory used {said}"))
            }
            None => Figure::unknown("memorychip", "Memory used", "memory not measured yet"),
        });
    }
    if shows.disk {
        all.push(match known.rooms.first() {
            Some(room) => {
                let (size, said) = (short(room.free, DECIMAL), aloud(room.free, DECIMAL));
                let label = format!("Disk available {size}");
                Figure::new("internaldrive", size, label, format!("disk available {said}"))
            }
            None => Figure::unknown("internaldrive", "Disk available", "disk not read yet"),
        });
    }
    all.extend(known.limits.first().filter(|_| shows.limit).map(limit_figure));
    if shows.working {
        let words = match known.working {
            1 => "1 agent working".to_owned(),
            count => format!("{count} agents working"),
        };
        all.push(Figure::new("hammer", known.working.to_string(), words.clone(), words));
    }
    all
}

const GAUGE: &str = "gauge.with.needle";
/// From when on a limit's figure says its age beside itself.
const OLD: Duration = Duration::from_secs(3600);

fn limit_figure(limit: &Limit) -> Figure {
    let agent = &limit.agent;
    let Some((window, used)) = &limit.used else {
        let label = format!("{agent}: rolled over");
        let spoken = format!("{agent} usage: every window has started again since its figures");
        return Figure::new(GAUGE, "—".into(), label, spoken);
    };
    let used = used.round();
    let mut text = format!("{used}%");
    let mut label = format!("{agent} {window} {used}% used");
    let mut spoken = format!("{agent} {window} limit {used} percent used");
    if let Some(age) = limit.age {
        let hours = age.as_secs() / 3600;
        match hours {
            _ if age < OLD => {}
            0..24 => text += &format!(" {hours}h"),
            _ => text += &format!(" {}d", hours / 24),
        }
        let ago = format!(", as of {}", ago(age));
        label += &ago;
        spoken += &ago;
    }
    Figure::new(GAUGE, text, label, spoken)
}

/// Under the pointer, a line for each figure.
pub fn item_tip(app: &str, figures: &[Figure]) -> String {
    let labels = figures.iter().map(|it| it.label.as_str());
    [app].into_iter().chain(labels).collect::<Vec<_>>().join("\n")
}

/// For who can't see it: what each number is.
pub fn item_label(app: &str, figures: &[Figure]) -> String {
    let spoken: Vec<&str> = figures.iter().map(|it| it.spoken.as_str()).collect();
    if spoken.is_empty() { app.into() } else { format!("{app}: {}", spoken.join(", ")) }
}

/// Lines of the item's menu that belong together.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Rows {
    pub title: Option<String>,
    pub rows: Vec<Row>,
}

/// How many tabs the item's menu lists.
const MOST_IN_MENU: usize = 8;

/// The menu behind the item.
pub fn item_menu(known: &Known, now: Instant) -> Vec<Rows> {
    let last = Row { does: Some(Does::NewWindow), ..Row::says("new window", "New Window") };
    vec![
        needs_you(&known.wanted, now),
        this_mac(known),
        agents(known),
        Rows { title: None, rows: vec![last] },
    ]
}

/// Whether an open menu can say the other in place: the same lines, in order.
pub fn is_same_shape(one: &[Rows], other: &[Rows]) -> bool {
    let is_same = |(one, other): (&Rows, &Rows)| {
        one.title == other.title
            && one.rows.len() == other.rows.len()
            && one.rows.iter().zip(&other.rows).all(|(one, other)| one.id == other.id)
    };
    one.len() == other.len() && one.iter().zip(other).all(is_same)
}

fn needs_you(wanted: &[Wanted], now: Instant) -> Rows {
    if wanted.is_empty() {
        let symbol = Some("checkmark.circle");
        let none = Row { symbol, ..Row::says("none", "Nothing needs you") };
        return Rows { title: Some("Needs You".into()), rows: vec![none] };
    }
    let row = |it: &Wanted| {
        let (symbol, how) = match (it.mark, it.since) {
            (Mark::Waiting, Some(since)) => {
                let waited = lasting(now.saturating_duration_since(since));
                ("exclamationmark.circle", format!("waiting {waited}"))
            }
            (Mark::Waiting, None) => ("exclamationmark.circle", "waiting".into()),
            (Mark::Failed, _) => ("xmark.circle", "failed".into()),
            _ => ("checkmark.circle", "finished".into()),
        };
        let window = it.window.map(|at| format!("Window {at}"));
        // "failed · Failed" says it twice.
        let note = it.note.as_deref().map(|it| one_line(it, 80));
        let note = note.filter(|it| !it.is_empty() && !it.eq_ignore_ascii_case(&how));
        let parts = [it.agent.map(str::to_owned), window, Some(how), note];
        let detail = parts.into_iter().flatten().collect::<Vec<_>>().join(" · ");
        Row {
            detail: Some(detail),
            symbol: Some(symbol),
            does: Some(Does::GoTo(it.tab)),
            ..Row::says(tab_id(it), one_line(&it.title, 60))
        }
    };
    let mut rows: Vec<Row> = wanted.iter().take(MOST_IN_MENU).map(row).collect();
    let more = more(wanted.len(), MOST_IN_MENU);
    rows.extend(more.map(|it| Row { symbol: Some("ellipsis.circle"), ..it }));
    rows.push(Row {
        symbol: Some(item_symbol(wanted.len())),
        count: Some(wanted.len()),
        does: Some(Does::Inbox),
        ..Row::says("inbox", "Open Inbox")
    });
    Rows { title: Some(format!("Needs You — {}", wanted_words(wanted))), rows }
}

fn this_mac(known: &Known) -> Rows {
    let with =
        |id: &str, title: String, symbol| Row { symbol: Some(symbol), ..Row::says(id, title) };
    let cpu = known.cpu.map_or("CPU —".into(), |it| format!("CPU {}%", percent(it)));
    let memory = known.memory.map_or("Memory —".into(), |(used, all)| {
        format!("Memory {} used of {}", short(used, BINARY), short(all, BINARY))
    });
    // By the system's word, and not by how much is used: it keeps that high on purpose.
    let worry = match known.pressure {
        Some("critical") => Worry::Critical,
        Some(_) => Worry::Warning,
        None => Worry::None,
    };
    let filled = known.memory.filter(|(_, all)| *all > 0);
    let filled =
        filled.map(|(used, all)| Meter { percent: percent(used as f64 / all as f64), worry });
    let mut rows = vec![
        Row {
            meter: known.cpu.map(|it| Meter::of(percent(it), 70, 90)),
            ..with("cpu", cpu, "cpu")
        },
        Row {
            detail: known.pressure.map(|it| format!("Memory pressure: {it}")),
            warns: known.pressure.is_some(),
            meter: filled,
            ..with("memory", memory, "memorychip")
        },
    ];
    rows.extend(known.rooms.iter().enumerate().map(|(at, room)| {
        let title = format!("{}: {} available", room.name, short(room.free, DECIMAL));
        let symbol = if room.is_low { "exclamationmark.triangle" } else { "internaldrive" };
        let detail = room.is_low.then(|| "Low".to_owned());
        let worry = if room.is_low { Worry::Critical } else { Worry::None };
        let meter = (room.total > 0).then(|| {
            let free = room.free as f64 / room.total as f64;
            Meter { percent: percent(1.0 - free), worry }
        });
        Row { detail, warns: room.is_low, meter, ..with(&format!("disk {at}"), title, symbol) }
    }));
    if known.rooms.is_empty() {
        // The same line that says it once it is read.
        rows.push(with("disk 0", "Disk —".into(), "internaldrive"));
    }
    Rows { title: Some("This Mac".into()), rows }
}

fn agents(known: &Known) -> Rows {
    let counts = format!("{} working · {} waiting", known.working, known.waiting);
    let mut rows = vec![Row { symbol: Some("hammer"), ..Row::says("agents", counts) }];
    rows.extend(known.limits.iter().map(|limit| {
        let age = limit.age.map(|it| format!("as of {}", ago(it)));
        let (title, detail) = match &limit.used {
            Some((window, used)) => {
                let title = format!("{} — {window} {}% used", limit.agent, used.round());
                (title, [age, limit.resets.clone()])
            }
            None => {
                let why = "every window has started again since its figures";
                (format!("{} — rolled over", limit.agent), [Some(why.to_owned()), age])
            }
        };
        let detail = detail.into_iter().flatten().collect::<Vec<_>>().join(" · ");
        let detail = Some(detail).filter(|it| !it.is_empty());
        let used = limit.used.as_ref();
        let meter = used.map(|(_, used)| Meter::of(percent(used / 100.0), 75, 90));
        Row {
            detail,
            meter,
            symbol: Some(GAUGE),
            ..Row::says(format!("limit {}", limit.agent), title)
        }
    }));
    Rows { title: Some("Agents".into()), rows }
}

fn percent(share: f64) -> u32 {
    (share.clamp(0.0, 1.0) * 100.0).round() as u32
}

/// Memory goes by these, as the system's own tool says it, and disks by tens.
const BINARY: f64 = 1024.0;
const DECIMAL: f64 = 1000.0;

/// "820M", "4.2G", "110G", "1.2T".
fn short(bytes: u64, unit: f64) -> String {
    let mega = bytes as f64 / (unit * unit);
    let (giga, tera) = (mega / unit, mega / unit / unit);
    if giga < 1.0 {
        format!("{mega:.0}M")
    } else if giga < 10.0 {
        format!("{giga:.1}G")
    } else if tera < 1.0 {
        format!("{giga:.0}G")
    } else {
        format!("{tera:.1}T")
    }
}

/// "14 gigabytes".
fn aloud(bytes: u64, unit: f64) -> String {
    let text = short(bytes, unit);
    let (number, of) = text.split_at(text.len() - 1);
    let of = match of {
        "M" => "megabytes",
        "G" => "gigabytes",
        _ => "terabytes",
    };
    format!("{number} {of}")
}

/// "just now", "12 min ago", "3 h ago", "2 d ago".
fn ago(age: Duration) -> String {
    let minutes = age.as_secs() / 60;
    match (minutes, minutes / 60) {
        (0, _) => "just now".into(),
        (_, 0) => format!("{minutes} min ago"),
        (_, hours) if hours < 24 => format!("{hours} h ago"),
        (_, hours) => format!("{} d ago", hours / 24),
    }
}
