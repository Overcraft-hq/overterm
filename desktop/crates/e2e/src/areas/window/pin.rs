//! Swift's `pin`, check 9: the tab menu's Color offers the swatches. With it,
//! Pin Tab puts the tab first and Unpin gives it back.

use super::seen;
use crate::{Run, Scenario};

pub fn scenario() -> Scenario {
    Scenario::new("a tab's Color offers every swatch, and pinning puts it first", steps)
}

const SWATCHES: [&str; 9] =
    ["Red", "Orange", "Yellow", "Green", "Cyan", "Blue", "Purple", "Pink", "Gray"];

fn steps(run: &mut Run<'_>) {
    run.perform("tabs.new");
    let view = run.view();
    let tabs = seen::tabs(&view);
    run.check("two tabs", tabs.len() == 2, || view.to_string());
    let Some(second) = tabs.get(1).map(|it| it.id.clone()) else { return };
    seen::press(run, &format!("{second}.menu"));
    let view = run.view();
    let rows: Vec<String> = seen::all(&view, "row").into_iter().map(|it| it.text).collect();
    run.check("the tab's menu offers Color", rows.iter().any(|it| it == "Color"), || {
        format!("{rows:?}")
    });
    seen::press(run, "menu.Color");
    let view = run.view();
    let rows: Vec<String> = seen::all(&view, "row").into_iter().map(|it| it.text).collect();
    let every = SWATCHES.iter().all(|swatch| rows.iter().any(|it| it.contains(swatch)));
    run.check("Color submenu has the swatches", every, || format!("{rows:?}"));
    seen::press(run, "menu.Green");
    let view = run.view();
    let green = seen::tabs(&view).iter().any(|it| it.id == second && it.is("green"));
    run.check("a swatch colours the tab", green, || view.to_string());

    if run.perform("tabs.pin") {
        let view = run.view();
        let first = seen::tabs(&view).first().is_some_and(|it| it.id == second && it.is("pinned"));
        run.check("Pin Tab moves it first", first, || view.to_string());
        run.perform("tabs.pin");
        let view = run.view();
        let back = seen::tabs(&view).iter().all(|it| !it.is("pinned"));
        run.check("Unpin restores it", back, || view.to_string());
    }
}
