//! What the app says where none of its windows is looked at: the menu of its
//! picture in the Dock, and its item in the menu bar with the menu behind that.
//! A Mac's alone; the words are `overterm-layout`'s.
//!
//! The windows are looked at after each change of any of them. The computer is
//! read only while the menu is open, or while the person has a figure of it
//! beside the item; the rest of the time this costs nothing.

use std::path::PathBuf;
use std::time::{Duration, Instant};

use futures::StreamExt as _;
use futures::channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use gpui::{App, AppContext as _, Context, Entity, MenuItem, Subscription, Task};
use jiff::Timestamp;
use overterm_activity::meters::Pressure;
use overterm_activity::sampler::Want;
use overterm_activity::snapshot::{Demand, Level};
use overterm_disk::space::{Level as Left, Line};
use overterm_disk::system::{Computer, Files as _};
use overterm_inbox::INBOX;
use overterm_info::Readings;
use overterm_layout::{
    Does, Figure, Known, Room, Row, Rows, Shows, TabId, dock_menu, figures, item_label, item_menu,
    item_symbol, item_tip,
};
use overterm_menu_bar::{Heard, Item};
use overterm_platform::{Folder, Platform};
use overterm_usage_view::Usage;
use overterm_window::commands::NewWindow;
use overterm_window::{ShowPanel, Workspace, go_to_tab, wanted, windows};

use crate::NAME;
use crate::settings::{Changed, Settings};

/// How often a figure beside the item is read, and those of an open menu.
const GLANCED: Duration = Duration::from_secs(5);
const LOOKED_AT: Duration = Duration::from_secs(2);
/// How busy the computer is takes two readings: the second comes soon.
const FIRST: Duration = Duration::from_millis(500);
const DISK: Duration = Duration::from_secs(60);

/// A line of the Dock's menu.
#[derive(Clone, PartialEq, gpui::Action)]
#[action(namespace = overterm, no_json)]
struct GoToTab(TabId);

// One that only says something: nobody answers it, so it is grey.
gpui::actions!(overterm, [Says]);

/// The item, or what a test has in its place.
trait Bar {
    fn say(&self, symbol: &str, figures: &[Figure], tip: &str, label: &str);
    fn set_menu(&mut self, menu: Vec<Rows>);
}

impl Bar for Item {
    fn say(&self, symbol: &str, figures: &[Figure], tip: &str, label: &str) {
        self.say(symbol, figures, tip, label);
    }

    fn set_menu(&mut self, menu: Vec<Rows>) {
        self.set_menu(menu);
    }
}

/// Puts it into the menu bar.
type Make = Box<dyn Fn() -> Option<Box<dyn Bar>>>;

/// One for the app.
pub struct Glance {
    shows: Shows,
    /// Under it there is little room left.
    line: Line,
    home: PathBuf,
    readings: Entity<Readings>,
    make: Make,
    /// None while the menu bar has none.
    item: Option<Box<dyn Bar>>,
    /// What the item says.
    said: Option<(&'static str, Vec<Figure>)>,
    known: Known,
    dock: Vec<Row>,
    is_open: bool,
    /// The windows are looked at once this update is over.
    is_due: bool,
    /// While the computer is read.
    want: Option<(Want, Duration)>,
    disk: Option<Task<()>>,
    _hearing: Task<()>,
    _reading: Subscription,
    _setting: Subscription,
}

/// What the person has beside the item and when it is there, and under how much
/// room there is little left.
fn wished(settings: &Settings) -> (Shows, Line) {
    let shows = Shows::read(
        |key| settings.value(key)?.as_str().map(str::to_owned),
        |key| settings.value(key).and_then(|it| it.as_bool()).unwrap_or(false),
    );
    let gigabytes = settings.value("disk.lowSpaceGB").and_then(|it| it.as_number());
    (shows, Line { gigabytes: gigabytes.unwrap_or_default() })
}

impl Glance {
    pub fn new(
        platform: &Platform,
        settings: &Entity<Settings>,
        readings: &Entity<Readings>,
        usage: &Entity<Usage>,
        cx: &mut App,
    ) -> Entity<Self> {
        let is_isolated = platform.is_isolated();
        let home = platform.folders().path(Folder::Home).to_owned();
        let make = move |tell: UnboundedSender<Heard>| -> Make {
            Box::new(move || {
                let item = (!is_isolated).then(|| Item::new(tell.clone()))??;
                Some(Box::new(item) as Box<dyn Bar>)
            })
        };
        let this = Self::with(make, settings, home, readings.clone(), cx);
        this.update(cx, |this, cx| this.follows(usage, cx));
        this
    }

