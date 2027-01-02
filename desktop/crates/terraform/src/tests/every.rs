//! Every open checkout's roots: the switcher, the page, and what is done from them.

use std::fs;
use std::path::PathBuf;

use gpui::{Entity, TestAppContext};
use overterm_layout::Opening;
use overterm_terraform::marked::Marked;
use overterm_terraform_run::Wrote;

use super::runs::{asks, planned, ready};
use super::support::{Desk, Stage, production, stage};
use crate::ROOTS;
use crate::every_page::{EVERY, Of};
use crate::plan::{Plans, Shows};
use crate::switcher::Switcher;

const LOCAL: &str = "resource \"acme_disk\" \"b\" {}\n";

/// Beside `shop` a second checkout of it, on the same states, and one with a root of its own.
pub fn more_checkouts(desk: &Desk) {
    for (path, text) in [
        ("../shop-new/envs/dev/main.tf", super::support::S3.replace("net", "dev")),
        ("../net/main.tf", LOCAL.to_owned()),
    ] {
        desk.has(path, &text);
    }
    for top in ["shop-new", "net"] {
        fs::create_dir_all(desk.top.parent().unwrap().join(top).join(".git")).unwrap();
    }
}

fn beside(stage: &Stage, name: &str) -> PathBuf {
    stage.desk.top.parent().unwrap().join(name)
}

/// A tab there, in front.
fn open(stage: &mut Stage, folder: PathBuf) {
    let window = stage.window.clone();
    stage.cx.update(|w, cx| {
        window.update(cx, |it, cx| it.open_terminal(Some(folder), Opening::Here, None, w, cx));
    });
    stage.cx.run_until_parked();
}

fn asked(stage: &mut Stage, command: &'static str) {
    stage.cx.update(|w, cx| {
        w.dispatch_action(Box::new(overterm_window::AskPanel(command)), cx);
    });
    stage.cx.run_until_parked();
}

fn switcher(stage: &mut Stage) -> Option<Entity<Switcher>> {
    let window = stage.window.clone();
    stage.cx.update(|_, cx| window.read(cx).laid_over()?.clone().downcast().ok())
}

/// Once all is read.
#[track_caller]
fn lines(stage: &mut Stage, all: usize) -> Vec<String> {
    let mut found = Vec::new();
    stage.until("they are listed", |it| {
        let view = switcher(it).unwrap();
        found = it.cx.update(|_, cx| view.read(cx).lines(cx));
        found.len() == all
    });
    found
}

#[track_caller]
fn shows_page(stage: &mut Stage) {
    let window = stage.window.clone();
    stage.cx.update(|w, cx| {
        window.update(cx, |it, cx| it.show_page(EVERY.id, w, cx).map(|_| ()).unwrap());
    });
    let page = stage.every.clone();
    stage.until("all are read", |it| {
        it.cx.update(|_, cx| {
            let every = page.read(cx).every.read(cx);
            every.was_read && !every.is_reading()
        })
    });
}

fn rows(stage: &mut Stage, of: Of) -> Vec<String> {
    let page = stage.every.clone();
    stage.cx.update(|_, cx| {
        let page = page.read(cx);
        page.rows.iter().map(|it| page.words(it, of)).collect()
    })
}

#[track_caller]
fn card_of(stage: &mut Stage, top: PathBuf, path: &str) {
    stage.until("its card is open", |it| {
        it.roots(|it, _| {
            it.top.as_ref() == Some(&top) && it.card.as_ref().is_some_and(|it| it.path == path)
        })
    });
}

#[gpui::test]
fn the_switcher_goes_to_a_root_of_any_open_checkout(cx: &mut TestAppContext) {
    let desk = Desk::new();
    more_checkouts(&desk);
    let mut stage = stage(cx, desk, Some(Marked::default()));
    let new = beside(&stage, "shop-new");
    open(&mut stage, new.join("envs"));
    let shop = stage.desk.top.clone();
    open(&mut stage, shop.clone());
    asked(&mut stage, "terraform.switch");
    let all = lines(&mut stage, 3);
    assert_eq!(all, ["> shop · envs/dev", "shop · envs/prod", "shop-new · envs/dev"]);
    stage.cx.simulate_input("new dev");
    assert_eq!(lines(&mut stage, 1), ["> shop-new · envs/dev"]);
    stage.cx.simulate_keystrokes("enter");
    card_of(&mut stage, new, "envs/dev");
    assert!(switcher(&mut stage).is_none());
    // To one of the checkout that is in front already.
    asked(&mut stage, "terraform.switch");
    lines(&mut stage, 3);
    stage.cx.simulate_input("prod");
    stage.cx.simulate_keystrokes("enter");
    card_of(&mut stage, shop, "envs/prod");
    assert!(stage.typed.borrow().is_empty());
}

