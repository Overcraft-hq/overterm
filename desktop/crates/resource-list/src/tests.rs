//! A page with a list of made-up things.

use std::time::Instant;

use gpui::{
    Entity, KeyDownEvent, Modifiers, MouseButton, ScrollDelta, ScrollEvent, TestAppContext,
    VisualTestContext, div, point, prelude::*, size,
};
use overterm_window::{MenuItem, Tone};

use super::*;

mod head;
#[cfg(any(target_os = "macos", target_os = "linux"))]
mod pictures;

pub fn theme(dark: bool) -> ChromeTheme {
    let (ground, text) = (Tone(0.086, 0.09, 0.102), Tone(0.922, 0.922, 0.941));
    if dark { ChromeTheme::of(ground, text) } else { ChromeTheme::of(Tone::WHITE, ground) }
}

#[derive(Clone, Default)]
pub struct Thing {
    pub name: &'static str,
    pub depth: usize,
    pub is_open: Option<bool>,
    pub is_heading: bool,
}

pub struct Things {
    pub listing: Listing<&'static str, &'static str>,
    pub rows: Vec<Thing>,
    pub theme: ChromeTheme,
    focus: FocusHandle,
    /// What the list told.
    said: Vec<String>,
}

fn thing(name: &'static str, depth: usize) -> Thing {
    Thing { name, depth, ..Thing::default() }
}

impl Thing {
    /// Of the headings, those that fold.
    fn can_be_chosen(&self) -> bool {
        !self.is_heading || self.is_open.is_some()
    }
}

impl Things {
    pub fn new(cx: &mut Context<Self>) -> Self {
        let mut listing = Listing::new(vec![
            Column::new("name", "Name", 200.0).least(100.0),
            Column::new("cpu", "CPU", 60.0).number().help("Of one core"),
            Column::new("state", "State", 80.0).unsorted(),
            Column::new("path", "Path", 260.0),
        ]);
        listing.has_folds = true;
        let is_open = Some(true);
        let rows = vec![
            Thing { is_heading: true, ..thing("web", 0) },
            Thing { is_open, ..thing("npm", 0) },
            thing("node", 1),
            thing("esbuild", 1),
            Thing { is_heading: true, ..thing("others", 0) },
            thing("postgres", 0),
            thing("redis", 0),
        ];
        Self { listing, rows, theme: theme(true), focus: cx.focus_handle(), said: Vec::new() }
    }

    fn chosen(&self) -> Vec<&'static str> {
        chosen_names(self)
    }
}

impl Lists for Things {
    type Name = &'static str;
    type Column = &'static str;

    fn listing(&self) -> &Listing<&'static str, &'static str> {
        &self.listing
    }
    fn listing_mut(&mut self) -> &mut Listing<&'static str, &'static str> {
        &mut self.listing
    }
    fn theme(&self) -> &ChromeTheme {
        &self.theme
    }
    fn focus(&self) -> &FocusHandle {
        &self.focus
    }
    fn count(&self) -> usize {
        self.rows.len()
    }
    fn name(&self, at: usize) -> Option<&'static str> {
        self.rows.get(at).filter(|it| it.can_be_chosen()).map(|it| it.name)
    }
    fn place(&self, name: &&'static str) -> Option<usize> {
        self.rows.iter().position(|it| it.name == *name && it.can_be_chosen())
    }
    fn look(&self, at: usize, _: &Context<Self>) -> Look {
        let row = &self.rows[at];
        let across = row
            .is_heading
            .then(|| div().h_full().flex().items_center().child(row.name).into_any_element());
        let (depth, is_open, spoken) = (row.depth, row.is_open, row.name.into());
        let is_dim = row.name == "redis";
        Look { depth, is_open, is_dim, spoken, across, ..Look::default() }
    }
    fn cell(&self, at: usize, column: &&'static str, _: &Context<Self>) -> Cell {
        let name = self.rows[at].name;
        match *column {
            "name" => Cell::words(name).color(self.theme.text),
            "cpu" => Cell::words(format!("{}.5", at * 7)),
            "state" => Cell::words("runs").icon(Icon::DONE).color(self.theme.green_text),
            _ => Cell::words(format!("/work/shop/node_modules/.bin/{name}")).help("Where it is"),
        }
    }

    fn sorted(&mut self, _: &mut Window, _: &mut Context<Self>) {
        let sort = self.listing.sort.unwrap();
        self.said.push(format!("sort {} {}", sort.column, sort.is_descending));
    }
    fn chose(&mut self, _: &mut Window, _: &mut Context<Self>) {
        self.said.push("chose".into());
    }
    fn pressed(&mut self, at: usize, _: &mut Window, _: &mut Context<Self>) {
        self.said.push(format!("press {}", self.rows[at].name));
    }
    fn opened(&mut self, at: usize, _: &mut Window, _: &mut Context<Self>) {
        self.said.push(format!("open {}", self.rows[at].name));
    }
    fn peeked(&mut self, at: usize, _: &mut Window, _: &mut Context<Self>) {
        self.said.push(format!("peek {}", self.rows[at].name));
    }
    fn folded(&mut self, at: usize, is_open: bool, _: &mut Context<Self>) {
        self.rows[at].is_open = Some(is_open);
        self.said.push(format!("fold {} {is_open}", self.rows[at].name));
    }
    fn arranged(&mut self, _: &mut Context<Self>) {
        self.said.push("arranged".into());
    }
    fn menu(&self, chosen: &[&'static str], _: &Context<Self>) -> Vec<Entry> {
        vec![MenuItem::new(format!("Stop {}", chosen.join(" ")), |_, _| {}).into()]
    }
    fn open_menu(
        &mut self,
        entries: Vec<Entry>,
        at: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) {
        self.said.push(format!("menu {} at {:?}", entries.len(), at.y));
    }
}

