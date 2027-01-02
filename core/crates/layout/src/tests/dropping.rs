use super::*;

const PANE: Rect = Rect { x: 100.0, y: 50.0, width: 400.0, height: 200.0 };

fn zone(x: f32, y: f32) -> Option<Zone> {
    Zone::at(PANE.x + PANE.width * x, PANE.y + PANE.height * y, PANE)
}

#[test]
fn an_edge_is_its_side_and_the_middle_is_easy() {
    assert_eq!(zone(0.5, 0.5), Some(Zone::Into));
    assert_eq!(zone(0.5, 0.05), Some(Zone::Up));
    assert_eq!(zone(0.5, 0.95), Some(Zone::Down));
    assert_eq!(zone(0.05, 0.5), Some(Zone::Left));
    assert_eq!(zone(0.95, 0.5), Some(Zone::Right));
    // The corners.
    assert_eq!(zone(0.02, 0.02), Some(Zone::Up));
    assert_eq!(zone(0.98, 0.98), Some(Zone::Down));
    assert_eq!(Zone::Into.direction(), Direction::Right);
}

#[test]
fn outside_of_the_pane_is_nowhere() {
    assert_eq!(Zone::at(0.0, 0.0, PANE), None);
    assert_eq!(Zone::at(600.0, 100.0, PANE), None);
    assert_eq!(Zone::at(200.0, 100.0, Rect::new(0.0, 0.0, 0.0, 0.0)), None);
    assert_eq!(Zone::at(200.0, 100.0, Rect::new(200.0, 100.0, 0.0, 0.0)), None);
}

/// With no gap to let go in and hit nothing; and each answers for its middle.
#[test]
fn they_cover_the_pane() {
    let mut area = 0.0;
    for zone in Zone::ALL {
        let Rect { x, y, width, height } = zone.frame(PANE);
        assert!(x >= PANE.x && x + width <= PANE.x + PANE.width);
        assert!(y >= PANE.y && y + height <= PANE.y + PANE.height);
        assert_eq!(Zone::at(x + width / 2.0, y + height / 2.0, PANE), Some(zone));
        area += width * height;
    }
    assert!((area - PANE.width * PANE.height).abs() < 0.5);
}

#[test]
fn a_tab_joins_the_one_it_is_dropped_on() {
    let mut strip = Strip::of("a b c");
    strip.group("a b", "work");
    let (a, b) = (strip.id("a"), strip.id("b"));
    let pane = |strip: &Strip, tab| strip.tabs.get(tab).unwrap().focused;
    let [first, second] = [a, b].map(|it| pane(&strip, it));
    // Two panes of its own, one over the other, and one of them alone.
    let under = PaneId::new();
    strip.tabs.get_mut(a).unwrap().split(first, under, Direction::Down);
    strip.tabs.get_mut(a).unwrap().toggle_zoom(under);
    strip.tabs.select(strip.id("c"));
    assert!(strip.tabs.drop_onto(a, second, Direction::Left));
    assert_eq!((strip.islands().as_str(), strip.selected()), ("[work: b] c", "b"));
    let tab = strip.tabs.get(b).unwrap();
    assert_eq!(
        (tab.panes.leaves(), tab.focused, tab.zoomed),
        (vec![first, under, second], under, None)
    );
    let (places, _) = tab.panes.layout(Rect::new(0.0, 0.0, 201.0, 101.0));
    let at = |pane| places.iter().find(|it| it.0 == pane).unwrap().1;
    assert_eq!((at(first).x, at(under).x, at(second).x), (0.0, 0.0, 101.0));
    assert!(at(under).y > at(first).y);
    // Onto itself, or onto one that is gone.
    assert!(!strip.tabs.drop_onto(b, second, Direction::Left));
    assert!(!strip.tabs.drop_onto(a, second, Direction::Left));
    assert!(!strip.tabs.drop_onto(b, PaneId::new(), Direction::Left));
    assert_eq!(strip.order(), "b c");
}

/// The last tab of an island takes that with it.
#[test]
fn it_leaves_its_island() {
    let mut strip = Strip::of("a b");
    strip.group("a", "work");
    let (a, b) = (strip.id("a"), strip.id("b"));
    let onto = strip.tabs.get(b).unwrap().focused;
    assert!(strip.tabs.drop_onto(a, onto, Direction::Down));
    assert_eq!((strip.islands().as_str(), strip.tabs.groups().len()), ("b", 0));
}
