//! What the panel says of a checkout.

use gpui::TestAppContext;
use overterm_terraform::marked::{Badge, Marked};

use super::support::{Desk, Stage, production, stage};
use crate::panel::{Fold, Seen};

fn paths(stage: &mut Stage) -> Vec<String> {
    stage.roots(|it, _| match &it.seen {
        Seen::Is(it) => it.list.roots().map(|it| it.path.clone()).collect(),
        _ => Vec::new(),
    })
}

fn badges(stage: &mut Stage) -> Vec<(String, Badge)> {
    stage.roots(|it, _| match &it.seen {
        Seen::Is(it) => it.badges.clone().into_iter().collect(),
        _ => Vec::new(),
    })
}

#[gpui::test]
fn its_roots_and_a_card(cx: &mut TestAppContext) {
    let mut stage = stage(cx, Desk::new(), Some(Marked::default()));
    stage.open("envs/dev");
    assert_eq!(paths(&mut stage), ["envs/dev", "envs/prod"]);
    // Whatever it is called.
    assert_eq!(badges(&mut stage), []);
    let card = stage.roots(|it, _| it.card.clone().unwrap());
    assert!(card.card.state.contains("acme-state"), "{}", card.card.state);
    assert_eq!((&card.card.badge, &card.card.marks), (&None, &None), "nothing is marked anywhere");
    assert!(stage.is_drawn("card"));
    stage.click("root envs/dev");
    assert!(!stage.is_drawn("card"), "a press closes it");
}

#[gpui::test]
fn what_is_marked_later_is_said_at_once(cx: &mut TestAppContext) {
    let mut stage = stage(cx, Desk::new(), Some(Marked::default()));
    stage.open("envs/prod");
    let known = stage.desk.known(Some(production("envs/prod")));
    let app = stage.app.clone();
    stage.cx.update(|_, cx| app.update(cx, |it, cx| it.set(known, cx)));
    stage.until("it is", |it| badges(it) == [("envs/prod".to_owned(), Badge::Production)]);
    stage.until("on its card too", |it| {
        it.roots(|it, _| {
            it.card.as_ref().is_some_and(|it| it.card.badge == Some(Badge::Production))
        })
    });
    // The settings can't be read for a moment: what was known counts.
    let unread = stage.desk.known(None);
    stage.cx.update(|_, cx| app.update(cx, |it, cx| it.set(unread, cx)));
    let before = stage.roots(|it, _| it.reads);
    stage.until("read again", |it| it.roots(|it, _| it.reads) > before || !badges(it).is_empty());
    assert_eq!(badges(&mut stage).len(), 1);
}

#[gpui::test]
fn nothing_is_planned_while_the_marks_arent_read(cx: &mut TestAppContext) {
    let mut stage = stage(cx, Desk::new(), None);
    stage.until("it is listed", |it| paths(it).len() == 2);
    stage.roots(|it, cx| it.press("envs/dev", cx));
    stage.until("it was looked at", |it| it.roots(|it, _| !it.is_opening()));
    assert!(stage.roots(|it, _| it.card.is_none() && it.cannot().is_some()));
    assert!(!stage.is_drawn("plan"));
}

#[gpui::test]
fn it_reads_only_while_it_is_shown(cx: &mut TestAppContext) {
    let mut stage = stage(cx, Desk::new(), Some(Marked::default()));
    stage.open("envs/dev");
    let before = stage.roots(|it, _| it.reads);
    let top = stage.desk.top.clone();
    stage.roots(|it, cx| it.set_shown(false, cx));
    std::fs::create_dir_all(top.join("envs/new")).unwrap();
    std::fs::write(top.join("envs/new/main.tf"), super::support::S3).unwrap();
    stage.roots(|it, cx| it.read(cx));
    assert_eq!(stage.roots(|it, _| it.reads), before);
    stage.roots(|it, cx| it.set_shown(true, cx));
    stage.until("it is there", |it| paths(it).len() == 3);
}

#[gpui::test]
fn a_root_that_comes_is_heard_of(cx: &mut TestAppContext) {
    let mut stage = stage(cx, Desk::new(), Some(Marked::default()));
    stage.open("envs/dev");
    if cfg!(target_os = "linux") {
        return; // Only the top is followed there.
    }
    stage.until("it is followed or can't be", |it| it.roots(|it, _| it.is_following()));
    // A watcher says nothing of what was there as it began.
    std::thread::sleep(std::time::Duration::from_millis(300));
    stage.desk.has("envs/new/main.tf", super::support::S3);
    stage.until("it is there", |it| paths(it).len() == 3);
}

#[gpui::test]
fn what_isnt_run_here_is_typed_for_the_person(cx: &mut TestAppContext) {
    let mut stage = stage(cx, Desk::new(), Some(Marked::default()));
    stage.open("envs/dev");
    stage.click("more");
    let menu = |stage: &mut Stage| {
        let window = stage.window.clone();
        stage.cx.update(|_, cx| window.read(cx).menu_labels(cx))
    };
    let labels = menu(&mut stage).expect("it is open");
    for label in ["Check Drift", "Plan Destroy…", "Init…", "Validate", "Test", "State", "Terminal"]
    {
        assert!(labels.iter().any(|it| it.contains(label)), "{label}: {labels:?}");
    }
    assert!(stage.typed.borrow().is_empty(), "nothing by itself");
}

#[gpui::test]
fn lists_that_fold(cx: &mut TestAppContext) {
    let desk = Desk::new();
    desk.has("examples/small/main.tf", "module \"net\" {\n  source = \"../../modules/net\"\n}\n");
    let mut stage = stage(cx, desk, Some(Marked::default()));
    stage.open("envs/dev");
    assert!(stage.roots(|it, _| !it.is_folded(Fold::Modules) && it.is_folded(Fold::Examples)));
    stage.click("fold Modules");
    assert!(stage.roots(|it, _| it.is_folded(Fold::Modules)));
}

#[gpui::test]
fn off_is_off(cx: &mut TestAppContext) {
    let mut stage = stage(cx, Desk::new(), Some(Marked::default()));
    stage.open("envs/dev");
    let (app, known) = (stage.app.clone(), crate::Known::default());
    let before = stage.roots(|it, _| it.reads);
    stage.cx.update(|_, cx| app.update(cx, |it, cx| it.set(known, cx)));
    stage.roots(|it, cx| it.read(cx));
    assert_eq!(stage.roots(|it, _| it.reads), before);
    assert!(!stage.is_drawn("card"));
}
