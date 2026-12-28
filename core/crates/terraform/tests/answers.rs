//! A plan's page answered as Swift answers it: `Tests/Answers/terraform`.

use std::collections::{BTreeMap, BTreeSet};

use overterm_answers::{load, text};
use overterm_terraform::cause::{self, AtLine, Chains, ChangedLines, Link, Place, Sources};
use overterm_terraform::difference::{Attributes, Line};
use overterm_terraform::plan::Plan;
use overterm_terraform::rows::{self, Chip, Group, Grouping, Query, Row, Section, Shown};
use overterm_terraform::value::Value as Attribute;
use serde_json::{Value, json};

fn plan(input: &Value) -> Plan {
    Plan::read(text(input, "plan").as_bytes()).unwrap()
}

fn row(row: &Row, plan: &Plan) -> Value {
    let section = match row.section {
        Section::Drift => "drift",
        Section::Risky => "risky",
        Section::Actions => "actions",
        Section::Changes => "changes",
        Section::Moved => "moved",
        Section::Imported => "imported",
        Section::Reads => "reads",
    };
    json!({
        "section": section,
        "sign": row.sign(plan).to_string(),
        "address": row.address(plan),
        "what": row.what(plan),
        "count": row.count(),
        "members": row.changes(plan).map(|change| &*change.address).collect::<Vec<_>>(),
    })
}

fn all(rows: &[Row], plan: &Plan) -> Value {
    rows.iter().map(|one| row(one, plan)).collect()
}

/// Swift writes a place in what forces a replacement as `d.0.size`, and `d[0].size` where it
/// lists the attributes.
fn one_spelling(answer: Value) -> Value {
    serde_json::from_str(&answer.to_string().replace("d.0.size forces", "d[0].size forces"))
        .unwrap()
}

fn shown(input: &Value) -> Shown {
    let chips = input["chips"].as_array().into_iter().flatten().map(|chip| match chip.as_str() {
        Some("replace") => Chip::Replace,
        Some("delete") => Chip::Delete,
        Some("update") => Chip::Update,
        Some("create") => Chip::Create,
        Some("drift") => Chip::Drift,
        Some("moved") => Chip::Moved,
        Some("imported") => Chip::Imported,
        other => panic!("{other:?}"),
    });
    Shown { query: Query::read(text(input, "filter")), chips: chips.collect::<BTreeSet<_>>() }
}

#[test]
fn rows_under_every_filter() {
    load("terraform", "plan-rows").check_normalized(one_spelling, |input| {
        let plan = plan(input);
        all(&rows::rows(&plan, &shown(input), &Chains::default()), &plan)
    });
}

#[test]
fn rows_in_groups() {
    load("terraform", "plan-groups").check_normalized(one_spelling, |input| {
        let plan = plan(input);
        let by = match text(input, "by") {
            "section" => Grouping::Section,
            "module" => Grouping::Module,
            _ => Grouping::Kind,
        };
        let rows = rows::rows(&plan, &shown(input), &Chains::default());
        let group = |group: &Group| {
            json!({
                "title": group.title, "resources": group.count(), "rows": all(&group.rows, &plan),
            })
        };
        rows::groups(&plan, rows, by).iter().map(group).collect()
    });
}

fn files(input: &Value, field: &str) -> Vec<(String, String)> {
    let word = |file: &Value, at: usize| file[at].as_str().unwrap().to_owned();
    let files = input[field].as_array().unwrap().iter();
    files.map(|file| (word(file, 0), word(file, 1))).collect()
}

fn borrowed(files: &[(String, String)]) -> impl Iterator<Item = (&str, &str)> {
    files.iter().map(|(path, text)| (&**path, &**text))
}

#[test]
fn chains_down_to_the_changed_line() {
    load("terraform", "plan-causes").check(|input| {
        let plan = plan(input);
        let (config, values) = (files(input, "config"), files(input, "values"));
        let sources = Sources::read(borrowed(&config), borrowed(&values));
        let mut changed = ChangedLines::default();
        for (file, lines) in input["lines"].as_object().unwrap() {
            for line in lines.as_array().unwrap() {
                let line = line.as_u64().unwrap() as usize;
                changed.add(file, line..=line);
            }
        }
        let chains = Chains::of(&plan, &sources, &changed);
        let mut from: BTreeMap<&str, BTreeMap<String, Vec<&str>>> = BTreeMap::new();
        for (place, changes) in chains.from_changed_lines() {
            let addresses = changes.iter().map(|at| &*plan.changes[*at].address).collect();
            from.entry(&place.file).or_default().insert(place.line.to_string(), addresses);
        }
        json!({ "chains": chains.by_address(&plan), "from": from })
    });
}

#[test]
fn a_filter_by_a_line() {
    load("terraform", "plan-at-line").check(|input| {
        let line = input["line"].as_u64().unwrap() as usize;
        let place = Place { file: text(input, "file").to_owned(), line };
        let links = [Link::Line { place, is_changed: false }];
        json!(AtLine::read(text(input, "word")).map(|at| at.is_in(&links)))
    });
}

#[test]
fn lines_that_a_branch_has_added() {
    let answers = load("terraform", "plan-changed-lines");
    answers.check(|input| {
        let changed = ChangedLines::read(text(input, "diff"));
        let mut found: BTreeMap<&str, Vec<usize>> = BTreeMap::new();
        for file in ["main.tf", "envs/new.tfvars", "gone.tf", "README.md", "envs/prod.tfvars.json"]
        {
            for line in 0..40 {
                if changed.has(&Place { file: file.to_owned(), line }) {
                    found.entry(file).or_default().push(line);
                }
            }
        }
        json!(found)
    });
    answers.survives("diff", 64, ChangedLines::read);
}

/// As Swift says one in its list: what can't be shown by its own words.
fn said(value: Option<&Attribute>) -> Value {
    json!(value.map(|value| match value {
        Attribute::Sensitive => "••••••".to_owned(),
        Attribute::Unknown => "known after apply".to_owned(),
        value => value.said(400),
    }))
}

#[test]
fn attributes_before_and_after() {
    /// Foundation writes a space before the colon.
    fn laid_out(mut answer: Value) -> Value {
        for change in answer["changed"].as_array_mut().unwrap() {
            for line in change["lines"].as_array_mut().into_iter().flatten() {
                *line = json!(line.as_str().unwrap().replace("\" : ", "\": "));
            }
        }
        // Swift has them in the order of their spelling.
        let changed = answer["changed"].as_array_mut().unwrap();
        changed.sort_by_key(|change| change["path"].as_str().unwrap().to_owned());
        answer
    }
    load("terraform", "plan-attributes").check_normalized(laid_out, |input| {
        let plan = plan(input);
        let found = Attributes::of(&plan.changes[0]);
        let changed = found.changed.iter().map(|one| {
            let line = |line: &Line| match line {
                Line::Same(text) => format!("  {text}"),
                Line::Gone(text) => format!("- {text}"),
                Line::New(text) => format!("+ {text}"),
                Line::Gap => "  …".to_owned(),
            };
            let lines = one.lines.as_ref().map(|all| all.iter().map(line).collect::<Vec<_>>());
            json!({
                "path": one.path.to_string(), "before": said(one.before),
                "after": said(one.after), "forces": one.forces, "lines": lines,
            })
        });
        json!({ "changed": changed.collect::<Vec<_>>(), "unchanged": found.unchanged })
    });
}

#[test]
fn a_chain_is_said_on_one_line() {
    assert_eq!(cause::said(&[]), "");
}
