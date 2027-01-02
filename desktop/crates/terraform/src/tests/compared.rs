//! Two plans side by side, and who uses what a plan takes away.

use std::path::Path;
use std::sync::Arc;

use futures::executor::block_on;
use gpui::TestAppContext;
use overterm_terraform::cause::Sources;
use overterm_terraform::disk::Checkout;
use overterm_terraform::marked::{Mark, Marked};
use overterm_terraform::state::{Listed, State};
use overterm_terraform_run::session::{Contents, PlanRun};
use overterm_terraform_run::{Ask, Scope};
use serde_json::{Value, json};

use super::runs::{planned, ready};
use super::support::{SECRET, Stage, plan};
use crate::lines::Line;
use crate::plan::{Page, Shows};

/// The usual plan with something else in it.
fn other(change: impl FnOnce(&mut Value)) -> String {
    let mut plan: Value = serde_json::from_str(&plan()).unwrap();
    change(&mut plan);
    plan.to_string()
}

/// What is drawn, a line each.
fn drawn(stage: &mut Stage) -> Vec<String> {
    stage.plans(|it, _, _| {
        let said = it.lines.iter().map(|it| match it {
            Line::Title(words) => format!("# {words}"),
            Line::Row { sign, address, what, .. } => format!("{sign} {address} {what}"),
            Line::Said { sign, text, .. } => format!("{sign} {text}"),
            Line::Under { text, .. } => format!("  {text}"),
        });
        said.collect()
    })
}

#[track_caller]
fn compared(stage: &mut Stage) -> Vec<String> {
    stage.until("they are compared", |it| {
        it.plans(|it, _, _| matches!(&it.shows, Shows::Compared(it) if it.said.is_some()))
    });
    drawn(stage)
}

/// By the session alone, as an agent's or another window's is: `scope` of the root at `path`
/// in the checkout at `top`.
fn plans(stage: &mut Stage, top: &Path, path: &str, scope: Scope) -> PlanRun {
    let shared = stage.cx.update(|_, cx| stage.app.read(cx).shared.clone());
    let checkout = Checkout::open(top, &shared.home).unwrap();
    let root = checkout.root(path).unwrap();
    let place = overterm_terraform_run::session::Place {
        checkout: checkout.top().to_owned(),
        root: path.to_owned(),
        workspace: "default".to_owned(),
    };
    let run = block_on(async {
        let program = shared.program(&checkout.top().join(path), false).await.unwrap();
        let ask = Ask { scope, ..Ask::default() };
        shared
            .session
            .plan(&program, &root, place, Mark::default(), &ask, Box::new(|| Ok(None)))
            .await
            .unwrap()
    });
    run.wait(std::time::Duration::from_secs(30));
    run
}

#[gpui::test]
fn the_newer_one_is_said_by_what_it_does_otherwise(cx: &mut TestAppContext) {
    let Some(mut stage) = ready(cx, Marked::default(), |_| {}) else { return };
    stage.click("plan");
    planned(&mut stage);
    assert!(!stage.is_drawn("compare"), "there is nothing to lay it beside");
    let changed = other(|plan| {
        let changes = plan["resource_changes"].as_array_mut().unwrap();
        // The disk goes now, its key is another, and the last rule isn't made.
        changes[0]["change"]["actions"] = json!(["delete", "create"]);
        changes[0]["change"]["after"]["size"] = json!(30);
        changes[0]["change"]["after"]["key"] = json!("acme-hunter3");
        // Here the key of the host is written out.
        changes[1]["change"]["after_sensitive"] = json!({});
        changes[1]["change"]["after"]["key"] = json!("written-out");
        changes.pop();
    });
    stage.desk.says("show.stdout", &changed);
    stage.click("plan");
    planned(&mut stage);
    stage.click("compare");
    let said = compared(&mut stage);
    assert_eq!(
        said,
        [
            "# Riskier than before",
            "± acme_disk.a   update → replace",
            "  size: 20 → 30",
            "  sensitive, not compared: key",
            "# The same with other values",
            "± acme_host.web   replace",
            "  sensitive in one of them alone: key",
            "# Planned before, and no more",
            "+ acme_rule.all[\"three\"]   create no more",
        ]
    );
    let whole = said.join("\n");
    for secret in [SECRET, "acme-hunter3", "written-out"] {
        assert!(!whole.contains(secret), "{secret}");
    }
    assert!(stage.is_drawn("sum 1 gone, 1 with another action, 1 with other values"));
    stage.click("back");
    assert!(stage.is_drawn("apply"));
    assert!(drawn(&mut stage).iter().any(|it| it.contains("acme_host.web")));
}