    fn with(
        make: impl FnOnce(UnboundedSender<Heard>) -> Make,
        settings: &Entity<Settings>,
        home: PathBuf,
        readings: Entity<Readings>,
        cx: &mut App,
    ) -> Entity<Self> {
        // The window it is asked in can't be reached until that is done.
        cx.on_action(|GoToTab(tab), cx| {
            let tab = *tab;
            cx.defer(move |cx| go_to_tab(tab, cx));
        });
        let (tell, heard) = unbounded();
        let make = make(tell);
        let (shows, line) = wished(settings.read(cx));
        cx.new(|cx| Self {
            shows,
            line,
            home,
            make,
            item: None,
            said: None,
            known: Known::default(),
            dock: Vec::new(),
            is_open: false,
            is_due: false,
            want: None,
            disk: None,
            _hearing: Self::hearing(heard, cx),
            _reading: cx.observe(&readings, |this, _, cx| this.was_read(cx)),
            _setting: cx.subscribe(settings, |this, settings, _: &Changed, cx| {
                let wished = wished(settings.read(cx));
                if wished != (this.shows, this.line) {
                    (this.shows, this.line) = wished;
                    this.show(cx);
                }
            }),
            readings,
        })
    }

    fn hearing(mut heard: UnboundedReceiver<Heard>, cx: &Context<Self>) -> Task<()> {
        cx.spawn(async move |this, cx| {
            while let Some(heard) = heard.next().await {
                if this.update(cx, |this, cx| this.hears(heard, cx)).is_err() {
                    return;
                }
            }
        })
    }

    /// A window opened.
    pub fn follow(&self, workspace: &Entity<Workspace>, cx: &mut Context<Self>) {
        cx.observe(workspace, |this, _, cx| this.changed(cx)).detach();
        cx.observe_release(workspace, |this, _, cx| this.changed(cx)).detach();
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.is_due, true) {
            return;
        }
        // The window that changed can't be read before it is done.
        let this = cx.weak_entity();
        cx.defer(move |cx| {
            let _ = this.update(cx, |this, cx| this.look(cx));
        });
    }

    /// What is left of the agents' limits, each time that it is read.
    fn follows(&mut self, usage: &Entity<Usage>, cx: &mut Context<Self>) {
        let following = cx.observe(usage, |this, usage, cx| {
            let limits = crate::usage::limits(usage.read(cx), Timestamp::now());
            if this.known.limits != limits {
                this.known.limits = limits;
                this.show(cx);
            }
        });
        following.detach();
    }

    fn look(&mut self, cx: &mut Context<Self>) {
        self.is_due = false;
        let (wanted, agents) = wanted(cx);
        let dock = dock_menu(&wanted);
        // GPUI keeps what each line of each menu does for as long as the app
        // runs: another only when it says something else.
        if dock != self.dock {
            cx.set_dock_menu(dock.iter().map(line).collect());
            self.dock = dock;
        }
        self.known = Known {
            wanted,
            working: agents.working,
            waiting: agents.waiting,
            ..std::mem::take(&mut self.known)
        };
        self.show(cx);
    }

    /// The item as it is by now, or none.
    fn show(&mut self, cx: &mut Context<Self>) {
        let count = self.known.wanted.len();
        // Not from under the pointer.
        if !self.shows.is_there(count) && !self.is_open {
            (self.item, self.said) = (None, None);
        } else if self.item.is_none() {
            self.item = (self.make)();
        }
        self.read(cx);
        let Some(item) = &mut self.item else { return };
        let says = (item_symbol(count), figures(&self.known, self.shows));
        if self.said.as_ref() != Some(&says) {
            let (symbol, figures) = &says;
            item.say(symbol, figures, &item_tip(NAME, figures), &item_label(NAME, figures));
            self.said = Some(says);
        }
        item.set_menu(item_menu(&self.known, Instant::now()));
    }

    // The computer

