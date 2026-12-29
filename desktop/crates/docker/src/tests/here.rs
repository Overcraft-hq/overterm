//! What the rest of the app is told of this computer's containers.

use overterm_platform::process::warden::Guard;
use overterm_platform::process::{Environment, Processes};

use super::*;
use crate::{Place, Wishes};

/// Another page of the app's.
struct Page;

fn names(stage: &mut Stage) -> Vec<String> {
    let hub = stage.hub.clone();
    let read = |it: &Docker, _: &App| {
        let named = |it: crate::Here<'_>| {
            let folder = it.folder.unwrap_or("-");
            format!("{} {folder} {}", it.container.name(), it.usage.is_some())
        };
        it.running_here().map(named).collect()
    };
    hub.read_with(&stage.cx, read)
}

#[gpui::test]
fn what_runs_here_is_followed_for_another_page(cx: &mut TestAppContext) {
    let mut stage = Stage::new(cx);
    let hub = stage.hub.clone();
    let page = stage.cx.update(|_, cx| cx.new(|_| Page)).entity_id();
    assert!(names(&mut stage).is_empty());
    assert_eq!(stage.asked("/containers/json"), 0, "asked for nobody");
    let follow = |stage: &mut Stage, is_shown, reads_use| {
        stage.cx.update(|_, cx| {
            hub.update(cx, |it, cx| it.follow_here(page, is_shown, reads_use, cx));
        });
    };
    follow(&mut stage, true, false);
    let all = |used| {
        [
            "cache - false".to_owned(),
            "shop-db-1 /work/shop false".to_owned(),
            format!("shop-web-1 /work/shop {used}"),
        ]
    };
    stage.until("those that run", |it| names(it).len() == 3);
    assert_eq!(names(&mut stage), all(false));
    // What they use is read for the list that says it alone.
    assert!(!stage.hub.read_with(&stage.cx, |it, _| it.reads_use()));
    follow(&mut stage, true, true);
    stage.until("its use", |it| names(it).contains(&all(true)[2]));
    follow(&mut stage, false, false);
    let rests = |it: &Docker, _: &App| !it.is_shown() && !it.reads_use();
    assert!(stage.hub.read_with(&stage.cx, rests));
}

#[gpui::test]
fn one_is_stopped_by_name_where_the_engine_may_be_changed(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    let hub = stage.hub.clone();
    let may = |stage: &Stage, name: &str| hub.read_with(&stage.cx, |it, _| it.may_stop_here(name));
    let ended = may(&stage, "shop-worker-1").unwrap_err();
    assert!(ended.contains("doesn’t run any more"), "{ended}");
    assert_eq!(may(&stage, "cache"), Ok(None));
    stage.set_engine(serde_json::json!({"writable": false}));
    let refused = may(&stage, "cache").unwrap_err();
    assert!(refused.contains("is read-only"), "{refused}");
    let stopped = hub.read_with(&stage.cx, |it, cx| it.stop_here("cache", cx));
    assert!(stage.cx.foreground_executor().block_test(stopped).is_err());
    assert_eq!(stage.sent("POST", "/containers/r1/stop"), 0);
    stage.set_engine(serde_json::json!({"class": "production"}));
    let scope = may(&stage, "cache").unwrap().expect("production is said");
    assert!(scope.starts_with("PRODUCTION · "), "{scope}");
    let stopped = hub.read_with(&stage.cx, |it, cx| it.stop_here("cache", cx));
    assert_eq!(stage.cx.foreground_executor().block_test(stopped), Ok(()));
    assert_eq!(stage.sent("POST", "/containers/r1/stop"), 1);
    // The way to one from elsewhere.
    stage.cx.update(|window, cx| crate::show_container("shop-db-1".into(), window, cx));
    stage.cx.run_until_parked();
    let is_it = |it: &mut DockerPage, _: &mut Window, _: &mut Context<DockerPage>| {
        it.part().listing.chosen.single() == Some(&Name::Container("d1".into()))
    };
    assert!(stage.update(is_it));
}

/// Its ports aren't this computer's, and nobody asked for its page.
#[gpui::test]
fn an_engine_elsewhere_isnt_connected_for_it(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let folder = tempfile::tempdir().unwrap();
    let place = Place {
        environment: Environment::empty(),
        home: folder.path().to_owned(),
        is_isolated: false,
        processes: Processes::new(Guard::Nobody).unwrap(),
        support: folder.path().join("support"),
        ssh: None,
    };
    let wishes = Wishes { endpoint: "tcp://192.0.2.1:2375".to_owned(), ..Wishes::default() };
    let hub = cx.update(|cx| Docker::new(wishes, place, cx));
    let page = cx.new(|_| Page).entity_id();
    hub.update(cx, |it, cx| it.follow_here(page, true, true, cx));
    for _ in 0..20 {
        std::thread::sleep(Duration::from_millis(5));
        cx.run_until_parked();
    }
    hub.read_with(cx, |it, _| assert!(it.model().is_none() && !it.is_shown()));
}
