//! Anything a person can do to a strip, in any order, against what has to
//! hold after each of it.

use std::time::{Instant, SystemTime};

use proptest::prelude::*;

use super::*;

/// Numbers are places, taken modulo what there is.
#[derive(Clone, Debug)]
enum Doing {
    Open { after: usize, joining: Option<usize> },
    Close(usize),
    Withdraw(usize),
    BringBack(usize),
    Select(usize),
    Step(isize),
    Reveal(usize),
    Mark(usize),
    Pin(usize, bool),
    MoveBy(usize, isize),
    MoveTo(usize, usize),
    Drop(usize, f32),
    Group(Vec<usize>),
    AddTo(Vec<usize>, usize),
    Leave(Vec<usize>),
    Ungroup(usize),
    MoveGroup(usize, usize),
    DragGroup(usize, f32),
    Collapse(usize, bool),
    Stash(usize),
    Unstash(usize),
    Focus(Option<usize>),
}

fn doing() -> impl Strategy<Value = Doing> {
    let n = || 0..12usize;
    let several = || prop::collection::vec(n(), 1..4);
    let at = || -50.0..1500.0f32;
    prop_oneof![
        4 => (n(), prop::option::of(n())).prop_map(|(after, joining)| Doing::Open { after, joining }),
        2 => n().prop_map(Doing::Close),
        1 => n().prop_map(Doing::Withdraw),
        1 => n().prop_map(Doing::BringBack),
        2 => n().prop_map(Doing::Select),
        1 => (-3..4isize).prop_map(Doing::Step),
        1 => n().prop_map(Doing::Reveal),
        1 => n().prop_map(Doing::Mark),
        2 => (n(), any::<bool>()).prop_map(|(tab, on)| Doing::Pin(tab, on)),
        1 => (n(), -4..5isize).prop_map(|(tab, by)| Doing::MoveBy(tab, by)),
        1 => (n(), n()).prop_map(|(tab, to)| Doing::MoveTo(tab, to)),
        2 => (n(), at()).prop_map(|(tab, at)| Doing::Drop(tab, at)),
        3 => several().prop_map(Doing::Group),
        1 => (several(), n()).prop_map(|(tabs, group)| Doing::AddTo(tabs, group)),
        1 => several().prop_map(Doing::Leave),
        1 => n().prop_map(Doing::Ungroup),
        1 => (n(), n()).prop_map(|(group, to)| Doing::MoveGroup(group, to)),
        1 => (n(), at()).prop_map(|(group, at)| Doing::DragGroup(group, at)),
        1 => (n(), any::<bool>()).prop_map(|(group, on)| Doing::Collapse(group, on)),
        1 => n().prop_map(Doing::Stash),
        1 => n().prop_map(Doing::Unstash),
        1 => prop::option::of(n()).prop_map(Doing::Focus),
    ]
}

fn pick<T: Copy>(from: &[T], at: usize) -> Option<T> {
    from.get(at % from.len().max(1)).copied()
}