/// Another root's is about something else, and so is one that only looks, or one of a
/// repository that happens to call its root the same.
#[gpui::test]
fn only_what_can_be_compared_is_offered(cx: &mut TestAppContext) {
    let Some(mut stage) = ready(cx, Marked::default(), |_| {}) else { return };
    let top = stage.desk.top.clone();
    let tree = top.with_file_name("shop-two");
    let strange = top.with_file_name("strange");
    for top in [&tree, &strange] {
        std::fs::create_dir_all(top.join(".git")).unwrap();
        for file in ["main.tf", ".terraform.lock.hcl"] {
            let path = format!("envs/dev/{file}");
            let text = std::fs::read_to_string(stage.desk.top.join(&path)).unwrap();
            std::fs::create_dir_all(top.join("envs/dev")).unwrap();
            std::fs::write(top.join(&path), text).unwrap();
        }
    }
    let in_tree = plans(&mut stage, &tree, "envs/dev", Scope::All);
    plans(&mut stage, &strange, "envs/dev", Scope::All);
    plans(&mut stage, &top, "envs/prod", Scope::All);
    plans(&mut stage, &top, "envs/dev", Scope::Destroy);
    let here = plans(&mut stage, &top, "envs/dev", Scope::All);
    stage.click("plan");
    planned(&mut stage);
    let offered = |stage: &mut Stage| {
        stage.plans(|it, _, cx| {
            let Shows::Plan(run, Some(page)) = &it.shows else { unreachable!() };
            let all = it.comparable(run, page, cx);
            all.into_iter().map(|(tree, run)| (tree, run.id().to_owned())).collect::<Vec<_>>()
        })
    };
    assert_eq!(offered(&mut stage), [("here".to_owned(), here.id().to_owned())]);
    // Its repository has another worktree, as git would say it.
    stage.plans(|it, _, _| {
        let Shows::Plan(_, Some(page)) = &mut it.shows else { unreachable!() };
        let trees = [("here".to_owned(), top.clone()), ("two".to_owned(), tree.clone())].into();
        *page = Arc::new(Page {
            shown: page.shown.clone(),
            chains: Default::default(),
            used: Default::default(),
            sources: Sources::default(),
            branch: None,
            trees,
        });
    });
    let both = [("here", &here), ("two", &in_tree)].map(|(it, run)| (it.into(), run.id().into()));
    assert_eq!(offered(&mut stage), both);
    stage.click("compare");
    assert!(compared(&mut stage).is_empty());
    let beside: &'static str = format!("beside {}", in_tree.id()).leak();
    stage.click(beside);
    compared(&mut stage);
    let is_it = stage.plans(|it, _, _| match &it.shows {
        Shows::Compared(it) => it.other.id() == in_tree.id(),
        _ => false,
    });
    assert!(is_it);
}

const READS: &str = "data \"terraform_remote_state\" \"dev\" {\n  backend = \"s3\"\n  config = {\n    \
                     bucket = \"acme-state\"\n    key    = \"dev.tfstate\"\n    region = \
                     \"eu-west-1\"\n  }\n}\n";

fn has_users(plan: &mut Value) {
    plan["configuration"]["root_module"] = json!({
        "resources": [
            { "address": "acme_disk.a", "mode": "managed", "type": "acme_disk", "name": "a",
              "expressions": { "host": { "references": ["acme_host.web.id", "acme_host.web"] } } },
            { "address": "acme_host.web", "mode": "managed", "type": "acme_host", "name": "web",
              "expressions": {} },
        ],
        "outputs": { "url": {
            "expression": { "references": ["acme_host.web.url", "acme_host.web"] }
        } },
    });
}

/// By their names, once its row is opened, and only under what goes.
#[gpui::test]
fn who_uses_what_goes_is_said(cx: &mut TestAppContext) {
    let is_read = |desk: &super::support::Desk| {
        desk.has("envs/prod/reads.tf", READS);
        desk.says("show.stdout", &other(has_users));
    };
    let Some(mut stage) = ready(cx, Marked::default(), is_read) else { return };
    stage.click("plan");
    planned(&mut stage);
    let is_said = |stage: &mut Stage, words: &str| {
        let said = drawn(stage);
        assert!(said.iter().any(|it| it == words), "{words}\nin\n{}", said.join("\n"));
    };
    assert!(!drawn(&mut stage).join("\n").contains("used by"));
    stage.click("change acme_host.web");
    is_said(&mut stage, "  used by acme_disk.a");
    is_said(&mut stage, "  used by output url");
    is_said(&mut stage, "  this root’s state is read by envs/prod");
    // The state isn't read for it.
    is_said(&mut stage, "  what depends on it in the state isn’t known: State reads that");
    assert!(!stage.desk.bin.join("calls").read_dir().unwrap().any(|it| {
        std::fs::read_to_string(it.unwrap().path()).unwrap().contains("argument state\n")
    }));

    // Once a person has read it.
    let object = |name: &str, depends: &[&str]| {
        json!({ "address": name, "mode": "managed", "type": name.split_once('.').unwrap().0,
            "name": name.split_once('.').unwrap().1, "provider_name": "acme",
            "schema_version": 0, "values": { "key": SECRET }, "sensitive_values": { "key": true },
            "depends_on": depends })
    };
    let state = json!({ "format_version": "1.0", "terraform_version": "1.17.1", "values": {
        "root_module": { "resources": [
            object("acme_host.web", &[]),
            object("acme_name.web", &["acme_host.web"]),
        ] },
    } });
    let place = stage.plans(|it, _, _| match &it.shows {
        Shows::Plan(run, _) => run.place().clone(),
        _ => unreachable!(),
    });
    stage.plans(|it, _, cx| {
        let session = it.session(cx);
        let state = Some(State::read(state.to_string().as_bytes()).unwrap());
        let listed = Listed { addresses: Vec::new(), others: 0 };
        session.keep_state(place.clone(), Contents { listed, state }, session.clock());
        let Shows::Plan(run, _) = &it.shows else { unreachable!() };
        it.show(Shows::Plan(run.clone(), None), cx);
    });
    planned(&mut stage);
    stage.click("change acme_host.web");
    is_said(&mut stage, "  in the state, read just now, on it depends acme_name.web");
    assert!(!drawn(&mut stage).join("\n").contains(SECRET));
}