impl Render for Things {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let empty = div().child("Nothing here.").into_any_element();
        let list = list(self, "things", Some(empty), window, cx);
        div()
            .size_full()
            .track_focus(&self.focus)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                if !key(this, event, window, cx) {
                    this.said.push(format!("left {}", typed(event).unwrap_or("nothing")));
                }
            }))
            .child(list)
    }
}

fn open(cx: &mut TestAppContext) -> (Entity<Things>, &mut VisualTestContext) {
    let (page, cx) = cx.add_window_view(|_, cx| Things::new(cx));
    cx.simulate_resize(size(px(700.0), px(300.0)));
    page.update_in(cx, |it, window, cx| window.focus(&it.focus, cx));
    cx.run_until_parked();
    (page, cx)
}

fn said(page: &Entity<Things>, cx: &mut VisualTestContext) -> Vec<String> {
    page.update(cx, |it, _| std::mem::take(&mut it.said))
}

fn chosen(page: &Entity<Things>, cx: &mut VisualTestContext) -> Vec<&'static str> {
    page.read_with(cx, |it, _| it.chosen())
}

/// In the middle of a row, in the first column.
fn on(at: usize) -> Point<Pixels> {
    point(px(120.0), px(24.0) + ROW * (at as f32 + 0.5))
}

#[gpui::test]
fn the_keys_go_over_what_can_be_chosen(cx: &mut TestAppContext) {
    let (page, cx) = open(cx);
    let mut after = |keys: &str| {
        cx.simulate_keystrokes(keys);
        chosen(&page, cx)
    };
    assert_eq!(after("down"), ["npm"]);
    assert_eq!(after("down down down"), ["postgres"], "a heading isn't chosen");
    assert_eq!(after("up"), ["esbuild"]);
    assert_eq!(after("shift-down"), ["esbuild", "postgres"]);
    assert_eq!(after("shift-up shift-up"), ["node", "esbuild"]);
    assert_eq!(after("end"), ["redis"]);
    assert_eq!(after("home"), ["npm"]);
    assert_eq!(after("up"), ["npm"]);
    assert_eq!(after("pagedown"), ["redis"]);
    let all = if cfg!(target_os = "macos") { "cmd-a" } else { "ctrl-a" };
    assert_eq!(after(all).len(), 5);
}

#[gpui::test]
fn the_keys_open_and_fold(cx: &mut TestAppContext) {
    let (page, cx) = open(cx);
    cx.simulate_keystrokes("down right");
    assert_eq!(chosen(&page, cx), ["node"]);
    cx.simulate_keystrokes("left");
    assert_eq!(chosen(&page, cx), ["npm"], "up to what it is under");
    said(&page, cx);
    cx.simulate_keystrokes("left right enter space");
    assert_eq!(said(&page, cx), ["fold npm false", "fold npm true", "open npm", "peek npm"]);
    // The menu is below the row, and nothing moves while it is there.
    cx.simulate_keystrokes("m");
    assert_eq!(said(&page, cx), ["menu 1 at 76px"]);
    // The rest is the page's.
    cx.simulate_keystrokes("k shift-g escape ctrl-x");
    assert_eq!(said(&page, cx), ["left k", "left G", "left nothing", "left nothing"]);
}

