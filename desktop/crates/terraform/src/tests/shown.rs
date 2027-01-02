//! What the panel says of a checkout.

use gpui::TestAppContext;
use overterm_layout::Opening;
use overterm_terraform::marked::{Badge, Marked};

use super::support::{Desk, Stage, production, stage};
use crate::panel::{Fold, ROOTS, Seen};
use crate::plan::PLAN;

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
    // Once nobody knows them it isn't said any more that it is known.
    let unread = stage.desk.known(None);
    stage.cx.update(|_, cx| app.update(cx, |it, cx| it.set(unread, cx)));
    stage.until("its card says so", |it| {
        it.roots(|it, _| {
            it.card.as_ref().is_some_and(|it| it.card.badge == Some(Badge::MarksNotRead))
        })
    });
}

/// Neither while nobody knows them, nor while one is nothing that can be read.
#[gpui::test]
fn marks_that_arent_read_make_every_root_count_as_production(cx: &mut TestAppContext) {
    let odd = Marked::new([], "", ["12345678901".to_owned()], []);
    for marked in [None, Some(odd)] {
        let mut stage = stage(cx, Desk::new(), marked);
        stage.open("envs/dev");
        let (badge, words) = stage.roots(|it, _| {
            let card = &it.card.as_ref().unwrap().card;
            (card.badge, card.marks.clone())
        });
        assert_eq!(badge, Some(Badge::MarksNotRead));
        assert!(words.unwrap().contains("isn't read"));
        assert!(stage.is_drawn("plan"));
        let said = stage.roots(|it, _| match &it.seen {
            Seen::Is(overview) => overview.marks.clone(),
            _ => Vec::new(),
        });
        assert_eq!(said.len(), 1, "once for all: {said:?}");
    }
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
    // Nor for another tab, nor back at this one.
    let (elsewhere, window) = (stage.desk.bin.clone(), stage.window.clone());
    stage.cx.update(|w, cx| {
        window.update(cx, |it, cx| it.open_terminal(Some(elsewhere), Opening::Here, None, w, cx));
    });
    stage.cx.run_until_parked();
    stage.cx.update(|w, cx| {
        window.update(cx, |it, cx| {
            let first = it.tabs().iter().next().unwrap().id;
            it.go_to(first, w, cx);
        });
    });
    stage.cx.run_until_parked();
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
    // For the next window, and only while it isn't as the panel comes.
    let kept = |stage: &mut Stage| {
        stage.cx.update(|_, cx| overterm_window::look::<Vec<Fold>>("terraform", "folds", cx))
    };
    assert_eq!(kept(&mut stage), Some(vec![Fold::Modules]));
    stage.click("fold Modules");
    assert_eq!(kept(&mut stage), None);
}

/// As the last window left them; what nobody can read is passed over.
#[gpui::test]
fn lists_stay_as_they_were_left(cx: &mut TestAppContext) {
    cx.update(|cx| overterm_window::keep_look("terraform", "folds", &["examples"], cx));
    let mut again = stage(cx, Desk::new(), Some(Marked::default()));
    assert!(again.roots(|it, _| !it.is_folded(Fold::Examples) && !it.is_folded(Fold::Modules)));
    cx.update(|cx| overterm_window::keep_look("terraform", "folds", &["other"], cx));
    let mut other = stage(cx, Desk::new(), Some(Marked::default()));
    assert!(other.roots(|it, _| it.is_folded(Fold::Examples)));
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

/// In a window with no room for the panel, a terminal and a view, the plans it opens leave the
/// panel beside them: its card says which root they are of.
#[gpui::test]
fn the_panel_stays_beside_the_plans_it_opened(cx: &mut TestAppContext) {
    let mut stage = stage(cx, Desk::new(), Some(Marked::default()));
    stage.cx.simulate_resize(gpui::size(gpui::px(900.0), gpui::px(800.0)));
    stage.cx.run_until_parked();
    let (roots, window) = (stage.roots.clone(), stage.window.clone());
    stage.cx.update(|w, cx| roots.update(cx, |it, cx| it.show_plans(w, cx)));
    stage.cx.run_until_parked();
    let shown = stage.cx.update(|_, cx| {
        let it = window.read(cx);
        let id = |it: &std::rc::Rc<dyn overterm_window::Panel>| it.about().id;
        (it.shown_panel().map(id), it.shown_aside().map(id))
    });
    assert_eq!(shown, (Some(ROOTS.id), Some(PLAN.id)));
}
