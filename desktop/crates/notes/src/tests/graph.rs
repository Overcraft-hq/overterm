//! The graph at the right, over a vault made here.

use gpui::{
    Context, InputEvent as _, Modifiers, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    Pixels, Point, TestAppContext, Window, point, px,
};

use super::stage::{Stage, put, stage};
use crate::graph::{GRAPH, GraphView, Sight};

const VAULT: &[(&str, &str)] = &[
    ("Start.md", "[[Plan]] [[Nobody]]\n"),
    ("Projects/Plan.md", "[[Other]]\n"),
    ("Projects/Other.md", "[[Far]]\n"),
    ("Far.md", ""),
    ("Alone.md", ""),
];

impl Stage {
    fn graph<R>(
        &mut self,
        does: impl FnOnce(&mut GraphView, &mut Window, &mut Context<GraphView>) -> R,
    ) -> R {
        let graph = self.handed.graph.borrow().clone().unwrap();
        let done = self.cx.update(|w, cx| graph.update(cx, |it, cx| does(it, w, cx)));
        self.cx.run_until_parked();
        done
    }

    fn shows_graph(&mut self) {
        self.window(|it, window, cx| it.show_aside(GRAPH.id, window, cx));
    }

    /// Once these, and no others, are drawn.
    fn draws(&mut self, names: &[&str]) {
        self.until(&format!("{names:?} are drawn"), |it| {
            it.graph(|it, _, _| {
                let mut drawn: Vec<_> = it.graph.nodes.iter().map(|it| it.name()).collect();
                drawn.sort_unstable();
                !it.is_laying() && drawn == names
            })
        });
    }

    /// Where a note is drawn.
    fn place(&mut self, name: &str) -> Point<Pixels> {
        self.graph(|it, _, _| {
            let laid = it.laid(it.bounds);
            let node = it.graph.nodes.iter().find(|it| it.name() == name).unwrap();
            laid.place(node.x, node.y)
        })
    }

    fn goes_to(&mut self, position: Point<Pixels>, pressed_button: Option<MouseButton>) {
        let event = MouseMoveEvent { position, pressed_button, ..Default::default() };
        self.cx.update(|window, cx| window.dispatch_event(event.to_platform_input(), cx));
        self.cx.run_until_parked();
    }

    /// Down and up in one go: what is read meanwhile may lay the graph out anew.
    fn presses(&mut self, position: Point<Pixels>) {
        let button = MouseButton::Left;
        let down = MouseDownEvent { position, button, click_count: 1, ..Default::default() };
        let up = MouseUpEvent { position, button, click_count: 1, ..Default::default() };
        self.cx.update(|window, cx| {
            window.dispatch_event(down.to_platform_input(), cx);
            window.dispatch_event(up.to_platform_input(), cx);
        });
        self.cx.run_until_parked();
    }

    fn clicks(&mut self, name: &'static str) {
        let at = self.cx.debug_bounds(name).unwrap().center();
        self.cx.simulate_click(at, Modifiers::none());
    }
}

#[gpui::test]
fn it_is_around_the_note_in_front_or_of_the_whole_vault(cx: &mut TestAppContext) {
    let mut stage = stage(cx, VAULT);
    stage.shows_graph();
    // No note is in front.
    stage.draws(&[]);
    stage.opens("Start.md");
    stage.draws(&["Plan", "Start"]);
    stage.clicks("graph depth");
    stage.draws(&["Other", "Plan", "Start"]);
    stage.clicks("graph Unwritten");
    stage.draws(&["Nobody", "Other", "Plan", "Start"]);
    stage.clicks("graph Unwritten");
    stage.opens("Projects/Other.md");
    stage.draws(&["Far", "Other", "Plan", "Start"]);

    stage.clicks("graph Whole Vault");
    stage.draws(&["Alone", "Far", "Other", "Plan", "Start"]);
    stage.clicks("graph Orphans");
    stage.draws(&["Far", "Other", "Plan", "Start"]);
    // Followed on the disk: a link written, and words that are none.
    let before = stage.graph(|it, _, _| it.graph.clone());
    put(stage.top(), "Alone.md", "[[Far]]\n");
    stage.hub.clone().update(&mut stage.cx, |it, cx| {
        it.vault().unwrap().update(cx, |it, cx| it.read(cx));
    });
    stage.draws(&["Alone", "Far", "Other", "Plan", "Start"]);
    assert_ne!(stage.graph(|it, _, _| it.graph.edges.len()), before.edges.len());
}