/// A heading that folds is reached by the keys, and all of it is its switch.
#[gpui::test]
fn a_heading_that_folds(cx: &mut TestAppContext) {
    let (page, cx) = open(cx);
    page.update(cx, |it, cx| {
        it.rows[0].is_open = Some(true);
        cx.notify();
    });
    cx.simulate_keystrokes("down left");
    assert_eq!(chosen(&page, cx), ["web"]);
    said(&page, cx);
    let press = |held, cx: &mut VisualTestContext| {
        cx.simulate_click(on(0), held);
        said(&page, cx).into_iter().filter(|it| it != "chose").collect::<Vec<_>>()
    };
    assert_eq!(press(Modifiers::none(), cx), ["fold web true"]);
    assert_eq!(press(Modifiers::shift(), cx), Vec::<String>::new(), "only chosen");
    assert_eq!(chosen(&page, cx), ["web"]);
}

/// What was chosen has ended: the keys go on from where it was.
#[gpui::test]
fn a_row_that_is_gone_leaves_its_place(cx: &mut TestAppContext) {
    let (page, cx) = open(cx);
    cx.simulate_keystrokes("down down");
    page.update(cx, |it, cx| {
        it.rows.remove(2);
        let there: Vec<_> = it.rows.iter().map(|it| it.name).collect();
        assert!(it.listing.chosen.keep(|name| there.contains(name)));
        cx.notify();
    });
    cx.simulate_keystrokes("down");
    assert_eq!(chosen(&page, cx), ["esbuild"]);
    page.update(cx, |it, cx| {
        it.rows.clear();
        it.listing.chosen.clear();
        cx.notify();
    });
    cx.simulate_keystrokes("down end pageup m");
    assert!(chosen(&page, cx).is_empty());
}

#[gpui::test]
fn the_pointer_chooses(cx: &mut TestAppContext) {
    let (page, cx) = open(cx);
    cx.simulate_click(on(2), Modifiers::none());
    assert_eq!(chosen(&page, cx), ["node"]);
    cx.simulate_click(on(5), Modifiers::shift());
    assert_eq!(chosen(&page, cx), ["node", "esbuild", "postgres"]);
    let with = cx.update(|_, cx| Modifiers::secondary_key(cx));
    cx.simulate_click(on(3), with);
    assert_eq!(chosen(&page, cx), ["node", "postgres"]);
    // On one of them, the menu is about all; on another, about that one.
    said(&page, cx);
    cx.simulate_mouse_down(on(5), MouseButton::Right, Modifiers::none());
    assert_eq!((chosen(&page, cx).len(), said(&page, cx).len()), (2, 1));
    cx.simulate_mouse_down(on(6), MouseButton::Right, Modifiers::none());
    assert_eq!(chosen(&page, cx), ["redis"]);
    // Neither a heading nor what is below the rows.
    cx.simulate_click(on(0), Modifiers::none());
    assert_eq!(chosen(&page, cx), ["redis"]);
    cx.simulate_click(on(9), Modifiers::none());
    assert!(chosen(&page, cx).is_empty());
    said(&page, cx);
    cx.simulate_click(point(px(20.0), on(1).y), Modifiers::none());
    assert_eq!(said(&page, cx), ["fold npm false"]);
}

/// Told apart from what else chooses a row.
#[gpui::test]
fn one_plain_press_is_told(cx: &mut TestAppContext) {
    let (page, cx) = open(cx);
    said(&page, cx);
    cx.simulate_click(on(2), Modifiers::none());
    let name = page.read_with(cx, |it, _| it.rows[2].name);
    assert_eq!(said(&page, cx), ["chose".to_owned(), format!("press {name}")]);
    cx.simulate_keystrokes("down up");
    cx.simulate_click(on(3), Modifiers::shift());
    let secondary = cx.update(|_, cx| Modifiers::secondary_key(cx));
    cx.simulate_click(on(3), secondary);
    cx.simulate_mouse_down(on(2), MouseButton::Right, Modifiers::none());
    cx.simulate_mouse_up(on(2), MouseButton::Right, Modifiers::none());
    assert!(said(&page, cx).iter().all(|it| !it.starts_with("press")));
}

