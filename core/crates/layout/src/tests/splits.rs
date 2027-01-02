use super::*;

type Tree = SplitTree<char>;

/// a beside b, with c below b.
fn three() -> Tree {
    Tree::Leaf('a').inserting('b', 'a', Direction::Right).inserting('c', 'b', Direction::Down)
}

fn read(tree: &Tree) -> String {
    tree.leaves().into_iter().collect()
}

/// `(a |0.5 (b -0.5 c))`
fn shape(tree: &Tree) -> String {
    match tree {
        Tree::Leaf(leaf) => leaf.to_string(),
        Tree::Split { axis, ratio, first, second } => {
            let line = if *axis == Axis::Horizontal { '|' } else { '-' };
            format!("({} {line}{:.2} {})", shape(first), ratio, shape(second))
        }
    }
}

#[test]
fn inserting_keeps_the_reading_order() {
    let split = |direction| read(&Tree::Leaf('a').inserting('b', 'a', direction));
    assert_eq!(split(Direction::Right), "ab");
    assert_eq!(split(Direction::Left), "ba");
    assert_eq!(split(Direction::Up), "ba");
    assert_eq!(split(Direction::Down), "ab");
    assert_eq!(shape(&three()), "(a |0.50 (b -0.50 c))");
}

#[test]
fn removing_a_pane_gives_its_place_to_the_one_beside_it() {
    assert_eq!(shape(&three().removing('b').unwrap()), "(a |0.50 c)");
    assert_eq!(shape(&three().removing('a').unwrap()), "(b -0.50 c)");
    assert_eq!(Tree::Leaf('a').removing('a'), None, "the last leaves nothing");
    assert_eq!(three().removing('x'), Some(three()));
}

#[test]
fn the_layout_shares_the_space() {
    let (panes, dividers) = three().layout(Rect::new(0.0, 0.0, 201.0, 101.0));
    assert_eq!(
        panes,
        [
            ('a', Rect::new(0.0, 0.0, 100.0, 101.0)),
            ('b', Rect::new(101.0, 0.0, 100.0, 50.0)),
            ('c', Rect::new(101.0, 51.0, 100.0, 50.0)),
        ]
    );
    assert_eq!(dividers.iter().map(|it| it.path.clone()).collect::<Vec<_>>(), [vec![], vec![true]]);
    assert_eq!(dividers[0].line, Rect::new(100.0, 0.0, 1.0, 101.0));
    assert_eq!(dividers[1].area, Rect::new(101.0, 0.0, 100.0, 101.0));
}

#[test]
fn neighbours_by_side() {
    let go = |of, focus| three().neighbor(of, focus);
    assert_eq!(go('a', Focus::Right), Some('b'), "b and c have as much of it: the first read");
    assert_eq!(go('c', Focus::Left), Some('a'));
    assert_eq!(go('b', Focus::Down), Some('c'));
    assert_eq!(go('c', Focus::Up), Some('b'));
    assert_eq!(go('a', Focus::Left), None);
    assert_eq!(go('b', Focus::Right), None);
}

#[test]
fn previous_and_next_go_around() {
    assert_eq!(three().neighbor('c', Focus::Next), Some('a'));
    assert_eq!(three().neighbor('a', Focus::Previous), Some('c'));
    assert_eq!(Tree::Leaf('a').neighbor('a', Focus::Next), None, "one pane: nowhere to go");
}

#[test]
fn equal_counts_the_panes_along_the_axis() {
    let row = Tree::Leaf('a')
        .inserting('b', 'a', Direction::Right)
        .inserting('c', 'b', Direction::Right)
        .equalized();
    assert_eq!(shape(&row), "(a |0.33 (b |0.50 c))", "a third, not a half");
    assert_eq!(shape(&three().equalized()), "(a |0.50 (b -0.50 c))", "a stack counts once across");
}

#[test]
fn resizing_moves_the_nearest_divider_on_that_axis() {
    let resized = |pane, toward, by| {
        let mut tree = three();
        assert!(tree.resize(pane, toward, by));
        shape(&tree)
    };
    assert_eq!(resized('c', Direction::Up, 0.1), "(a |0.50 (b -0.40 c))");
    assert_eq!(resized('c', Direction::Right, 0.1), "(a |0.60 (b -0.50 c))");
    assert_eq!(resized('a', Direction::Left, 5.0), "(a |0.05 (b -0.50 c))", "none disappears");
    assert!(!three().resize('a', Direction::Up, 0.1), "nothing above or below it");
}

