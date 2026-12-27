use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

use super::*;

// Coming back.

/// Every island is there before its tabs are: the first tab of the first one
/// took the others as empty, and their tabs came back loose.
#[test]
fn restoring_two_islands_brings_both_back() {
    let mut strip = Strip::default();
    let groups = [Group::new("work", TabColor::Blue), Group::new("play", TabColor::Green)];
    let (work, play) = (groups[0].id, groups[1].id);
    strip.tabs.restore(groups.into(), |tabs| {
        for (name, group) in [("a", work), ("b", work), ("c", play), ("d", play)] {
            let last = tabs.iter().last().map(|it| it.id);
            tabs.insert(Strip::named(name), last, Some(group));
        }
    });
    assert_eq!(strip.islands(), "[work: a b] [play: c d]");
}

#[test]
fn a_tab_whose_island_is_gone_stays_loose() {
    let mut strip = Strip::of("a b");
    let gone = strip.group("b", "gone");
    strip.tabs.ungroup(gone);
    strip.tabs.insert(Strip::named("c"), None, Some(gone));
    assert_eq!(strip.islands(), "a b c");
}

// Dragging.

#[test]
fn an_island_dragged_right_goes_past_its_neighbours() {
    let mut strip = Strip::of("a b c d e");
    let work = strip.group("a b", "work");
    strip.group("c d", "play");
    let mut drag = |at: f32| {
        strip.lay_out();
        strip.tabs.drag_group(work, at, &strip.frames);
        strip.islands()
    };
    assert_eq!(drag(340.0), "[play: c d] [work: a b] e", "past play's middle, before e's");
    assert_eq!(drag(10_000.0), "[play: c d] e [work: a b]");
    assert_eq!(drag(0.0), "[work: a b] [play: c d] e");
}

#[test]
fn a_tab_dragged_inside_its_island_changes_places_there() {
    let mut strip = Strip::of("x a b c y");
    strip.group("a b c", "work");
    // x 0–100, the chip to 120, a to 220, b to 320, c to 420, y to 520.
    let mut drag = |name: &str, at: f32| {
        strip.lay_out();
        strip.drag(name, at);
        strip.islands()
    };
    assert_eq!(drag("c", 150.0), "x [work: c a b] y", "left of a's middle");
    assert_eq!(drag("c", 390.0), "x [work: a b c] y");
    assert_eq!(drag("a", 300.0), "x [work: b a c] y", "past b's middle");
}

#[test]
fn a_tab_joins_the_island_it_is_dropped_on_and_leaves_it_beside() {
    let mut strip = Strip::of("a b c");
    strip.group("a b", "work");
    strip.lay_out();
    strip.drag("c", 200.0);
    assert_eq!(strip.islands(), "[work: a b c]");
    strip.lay_out();
    strip.drag("c", 900.0);
    assert_eq!(strip.islands(), "[work: a b] c");
}

/// Held over a collapsed island a tab stays where it was: in it nobody would
/// see it, and the selection would jump away under the pointer.
#[test]
fn a_collapsed_island_takes_a_tab_only_when_it_is_let_go() {
    let mut strip = Strip::of("a b c");
    let work = strip.group("a b", "work");
    strip.tabs.select(strip.id("c"));
    strip.tabs.set_collapsed(work, true);
    strip.lay_out();
    let c = strip.id("c");
    let over = strip.tabs.drag_tab(c, 15.0, &strip.frames);
    assert_eq!((over, strip.islands().as_str()), (Some(work), "[work: a b] c"));
    assert_eq!(strip.selected(), "c");
    strip.drag("c", 15.0);
    assert_eq!(strip.islands(), "[work: a b c]");
    // An open one shows where it would be.
    strip.tabs.set_collapsed(work, false);
    strip.lay_out();
    assert_eq!(strip.tabs.drag_tab(c, 900.0, &strip.frames), None);
    assert_eq!(strip.islands(), "[work: a b] c");
    strip.lay_out();
    assert_eq!(strip.tabs.drag_tab(c, 30.0, &strip.frames), Some(work));
    assert_eq!(strip.islands(), "[work: c a b]");
}

