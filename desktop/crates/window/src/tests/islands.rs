//! The islands in the strip: chips pressed, dragged and renamed, what stands
//! under them, and the keys.

use gpui::{Bounds, Pixels, TestAppContext, point, px};
use overterm_layout::{GroupId, TabId};

use super::support::Stage;
use crate::strip::Part;

/// The key of ours on this system.
fn key(mac: &'static str, other: &'static str) -> &'static str {
    if cfg!(target_os = "macos") { mac } else { other }
}

impl Stage {
    pub fn island(&mut self, tabs: &[TabId], name: &str) -> GroupId {
        self.update(|it, window, cx| {
            let id = it.tabs.add_to_new_group(tabs, Some(name.into()), None).unwrap();
            it.settle(window, cx);
            id
        })
    }

    pub fn chip(&mut self, island: GroupId) -> Bounds<Pixels> {
        self.read(|it, _| it.places.get(Part::Group(island))).expect("a chip that is drawn")
    }

    /// The islands and what is in them, as they lie in the strip.
    pub fn strip(&mut self) -> Vec<String> {
        self.read(|it, _| {
            let sections = it.tabs.sections().into_iter().map(|section| {
                let titles = section.tabs.iter().filter_map(|id| it.tabs.get(*id));
                let titles = titles.map(|it| it.title().to_owned()).collect::<Vec<_>>().join(" ");
                match section.group.and_then(|id| it.tabs.group(id)) {
                    Some(group) => format!("{}: {titles}", group.name),
                    None => titles,
                }
            });
            sections.collect()
        })
    }

    pub fn is_drawn(&mut self, tab: TabId) -> bool {
        self.read(|it, _| it.tabs.is_drawn(tab))
    }

    /// And isn't scrolled out of the strip either.
    pub fn is_seen(&mut self, tab: TabId) -> bool {
        self.is_drawn(tab) && {
            let name = self.name_of(tab);
            self.read(|it, cx| it.strip.read(cx).seen().contains(&name))
        }
    }

    fn drag(&mut self, from: gpui::Point<Pixels>, to: gpui::Point<Pixels>) {
        self.press(from, 1);
        for step in 1_u8..=12 {
            let part = f32::from(step) / 12.0;
            self.move_to(point(from.x + (to.x - from.x) * part, from.y));
        }
    }
}

#[gpui::test]
fn a_chip_folds_and_is_renamed(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 4);
    let ids = stage.ids();
    let shop = stage.island(&ids[..2], "shop");
    assert_eq!(stage.strip(), ["shop: tab 1 tab 2", "tab 3 tab 4"]);
    let at = stage.chip(shop).center();
    stage.press(at, 1);
    assert!(stage.is_drawn(ids[0]), "it may be a drag yet");
    stage.release(at, 1);
    assert!(!stage.is_drawn(ids[0]));
    assert_eq!(stage.selected(), "tab 4");
    stage.click(at);
    assert!(stage.is_drawn(ids[0]));
    // Two presses are a rename, and leave it as it was.
    stage.click(at);
    stage.press(at, 2);
    stage.release(at, 2);
    assert!(stage.is_drawn(ids[0]));
    stage.cx.simulate_input("store");
    stage.cx.simulate_keystrokes("enter");
    assert_eq!(stage.strip()[0], "store: tab 1 tab 2");
    // One typed over and left is as it was.
    stage.update(|it, window, cx| it.begin_rename(shop, window, cx));
    stage.cx.simulate_input("no");
    stage.cx.simulate_keystrokes("escape");
    assert_eq!(stage.strip()[0], "store: tab 1 tab 2");
}

