//! What refuses a plan, and what a person is asked before one is applied.

use overterm_terraform::apply::{Beside, Place, Planned, Purpose, Question, Unfit, unfit};
use overterm_terraform::marked::{Answer, Judged, Mark, Unknown, Why};
use overterm_terraform::plan::Plan;
use serde_json::{Value, json};

const PRODUCTION: Mark = Mark { is_production: true, is_not_known: false, is_writable: None };

static NOTHING_MARKED: Judged = Judged {
    answer: Answer::NotMarked { unseen: Vec::new() },
    is_writable: None,
    has_marks: false,
};
static MARKED: Judged =
    Judged { answer: Answer::Marked(Why::Set), is_writable: None, has_marks: true };

fn object(address: &str, actions: &[&str], before: Value, after: Value) -> Value {
    let (kind, name) = address.split_once('.').unwrap();
    json!({
        "address": address, "mode": "managed", "type": kind, "name": name,
        "provider_name": "registry.terraform.io/acme/acme",
        "change": {"actions": actions, "before": before, "after": after,
            "before_sensitive": {}, "after_sensitive": {}}
    })
}

fn plan(changes: &[(&str, Value)]) -> Plan {
    let mut plan = json!({
        "format_version": "1.2", "terraform_version": "1.17.1",
        "applyable": true, "complete": true, "errored": false,
        "resource_changes": [
            object("acme_disk.new", &["create"], Value::Null, json!({"size": 1})),
        ],
        "prior_state": {"format_version": "1.0", "terraform_version": "1.17.0"}
    });
    for (name, value) in changes {
        plan[name] = value.clone();
    }
    Plan::read(plan.to_string().as_bytes()).unwrap()
}

fn place() -> Place<'static> {
    Place {
        root: "envs/dev",
        checkout: "acme-infra",
        workspace: "default",
        state: Some("s3 acme-state/dev.tfstate"),
        judged: &NOTHING_MARKED,
        state_elsewhere: None,
    }
}

fn whole(plan: &Plan, purpose: Purpose) -> Planned<'_> {
    Planned { plan, purpose, is_of_some: false, has_overrides: false }
}

fn asked(plan: &Plan, purpose: Purpose, place: &Place<'_>) -> Question {
    let command = "terraform apply".to_owned();
    Question::of(&whole(plan, purpose), place, Beside { command, ..Beside::default() })
}

#[test]
fn what_is_never_applied() {
    let change = |changes: &[(&str, Value)], mark| {
        unfit(&whole(&plan(changes), Purpose::Change), mark).map(|unfit| unfit.to_string())
    };
    let none = Mark::default();
    assert_eq!(change(&[], none), None);
    assert_eq!(change(&[], PRODUCTION), None, "production is asked about, and not refused");
    let only_planned = Mark { is_writable: Some(false), ..Mark::default() };
    assert!(change(&[], only_planned).unwrap().contains("only planned"));
    assert!(change(&[("errored", json!(true))], none).unwrap().contains("error"));
    assert!(change(&[("applyable", json!(false))], none).unwrap().contains("terraform says"));
    let partial = [("complete", json!(false))];
    assert_eq!(change(&partial, none), None);
    assert!(change(&partial, PRODUCTION).unwrap().contains("plan the whole root"));
    let odd = [("wormholes", json!([{"to": "acme-hunter2"}]))];
    let said = change(&odd, none).unwrap();
    assert!(said.contains("(wormholes)") && !said.contains("hunter2"), "{said}");
    let plan = plan(&[]);
    let overrides = Planned { has_overrides: true, ..whole(&plan, Purpose::Change) };
    assert_eq!(unfit(&overrides, none), Some(Unfit::Overrides));
}

/// An older Terraform doesn't say in a plan whether it is complete.
#[test]
fn a_part_is_one_by_what_was_asked_for() {
    let mut plan = plan(&[]);
    plan.is_complete = true;
    let part = Planned { is_of_some: true, ..whole(&plan, Purpose::Change) };
    assert_eq!(unfit(&part, PRODUCTION), Some(Unfit::Partial));
    assert_eq!(unfit(&part, Mark::default()), None);
    let question = Question::of(&part, &place(), Beside::default());
    assert!(question.lines.iter().any(|line| line.starts_with("It is a part of the changes")));
}

#[test]
fn a_look_is_accepted_only_where_it_is_one() {
    let drift = object("acme_disk.a", &["update"], json!({"size": 1}), json!({"size": 2}));
    let found = [("resource_changes", json!([])), ("resource_drift", json!([drift]))];
    let look =
        |changes: &[(&str, Value)]| unfit(&whole(&plan(changes), Purpose::Drift), Mark::default());
    assert_eq!(look(&found), None);
    assert_eq!(look(&[]), Some(Unfit::MoreThanDrift));
    let nothing = [("resource_changes", json!([])), ("applyable", json!(false))];
    assert_eq!(look(&nothing), Some(Unfit::NothingToAccept));

    let question = asked(&plan(&found), Purpose::Drift, &place());
    assert_eq!(question.title, "Accept what changed into the state of envs/dev?");
    assert_eq!((question.typed, question.is_destructive), (None, false));
    assert!(question.lines.iter().any(|line| line.starts_with("Only the state is written")));
}