/// What waits for you comes through a focus on something else; what is only
/// over waits until it is left.
#[test]
fn news_from_outside_the_focused_island_is_held() {
    let mut strip = Strip::of("a b c");
    let work = strip.group("a", "work");
    let now = Instant::now();
    for (name, event) in [("a", Event::Finished), ("b", Event::Finished), ("c", Event::Bell)] {
        let id = strip.id(name);
        strip.tabs.get_mut(id).unwrap().activity.handle(event, Listening::new(false), now);
    }
    let held = |strip: &Strip| {
        let held = strip.tabs.iter().filter(|it| strip.tabs.is_held(it));
        held.map(Tab::title).collect::<Vec<_>>().join(" ")
    };
    assert_eq!(held(&strip), "");
    strip.tabs.set_focused(Some(work));
    assert_eq!(held(&strip), "b");
    strip.tabs.set_focused(None);
    assert_eq!(held(&strip), "");
}

#[test]
fn an_island_in_words() {
    let mut strip = Strip::of("a b c d");
    let one = strip.group("d", "one");
    let work = strip.group("a b c", "work");
    assert_eq!(strip.tabs.group_words(one), "1 tab · all idle");
    let now = Instant::now();
    for (name, event) in [("a", Event::Bell), ("b", Event::Working(None)), ("c", Event::Failed)] {
        let id = strip.id(name);
        strip.tabs.get_mut(id).unwrap().activity.handle(event, Listening::new(false), now);
    }
    assert_eq!(strip.tabs.group_words(work), "3 tabs · 1 waiting · 1 working · 1 failed");
}

/// A collapsed island's tabs are drawn nowhere, and a stashed one's never
/// were: a tab stopped in front of them, whatever the pointer had passed.
#[test]
fn a_tab_is_dragged_past_an_island_that_shows_no_tabs() {
    let mut strip = Strip::of("x a b s y");
    let work = strip.group("a b", "work");
    let away = strip.group("s", "away");
    strip.tabs.select(strip.id("x"));
    strip.tabs.set_collapsed(work, true);
    strip.tabs.stash(away, SystemTime::now());
    strip.lay_out();
    // x 0–100, work's chip to 120, y to 220.
    strip.drag("x", 130.0);
    assert_eq!(strip.islands(), "[work: a b] x y");
    strip.lay_out();
    strip.drag("x", 400.0);
    assert_eq!(strip.islands(), "[work: a b] y x");
    strip.lay_out();
    strip.drag("x", 0.0);
    assert_eq!(strip.islands(), "[work: x a b] y", "on the chip: into the island");
}

/// Its chip and its tabs together, edges and all.
#[test]
fn an_island_is_found_under_the_pointer() {
    let mut strip = Strip::of("a b x c d");
    let (work, play) = (strip.group("a b", "work"), strip.group("c d", "play"));
    strip.lay_out();
    let at = |x: f32| strip.tabs.island_at(x, &strip.frames);
    assert_eq!(strip.tabs.island_span(work, &strip.frames), Some(Span::new(0.0, 220.0)));
    assert_eq!((at(0.0), at(10.0), at(220.0)), (Some(work), Some(work), Some(work)));
    assert_eq!((at(-0.1), at(270.0), at(900.0)), (None, None, None));
    assert_eq!(at(330.0), Some(play));
    assert_eq!(strip.tabs.island_span(work, &Frames::default()), None, "nothing drawn yet");
    let chip = Frames { chips: [(work, Span::new(10.0, 60.0))].into(), ..Frames::default() };
    assert_eq!(strip.tabs.island_span(work, &chip), Some(Span::new(10.0, 60.0)), "collapsed");
}

// Making one.

#[test]
fn an_island_gathers_its_tabs_where_the_first_one_is() {
    let mut strip = Strip::of("a b c d");
    strip.group("b d", "work");
    assert_eq!(strip.islands(), "a [work: b d] c");
}

#[test]
fn its_tabs_keep_the_strips_order_not_the_one_asked_for() {
    let mut strip = Strip::of("a b c");
    strip.group("c a", "work");
    assert_eq!(strip.islands(), "[work: a c] b");
}

