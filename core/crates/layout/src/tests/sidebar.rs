use crate::Sidebar;

const PANELS: [&str; 3] = ["files", "git", "notes"];

/// (what is pressed, what shows after): one after another.
fn press(sidebar: &mut Sidebar, steps: &[(&str, Option<&str>)]) {
    for (pressed, shown) in steps {
        sidebar.press(pressed, &PANELS);
        assert_eq!(sidebar.shown(&PANELS), *shown, "after {pressed}");
    }
}

#[test]
fn the_icon_of_the_panel_shown_puts_it_away() {
    let mut sidebar = Sidebar::default();
    assert_eq!(sidebar.shown(&PANELS), Some("files"));
    let steps = [
        ("files", None),
        ("files", Some("files")),
        ("git", Some("git")),
        ("git", None),
        ("notes", Some("notes")),
    ];
    press(&mut sidebar, &steps);
    // The rail stays when a panel goes.
    press(&mut sidebar, &[("notes", None)]);
    assert!(sidebar.is_open);
}

#[test]
fn a_panels_key_shows_it_and_puts_it_away_only_from_inside() {
    let mut sidebar = Sidebar::default();
    sidebar.key("git", false, &PANELS);
    assert_eq!(sidebar.shown(&PANELS), Some("git"));
    sidebar.key("git", false, &PANELS);
    assert_eq!(sidebar.shown(&PANELS), Some("git"));
    sidebar.key("git", true, &PANELS);
    assert_eq!(sidebar.shown(&PANELS), None);
    // Whatever put it away, the key brings it.
    sidebar.toggle();
    assert!(!sidebar.is_open);
    sidebar.key("git", false, &PANELS);
    assert_eq!(sidebar.shown(&PANELS), Some("git"));
}

#[test]
fn one_put_away_for_another_comes_back_by_its_icon() {
    let mut sidebar = Sidebar::default();
    for _ in 0..2 {
        sidebar.put_away(&PANELS);
        assert!(sidebar.is_open && sidebar.is_put_away);
    }
    press(&mut sidebar, &[("files", Some("files"))]);
    // Hidden whole, it isn't in anyone's way, and comes back with its panel.
    sidebar.toggle();
    sidebar.put_away(&PANELS);
    sidebar.toggle();
    assert_eq!(sidebar.shown(&PANELS), Some("files"));
}

#[test]
fn hidden_whole_it_comes_back_as_it_was() {
    let mut sidebar = Sidebar::default();
    press(&mut sidebar, &[("git", Some("git"))]);
    sidebar.toggle();
    assert_eq!(sidebar.shown(&PANELS), None);
    sidebar.toggle();
    assert_eq!(sidebar.shown(&PANELS), Some("git"));
    press(&mut sidebar, &[("git", None)]);
    sidebar.toggle();
    sidebar.toggle();
    assert_eq!(sidebar.shown(&PANELS), None);
}

#[test]
fn a_panel_that_is_no_more_gives_way_to_the_first() {
    let mut sidebar = Sidebar { panel: Some("gone".into()), ..Sidebar::default() };
    assert_eq!(sidebar.shown(&PANELS), Some("files"));
    assert_eq!(sidebar.shown(&[]), None);
    press(&mut sidebar, &[("files", None)]);
}

#[test]
fn a_width_that_can_be_read_beside_what_is_there() {
    let mut sidebar = Sidebar::default();
    for (dragged, room, is) in
        [(300., 1000., 300.), (20., 1000., 176.), (900., 1000., 520.), (400., 500., 240.)]
    {
        sidebar.drag(dragged, room);
        assert_eq!(sidebar.width(room), is, "{dragged} in {room}");
    }
    sidebar.drag(400., 1000.);
    // The window got narrow, and wide again.
    assert_eq!(sidebar.width(500.), 240.);
    assert_eq!(sidebar.width(100.), 176.);
    assert_eq!(sidebar.width(1000.), 400.);
    sidebar.wanted = f32::NAN;
    assert_eq!(sidebar.width(1000.), 216.);
}