#[gpui::test]
fn a_new_island_asks_what_it_is_called(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 3);
    let ids = stage.ids();
    stage.feed(ids[2], "\x1b]7;file://localhost/work/shop\x07");
    stage.cx.simulate_keystrokes(key("ctrl-cmd-n", "ctrl-shift-g n"));
    assert_eq!(stage.read(|it, _| it.tabs.groups().len()), 1);
    let group = stage.read(|it, _| it.tabs.groups()[0].id);
    assert!(stage.read(|it, _| it.under.is_some() && it.name_of(group).is_some()));
    stage.cx.simulate_input("mine");
    // Tab goes from the name to what is under it, and through that.
    stage.cx.simulate_keystrokes("tab");
    assert_eq!(stage.strip()[1], "mine: tab 3");
    assert!(stage.read(|it, _| it.under.is_some()));
    let color = |stage: &mut Stage| stage.read(|it, _| it.tabs.groups()[0].color);
    let was = color(&mut stage);
    stage.push("tab space");
    let is = color(&mut stage);
    assert_ne!(is, was);
    stage.push("shift-tab space");
    assert_ne!(color(&mut stage), is);
    stage.cx.simulate_keystrokes("escape");
    assert!(stage.read(|it, _| it.under.is_none()));
    // The keyboard is the tab's again.
    stage.cx.simulate_input("x");
    let pane = stage.pane(ids[2]);
    assert!(stage.cx.update(|_, cx| pane.read(cx).written().ends_with(b"x")));
}

#[gpui::test]
fn marked_tabs_become_an_island_together(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 4);
    let ids = stage.ids();
    stage.update(|it, _, cx| {
        for id in [ids[0], ids[3]] {
            it.tabs.toggle_mark(id);
        }
        cx.notify();
    });
    stage.cx.simulate_keystrokes(key("ctrl-cmd-n", "ctrl-shift-g n"));
    stage.cx.simulate_keystrokes("enter escape");
    assert_eq!(stage.titles(), ["tab 1", "tab 4", "tab 2", "tab 3"]);
    assert_eq!(stage.read(|it, _| it.tabs.groups().len()), 1);
}

#[gpui::test]
fn a_tab_is_dragged_into_an_island_and_out(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 4);
    let ids = stage.ids();
    stage.island(&ids[..2], "shop");
    let from = stage.name_of(ids[3]);
    let over = stage.name_of(ids[1]);
    stage.drag(from, over);
    // As it is over it, not once it is let go.
    assert_eq!(stage.strip(), ["shop: tab 1 tab 4 tab 2", "tab 3"]);
    stage.release(over, 1);
    assert_eq!(stage.strip(), ["shop: tab 1 tab 4 tab 2", "tab 3"]);
    let from = stage.name_of(ids[3]);
    let out = stage.place(ids[2]).right() + px(60.0);
    stage.drag(from, point(out, from.y));
    stage.release(point(out, from.y), 1);
    assert_eq!(stage.strip(), ["shop: tab 1 tab 2", "tab 3 tab 4"]);
}

#[gpui::test]
fn a_chip_takes_its_island_along(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 4);
    let ids = stage.ids();
    let shop = stage.island(&ids[..2], "shop");
    let from = stage.chip(shop).center();
    let to = stage.place(ids[3]).right() + px(40.0);
    stage.drag(from, point(to, from.y));
    stage.release(point(to, from.y), 1);
    assert_eq!(stage.strip(), ["tab 3 tab 4", "shop: tab 1 tab 2"]);
    // A drag is no press: it isn't folded.
    assert!(stage.is_drawn(ids[0]));
    assert_eq!(stage.selected(), "tab 4");
}