    /// Reads it for as long as somebody sees that.
    fn read(&mut self, cx: &mut Context<Self>) {
        let is_there = self.item.is_some();
        if is_there && (self.is_open || self.shows.reads_meters()) {
            let every = match (self.known.cpu, self.is_open) {
                (None, _) => FIRST,
                (_, true) => LOOKED_AT,
                _ => GLANCED,
            };
            let demand = || Demand::of(&[Level::Meters]);
            match &mut self.want {
                Some((want, before)) if *before != every => {
                    want.change(demand(), every);
                    *before = every;
                }
                Some(_) => {}
                None => {
                    let want = self.readings.read(cx).sampler().want(demand(), every);
                    self.want = Some((want, every));
                }
            }
        } else if self.want.take().is_some() {
            // As it is now says nothing of the next time.
            (self.known.cpu, self.known.memory, self.known.pressure) = (None, None, None);
        }
        if !is_there || !(self.is_open || self.shows.disk) {
            if self.disk.take().is_some() {
                self.known.rooms.clear();
            }
        } else if self.disk.is_none() {
            self.disk = Some(self.reads_disk(cx));
        }
    }

    fn was_read(&mut self, cx: &mut Context<Self>) {
        // For somebody else, and not for this.
        if self.want.is_none() {
            return;
        }
        let latest = self.readings.read(cx).sampler().latest();
        let Some(meters) = latest.as_ref().and_then(|it| it.meters.as_ref()) else { return };
        self.known.cpu = meters.cpu().or(self.known.cpu);
        self.known.memory = Some((meters.used(), meters.counters.memory));
        self.known.pressure = match meters.counters.pressure {
            Some(Pressure::Warning) => Some("warning"),
            Some(Pressure::Critical) => Some("critical"),
            Some(Pressure::Normal) | None => None,
        };
        self.show(cx);
    }

    fn reads_disk(&self, cx: &Context<Self>) -> Task<()> {
        let home = self.home.clone();
        cx.spawn(async move |this, cx| {
            loop {
                let home = home.clone();
                let volume = cx.background_executor().spawn(async move { Computer.volume(&home) });
                let volume = volume.await;
                let shown = this.update(cx, |this, cx| {
                    let room = volume.ok().map(|it| Room {
                        name: it.name.unwrap_or_else(|| "Your disk".into()),
                        free: it.space.available,
                        total: it.space.total,
                        is_low: this.line.level(it.space.available) != Left::Enough,
                    });
                    this.known.rooms = room.into_iter().collect();
                    this.show(cx);
                });
                if shown.is_err() {
                    return;
                }
                cx.background_executor().timer(DISK).await;
            }
        })
    }

    // What the person does with it

    fn hears(&mut self, heard: Heard, cx: &mut Context<Self>) {
        match heard {
            Heard::Opened => {
                self.is_open = true;
                self.show(cx);
            }
            Heard::Closed => {
                self.is_open = false;
                self.show(cx);
            }
            Heard::Picked(does) => cx.defer(move |cx| match does {
                Does::GoTo(tab) => go_to_tab(tab, cx),
                Does::Inbox => open_inbox(cx),
                Does::NewWindow => {
                    cx.activate(true);
                    cx.dispatch_action(&NewWindow);
                }
            }),
        }
    }
}

/// In the window that was in front, with the keyboard.
fn open_inbox(cx: &mut App) {
    cx.activate(true);
    let front = cx.active_window().and_then(|it| it.downcast::<Workspace>());
    let Some(front) = front.or_else(|| windows(cx).pop()) else { return };
    let _ = front.update(cx, |it, window, cx| {
        window.activate_window();
        let is_there = it.shown_aside().is_some_and(|it| it.about().id == INBOX.id);
        // Its key would put it away where it has the keyboard already.
        if is_there {
            let focus = it.shown_aside().map(|it| it.focus_handle(cx));
            focus.into_iter().for_each(|it| window.focus(&it, cx));
        } else {
            it.show_panel(INBOX.id, window, cx);
        }
    });
}

fn line(row: &Row) -> MenuItem {
    match row.does {
        Some(Does::GoTo(tab)) => MenuItem::action(row.title.clone(), GoToTab(tab)),
        Some(Does::Inbox) => MenuItem::action(row.title.clone(), ShowPanel(INBOX.id)),
        Some(Does::NewWindow) => MenuItem::action(row.title.clone(), NewWindow),
        None => MenuItem::action(row.title.clone(), Says).disabled(true),
    }
}

#[cfg(test)]
mod tests;