/// Does it; the tabs that are to be there afterwards, by how many come and go.
fn act(tabs: &mut Tabs, doing: &Doing) -> isize {
    let ids: Vec<TabId> = tabs.iter().map(|it| it.id).collect();
    let groups: Vec<GroupId> = tabs.groups().iter().map(|it| it.id).collect();
    let tab = |at: usize| pick(&ids, at);
    let several = |at: &[usize]| at.iter().filter_map(|it| tab(*it)).collect::<Vec<_>>();
    let group = |at: usize| pick(&groups, at);
    match doing {
        Doing::Open { after, joining } => {
            tabs.insert(Tab::new(PaneId::new(), None), tab(*after), joining.and_then(group));
            return 1;
        }
        Doing::Close(at) => {
            return -(tab(*at).and_then(|it| tabs.remove(it)).is_some() as isize);
        }
        Doing::Withdraw(at) => {
            let there = tab(*at).inspect(|it| drop(tabs.withdraw(*it, Instant::now())));
            return -(there.is_some() as isize);
        }
        Doing::BringBack(at) => {
            let closing: Vec<TabId> = tabs.closing().iter().map(|it| it.tab.id).collect();
            return pick(&closing, *at).is_some_and(|it| tabs.bring_back(it)) as isize;
        }
        Doing::Select(at) => {
            // As a press does: only what is drawn can be pressed.
            if let Some(id) = pick(&tabs.drawn(), *at) {
                tabs.select(id);
            }
        }
        Doing::Step(by) => tabs.select_adjacent(*by),
        Doing::Reveal(at) => {
            if let Some(it) = tab(*at) {
                tabs.reveal(it);
            }
        }
        Doing::Mark(at) => {
            if let Some(it) = tab(*at) {
                tabs.toggle_mark(it);
            }
        }
        Doing::Pin(at, on) => {
            if let Some(it) = tab(*at) {
                tabs.set_pinned(it, *on);
            }
        }
        Doing::MoveBy(at, by) => {
            if let Some(it) = tab(*at) {
                tabs.move_by(it, *by);
            }
        }
        Doing::MoveTo(at, to) => {
            if let Some(it) = tab(*at).zip(tab(*to)) {
                tabs.move_to(it.0, it.1);
            }
        }
        Doing::Drop(at, x) => {
            let frames = laid_out(tabs);
            if let Some(id) = tab(*at) {
                tabs.drop_tab(id, *x, &frames);
                let once: Vec<_> = tabs.iter().map(|it| it.id).collect();
                tabs.drop_tab(id, *x, &frames);
                let twice: Vec<_> = tabs.iter().map(|it| it.id).collect();
                assert_eq!(once, twice, "the same pointer over old frames moved it again");
            }
        }
        Doing::Group(at) => drop(tabs.add_to_new_group(&several(at), None, None)),
        Doing::AddTo(at, to) => {
            if let Some(it) = group(*to) {
                tabs.add_to_group(&several(at), it);
            }
        }
        Doing::Leave(at) => tabs.remove_from_group(&several(at)),
        Doing::Ungroup(at) => {
            if let Some(it) = group(*at) {
                tabs.ungroup(it);
            }
        }
        Doing::MoveGroup(at, to) => {
            if let Some(it) = group(*at).zip(group(*to)) {
                tabs.move_group(it.0, it.1);
            }
        }
        Doing::DragGroup(at, x) => {
            let frames = laid_out(tabs);
            if let Some(it) = group(*at) {
                tabs.drag_group(it, *x, &frames);
            }
        }
        Doing::Collapse(at, on) => {
            if let Some(it) = group(*at) {
                tabs.set_collapsed(it, *on);
            }
        }
        Doing::Stash(at) => {
            if let Some(it) = group(*at) {
                tabs.stash(it, SystemTime::now());
            }
        }
        Doing::Unstash(at) => {
            if let Some(it) = group(*at) {
                tabs.unstash(it);
            }
        }
        Doing::Focus(at) => tabs.set_focused(at.and_then(group)),
    }
    0
}

fn check(tabs: &Tabs) {
    let all: Vec<&Tab> = tabs.iter().collect();
    let pinned = all.iter().take_while(|it| it.is_pinned()).count();
    assert!(all[pinned..].iter().all(|it| !it.is_pinned()), "a pinned tab after another");
    assert!(all[..pinned].iter().all(|it| it.group().is_none()), "a pinned tab in an island");
    for group in tabs.groups() {
        let at: Vec<usize> =
            (0..all.len()).filter(|it| all[*it].group() == Some(group.id)).collect();
        assert!(!at.is_empty(), "an island with no tab");
        assert_eq!(at.last().unwrap() - at[0] + 1, at.len(), "an island in two");
    }
    for tab in &all {
        assert!(tab.group().is_none_or(|it| tabs.group(it).is_some()), "an island that is gone");
        assert!(tab.panes.contains(tab.focused));
    }
    assert_eq!(tabs.selected().is_some(), !tabs.is_empty(), "one is selected while there is any");
    let drawn = tabs.drawn();
    if let Some(selected) = tabs.selected_id().filter(|_| !drawn.is_empty()) {
        assert!(drawn.contains(&selected), "the selected tab isn't drawn");
    }
    if let Some(focused) = tabs.focused_group() {
        assert!(!focused.is_stashed() && !focused.is_collapsed());
    }
    let mut ids: Vec<TabId> = all.iter().map(|it| it.id).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), all.len(), "a tab twice");
}