#[gpui::test]
fn its_command_again_puts_it_away_and_esc_does(cx: &mut TestAppContext) {
    let mut stage = stage(cx, Desk::new(), Some(Marked::default()));
    asked(&mut stage, "terraform.switch");
    lines(&mut stage, 2);
    asked(&mut stage, "terraform.switch");
    assert!(switcher(&mut stage).is_none());
    asked(&mut stage, "terraform.terminal");
    lines(&mut stage, 2);
    stage.cx.simulate_input("x");
    stage.cx.simulate_keystrokes("escape");
    assert_eq!(lines(&mut stage, 2).len(), 2);
    stage.cx.simulate_keystrokes("escape");
    assert!(switcher(&mut stage).is_none());
}

#[gpui::test]
fn a_terminal_in_a_root_is_a_plain_shell_in_its_folder(cx: &mut TestAppContext) {
    let mut stage = stage(cx, Desk::new(), Some(Marked::default()));
    asked(&mut stage, "terraform.terminal");
    lines(&mut stage, 2);
    stage.cx.simulate_keystrokes("down enter");
    let folder = stage.desk.top.join("envs/prod");
    assert_eq!(*stage.typed.borrow(), [(folder.clone(), String::new())]);
    asked(&mut stage, "terraform.switch");
    lines(&mut stage, 2);
    stage.cx.simulate_keystrokes("down alt-enter");
    assert_eq!(stage.typed.borrow().len(), 2);
    assert_eq!(stage.typed.borrow()[1].0, folder);
}

#[gpui::test]
fn where_terraform_is_off_the_panel_says_so(cx: &mut TestAppContext) {
    let desk = Desk::new();
    let known = crate::Known { is_on: false, ..desk.known(Some(Marked::default())) };
    let mut stage = stage(cx, desk, Some(Marked::default()));
    let app = stage.app.clone();
    stage.cx.update(|_, cx| app.update(cx, |it, cx| it.set(known, cx)));
    asked(&mut stage, "terraform.switch");
    assert!(switcher(&mut stage).is_none());
    let window = stage.window.clone();
    let shown = stage.cx.update(|_, cx| window.read(cx).shown_panel().map(|it| it.about().id));
    assert_eq!(shown, Some(ROOTS.id));
}

#[gpui::test]
fn a_plan_of_a_chosen_root_takes_the_files_that_were_chosen_for_it(cx: &mut TestAppContext) {
    let values = |desk: &Desk| desk.has("envs/dev/big.tfvars", "size = 20\n");
    let Some(mut stage) = ready(cx, Marked::default(), values) else { return };
    stage.roots(|it, cx| it.choose("envs/dev", "big.tfvars", cx));
    asked(&mut stage, "terraform.plan");
    lines(&mut stage, 2);
    stage.cx.simulate_keystrokes("enter");
    planned(&mut stage);
    let files = stage.plans(|it, _, _| match &it.shows {
        Shows::Plan(run, _) => run.files().to_vec(),
        _ => unreachable!(),
    });
    assert_eq!(files, ["big.tfvars"]);
}

#[gpui::test]
fn production_is_asked_about_from_there_too(cx: &mut TestAppContext) {
    let Some(mut stage) = ready(cx, production("envs/prod"), |_| {}) else { return };
    asked(&mut stage, "terraform.plan");
    lines(&mut stage, 2);
    stage.cx.simulate_keystrokes("down enter");
    stage.until("it asks", |it| asks(it).is_some());
    assert_eq!(super::jobs::calls(&stage, "plan").0, 0);
}

