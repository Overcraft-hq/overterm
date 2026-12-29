use gpui::{TestAppContext, point, px};

use super::support::{BOARDS, Scripted, Stage};

fn stage(cx: &mut TestAppContext, tabs: usize) -> Stage {
    let host = Scripted::colored(true);
    host.boards.set(&BOARDS);
    let stage = Stage::with(host, cx, tabs);
    stage.host.told.borrow_mut().clear();
    stage
}

impl Stage {
    fn told(&mut self) -> Vec<String> {
        std::mem::take(&mut *self.host.told.borrow_mut())
    }

    fn shown(&mut self) -> Option<&'static str> {
        self.read(|it, _| it.shown_panel().map(|it| it.about().id))
    }

    fn icon(&mut self, id: &str) {
        self.update(|it, window, cx| it.press_icon(id, window, cx));
    }

    /// Who has the keyboard: a panel or a page by its id, else the tab.
    pub fn keyboard(&mut self) -> &'static str {
        let root = self.window.clone();
        self.cx.update(|window, cx| {
            let panels = root.read(cx).panels.iter();
            let mut has = panels.filter(|it| it.focus_handle(cx).is_focused(window));
            has.next().map_or("tab", |it| it.about().id)
        })
    }
}

fn keys(mac: &'static str, other: &'static str) -> &'static str {
    if cfg!(target_os = "macos") { mac } else { other }
}

/// Only a panel that is on screen hears of anything.
#[gpui::test]
fn a_panel_hears_only_while_it_shows(cx: &mut TestAppContext) {
    let mut stage = stage(cx, 0);
    assert_eq!(stage.shown(), Some("one"));
    stage.note("/work/shop/a.rs");
    assert_eq!(stage.told(), ["one shop a.rs"]);
    stage.icon("two");
    assert_eq!(stage.told(), ["one gone", "two shop a.rs", "two shown"]);
    // The same tab again is nothing new.
    stage.update(|it, window, cx| it.settle(window, cx));
    assert!(stage.told().is_empty());
    stage.icon("two");
    assert_eq!((stage.told(), stage.shown()), (vec!["two gone".into()], None));
    stage.note("/work/site/b.rs");
    assert!(stage.told().is_empty());
    stage.icon("one");
    assert_eq!(stage.told(), ["one site b.rs", "one shown"]);
    stage.update(|it, window, cx| it.toggle_sidebar(window, cx));
    assert_eq!(stage.told(), ["one gone"]);
}

#[gpui::test]
fn keys_show_a_panel_and_put_it_away(cx: &mut TestAppContext) {
    let mut stage = stage(cx, 1);
    let (two, sidebar) = (keys("alt-cmd-2", "ctrl-@"), keys("cmd-b", "ctrl-shift-b"));
    let focus = keys("ctrl-alt-cmd-1", "ctrl-shift-s");
    stage.cx.simulate_keystrokes(two);
    assert_eq!((stage.shown(), stage.keyboard()), (Some("two"), "two"));
    // From inside it goes, and the keyboard with it.
    stage.cx.simulate_keystrokes(two);
    assert_eq!((stage.shown(), stage.keyboard()), (None, "tab"));
    stage.cx.simulate_keystrokes(focus);
    assert_eq!((stage.shown(), stage.keyboard()), (Some("two"), "two"));
    stage.cx.simulate_keystrokes(focus);
    assert_eq!((stage.shown(), stage.keyboard()), (Some("two"), "tab"));
    // From elsewhere the panel's key only brings the keyboard.
    stage.cx.simulate_keystrokes(two);
    assert_eq!((stage.shown(), stage.keyboard()), (Some("two"), "two"));
    stage.cx.simulate_keystrokes(sidebar);
    assert_eq!((stage.shown(), stage.keyboard()), (None, "tab"));
    stage.cx.simulate_keystrokes(sidebar);
    assert_eq!((stage.shown(), stage.keyboard()), (Some("two"), "tab"));
}

/// A page lies over the tabs until one is chosen, be it the one behind it.
#[gpui::test]
fn a_page_over_the_tabs(cx: &mut TestAppContext) {
    let mut stage = stage(cx, 2);
    let key = keys("alt-cmd-3", "ctrl-#");
    let page = |stage: &mut Stage| stage.read(|it, _| it.page);
    stage.cx.simulate_keystrokes(key);
    assert_eq!((page(&mut stage), stage.keyboard()), (Some("page"), "page"));
    assert_eq!(stage.shown(), Some("one"));
    let tabs = stage.ids();
    // The tab behind it isn't seen, so its news stay.
    stage.feed(tabs[1], "\x1b]9;4;2;0\x07");
    let failed = stage.read(|it, _| it.tabs.get(tabs[1]).unwrap().activity.needs_attention());
    assert!(failed);
    stage.update(|it, window, cx| it.go_to(tabs[1], window, cx));
    assert_eq!((page(&mut stage), stage.keyboard()), (None, "tab"));
    stage.icon("page");
    assert_eq!(page(&mut stage), Some("page"));
    stage.note("/work/a.rs");
    assert_eq!(page(&mut stage), None);
    stage.icon("page");
    stage.icon("page");
    assert_eq!((page(&mut stage), stage.keyboard()), (None, "tab"));
}