#[test]
fn an_empty_island_is_none() {
    let mut strip = Strip::of("a b");
    let group = strip.group("a", "work");
    strip.tabs.remove(strip.id("a"));
    assert!(strip.tabs.group(group).is_none(), "closing its last tab takes it along");
    assert_eq!(strip.order(), "b");
}

#[test]
fn ungrouping_leaves_the_tabs_where_they_are() {
    let mut strip = Strip::of("a b c");
    let group = strip.group("a b", "work");
    strip.tabs.ungroup(group);
    assert_eq!(strip.islands(), "a b c");
    assert!(strip.tabs.groups().is_empty());
}

#[test]
fn a_tab_can_leave_its_island_alone() {
    let mut strip = Strip::of("a b c");
    strip.group("a b c", "work");
    strip.tabs.remove_from_group(&strip.ids("b"));
    assert_eq!(strip.islands(), "[work: a c] b", "out of the middle, the island stays whole");
}

#[test]
fn moving_an_island_moves_all_of_it() {
    let mut strip = Strip::of("a b c d");
    let (one, two) = (strip.group("a b", "one"), strip.group("c d", "two"));
    strip.tabs.move_group(two, one);
    assert_eq!(strip.islands(), "[two: c d] [one: a b]");
}

// New tabs.

#[test]
fn a_new_tab_does_not_join_its_anchors_island() {
    let mut strip = Strip::of("a b");
    strip.group("a", "work");
    let anchor = strip.id("a");
    strip.tabs.insert(Strip::named("new"), Some(anchor), None);
    assert_eq!(strip.islands(), "[work: a] new b", "joined on purpose or not at all");
}

#[test]
fn a_new_tab_joins_the_island_it_is_opened_in() {
    let mut strip = Strip::of("a");
    let group = strip.group("a", "work");
    let anchor = strip.id("a");
    strip.tabs.insert(Strip::named("new"), Some(anchor), Some(group));
    assert_eq!(strip.islands(), "[work: a new]");
}

#[test]
fn placement_reads_the_strip() {
    let mut strip = Strip::of("a b");
    let group = strip.group("a", "work");
    let (a, b) = (strip.id("a"), strip.id("b"));
    let place = |strip: &Strip| strip.tabs.placement(Opening::Here, Some(a), None);
    assert_eq!(place(&strip), Placement::Loose, "b is outside the island");
    strip.tabs.add_to_group(&[b], group);
    assert_eq!(place(&strip), Placement::Ask(group), "nothing outside to read it from");
    strip.tabs.group_mut(group).unwrap().takes_new_tabs = Some(true);
    assert_eq!(place(&strip), Placement::Join(group));
}

#[test]
fn a_bound_folder_takes_a_tab_opened_under_it() {
    let mut strip = Strip::of("a b");
    let group = strip.group("a", "work");
    strip.tabs.group_mut(group).unwrap().folder = Some("/tmp/repo".into());
    let place = |opening, anchor, folder: Option<&str>| {
        strip.tabs.placement(opening, anchor, folder.map(Path::new))
    };
    let join = Placement::Join(group);
    assert_eq!(place(Opening::Folder, None, Some("/tmp/repo/src")), join);
    assert_eq!(place(Opening::Folder, None, Some("/tmp/repository")), Placement::Loose);
    assert_eq!(place(Opening::Folder, None, None), Placement::Loose);
    let a = Some(strip.id("a"));
    let here = place(Opening::Here, a, Some("/tmp/repo"));
    assert_eq!(here, Placement::Loose, "New Tab in its folder isn't someone opening that folder");
}

