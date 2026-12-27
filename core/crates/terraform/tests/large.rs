//! A plan as large as they get, and how long it takes:
//! `cargo test --release -p overterm-terraform --test large -- --ignored --nocapture`.

mod common;

use std::time::Instant;

use overterm_terraform::agent::{self, MOST_LINES, Of};
use overterm_terraform::plan::Plan;
use overterm_terraform::state::State;
use serde_json::{Value, json};

/// A resource's values: twenty tags, a text of a kilobyte, a secret that is
/// marked in one place and stands in another too.
fn values(at: usize, rev: usize) -> Value {
    let secret = format!("acme-pw-{at}-{:08x}", at.wrapping_mul(2_654_435_761) & 0xFFFF_FFFF);
    let filler = "acme-filler-".repeat(85);
    let mut tags = json!({ "label0": format!("acme-{rev}") });
    for tag in 1..20 {
        tags[format!("label{tag}")] = json!(format!("acme-{tag}"));
    }
    json!({
        "input": { "result": secret, "note": format!("{filler}{rev}"), "tags": tags },
        "output": { "copy": secret, "note": filler },
    })
}

/// `count` resources, every one changed, or one in a hundred.
fn plan(count: usize, is_all: bool) -> Vec<u8> {
    let marked = json!({ "input": { "result": true } });
    let resources = (0..count).map(|at| {
        let action = if is_all || at % 100 == 0 { "update" } else { "no-op" };
        json!({
            "address": format!("terraform_data.acme[{at}]"), "index": at, "mode": "managed",
            "type": "terraform_data", "name": "acme",
            "provider_name": "terraform.io/builtin/terraform",
            "change": {
                "actions": [action], "before": values(at, at), "after": values(at, at + 1),
                "after_unknown": {}, "before_sensitive": marked, "after_sensitive": marked,
            },
        })
    });
    let resources: Vec<Value> = resources.collect();
    json!({ "format_version": "1.2", "resource_changes": resources }).to_string().into_bytes()
}

fn state(count: usize) -> Vec<u8> {
    let resources = (0..count).map(|at| {
        json!({
            "address": format!("terraform_data.acme[{at}]"), "index": at, "type": "terraform_data",
            "name": "acme", "values": values(at, at),
            "sensitive_values": { "input": { "result": true } },
        })
    });
    let resources: Vec<Value> = resources.collect();
    let values = json!({ "root_module": { "resources": resources } });
    json!({ "format_version": "1.0", "values": values }).to_string().into_bytes()
}

#[test]
fn every_secret_of_many_is_masked() {
    let read = Plan::read(&plan(300, true)).unwrap();
    assert_eq!(read.changes.len(), 300);
    let changed: Vec<String> = read.changes[7].changed.iter().map(ToString::to_string).collect();
    assert_eq!(changed, ["input.note", "input.tags.label0"]);
    let said = agent::plan(&read.for_agent(), &Of::default(), MOST_LINES);
    common::assert_kept_back(&format!("{read:?}{said}"), &["acme-pw-"]);
    let read = State::read(&state(300)).unwrap();
    common::assert_kept_back(&format!("{read:?}"), &["acme-pw-"]);
}

#[test]
#[ignore = "measures, in release"]
fn how_long_it_takes() {
    let plans = [(2_000, true), (20_000, true), (20_000, false)];
    for (count, is_all) in plans {
        let json = plan(count, is_all);
        let started = Instant::now();
        let read = Plan::read(&json).unwrap();
        let took = started.elapsed();
        let started = Instant::now();
        let said = agent::plan(&read.for_agent(), &Of::default(), MOST_LINES);
        println!(
            "a plan of {count}, {} changed, {} MB: read in {took:?}, said in {:?} ({} bytes)",
            read.counts().update,
            json.len() >> 20,
            started.elapsed(),
            said.len()
        );
    }
    let json = state(20_000);
    let started = Instant::now();
    let read = State::read(&json).unwrap();
    let took = started.elapsed();
    println!("a state of {}, {} MB: {took:?}", read.resources.len(), json.len() >> 20);
}