/// A page's own command is heard whether it shows or not; and who leads somebody to
/// it finds it there, however often.
#[gpui::test]
fn a_page_is_asked_and_led_to(cx: &mut TestAppContext) {
    let mut stage = stage(cx, 1);
    let page = |stage: &mut Stage| stage.read(|it, _| it.page);
    stage.cx.simulate_keystrokes(keys("alt-cmd-4", "ctrl-$"));
    let told = stage.host.told.borrow().clone();
    assert!(told.contains(&"page does page.look".to_owned()), "{told:?}");
    assert_eq!(page(&mut stage), None);
    for _ in 0..2 {
        let view = stage.update(|it, window, cx| it.show_page("page", window, cx));
        assert!(view.is_some());
        assert_eq!((page(&mut stage), stage.keyboard()), (Some("page"), "page"));
    }
    // One beside the tabs is no page.
    assert!(stage.update(|it, window, cx| it.show_page("one", window, cx)).is_none());
    let panels: Vec<_> = BOARDS.iter().collect();
    for id in ["page.look", "page.page", "one.show"] {
        assert!(crate::has(id, &panels), "{id}");
    }
    assert!(!crate::has("page.show", &panels));
}

/// The gap between the sidebar and what is beside it is what widens it, and
/// the width is kept.
#[gpui::test]
fn the_edge_is_dragged(cx: &mut TestAppContext) {
    let mut stage = stage(cx, 1);
    let width = |stage: &mut Stage| stage.read(|it, _| it.sidebar.wanted);
    // The gap, the rail, the panel, and into the next gap.
    let edge = |width: f32| point(px(10.0 + 44.0 + width + 5.0), px(300.0));
    let before = width(&mut stage);
    stage.press(edge(before), 1);
    stage.cx.run_until_parked();
    stage.move_to(edge(300.0));
    stage.move_to(edge(320.0));
    stage.release(edge(320.0), 1);
    assert_eq!(width(&mut stage), 320.0);
    assert_eq!(stage.host.sidebar.borrow().wanted, 320.0);
    // Let go: it stays.
    stage.move_to(edge(400.0));
    assert_eq!(width(&mut stage), 320.0);
    stage.press(edge(320.0), 2);
    stage.release(edge(320.0), 2);
    assert_eq!(width(&mut stage), before);
}

#[gpui::test]
fn it_opens_as_it_was_left(cx: &mut TestAppContext) {
    let host = Scripted::colored(true);
    host.boards.set(&BOARDS);
    host.sidebar.borrow_mut().show("two");
    let mut stage = Stage::with(host, cx, 1);
    assert_eq!(stage.shown(), Some("two"));
    stage.icon("two");
    assert!(stage.host.sidebar.borrow().is_put_away);
    // Without a panel there is no sidebar, and nothing to show.
    let mut bare = Stage::new(cx, 1);
    bare.update(|it, window, cx| it.toggle_sidebar(window, cx));
    assert!(bare.read(|it, _| it.sidebar.is_open));
}

/// A scenario reads what a page and a panel draw under their own nodes, and
/// presses it there; what none of them has is nothing.
#[gpui::test]
fn a_scenario_reads_and_presses_what_a_page_draws(cx: &mut TestAppContext) {
    let mut stage = stage(cx, 0);
    stage.icon("page");
    stage.told();
    let view = stage.update(|it, window, cx| it.describe(window, cx));
    let page = view.find("page.page").expect("the page");
    assert!(page.children.iter().any(|it| it.id == "page.knob"), "{view}");
    assert!(
        view.find("panel.one").is_some_and(|it| it.children.iter().any(|it| it.id == "one.knob"))
    );
    let pressed = stage.update(|it, window, cx| it.press_node("page.knob", window, cx));
    assert_eq!((pressed, stage.told()), (Ok(()), vec!["page pressed".to_owned()]));
    let pressed = stage.update(|it, window, cx| it.press_node("two.knob", window, cx));
    assert_eq!(pressed, Err("nothing is two.knob".to_owned()));
}