/// It stands as it did when only words were written, and reads nothing once it is away.
#[gpui::test]
fn it_is_laid_out_only_for_other_links(cx: &mut TestAppContext) {
    let mut stage = stage(cx, VAULT);
    stage.window(|it, window, cx| it.toggle_sidebar(window, cx));
    stage.shows_graph();
    stage.opens("Start.md");
    stage.draws(&["Plan", "Start"]);
    let read = |stage: &mut Stage| {
        let book = stage.hub.read_with(&stage.cx, |it, _| it.vault().unwrap());
        book.read_with(&stage.cx, |it, _| (it.reads, it.index.clone()))
    };
    let (before, (_, index)) = (stage.graph(|it, _, _| it.graph.clone()), read(&mut stage));
    put(stage.top(), "Far.md", "only words\n");
    let again = |stage: &mut Stage| {
        let book = stage.hub.read_with(&stage.cx, |it, _| it.vault().unwrap());
        book.update(&mut stage.cx, |it, cx| it.read(cx));
    };
    again(&mut stage);
    stage.until("it is read", |it| !std::sync::Arc::ptr_eq(&read(it).1, &index));
    stage.draws(&["Plan", "Start"]);
    assert!(std::sync::Arc::ptr_eq(&stage.graph(|it, _, _| it.graph.clone()), &before));

    stage.window(|it, window, cx| it.close_aside(GRAPH.id, window, cx));
    let reads = read(&mut stage).0;
    again(&mut stage);
    assert_eq!(read(&mut stage).0, reads);
}

#[gpui::test]
fn a_note_is_found_by_its_name(cx: &mut TestAppContext) {
    let mut stage = stage(cx, VAULT);
    stage.shows_graph();
    stage.clicks("graph Whole Vault");
    stage.draws(&["Alone", "Far", "Other", "Plan", "Start"]);
    let focus = stage.graph(|it, _, cx| gpui::Focusable::focus_handle(it.filter.read(cx), cx));
    stage.cx.update(|window, cx| window.focus(&focus, cx));
    let stood_on = |stage: &mut Stage| {
        stage.graph(|it, _, _| it.stood_on().map(|at| it.graph.nodes[at].name().to_owned()))
    };
    // Two have it, one of them begins with it.
    stage.cx.simulate_input("a");
    assert_eq!(stage.graph(|it, _, _| it.found.len()), 4);
    assert_eq!(stood_on(&mut stage).as_deref(), Some("Alone"));
    stage.cx.simulate_keystrokes("down");
    let second = stood_on(&mut stage).unwrap();
    let (at, middle) = (stage.place(&second), stage.graph(|it, _, _| it.bounds.center()));
    assert!((at - middle).x.abs() < px(0.1) && (at - middle).y.abs() < px(0.1), "{at:?}");
    stage.cx.simulate_keystrokes("up up");
    assert_ne!(stood_on(&mut stage), Some(second));
    stage.cx.simulate_keystrokes("escape");
    assert_eq!(stage.graph(|it, _, _| it.found.len()), 0);

    stage.cx.simulate_input("sta");
    stage.cx.simulate_keystrokes("enter");
    assert_eq!(stage.front().as_deref(), Some("Start.md"));
    // With nothing typed Escape is for the graph itself.
    stage.cx.update(|window, cx| window.focus(&focus, cx));
    stage.cx.simulate_keystrokes("escape");
    assert!(stage.window(|it, _, _| it.shown_aside().is_some()));
    stage.cx.simulate_keystrokes("escape");
    assert!(stage.window(|it, _, _| it.shown_aside().is_none()));
}

#[gpui::test]
fn the_pointer_opens_drags_and_zooms(cx: &mut TestAppContext) {
    let mut stage = stage(cx, VAULT);
    stage.shows_graph();
    stage.clicks("graph Whole Vault");
    stage.clicks("graph Unwritten");
    stage.draws(&["Alone", "Far", "Nobody", "Other", "Plan", "Start"]);
    let plan = stage.place("Plan");
    stage.goes_to(plan, None);
    let lit = stage.graph(|it, _, _| {
        let beside = it.beside(it.hovered.unwrap());
        let mut names: Vec<_> = beside.iter().map(|at| it.graph.nodes[*at].name()).collect();
        names.sort_unstable();
        names.join(" ")
    });
    assert_eq!(lit, "Other Start");

    // Dragged: nothing opens where it is let go.
    let by = point(px(20.0), px(10.0));
    stage.cx.simulate_mouse_down(plan, MouseButton::Left, Modifiers::none());
    stage.goes_to(plan + by, Some(MouseButton::Left));
    stage.cx.simulate_mouse_up(plan + by, MouseButton::Left, Modifiers::none());
    assert_eq!(stage.front(), None);
    assert_eq!(stage.graph(|it, _, _| it.sight), Sight { zoom: 1.0, moved: by });
    let before = stage.place("Plan");
    stage.graph(|it, _, cx| it.zoom(2.0, before, cx));
    let (after, other) = (stage.place("Plan"), stage.place("Other"));
    assert!((after - before).x.abs() < px(0.1) && (after - before).y.abs() < px(0.1));
    assert_ne!(other, after);
    stage.graph(|it, _, cx| it.zoom(1000.0, before, cx));
    assert!(stage.graph(|it, _, _| it.sight.zoom) <= 8.0);
    stage.graph(|it, _, cx| it.fit(cx));

    // One that nobody has written has no file, and none is made.
    let nobody = stage.place("Nobody");
    stage.presses(nobody);
    assert_eq!(stage.front(), None);
    stage.presses(plan);
    assert_eq!(stage.front().as_deref(), Some("Projects/Plan.md"));
    assert!(!stage.top().join("Nobody.md").exists());
}