#[test]
fn a_divider_is_set_by_its_path() {
    let mut tree = three();
    tree.set_ratio(0.3, &[true]);
    assert_eq!(shape(&tree), "(a |0.50 (b -0.30 c))");
    tree.set_ratio(2.0, &[]);
    assert_eq!(shape(&tree), "(a |0.95 (b -0.30 c))");
}

#[test]
fn two_panes_trade_places_and_the_shape_stays() {
    let mut tree = three();
    tree.swap('a', 'c');
    assert_eq!(shape(&tree), "(c |0.50 (b -0.50 a))");
    tree.swap('a', 'c');
    assert_eq!(tree, three(), "twice is back");
    tree.swap('a', 'x');
    assert_eq!(read(&tree), "xbc", "one that isn't in it only takes a's place");
}

#[test]
fn rotating_turns_the_split_right_around_the_pane() {
    let mut tree = three();
    tree.set_ratio(0.3, &[true]);
    tree.rotate('c');
    assert_eq!(shape(&tree), "(a |0.50 (b |0.30 c))", "its ratio kept");
    let mut outer = three();
    outer.rotate('a');
    assert_eq!(shape(&outer), "(a -0.50 (b -0.50 c))");
    outer.rotate('a');
    assert_eq!(outer, three(), "twice is back");
    let mut one = Tree::Leaf('a');
    one.rotate('a');
    assert_eq!(one, Tree::Leaf('a'));
}

#[test]
fn best_fit_splits_the_longer_side() {
    assert_eq!(Direction::best_fit(800.0, 600.0), Direction::Right);
    assert_eq!(Direction::best_fit(400.0, 600.0), Direction::Down);
}

#[test]
fn a_pane_that_goes_leaves_its_room_to_the_nearest() {
    // a over b, beside c over d.
    let tree = Tree::Leaf('a')
        .inserting('c', 'a', Direction::Right)
        .inserting('b', 'a', Direction::Down)
        .inserting('d', 'c', Direction::Down);
    let beside = ['a', 'b', 'c', 'd'].map(|it| tree.beside(it));
    assert_eq!(beside, [Some('b'), Some('a'), Some('d'), Some('c')]);
    let tree = tree.removing('d').unwrap();
    assert_eq!(tree.beside('c'), Some('b'));
    assert_eq!((tree.beside('x'), Tree::Leaf('a').beside('a')), (None, None));
}

#[test]
fn the_keyboard_and_the_zoom_stay_with_what_is_there() {
    let [a, b, c] = [(); 3].map(|()| PaneId::new());
    let mut tab = Tab::new(a, None);
    tab.toggle_zoom(a);
    assert_eq!(tab.zoomed, None, "one pane is all there is");
    tab.split(a, b, Direction::Right);
    tab.toggle_zoom(b);
    assert_eq!((tab.shown(), tab.focused), (vec![b], b));
    // A new one is seen, and so is one gone to.
    tab.split(b, c, Direction::Down);
    assert_eq!((tab.shown(), tab.focused), (vec![a, b, c], c));
    tab.toggle_zoom(c);
    tab.go_to(a);
    assert_eq!((tab.zoomed, tab.focused), (None, a));
    tab.toggle_zoom(a);
    assert!(tab.without(b));
    assert_eq!(tab.zoomed, Some(a), "another one went");
    tab.said_by = Some(c);
    assert_eq!(tab.told_by(), c);
    tab.toggle_zoom(c);
    tab.toggle_zoom(c);
    assert!(tab.without(c));
    assert_eq!((tab.zoomed, tab.focused, tab.told_by()), (None, a, a));
    assert!(!tab.without(a), "the last one is the tab");
    assert_eq!(tab.shown(), [a]);
}

/// Split again and again there is nothing left for the last ones, no divider either.
#[test]
fn a_divider_stays_in_what_it_divides() {
    for direction in [Direction::Down, Direction::Right] {
        let mut tree = SplitTree::Leaf(0);
        for new in 1..=12 {
            tree = tree.inserting(new, 0, direction);
        }
        for depth in 0..12 {
            tree.set_ratio(0.0, &vec![false; depth]);
        }
        let area = Rect::new(10.0, 20.0, 300.0, 200.0);
        let (panes, dividers) = tree.layout(area);
        let all = panes.iter().map(|it| it.1).chain(dividers.iter().map(|it| it.line));
        let covered: f32 = all
            .inspect(|it| {
                assert!(it.x + it.width <= 310.0 && it.y + it.height <= 220.0, "{it:?}");
            })
            .map(|it| it.width * it.height)
            .sum();
        assert_eq!(covered, 300.0 * 200.0, "{direction:?}");
    }
}
