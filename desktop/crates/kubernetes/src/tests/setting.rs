//! Context Settings: what is written, and what is asked before.

use std::collections::BTreeMap;

use overterm_kube::settings::draft::{CONTEXTS, FAVOURITES, PINNED};
use overterm_settings::value::Value;
use serde_json::json;

use super::*;
use crate::setting::Writes;

type File = Rc<RefCell<BTreeMap<&'static str, Value>>>;

impl Stage {
    /// The settings are written into this, and hold at once.
    fn writes(contexts: serde_json::Value, cx: &mut TestAppContext) -> (Self, File) {
        let contexts = Value::from_json(&contexts).unwrap();
        let file: File = Rc::new(RefCell::new([(CONTEXTS, contexts)].into()));
        let of = |file: &File| {
            let list = |key| Some(file.borrow().get(key)?.as_list()?.to_vec());
            Options {
                contexts: overterm_kube::settings::of_contexts(file.borrow().get(CONTEXTS)),
                pinned: list(PINNED).unwrap_or_default(),
                favourites: list(FAVOURITES).unwrap_or_default(),
                ..options()
            }
        };
        let mut stage = Self::with(of(&file), cx);
        let (into, clusters) = (file.clone(), stage.clusters.downgrade());
        let writes: Writes = Rc::new(move |key, becomes, cx| {
            let (tells, told) = futures::channel::oneshot::channel();
            let value = becomes(into.borrow().get(key));
            let done = value.map(|it| _ = into.borrow_mut().insert(key, it));
            let _ = tells.send(done);
            let now = of(&into);
            let _ = clusters.update(cx, |it, cx| it.set(now, cx));
            told
        });
        stage.clusters.update(&mut stage.cx, |it, _| it.writes = Some(writes));
        stage.toggle();
        stage.until("its pods are there", |it| !it.names().is_empty());
        (stage, file)
    }

    fn opens_setting(&mut self) {
        self.update(|it, window, cx| it.open_setting("fake-dev", window, cx));
        self.cx.run_until_parked();
    }

    fn why_unwritten(&mut self) -> Option<String> {
        self.update(|it, _, _| match &it.over {
            Some(Over::Setting(it)) => it.why.clone(),
            _ => panic!("it isn't open"),
        })
    }

    fn is_open(&mut self) -> bool {
        self.update(|it, _, _| matches!(it.over, Some(Over::Setting(_))))
    }
}

fn has(file: &File, key: &str) -> serde_json::Value {
    serde_json::from_str(&file.borrow()[key].json()).unwrap()
}

#[gpui::test]
fn a_context_is_named_and_marked_from_the_page(cx: &mut TestAppContext) {
    let kept = json!({ "fake-dev": { "loki": "logs" }, "other": { "class": "local" } });
    let (mut stage, file) = Stage::writes(kept, cx);
    stage.opens_setting();
    stage.types("Dev");
    stage.keys("tab");
    stage.types("Shop");
    stage.press("class Production");
    stage.press("save the settings");
    assert!(stage.why_unwritten().unwrap().starts_with("Shop: "));
    assert_eq!(has(&file, CONTEXTS)["fake-dev"], json!({ "loki": "logs" }));
    stage.keys("escape");
    assert!(!stage.is_open());

    stage.opens_setting();
    stage.types("Dev");
    stage.press("class Production");
    stage.press("save the settings");
    stage.until("it is closed", |it| !it.is_open());
    let wanted = json!({
        "fake-dev": { "class": "production", "displayName": "Dev", "loki": "logs" },
        "other": { "class": "local" },
    });
    assert_eq!(has(&file, CONTEXTS), wanted);
    stage.until("the page has it", |it| {
        it.update(|it, _, _| it.looks.as_ref().is_some_and(|it| it.context.is_production()))
    });
    assert!(stage.fake.requests().iter().all(|it| it.method == "GET"));
}

#[gpui::test]
fn production_is_made_another_only_by_its_name(cx: &mut TestAppContext) {
    let kept = json!({ "fake-dev": { "class": "production" } });
    let (mut stage, file) = Stage::writes(kept.clone(), cx);
    stage.opens_setting();
    stage.press("class Remote");
    stage.press("save the settings");
    assert!(stage.is_open());
    stage.types("fake");
    stage.keys("enter");
    assert!(
        stage.why_unwritten().unwrap().contains("type fake-dev"),
        "{:?}",
        stage.why_unwritten()
    );
    assert_eq!(has(&file, CONTEXTS), kept);
    stage.types("-dev");
    stage.keys("enter");
    stage.until("it is closed", |it| !it.is_open());
    assert_eq!(has(&file, CONTEXTS), json!({ "fake-dev": { "class": "remote" } }));
}

#[gpui::test]
fn a_context_is_pinned_and_hidden(cx: &mut TestAppContext) {
    let (mut stage, file) = Stage::writes(json!({}), cx);
    stage.update(|it, _, cx| it.pin_context("fake-dev".into(), true, cx));
    stage.cx.run_until_parked();
    assert_eq!(has(&file, PINNED), json!(["fake-dev"]));
    stage.update(|it, _, cx| it.hide_context("fake-prod".into(), true, cx));
    let is_hidden = |it: &mut Stage| {
        it.clusters.read_with(&it.cx, |it, _| {
            it.contexts.get("fake-prod").is_some_and(|it| it.settings.is_hidden)
        })
    };
    stage.until("it is hidden", is_hidden);
    stage.update(|it, _, cx| it.hide_context("fake-prod".into(), false, cx));
    stage.until("it is there again", |it| !is_hidden(it));
    assert_eq!(has(&file, CONTEXTS), json!({}));
    assert_eq!(stage.update(|it, _, cx| it.context_menu("fake-dev", cx).len()), 5);
    // Whoever has no settings to write says so.
    stage.clusters.update(&mut stage.cx, |it, _| it.writes = None);
    stage.opens_setting();
    assert_eq!(stage.says(), crate::setting::NO_SETTINGS);
}

#[gpui::test]
fn a_kind_is_made_a_favourite(cx: &mut TestAppContext) {
    let (mut stage, file) = Stage::writes(json!({}), cx);
    stage.press("favourite");
    assert_eq!(has(&file, FAVOURITES), json!(["pods"]));
    stage.cx.run_until_parked();
    assert!(stage.cx.debug_bounds("star pods").is_some());
    assert_eq!(stage.update(|it, _, cx| it.kind_menu("pods", cx).len()), 1);
    stage.press("favourite");
    assert_eq!(has(&file, FAVOURITES), json!([]));
}