/// The table of `NewTabGroupTests`, the rule alone.
#[test]
fn which_island_a_new_tab_joins() {
    use Opening::{Folder, Here};
    let (island, other) = (GroupId::new(), GroupId::new());
    let (this, that) = (Some(island), Some(other));
    let join = Placement::Join;
    for (opening, anchor, focused, bound, takes, outside, expected) in [
        (Here, None, None, None, None, true, Placement::Loose),
        (Here, this, None, None, None, true, Placement::Loose),
        // Focus shows one island: a loose tab would open out of sight.
        (Here, this, this, None, None, true, join(island)),
        (Here, None, that, None, None, true, join(other)),
        // A ticked folder, when a folder is what was opened.
        (Folder, None, None, this, None, true, join(island)),
        (Folder, that, None, this, None, true, join(island)),
        (Here, this, None, this, None, true, Placement::Loose),
        (Here, this, None, this, None, false, Placement::Ask(island)),
        (Here, None, None, this, None, true, Placement::Loose),
        // Told to take no tabs, over its own folder but no other's.
        (Folder, this, None, this, Some(false), true, Placement::Loose),
        (Folder, this, None, that, Some(false), true, join(other)),
        // One that answered is never asked again.
        (Here, this, None, None, Some(true), false, join(island)),
        (Here, this, None, None, Some(false), false, Placement::Loose),
        (Here, this, None, None, None, false, Placement::Ask(island)),
        (Here, None, None, None, None, false, Placement::Loose),
    ] {
        let placed = placement(opening, anchor, focused, bound, takes, outside);
        assert_eq!(placed, expected, "{opening:?} {anchor:?} {focused:?} {bound:?} {takes:?}");
    }
}

// Pinned tabs.

#[test]
fn grouping_a_pinned_tab_unpins_it() {
    let mut strip = Strip::of("a b");
    strip.tabs.set_pinned(strip.id("a"), true);
    strip.group("a b", "work");
    assert!(strip.tabs.iter().all(|it| !it.is_pinned()));
    assert_eq!(strip.islands(), "[work: a b]");
}

#[test]
fn pinned_tabs_stay_in_front_of_every_island() {
    let mut strip = Strip::of("a b c");
    strip.group("a b", "work");
    strip.tabs.set_pinned(strip.id("c"), true);
    assert_eq!(strip.order(), "c a b");
    strip.tabs.set_pinned(strip.id("b"), true);
    assert_eq!(strip.islands(), "c b [work: a]", "one pinned leaves its island");
}

// What holds.

#[test]
fn putting_in_order_twice_changes_nothing() {
    let mut strip = Strip::of("a b c d");
    strip.group("a c", "one");
    strip.group("b d", "two");
    let once = strip.islands();
    strip.tabs.normalize();
    strip.tabs.normalize();
    assert_eq!(strip.islands(), once);
}

#[test]
fn every_island_is_one_run() {
    let mut strip = Strip::of("a b c d e f");
    strip.group("a d f", "one");
    strip.group("b e", "two");
    assert_eq!(strip.islands(), "[one: a d f] [two: b e] c");
}

// Collapsed, stashed, focused.

#[test]
fn collapsing_moves_the_selection_out() {
    let mut strip = Strip::of("a b");
    let group = strip.group("a", "work");
    strip.tabs.select(strip.id("a"));
    strip.tabs.set_collapsed(group, true);
    assert_eq!(strip.selected(), "b", "the selected tab must not be out of sight");
}

#[test]
fn stashing_takes_an_island_out_of_the_strip_and_keeps_its_tabs() {
    let mut strip = Strip::of("a b");
    let group = strip.group("a", "work");
    strip.tabs.select(strip.id("a"));
    strip.tabs.stash(group, SystemTime::now());
    assert_eq!(strip.islands(), "b");
    assert_eq!(strip.selected(), "b");
    assert_eq!(strip.order(), "a b", "it closes nothing");
    assert_eq!(strip.tabs.stashed().map(|it| it.name.as_str()).collect::<Vec<_>>(), ["work"]);
    assert!(strip.tabs.group(group).unwrap().stashed_at().is_some());
    strip.tabs.unstash(group);
    assert_eq!(strip.islands(), "[work: a] b");
    assert_eq!(strip.selected(), "a", "back, and in front");
}

#[test]
fn focus_narrows_the_strip_to_one_island() {
    let mut strip = Strip::of("a b c");
    let one = strip.group("a", "one");
    strip.group("b", "two");
    strip.tabs.select(strip.id("c"));
    strip.tabs.set_focused(Some(one));
    assert_eq!(strip.said(&strip.tabs.focused_strip()), "[one: a]");
    assert_eq!(strip.selected(), "a", "the selection moves into it");
    strip.tabs.set_focused(None);
    assert_eq!(strip.said(&strip.tabs.focused_strip()), "[one: a] [two: b] c");
}