/// With one island for a strip nothing says where a new tab belongs, so it is
/// asked, once.
#[gpui::test]
fn a_tab_is_asked_where_it_belongs(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    let ids = stage.ids();
    let shop = stage.island(&ids, "shop");
    let open = |stage: &mut Stage, name: &str| {
        let id = stage.update(|it, window, cx| it.new_tab(window, cx));
        stage.title(id, name);
        id
    };
    let asks = |stage: &mut Stage| stage.read(|it, _| it.under.is_some());
    let third = open(&mut stage, "tab 3");
    assert!(asks(&mut stage));
    // It is there already, and what is typed is its own.
    stage.cx.simulate_input("l");
    assert!(!asks(&mut stage));
    let pane = stage.pane(third);
    assert!(stage.cx.update(|_, cx| pane.read(cx).written().ends_with(b"l")));
    assert_eq!(stage.strip(), ["shop: tab 1 tab 2", "tab 3"]);
    stage.close(third);
    stage.answer("Close Tab");
    // That was no answer; Esc is one.
    let third = open(&mut stage, "tab 3");
    assert!(asks(&mut stage));
    stage.cx.simulate_keystrokes("escape");
    assert_eq!(stage.strip(), ["shop: tab 1 tab 2", "tab 3"]);
    assert_eq!(stage.read(|it, _| it.tabs.group(shop).unwrap().takes_new_tabs), Some(false));
    stage.close(third);
    stage.answer("Close Tab");
    open(&mut stage, "tab 3");
    assert!(!asks(&mut stage));
    // And yes is the other one.
    stage.update(|it, _, _| it.tabs.group_mut(shop).unwrap().takes_new_tabs = None);
    let third = stage.ids()[2];
    stage.close(third);
    stage.answer("Close Tab");
    open(&mut stage, "tab 3");
    stage.update(|it, window, cx| it.belongs(true, window, cx));
    assert_eq!(stage.strip(), ["shop: tab 1 tab 2 tab 3"]);
    open(&mut stage, "tab 4");
    assert_eq!(stage.strip(), ["shop: tab 1 tab 2 tab 3 tab 4"]);
}

#[gpui::test]
fn an_island_alone_and_all_of_them_again(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 4);
    let ids = stage.ids();
    stage.island(&ids[2..], "shop");
    let focus = key("ctrl-cmd-f", "ctrl-shift-g f");
    stage.cx.simulate_keystrokes(focus);
    assert!(!stage.is_drawn(ids[0]) && stage.is_drawn(ids[2]));
    // Its news is held, but not a question.
    let wants = |stage: &mut Stage| {
        stage.read(|it, _| it.tabs.iter().filter(|tab| it.tabs.is_held(tab)).count())
    };
    stage.feed(ids[0], "\x1b]9;4;2;0\x07");
    assert_eq!(wants(&mut stage), 1);
    stage.feed(ids[1], "\x1b]9;Which one?\x07");
    assert_eq!(wants(&mut stage), 1);
    stage.cx.simulate_keystrokes(focus);
    assert!(stage.is_drawn(ids[0]));
    assert_eq!(wants(&mut stage), 0);
}

#[gpui::test]
fn an_island_goes_on_the_shelf_and_back(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 3);
    let ids = stage.ids();
    stage.island(&ids[1..], "shop");
    stage.cx.simulate_keystrokes(key("ctrl-cmd-s", "ctrl-shift-g s"));
    assert_eq!(stage.selected(), "tab 1");
    assert_eq!(stage.titles().len(), 3);
    stage.update(|it, window, cx| it.new_menu(point(px(500.0), px(40.0)), window, cx));
    let line = stage.menu().into_iter().find(|it| it.starts_with("Restore")).unwrap();
    assert_eq!(line, "Restore “shop”");
    stage.cx.simulate_keystrokes("escape");
    // The chip at the strip's end has the same, and is gone with the last.
    let width = stage.cx.update(|window, _| window.viewport_size().width);
    let own = if cfg!(windows) { 138.0 } else { 0.0 };
    let chip = point(width - px(own + 24.0), px(26.0));
    stage.click(chip);
    assert_eq!(stage.menu(), ["Restore “shop”"]);
    let said = stage.read(|it, cx| it.menu().unwrap().read(cx).keys());
    assert!(said[0].as_ref().unwrap().starts_with("2 tabs · all idle · "), "{said:?}");
    stage.choose(&line);
    assert!(stage.is_drawn(ids[2]));
    stage.click(chip);
    assert_eq!(stage.menu()[0], "New Tab");
    stage.cx.simulate_keystrokes("escape");
    // The only one there is, on the shelf: a window has a tab.
    let rest = stage.ids()[0];
    stage.close(rest);
    stage.answer("Close Tab");
    assert_eq!(stage.titles().len(), 2);
    stage.cx.simulate_keystrokes(key("ctrl-cmd-s", "ctrl-shift-g s"));
    assert_eq!(stage.titles().len(), 3);
    assert_eq!(stage.read(|it, _| it.tabs.strip().len()), 1);
}