#[gpui::test]
fn the_page_lists_the_roots_of_all_and_who_shares_a_state(cx: &mut TestAppContext) {
    let desk = Desk::new();
    more_checkouts(&desk);
    let mut stage = stage(cx, desk, Some(production("envs/prod")));
    for name in ["shop-new", "net"] {
        let folder = beside(&stage, name);
        open(&mut stage, folder);
    }
    let page = stage.every.clone();
    let reads = |stage: &mut Stage| stage.cx.update(|_, cx| page.read(cx).every.read(cx).reads);
    assert_eq!(reads(&mut stage), 0, "it reads nothing before it is looked at");
    shows_page(&mut stage);
    // The tab in front first.
    assert_eq!(rows(&mut stage, Of::Checkout), ["net", "shop", "shop", "shop-new"]);
    assert_eq!(rows(&mut stage, Of::Root), [".", "envs/dev", "envs/prod", "envs/dev"]);
    assert_eq!(rows(&mut stage, Of::Shares), ["", "shop-new", "", "shop"]);
    assert_eq!(rows(&mut stage, Of::Mark)[1..3], ["", "PRODUCTION"]);
    let summary = stage.cx.update(|_, cx| page.read(cx).summary(cx));
    assert_eq!(summary, "3 checkouts · 4 roots · 1 marked · 2 roots on a shared state");
    let before = reads(&mut stage);
    stage.cx.simulate_keystrokes("/");
    stage.cx.simulate_input("prod");
    assert_eq!(rows(&mut stage, Of::Root), ["envs/prod"]);
    // To the list, which has what is found.
    stage.cx.simulate_keystrokes("enter enter");
    let shop = stage.desk.top.clone();
    card_of(&mut stage, shop, "envs/prod");
    let app = stage.app.clone();
    stage.cx.update(|_, cx| app.update(cx, |_, cx| cx.notify()));
    stage.cx.run_until_parked();
    assert_eq!(reads(&mut stage), before, "nor while another thing is on screen");
}

#[gpui::test]
fn the_page_says_which_plan_is_old(cx: &mut TestAppContext) {
    let Some(mut stage) = ready(cx, Marked::default(), |_| {}) else { return };
    shows_page(&mut stage);
    assert_eq!(rows(&mut stage, Of::Plan), ["", ""]);
    stage.cx.simulate_keystrokes("down p");
    planned(&mut stage);
    stage.until("it is listed", |it| rows(it, Of::Plan)[0].ends_with("just now"));
    assert!(!rows(&mut stage, Of::Plan)[0].starts_with("old"));
    let (session, place) = stage.plans(|it, _, cx| match &it.shows {
        Shows::Plan(run, _) => (it.session(cx), run.place().clone()),
        _ => unreachable!(),
    });
    let command = overterm_terraform::command::command("make apply").unwrap();
    let whole = Wrote::Checkout(place.checkout);
    drop(session.typed(&command, whole, std::time::SystemTime::now()));
    stage.until("it is old", |it| rows(it, Of::Plan)[0].starts_with("old · "));
    let page = stage.every.clone();
    let summary = stage.cx.update(|_, cx| page.read(cx).summary(cx));
    assert_eq!(summary, "1 checkout · 2 roots · 1 old plan");
}

#[gpui::test]
fn the_summary_is_copied_from_anywhere(cx: &mut TestAppContext) {
    let Some(mut stage) = ready(cx, Marked::default(), |_| {}) else { return };
    asked(&mut stage, "terraform.copySummary");
    let says = |stage: &mut Stage| stage.plans(|it, _, _| it.says.clone().unwrap_or_default());
    assert!(says(&mut stage).starts_with("No plan is shown"));
    stage.click("plan");
    planned(&mut stage);
    asked(&mut stage, "terraform.copySummary");
    assert!(says(&mut stage).starts_with("The summary is copied"));
    let copied = super::more::copied(&mut stage);
    assert!(copied.contains("envs/dev") && !copied.contains(super::support::SECRET), "{copied}");
}

/// For a drawing: only while it is on screen, and as an agent would read it.
#[gpui::test]
fn the_plan_on_screen_is_handed_over_masked(cx: &mut TestAppContext) {
    let Some(mut stage) = ready(cx, Marked::default(), |_| {}) else { return };
    let plans = Plans(stage.plans.clone());
    assert!(stage.cx.update(|_, cx| plans.shown(cx)).is_none());
    stage.click("plan");
    planned(&mut stage);
    let (plan, place) = stage.cx.update(|_, cx| plans.shown(cx)).unwrap();
    assert_eq!((&*place.root, &*place.workspace), ("envs/dev", "default"));
    assert!(!plan.changes.is_empty());
    assert!(!format!("{plan:?}").contains(super::support::SECRET));
    let window = stage.window.clone();
    stage
        .cx
        .update(|w, cx| window.update(cx, |it, cx| it.close_aside(crate::plan::PLAN.id, w, cx)));
    stage.cx.run_until_parked();
    assert!(stage.cx.update(|_, cx| plans.shown(cx)).is_none());
}
