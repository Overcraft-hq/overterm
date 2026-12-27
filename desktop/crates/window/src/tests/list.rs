//! The tabs down a list.

use gpui::{Modifiers, TestAppContext};
use overterm_layout::TabId;

use super::support::{Scripted, Stage};
use crate::TAB_LIST;

fn stage(cx: &mut TestAppContext, tabs: usize) -> Stage {
    let host = Scripted::colored(true);
    host.boards.set(std::slice::from_ref(&TAB_LIST));
    let mut stage = Stage::with(host, cx, tabs);
    stage.update(|it, window, cx| it.show_panel(TAB_LIST.id, window, cx));
    stage
}

fn row(stage: &mut Stage, tab: TabId) -> gpui::Point<gpui::Pixels> {
    let name = format!("row {}", tab.number());
    // A name for life: a test ends.
    stage.cx.debug_bounds(String::leak(name)).expect("a row").center()
}

#[gpui::test]
fn a_row_goes_to_its_tab(cx: &mut TestAppContext) {
    let mut stage = stage(cx, 4);
    let ids = stage.ids();
    let shop = stage.island(&ids[..2], "shop");
    stage.update(|it, window, cx| it.fold(shop, window, cx));
    // A folded island is whole here, and opens for whoever goes to its tab.
    let at = row(&mut stage, ids[1]);
    stage.cx.simulate_click(at, Modifiers::none());
    assert_eq!(stage.selected(), "tab 2");
    assert!(stage.read(|it, _| it.tabs.is_drawn(ids[1])));
    let has_keyboard = |stage: &mut Stage| {
        let pane = stage.pane(ids[1]);
        stage.cx.update(|window, cx| gpui::Focusable::focus_handle(&pane, cx).is_focused(window))
    };
    assert!(has_keyboard(&mut stage));
}

#[gpui::test]
fn the_list_is_walked(cx: &mut TestAppContext) {
    let mut stage = stage(cx, 4);
    let ids = stage.ids();
    stage.island(&ids[..2], "shop");
    stage.cx.simulate_keystrokes("up up");
    assert_eq!(stage.selected(), "tab 4", "walking is not going");
    stage.cx.simulate_keystrokes("enter");
    assert_eq!(stage.selected(), "tab 2");
    // From where one is now, and no further than its ends.
    stage.update(|it, window, cx| it.focus_sidebar(window, cx));
    stage.cx.simulate_keystrokes("up up up enter");
    assert_eq!(stage.selected(), "tab 1");
}