/// Its last tab closed, the strip was still narrowed to an island that was
/// gone, and drew nothing.
#[test]
fn focus_ends_with_its_island() {
    let mut strip = Strip::of("a b");
    let one = strip.group("a", "one");
    strip.tabs.set_focused(Some(one));
    strip.tabs.remove(strip.id("a"));
    assert_eq!(strip.drawn(), "b");
    let other = strip.group("b", "other");
    strip.tabs.set_focused(Some(other));
    strip.tabs.set_collapsed(other, true);
    assert!(strip.tabs.focused_group().is_none());
}

// Folders, names, colours.

#[test]
fn the_nearest_bound_folder_wins() {
    let mut strip = Strip::of("a b");
    let (repo, inner) = (strip.group("a", "repo"), strip.group("b", "worktree"));
    strip.tabs.group_mut(repo).unwrap().folder = Some("/src/repo".into());
    strip.tabs.group_mut(inner).unwrap().folder = Some("/src/repo/wt".into());
    let bound = |it: &str| strip.tabs.group_for(Some(Path::new(it)));
    assert_eq!(bound("/src/repo/wt/apps"), Some(inner));
    assert_eq!(bound("/src/repo/apps"), Some(repo));
    assert_eq!(bound("/elsewhere"), None);
    assert_eq!(bound("/src/repo-other"), None, "a prefix is no parent");
    strip.tabs.stash(repo, SystemTime::now());
    assert_eq!(strip.tabs.group_for(Some(Path::new("/src/repo"))), None, "stashed: takes none");
}

#[test]
fn a_new_island_is_named_by_its_folder_and_not_bound_to_it() {
    let name = |it: Option<&str>| Group::name_for(it.map(Path::new));
    assert_eq!(name(Some("/src/shop-web")), "shop-web");
    assert_eq!(
        (name(None), name(Some("")), name(Some("/"))),
        ("Group".into(), "Group".into(), "Group".into())
    );
    let mut strip = Strip::of("a");
    let a = strip.id("a");
    let id = strip.tabs.add_to_new_group(&[a], None, Some(Path::new("/src/shop"))).unwrap();
    let group = strip.tabs.group(id).unwrap();
    assert_eq!((group.name.as_str(), &group.folder), ("shop", &None), "that is a decision");
}

#[test]
fn neighbouring_islands_never_share_a_colour() {
    let mut used = Vec::new();
    for _ in 0..8 {
        let next = TabColor::after(&used);
        assert!(!used.contains(&next) && next != TabColor::Gray);
        used.push(next);
    }
}

#[test]
fn how_long_ago_is_said_coarsely() {
    let now = SystemTime::now();
    let ago = |seconds| Group::stashed_ago(now - Duration::from_secs(seconds), now);
    assert_eq!(ago(10), "just now");
    assert_eq!(ago(12 * 60), "12 m ago");
    assert_eq!(ago(2 * 3600), "2 h ago");
    assert_eq!(ago(30 * 3600), "yesterday");
    assert_eq!(ago(4 * 86_400), "4 days ago");
}

// What the strip draws.

/// One island stashed, one collapsed, one drawn, a loose tab and a pinned one.
fn shelved() -> (Strip, [GroupId; 3]) {
    let mut strip = Strip::of("pinned loose s1 s2 s3 w1 w2 d1");
    strip.tabs.set_pinned(strip.id("pinned"), true);
    let groups = [
        strip.group("s1 s2 s3", "shop-api"),
        strip.group("w1 w2", "web"),
        strip.group("d1", "docs"),
    ];
    strip.tabs.select(strip.id("loose"));
    strip.tabs.stash(groups[0], SystemTime::now());
    strip.tabs.set_collapsed(groups[1], true);
    (strip, groups)
}

