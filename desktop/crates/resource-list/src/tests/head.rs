//! What is over a page's list, in a page of any width.

use gpui::{Bounds, Pixels, Render};

use super::*;

struct Page;

const CONTROLS: [(&str, f32); 5] =
    [("scope", 70.0), ("grouping", 110.0), ("filter", 200.0), ("export", 24.0), ("new", 40.0)];

impl Render for Page {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let one = |name: &'static str, wide: f32| {
            let it = div().debug_selector(|| name.into()).flex_none().w(px(wide)).h(px(24.0));
            it.into_any_element()
        };
        let line = head(one("title", 110.0), CONTROLS.map(|it| one(it.0, it.1)), one("keys", 24.0));
        let line = line.debug_selector(|| "head".into());
        let side = at_side(div(), 210.0).debug_selector(|| "side".into()).h_full();
        div().size_full().flex().child(side).child(beside_side(div()).child(line))
    }
}

#[gpui::test]
fn none_of_it_is_cut_off_or_over_another(cx: &mut TestAppContext) {
    let (_, cx) = cx.add_window_view(|_, _| Page);
    let mut heights = Vec::new();
    for wide in [1_400.0, 900.0, 700.0, 520.0, 440.0] {
        cx.simulate_resize(size(px(wide), px(500.0)));
        cx.run_until_parked();
        let mut at = |name: &'static str| -> Bounds<Pixels> { cx.debug_bounds(name).unwrap() };
        let head = at("head");
        assert_eq!(head.right(), px(wide));
        assert_eq!(at("side").right(), head.left());
        let names: Vec<_> = CONTROLS.iter().map(|it| it.0).chain(["title", "keys"]).collect();
        let all: Vec<_> = names.iter().map(|name| at(name)).collect();
        for (at, one) in all.iter().enumerate() {
            let name = names[at];
            assert!(one.left() >= head.left() && one.right() <= head.right(), "{name} at {wide}");
            assert!(one.top() >= head.top() && one.bottom() <= head.bottom(), "{name} at {wide}");
            let mut others = all[at + 1..].iter();
            assert!(!others.any(|other| one.intersects(other)), "{name} at {wide}");
        }
        heights.push(f32::from(head.size.height));
    }
    // One line where there is room for it.
    assert_eq!(heights[0], 56.0);
    assert!(heights.is_sorted() && heights[4] > 80.0, "{heights:?}");
}