#[gpui::test]
fn a_line_for_every_tab_of_an_island(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 4);
    let ids = stage.ids();
    stage.island(&ids[1..], "shop");
    let written = |stage: &mut Stage, id| {
        let pane = stage.pane(id);
        let bytes = stage.cx.update(|_, cx| pane.read(cx).written());
        String::from_utf8(bytes).unwrap()
    };
    // Return would answer for it.
    stage.feed(ids[2], "\x1b]9;Which one?\x07");
    stage.cx.simulate_keystrokes(key("ctrl-cmd-b", "ctrl-shift-g b"));
    stage.cx.simulate_input("make test");
    stage.cx.simulate_keystrokes("enter");
    assert!(written(&mut stage, ids[1]).ends_with("make test\r"));
    assert!(written(&mut stage, ids[3]).ends_with("make test\r"));
    assert!(!written(&mut stage, ids[2]).contains("make"));
    assert!(!written(&mut stage, ids[0]).contains("make"));
    // It stays for the next one, until Esc.
    stage.cx.simulate_input("ls");
    stage.cx.simulate_keystrokes("enter escape");
    assert!(written(&mut stage, ids[3]).ends_with("make test\rls\r"));
    stage.cx.simulate_input("x");
    assert!(written(&mut stage, ids[3]).ends_with("ls\rx"));
}

#[gpui::test]
fn islands_by_their_number(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 4);
    let ids = stage.ids();
    stage.island(&ids[..1], "one");
    let two = stage.island(&ids[2..], "two");
    stage.update(|it, window, cx| it.fold(two, window, cx));
    stage.cx.simulate_keystrokes(key("ctrl-cmd-1", "ctrl-shift-g 1"));
    assert_eq!(stage.selected(), "tab 1");
    stage.cx.simulate_keystrokes(key("ctrl-cmd-2", "ctrl-shift-g 2"));
    assert_eq!(stage.selected(), "tab 3");
    assert!(stage.is_drawn(ids[3]), "it opens for whoever goes there");
    stage.cx.simulate_keystrokes(key("ctrl-cmd-3", "ctrl-shift-g 3"));
    assert_eq!(stage.selected(), "tab 3");
}

/// The first of two keys that wasn't meant is nobody's, and nor is Esc then.
#[cfg(not(target_os = "macos"))]
#[gpui::test]
fn a_leading_key_is_taken_back(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 1);
    let pane = stage.ids()[0];
    let pane = stage.pane(pane);
    let wait = |stage: &mut Stage, time: u64| {
        stage.cx.executor().advance_clock(std::time::Duration::from_millis(time));
        stage.cx.run_until_parked();
    };
    stage.cx.simulate_keystrokes("ctrl-shift-g");
    wait(&mut stage, 400);
    assert_eq!(stage.cx.debug_bounds("leads"), None, "nobody has to think yet");
    wait(&mut stage, 200);
    assert!(stage.cx.debug_bounds("leads").is_some(), "what may follow isn't said");
    stage.cx.simulate_keystrokes("escape");
    stage.cx.run_until_parked();
    assert_eq!(stage.cx.debug_bounds("leads"), None);
    assert_eq!(stage.cx.update(|_, cx| pane.read(cx).written()), b"");
    // The next one is the program's again.
    stage.cx.simulate_keystrokes("escape");
    assert_eq!(stage.cx.update(|_, cx| pane.read(cx).written()), b"\x1b");
}

#[gpui::test]
fn what_an_islands_menu_offers(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 3);
    let ids = stage.ids();
    let shop = stage.island(&ids[1..], "shop");
    let at = stage.chip(shop).center();
    stage.update(|it, window, cx| it.part_menu(shop.into(), at, window, cx));
    let offered = [
        "Rename Group…",
        "Group Settings…",
        "Color",
        "Restore on Launch",
        "-",
        "Collapse Group",
        "New Tab in Group",
        "Broadcast Input to Group…",
        "Close Idle Tabs (2)",
        "-",
        "Focus on This Group",
        "Stash Group",
        "-",
        "Move Group to New Window",
        "Ungroup",
        "Close Group (2 tabs)",
    ];
    assert_eq!(stage.menu(), offered);
    stage.choose("New Tab in Group");
    let new = stage.ids()[3];
    stage.title(new, "tab 4");
    assert_eq!(stage.strip(), ["tab 1", "shop: tab 2 tab 3 tab 4"]);
    stage.update(|it, window, cx| it.part_menu(shop.into(), at, window, cx));
    stage.choose("Ungroup");
    assert_eq!(stage.strip(), ["tab 1 tab 2 tab 3 tab 4"]);
}