#[test]
fn only_drawn_tabs_are_walked() {
    let (mut strip, [_, _, docs]) = shelved();
    assert_eq!(strip.drawn(), "pinned loose d1");
    let mut seen = Vec::new();
    for _ in 0..6 {
        strip.tabs.select_adjacent(1);
        seen.push(strip.selected().to_owned());
    }
    assert_eq!(seen, ["d1", "pinned", "loose", "d1", "pinned", "loose"]);
    strip.tabs.select_adjacent(-1);
    assert_eq!(strip.selected(), "pinned");
    for (index, title) in [(2, "d1"), (8, "d1"), (1, "loose")] {
        strip.tabs.select_drawn(index);
        assert_eq!(strip.selected(), title, "{index}");
    }
    strip.tabs.set_focused(Some(docs));
    assert_eq!(strip.drawn(), "d1");
    assert!(!strip.tabs.can_step());
}

#[test]
fn revealing_a_tab_brings_it_into_the_strip() {
    let (mut strip, [shop, web, docs]) = shelved();
    let (s2, w1, loose) = (strip.id("s2"), strip.id("w1"), strip.id("loose"));
    strip.tabs.reveal(s2);
    assert!(!strip.tabs.group(shop).unwrap().is_stashed());
    assert_eq!(strip.selected(), "s2");
    strip.tabs.reveal(w1);
    assert!(!strip.tabs.group(web).unwrap().is_collapsed());
    assert_eq!(strip.selected(), "w1");
    strip.tabs.set_focused(Some(docs));
    strip.tabs.reveal(loose);
    assert!(strip.tabs.focused_group().is_none(), "focus is left for a tab outside it");
    assert_eq!(strip.selected(), "loose");
}

#[test]
fn a_question_says_why_tabs_are_hidden() {
    let (mut strip, [shop, web, docs]) = shelved();
    let all: Vec<TabId> = strip.tabs.iter().map(|it| it.id).collect();
    let said = strip.tabs.hidden_summary(&all);
    assert_eq!(said, ["“shop-api” (stashed)", "“web” (collapsed)"]);
    assert!(strip.tabs.hidden_summary(&strip.tabs.drawn()).is_empty());
    strip.tabs.unstash(shop);
    strip.tabs.set_collapsed(web, false);
    strip.tabs.set_focused(Some(docs));
    let said = strip.tabs.hidden_summary(&all);
    assert_eq!(said, ["“shop-api”, “web”, 2 loose tabs (outside the focused “docs”)"]);
}

/// Swift selected whatever stood next in the list, drawn or not: a tab of a
/// stashed island could come in front with nothing of it in the strip.
#[test]
fn closing_never_selects_a_tab_nobody_sees() {
    let mut strip = Strip::of("a s1 s2 b");
    let away = strip.group("s1 s2", "away");
    strip.tabs.stash(away, SystemTime::now());
    strip.tabs.select(strip.id("a"));
    strip.tabs.remove(strip.id("a"));
    assert_eq!(strip.selected(), "b");
    strip.tabs.remove(strip.id("b"));
    assert_eq!(strip.selected(), "s2", "with nothing drawn, one that is there");
    assert!(!strip.tabs.can_step());
    // Found by the random runs: a tab drawn again, and the keys still went to
    // the one nobody saw.
    strip.tabs.set_pinned(strip.id("s1"), true);
    assert_eq!(strip.selected(), "s1");
}

/// What a question says of the tabs that the strip hides.
#[test]
fn why_a_tab_isnt_there() {
    let mut strip = Strip::of("a b c d e f g");
    let (shop, web) = (strip.group("b c", "shop-api"), strip.group("d", "web"));
    let docs = strip.group("e", "docs");
    let hidden = |strip: &Strip| {
        let all: Vec<TabId> = strip.tabs.iter().map(|it| it.id).collect();
        strip.tabs.why_hidden(&all)
    };
    assert_eq!(hidden(&strip), Vec::<String>::new());
    strip.tabs.stash(shop, SystemTime::now());
    strip.tabs.set_collapsed(web, true);
    let mut said = hidden(&strip);
    said.sort();
    assert_eq!(said, ["“shop-api” (stashed)", "“web” (collapsed)"]);
    strip.tabs.unstash(shop);
    strip.tabs.set_collapsed(web, false);
    strip.tabs.set_focused(Some(docs));
    let outside = "“shop-api”, “web”, 3 loose tabs (outside the focused “docs”)";
    assert_eq!(hidden(&strip), [outside]);
}
