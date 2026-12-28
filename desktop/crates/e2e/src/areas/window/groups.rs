//! Swift's `groups` as the window draws it: marked tabs made an island, its
//! name typed at once, one run, collapsed and opened again by its chip, New
//! Tab staying out of the island in front, focus narrowing the strip, a
//! stashed island out of the strip with its tabs still there, and Ungroup.
//! Broadcast, Mirror Keys and the accessibility tree aren't here yet
//! (docs/scenarios/160-window.md).

use super::seen;
use crate::{Node, Run, Scenario, View};

pub fn scenario() -> Scenario {
    Scenario::new("islands are made, named, folded, focused, stashed and undone", steps)
}

fn order(view: &View) -> Vec<String> {
    seen::tabs(view).into_iter().map(|it| it.id).collect()
}

/// The island's tabs, in the strip's order.
fn members(island: &Node) -> Vec<String> {
    island.children.iter().filter(|it| it.role == "tab").map(|it| it.id.clone()).collect()
}

fn steps(run: &mut Run<'_>) {
    run.perform("tabs.new");
    run.perform("tabs.new");
    let view = run.view();
    let ids = order(&view);
    run.check("three tabs", ids.len() == 3, || view.to_string());
    if ids.len() < 3 {
        return;
    }
    seen::press(run, &format!("{}.mark", ids[1]));
    let view = run.view();
    let marked = seen::tabs(&view).iter().any(|it| it.id == ids[1] && it.is("marked"));
    run.check("⌘-click marks a tab", marked, || view.to_string());
    run.perform("groups.new");
    let view = run.view();
    let island = seen::islands(&view).into_iter().next();
    run.check("an island", island.is_some(), || view.to_string());
    let Some(island) = island else { return };
    let both = members(&island) == [ids[1].clone(), ids[2].clone()];
    run.check("the island takes both", both, || view.to_string());
    let spent = seen::tabs(&view).iter().all(|it| !it.is("marked"));
    run.check("and the marks are spent", spent, || view.to_string());
    let field = seen::all(&view, "field").into_iter().find(|it| it.id.starts_with("rename.island."));
    let editable = field.is_some_and(|it| it.is("focused"));
    run.check("its name is editable at once", editable, || view.to_string());
    run.drive().type_text("api\r");
    let named = seen::soon(run, |view| seen::islands(view).iter().any(|it| it.text == "api"));
    let view = run.view();
    run.check("typing and ↩ rename the island", named, || view.to_string());
    let back = seen::keyboard(&view).is_some_and(|it| it.role == "pane");
    run.check("and the terminal has the keyboard again", back, || view.to_string());

    seen::press(run, &island.id);
    let view = run.view();
    let folded = seen::islands(&view).iter().any(|it| it.is("collapsed") && members(it).is_empty());
    run.check("pressing the chip collapses the island", folded, || view.to_string());
    let outside = seen::selected(&view).is_some_and(|it| it.id == ids[0]);
    run.check("and the selection leaves it", outside, || view.to_string());
    seen::press(run, &island.id);
    let view = run.view();
    let open = seen::islands(&view).iter().any(|it| !it.is("collapsed") && members(it).len() == 2);
    run.check("and again opens it", open, || view.to_string());

    // New Tab from inside it stays out, after its run.
    seen::press(run, &ids[1]);
    run.perform("tabs.new");
    let view = run.view();
    let island_now = seen::islands(&view).into_iter().next().unwrap_or_default();
    let new = order(&view).into_iter().find(|it| !ids.contains(it)).unwrap_or_default();
    let out = !members(&island_now).contains(&new);
    run.check("New Tab stays out of the selected tab's island", out, || view.to_string());
    let after = order(&view).last() == Some(&new);
    run.check("and lands after the island's run", after, || view.to_string());

    seen::press(run, &ids[1]);
    run.perform("groups.focus");
    let view = run.view();
    let narrowed = seen::tabs(&view).iter().all(|it| members(&island_now).contains(&it.id));
    run.check("focus narrows the strip to one island", narrowed, || view.to_string());
    run.perform("groups.focus");
    let view = run.view();
    run.check("and leaving focus brings them back", seen::tabs(&view).len() == 4, || view.to_string());

    run.perform("groups.stash");
    let view = run.view();
    let stashed = seen::islands(&view).iter().any(|it| it.text == "api" && it.is("stashed"));
    run.check("a stashed island leaves the strip", stashed, || view.to_string());
    let drawn = seen::tabs(&view).len() == 2;
    run.check("its tabs aren't drawn", drawn, || view.to_string());
    seen::press(run, &island.id);
    let view = run.view();
    let back = seen::islands(&view).iter().any(|it| it.text == "api" && !it.is("stashed"));
    run.check("pressing it brings it back", back, || view.to_string());
}