#[gpui::test]
fn what_a_tabs_menu_offers_of_islands(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 3);
    let ids = stage.ids();
    stage.island(&ids[..1], "shop");
    let at = stage.place(ids[2]).center();
    stage.update(|it, window, cx| it.tab_menu(ids[2], at, window, cx));
    assert!(stage.menu().contains(&"Add Tab to New Group".into()));
    assert!(stage.menu().contains(&"Add Tab to Group".into()));
    stage.update(|it, window, cx| {
        it.tabs.toggle_mark(ids[1]);
        it.tabs.toggle_mark(ids[2]);
        it.tab_menu(ids[2], at, window, cx);
    });
    assert!(stage.menu().contains(&"Add 2 Tabs to New Group".into()));
    // Another than the marked ones is meant alone.
    stage.update(|it, window, cx| it.tab_menu(ids[0], at, window, cx));
    assert!(stage.menu().contains(&"Add Tab to New Group".into()));
    stage.choose("Remove from shop");
    assert_eq!(stage.strip(), ["tab 1 tab 2 tab 3"]);
}

#[gpui::test]
fn the_switcher_finds_an_island_and_a_tab(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 4);
    let ids = stage.ids();
    let shop = stage.island(&ids[..2], "shop");
    stage.island(&ids[2..3], "site");
    let open = key("ctrl-cmd-g", "ctrl-shift-g g");
    let is_open = |stage: &mut Stage| stage.read(|it, _| it.switcher.is_some());
    stage.cx.simulate_keystrokes(open);
    assert!(is_open(&mut stage));
    // The same key puts it away, and so does Esc.
    stage.cx.simulate_keystrokes(open);
    assert!(!is_open(&mut stage));
    stage.cx.simulate_keystrokes(open);
    stage.cx.simulate_input("si");
    stage.cx.simulate_keystrokes("escape");
    assert!(is_open(&mut stage), "it empties what was typed first");
    stage.cx.simulate_keystrokes("escape");
    assert!(!is_open(&mut stage));
    // To an island, by its letters.
    stage.cx.simulate_keystrokes(open);
    stage.cx.simulate_input("site");
    stage.cx.simulate_keystrokes("enter");
    assert_eq!(stage.selected(), "tab 3");
    // It begins where you are; up from there, and into its tabs.
    stage.cx.simulate_keystrokes(open);
    stage.cx.simulate_keystrokes("up up right down down enter");
    assert_eq!(stage.selected(), "tab 2");
    // One from the shelf comes back.
    stage.update(|it, window, cx| it.stash(shop, window, cx));
    assert_eq!(stage.selected(), "tab 3");
    stage.cx.simulate_keystrokes(open);
    stage.cx.simulate_input("shop");
    stage.cx.simulate_keystrokes("enter");
    assert_eq!(stage.selected(), "tab 1");
    // And the tab in front goes elsewhere with it.
    stage.update(|it, window, cx| it.go_to(ids[3], window, cx));
    stage.cx.simulate_keystrokes(open);
    stage.cx.simulate_input("site");
    stage.cx.simulate_keystrokes("alt-enter");
    assert_eq!(stage.strip()[1], "site: tab 3 tab 4");
    assert_eq!(stage.selected(), "tab 4");
}

#[gpui::test]
fn without_islands_there_is_nothing_to_switch(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx, 2);
    stage.cx.simulate_keystrokes(key("ctrl-cmd-g", "ctrl-shift-g g"));
    assert!(stage.read(|it, _| it.switcher.is_none()));
}
