//! Swift's `splits` as far as the window goes: Split Right and Down, the
//! keyboard going with the new pane and between them, every pane with its
//! header and the unfocused ones apart, zoom alone and back, equalize, ⌘W
//! closing the focused pane only, and a pane's name in its header (Swift's
//! `paneName`). Tab Info's processes and the census are another area's.

use super::seen;
use crate::{Run, Scenario};

pub fn scenario() -> Scenario {
    Scenario::new("panes split, move the keyboard, zoom, close one at a time, take a name", steps)
}

fn steps(run: &mut Run<'_>) {
    let view = run.view();
    run.check("a tab", seen::panes(&view).len() == 1, || view.to_string());
    let first = seen::panes(&view).first().map(|it| it.id.clone()).unwrap_or_default();
    run.perform("splits.right");
    let view = run.view();
    let panes = seen::panes(&view);
    run.check("Split Right makes a second pane", panes.len() == 2, || view.to_string());
    let second = panes.get(1).map(|it| it.id.clone()).unwrap_or_default();
    let has = seen::keyboard(&view).is_some_and(|it| it.id == second);
    run.check("the new pane has the keyboard", has, || view.to_string());
    let selected = seen::selected(&view).is_some_and(|it| it.is("split"));
    run.check("the tab says it is split", selected, || view.to_string());
    run.perform("splits.down");
    let view = run.view();
    let panes = seen::panes(&view);
    run.check("Split Down makes a third", panes.len() == 3, || view.to_string());
    let third = panes.get(2).map(|it| it.id.clone()).unwrap_or_default();
    let below = panes.iter().position(|it| it.id == third) == Some(2);
    run.check("after the second, as they are read", below, || view.to_string());
    run.perform("splits.next");
    let view = run.view();
    let moved = seen::keyboard(&view).is_some_and(|it| it.id == first);
    run.check("Next Pane moves the keyboard, around the end", moved, || view.to_string());
    let one = seen::panes(&view).iter().filter(|it| it.is("front")).count() == 1;
    run.check("one pane is in front, the others apart", one, || view.to_string());
    let headers = seen::panes(&view).iter().all(|it| !it.text.is_empty());
    run.check("every pane has a header", headers, || view.to_string());

    run.perform("splits.zoom");
    let view = run.view();
    let alone = seen::panes(&view).iter().filter(|it| !it.is("hidden")).count() == 1
        && seen::panes(&view).iter().any(|it| it.id == first && it.is("zoomed"));
    run.check("zoom shows the pane alone", alone, || view.to_string());
    run.perform("splits.zoom");
    let view = run.view();
    let back = seen::panes(&view).iter().all(|it| !it.is("hidden"));
    run.check("and back", back, || view.to_string());
    let equalized = run.drive().perform("splits.equalize");
    run.check("equalize is offered on a split", equalized.is_ok(), || format!("{equalized:?}"));

    // A name of the person's, in its header.
    if run.perform("splits.rename") {
        let view = run.view();
        let field = seen::all(&view, "field").into_iter().find(|it| it.id.starts_with("rename.pane."));
        run.check("Rename Pane opens its field", field.is_some(), || view.to_string());
        run.drive().type_text("web\r");
        let named = seen::soon(run, |view| {
            seen::panes(view).iter().any(|it| it.id == first && it.text.starts_with("web"))
        });
        let said = seen::said(run);
        run.check("its header says the name", named, || said);
        let view = run.view();
        let others = seen::panes(&view).iter().filter(|it| it.text.starts_with("web")).count() == 1;
        run.check("the other's doesn't", others, || view.to_string());
        let back = seen::keyboard(&view).is_some_and(|it| it.id == first);
        run.check("the keyboard is back in the pane", back, || view.to_string());
    }

    run.perform("tabs.close");
    let view = run.view();
    if seen::prompt(&view).is_some() {
        seen::press(run, "prompt.Close Pane");
    }
    let one_less = seen::soon(run, |view| seen::panes(view).len() == 2);
    let view = run.view();
    run.check("⌘W closes the focused pane", one_less, || view.to_string());
    run.check("and the tab stays", seen::tabs(&view).len() == 1, || view.to_string());
    for _ in 0..2 {
        if seen::panes(&run.view()).len() > 1 {
            run.perform("tabs.close");
            let view = run.view();
            if seen::prompt(&view).is_some() {
                seen::press(run, "prompt.Close Pane");
            }
        }
    }
    let view = run.view();
    let whole = seen::panes(&view).len() == 1 && seen::tabs(&view).len() == 1;
    run.check("the last pane fills the tab again", whole, || view.to_string());
    let has = seen::keyboard(&view).is_some_and(|it| it.role == "pane");
    run.check("and has the keyboard", has, || view.to_string());
}
