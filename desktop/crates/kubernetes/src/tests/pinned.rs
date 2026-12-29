//! The pinned contexts beside each other.

use overterm_kube_fake::Reply;

use super::*;
use crate::page::Shows;

fn pins(stage: &mut Stage, names: &[&str]) {
    let pinned = names.iter().map(|it| (*it).to_owned()).collect();
    let options = Options { pinned, ..options() };
    stage.clusters.update(&mut stage.cx, |it, cx| it.set(options, cx));
}

fn cards(stage: &mut Stage) -> Vec<(String, Option<Vec<String>>)> {
    stage.update(|it, _, cx| {
        let Some(glance) = it.looks.as_ref().and_then(|it| it.glance.as_ref()) else {
            return Vec::new();
        };
        let cards = glance.read(cx).pinned.cards.iter().map(|it| {
            let said = it.health.as_ref().map(|it| match it {
                Ok(it) => it.wrong.iter().chain(&it.unread).cloned().collect(),
                Err(why) => vec![why.clone()],
            });
            (it.context.clone(), said)
        });
        cards.collect()
    })
}

#[gpui::test]
fn a_card_for_each_other_pinned_context(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    pins(&mut stage, &["fake-dev", "kind-shop", "gone"]);
    let nodes = "/api/v1/nodes?limit=500";
    stage.fake.says(nodes, Some(Reply::json(403, "{\"message\":\"nodes are forbidden\"}")));
    stage.update(|it, _, cx| it.show_section(Section::Overview, cx));
    stage.until("its card", |it| cards(it).iter().any(|it| it.1.is_some()));
    let all = cards(&mut stage);
    assert_eq!(all.len(), 1, "not the one that shows, nor one that isn't there: {all:?}");
    let (name, said) = &all[0];
    let said = said.as_ref().unwrap();
    assert_eq!(name, "kind-shop");
    assert!(said.iter().any(|it| it.contains("nodes are forbidden")), "{said:?}");
    // It is read again while it shows, and not when it doesn't.
    let count = |stage: &Stage| stage.fake.asked().iter().filter(|it| it.contains(nodes)).count();
    let before = count(&stage);
    stage.cx.executor().advance_clock(crate::pinned::APART);
    stage.until("again", |it| count(it) > before);
    stage.update(|it, _, cx| it.show_kind("pods", cx));
    stage.cx.run_until_parked();
    let before = count(&stage);
    stage.cx.executor().advance_clock(crate::pinned::APART * 2);
    stage.cx.run_until_parked();
    assert_eq!(count(&stage), before);
}

#[gpui::test]
fn one_kind_of_all_pinned_contexts(cx: &mut TestAppContext) {
    let mut stage = Stage::shown(cx);
    stage.until("its pods", |it| !it.names().is_empty());
    stage.types("P");
    assert!(stage.says().starts_with("No context is pinned"));
    pins(&mut stage, &["fake-dev", "fake-prod", "kind-shop"]);
    stage.types("P");
    let said = |stage: &mut Stage| {
        stage.update(|it, _, _| it.everywhere.as_ref().map(|it| it.said()).unwrap_or_default())
    };
    stage.until("all were read", |it| {
        let said = said(it);
        said.len() == 3 && !said.iter().any(|it| it.contains("reading"))
    });
    let rows = |stage: &mut Stage| {
        stage.update(|it, _, _| {
            let lines = &it.everywhere.as_ref().unwrap().merged.lines;
            let name = |it: &overterm_kube_rows::pinned::Line| {
                format!("{} {}", it.cells[0], it.id.as_ref())
            };
            lines.iter().map(name).collect::<Vec<_>>()
        })
    };
    let all = rows(&mut stage);
    let of = |name: &str| all.iter().filter(|it| it.starts_with(name)).count();
    assert!(of("fake-dev") > 0 && of("fake-prod") > 0, "{all:?}");
    // Nothing is done to a row of it.
    stage.keys("down");
    for sign in ["r", "+", "y"] {
        stage.types(sign);
        assert!(stage.says().starts_with("Nothing is done"), "{sign}");
        assert!(stage.question_of().is_none());
    }
    stage.update(|it, _, cx| it.set_filter("fake-prod", cx));
    let left = rows(&mut stage);
    assert!(!left.is_empty() && left.iter().all(|it| it.starts_with("fake-prod ")), "{left:?}");
    let first = left[0].strip_prefix("fake-prod ").unwrap().to_owned();
    stage.keys("home");
    stage.keys("enter");
    stage.until("it is on its own page", |it| {
        it.update(|it, _, _| {
            let is_there = it.looks.as_ref().is_some_and(|it| it.context.name == "fake-prod");
            is_there
                && it.shows == Shows::List
                && it.everywhere.is_none()
                && it.opened_detail().is_some_and(|it| first.ends_with(&*it.place.name))
        })
    });

    // Back is the list of the one that shows.
    stage.keys("escape");
    stage.types("P");
    assert!(stage.update(|it, _, _| it.shows == Shows::Pinned));
    stage.keys("escape");
    assert!(stage.update(|it, _, _| it.shows == Shows::List && it.kind == "pods"));
}