#[gpui::test]
fn a_press_holds_the_order(cx: &mut TestAppContext) {
    let (page, cx) = open(cx);
    let ends = |cx: &mut VisualTestContext| {
        page.read_with(cx, |it, _| {
            (it.listing.hold.holds(Instant::now()), it.listing.hold.ends().is_some())
        })
    };
    assert_eq!(ends(cx), (false, false));
    cx.simulate_mouse_move(on(2), None, Modifiers::none());
    assert_eq!(ends(cx), (true, true));
    cx.simulate_mouse_down(on(2), MouseButton::Left, Modifiers::none());
    assert_eq!(ends(cx), (true, false));
    cx.simulate_mouse_up(on(2), MouseButton::Left, Modifiers::none());
    assert_eq!(ends(cx), (true, true));
    // Let go of elsewhere.
    cx.simulate_mouse_down(on(2), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_up(point(px(300.0), px(5.0)), MouseButton::Left, Modifiers::none());
    assert_eq!(ends(cx), (false, false));
}

#[gpui::test]
fn a_title_sorts_and_its_side_widens(cx: &mut TestAppContext) {
    let (page, cx) = open(cx);
    // The first column takes what the others leave: 692 - 400.
    let cpu = px(4.0 + 292.0);
    let at = |x: f32| point(cpu + px(x), px(12.0));
    cx.simulate_click(at(30.0), Modifiers::none());
    cx.simulate_click(at(30.0), Modifiers::none());
    cx.simulate_click(point(px(50.0), px(12.0)), Modifiers::none());
    // One that doesn't sort.
    cx.simulate_click(at(90.0), Modifiers::none());
    assert_eq!(said(&page, cx), ["sort cpu true", "sort cpu false", "sort name false"]);
    let width =
        |cx: &mut VisualTestContext| page.read_with(cx, |it, _| it.listing.columns.width(&"cpu"));
    cx.simulate_mouse_down(at(58.0), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(at(98.0), MouseButton::Left, Modifiers::none());
    assert_eq!(width(cx), 100.0);
    cx.simulate_mouse_up(at(98.0), MouseButton::Left, Modifiers::none());
    cx.simulate_mouse_move(at(20.0), None, Modifiers::none());
    assert_eq!((width(cx), said(&page, cx)), (100.0, vec!["arranged".to_owned()]));
    cx.simulate_mouse_down(at(10.0), MouseButton::Right, Modifiers::none());
    // Three columns, a line and what puts them back.
    assert!(said(&page, cx)[0].starts_with("menu 5"));
}

#[gpui::test]
fn the_others_go_sideways(cx: &mut TestAppContext) {
    let (page, cx) = open(cx);
    let side = |cx: &mut VisualTestContext| {
        page.read_with(cx, |it, _| {
            let side = &it.listing.side;
            (side.x(), side.width().unwrap(), view::seen(it))
        })
    };
    assert_eq!(side(cx), (0.0, 400.0, 1..4));
    cx.simulate_resize(size(px(408.0), px(300.0)));
    cx.run_until_parked();
    // The name as wide as it was made, and the rest cut.
    assert_eq!(side(cx), (0.0, 200.0, 1..4));
    cx.simulate_keystrokes("down down right right");
    assert_eq!(side(cx).0, 120.0);
    cx.simulate_event(ScrollEvent {
        position: on(2),
        delta: ScrollDelta::Pixels(point(px(-500.0), px(3.0))),
        ..ScrollEvent::default()
    });
    assert_eq!(side(cx), (200.0, 200.0, 3..4));
    // Others in place of these.
    page.update(cx, |it, cx| {
        it.listing.sort = Some(Sort { column: "cpu", is_descending: true });
        it.listing
            .set_columns(vec![Column::new("name", "Name", 200.0), Column::new("age", "Age", 60.0)]);
        assert_eq!(it.listing.sort, None);
        cx.notify();
    });
    cx.run_until_parked();
    assert_eq!(side(cx), (0.0, 60.0, 1..2));
}

#[gpui::test]
fn only_what_is_seen_is_drawn(cx: &mut TestAppContext) {
    let (page, cx) = open(cx);
    page.update(cx, |it, cx| {
        it.rows = (0..10_000)
            .map(|at| thing(Box::leak(format!("row {at}").into_boxed_str()), 0))
            .collect();
        cx.notify();
    });
    cx.run_until_parked();
    cx.simulate_keystrokes("end");
    cx.run_until_parked();
    let seen = page.read_with(cx, |it, _| it.listing.seen(it.rows.len()));
    assert!(seen.end == 10_000 && seen.len() < 14, "{seen:?}");
    assert_eq!(chosen(&page, cx), ["row 9999"]);
}