proptest! {
    #[test]
    fn whatever_is_done_the_strip_holds(doings in prop::collection::vec(doing(), 1..60)) {
        let mut tabs = Tabs::new();
        for doing in &doings {
            let expected = tabs.len() as isize + act(&mut tabs, doing);
            prop_assert_eq!(tabs.len() as isize, expected, "tabs lost or made up by {:?}", doing);
            check(&tabs);
        }
    }

    /// Two windows, and what goes from one to the other.
    #[test]
    fn whatever_goes_to_another_window_both_strips_hold(
        doings in prop::collection::vec((any::<bool>(), doing()), 1..40),
        moves in prop::collection::vec((any::<bool>(), any::<bool>(), 0..12usize), 1..12),
    ) {
        let mut windows = [Tabs::new(), Tabs::new()];
        let mut moves = moves.iter();
        for (at, doing) in &doings {
            act(&mut windows[usize::from(*at)], doing);
            let Some((from, whole, which)) = moves.next() else { continue };
            let [first, second] = &mut windows;
            let (from, to) = if *from { (first, second) } else { (second, first) };
            let ids: Vec<TabId> = from.iter().map(|it| it.id).collect();
            let groups: Vec<GroupId> = from.groups().iter().map(|it| it.id).collect();
            let goes = match whole {
                true => pick(&groups, *which).map(Goes::Group),
                false => pick(&ids, *which).map(Goes::Tab),
            };
            let Some(goes) = goes else { continue };
            let all = |a: &Tabs, b: &Tabs| {
                a.len() + b.len() + a.closing().len() + b.closing().len()
            };
            let (before, going) = (all(from, to), from.going(goes));
            let over = to.arrive(from.leave_with(goes));
            prop_assert_eq!(all(from, to) + over.len(), before);
            prop_assert!(to.closing().len() <= Tabs::MOST_CLOSING);
            if let Some(last) = going.last() {
                prop_assert_eq!(to.selected_id(), Some(*last));
                prop_assert!(to.is_drawn(*last), "what arrived isn't drawn");
            }
            check(from);
            check(to);
        }
    }

    /// Splits of anything: every pane once, none off the area, and taken away
    /// one by one until none is left.
    #[test]
    fn whatever_is_split_the_panes_fill_the_area(
        splits in prop::collection::vec((any::<usize>(), 0..4usize, 0.0..1.0f32), 0..12)
    ) {
        let mut tree = SplitTree::Leaf(0);
        for (new, (at, direction, ratio)) in splits.iter().enumerate() {
            let leaves = tree.leaves();
            let direction =
                [Direction::Right, Direction::Down, Direction::Left, Direction::Up][*direction];
            tree = tree.inserting(new + 1, leaves[at % leaves.len()], direction);
            tree.set_ratio(*ratio, &[at % 2 == 0]);
        }
        let area = Rect::new(10.0, 20.0, 3000.0, 2000.0);
        let (panes, dividers) = tree.layout(area);
        prop_assert_eq!(panes.len(), splits.len() + 1);
        prop_assert_eq!(dividers.len(), splits.len());
        let covered: f64 = panes.iter().map(|it| it.1).chain(dividers.iter().map(|it| it.line))
            .map(|it| f64::from(it.width) * f64::from(it.height)).sum();
        prop_assert!((covered - 6_000_000.0).abs() < 1.0, "{covered}");
        let mut left = Some(tree);
        while let Some(tree) = left {
            let leaves = tree.leaves();
            left = tree.removing(leaves[leaves.len() / 2]);
            prop_assert_eq!(left.as_ref().map_or(0, |it| it.leaves().len()), leaves.len() - 1);
        }
    }
}