#[test]
fn the_name_is_typed_where_it_matters() {
    let typed = |purpose, change: fn(&mut Place), changes: &[(&str, Value)]| {
        let mut place = place();
        change(&mut place);
        asked(&plan(changes), purpose, &place).typed
    };
    let nothing: fn(&mut Place) = |_| {};
    let name = Some("envs/dev".to_owned());
    assert_eq!(typed(Purpose::Change, nothing, &[]), None);
    assert_eq!(typed(Purpose::Change, |place| place.judged = &MARKED, &[]), name);
    assert_eq!(typed(Purpose::Drift, |place| place.judged = &MARKED, &[]), name);
    assert_eq!(typed(Purpose::Destroy, nothing, &[]), name);

    // Without a state everything is made. In the default workspace that is a first time.
    let first = [("prior_state", Value::Null)];
    assert_eq!(typed(Purpose::Change, nothing, &first), None);
    let eu: fn(&mut Place) = |place| place.workspace = "eu";
    assert_eq!(typed(Purpose::Change, eu, &first), Some("envs/dev@eu".to_owned()));
    assert_eq!(typed(Purpose::Change, eu, &[]), None);
    assert_eq!(
        typed(Purpose::Change, |place| place.state_elsewhere = Some("acme-infra-2"), &first),
        name
    );
    let mut place = place();
    place.state_elsewhere = Some("acme-infra-2");
    let lines = asked(&plan(&first), Purpose::Change, &place).lines;
    assert!(lines.iter().any(|line| line.contains("acme-infra-2 has one")), "{lines:?}");
}

#[test]
fn a_person_is_told_by_what_it_is_production() {
    let of = |answer, has_marks| {
        let judged = Judged { answer, is_writable: None, has_marks };
        let place = Place { judged: &judged, ..place() };
        let Question { title, scope, lines, typed, is_production, .. } =
            asked(&plan(&[]), Purpose::Change, &place);
        assert_eq!(typed.is_some(), is_production, "whatever counts as it wants the name");
        (title, scope.split(" · ").next().unwrap().to_owned(), lines[1].clone())
    };
    let plain = "Apply this plan to envs/dev?";
    let said = |title: &str, scope: &str, line: &str| {
        (title.to_owned(), scope.to_owned(), line.to_owned())
    };
    let account = Answer::Marked(Why::Account("123456789012".to_owned()));
    assert_eq!(
        of(account, true),
        said(
            "Apply this plan to production, envs/dev?",
            "PRODUCTION",
            "Production: account 123456789012"
        )
    );
    assert_eq!(
        of(Answer::NotKnown(Unknown::Files(vec!["main.tf".to_owned()])), true),
        said(
            "Apply this plan to envs/dev, which may be production?",
            "MAY BE PRODUCTION",
            "May be production: main.tf can't be read, or not all of it"
        )
    );
    // One who marks some may have forgotten this one. One who marks none hears nothing of it.
    let unseen = |names: &[&str]| Answer::NotMarked {
        unseen: names.iter().map(|name| (*name).to_owned()).collect(),
    };
    assert_eq!(of(unseen(&[]), true), said(plain, "envs/dev", "Not marked as production"));
    let (_, _, line) = of(unseen(&["backend key"]), true);
    assert!(line.ends_with("only terraform knows what this says: backend key"), "{line}");
    let counts = "Plan: 1 to add, 0 to change, 0 to destroy.  +1 ~0 -0 ±0";
    assert_eq!(of(unseen(&[]), false), said(plain, "envs/dev", counts));
}

#[test]
fn a_state_that_moves_on_is_a_sentence_of_its_own() {
    let from = |version: &str| {
        let prior = json!({"format_version": "1.0", "terraform_version": version});
        asked(&plan(&[("prior_state", prior)]), Purpose::Change, &place()).moves
    };
    assert_eq!(from("1.17.0"), None);
    assert_eq!(from("1.18.2"), None, "terraform refuses that itself");
    let moves = from("1.9.8").unwrap();
    assert!(moves.contains("to Terraform 1.17. Whoever has 1.9 can't"), "{moves}");
}

#[test]
fn what_goes_and_what_may_be_the_worst_is_named() {
    let changes = json!([
        object("acme_disk.old", &["delete"], json!({"size": 1}), Value::Null),
        object("acme_net.\u{202e}a", &["delete", "create"], json!({"a": 1}), json!({"a": 2})),
        object("acme_disk.kept", &["update"], json!({"size": 1}), json!({"size": 2})),
        object(
            "acme_db.main",
            &["update"],
            json!({"deletion_protection": true, "ingress": [{"cidr": "10.0.0.0/8"}]}),
            json!({"deletion_protection": false, "ingress": [{"cidr": "0.0.0.0/0"}]})
        ),
    ]);
    let question = asked(&plan(&[("resource_changes", changes)]), Purpose::Change, &place());
    assert!(question.is_destructive);
    let expected = [
        "In acme-infra",
        "Plan: 1 to add, 2 to change, 2 to destroy.  +0 ~2 -1 ±1",
        "Destroyed, replaced, forgotten, invoked (2):",
        "  acme_disk.old (delete)",
        "  acme_net.\\u{202E}a (replace)",
        "Changes that can be the worst, by their names (1):",
        "  acme_db.main: deletion_protection, ingress, open to everybody",
        "terraform apply",
    ];
    assert_eq!(question.lines, expected);
    assert_eq!(question.scope, "envs/dev · default · s3 acme-state/dev.tfstate");
}

#[test]
fn no_more_are_named_than_a_person_reads() {
    let changes: Vec<Value> = (0..60)
        .map(|at| object(&format!("acme_disk.a{at}"), &["delete"], json!({}), Value::Null))
        .collect();
    let question = asked(&plan(&[("resource_changes", json!(changes))]), Purpose::Change, &place());
    assert!(question.lines.contains(&"  and 10 more".to_owned()));
    assert_eq!(question.lines.iter().filter(|line| line.starts_with("  acme_disk")).count(), 50);
}
