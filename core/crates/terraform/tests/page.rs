//! A plan as its page shows it, where that is other than Swift's or more.

mod common;

use common::*;
use overterm_terraform::cause::{self, Chains, ChangedLines, Sources};
use overterm_terraform::difference::{Attributes, Line, lines};
use overterm_terraform::plan::Plan;
use overterm_terraform::rows::{self, Grouping, Query, Shown};
use serde_json::{Value, json};

fn plan(changes: Value, configuration: Value) -> Plan {
    let plan = json!({
        "format_version": "1.2", "resource_changes": changes,
        "configuration": {"root_module": configuration},
    });
    Plan::read(plan.to_string().as_bytes()).unwrap()
}

fn replaced(module: Option<&str>) -> Value {
    let address = module.map_or("acme_disk.api".into(), |module| format!("{module}.acme_disk.api"));
    json!([{
        "address": address, "module_address": module, "mode": "managed", "type": "acme_disk",
        "name": "api", "change": {"actions": ["delete", "create"], "before": {"size": 1},
        "after": {"size": 2}, "replace_paths": [["size"]]},
    }])
}

/// `size` of the disk reads `var.size`.
fn disk() -> Value {
    let size = json!({"size": {"references": ["var.size"]}});
    json!({"resources": [{"address": "acme_disk.api", "expressions": size}]})
}

fn chain(plan: &Plan, sources: &Sources, changed: &str) -> String {
    let mut lines = ChangedLines::default();
    if let Some((file, line)) = changed.rsplit_once(':') {
        let line = line.parse().unwrap();
        lines.add(file, line..=line);
    }
    let chains = Chains::of(plan, sources, &lines);
    chains.by_address(plan).into_values().next().unwrap_or_default()
}

const MAIN: &str = "variable \"size\" { default = 1 }

module \"net\" {
  source = \"./net\"
  size   = local.disks
}

locals {
  disks = var.disks
}
";

/// The root has a variable of the same name, which has nothing to do with it: Swift names
/// the root's line.
#[test]
fn a_modules_variable_is_what_its_call_gives_it() {
    let configuration = json!({"module_calls": {"net": {"module": disk()}}});
    let plan = plan(replaced(Some("module.net[0]")), configuration);
    let values = [("dev.tfvars", "size  = 7\ndisks = 9\n")];
    let mut sources = Sources::read([("main.tf", MAIN)], values);
    sources.add_module("module.net", [("net/main.tf", "variable \"size\" {}\n")]);
    // Down to the line that was changed, over two names.
    assert_eq!(
        chain(&plan, &sources, "dev.tfvars:2"),
        "← size ← var.size ← main.tf:5 ← local.disks ← main.tf:9 ← var.disks \
         ← dev.tfvars:2  changed in this branch"
    );
    // Without the call's own line it is the module's default.
    let mut sources =
        Sources::read([("main.tf", "module \"net\" {\n source = \"./net\"\n}\n")], []);
    sources.add_module("module.net", [("net/main.tf", "variable \"size\" {\n  default = 3\n}\n")]);
    assert_eq!(chain(&plan, &sources, ""), "← size ← var.size ← net/main.tf:2");
}

#[test]
fn names_that_go_round_end() {
    let plan = plan(replaced(None), disk());
    let round = "locals {\n  a = local.b\n  b = local.a\n}\n";
    let sources = Sources::read(
        [("main.tf", "variable \"size\" {\n  default = local.a\n}\n"), ("round.tf", round)],
        [],
    );
    let said = chain(&plan, &sources, "");
    assert!(said.starts_with("← size ← var.size ← main.tf:2 ← local.a ← round.tf:2 ← local.b"));
    assert!(said.matches("round.tf").count() < 10, "{said}");
}

#[test]
fn a_block_is_found_by_its_first_and_last_line() {
    let main = "\u{FEFF}# mine\n\nresource \"acme_disk\" \"api\" {\n  size = 1\n}\n";
    let sources = Sources::read([("envs/dev/main.tf", main)], []);
    let block = sources.block(&plan(replaced(None), disk()).changes[0]).unwrap().clone();
    assert_eq!((block.place.to_string().as_str(), block.last), ("envs/dev/main.tf:3", 5));
}

#[test]
fn git_is_read_with_odd_names_and_lines_that_look_like_a_head() {
    let diff = "--- \"a/a \\\"b\\\".tf\"\n+++ \"b/a \\\"b\\\".tf\"\n@@ -1 +1 @@\n--- x\n+++ b/c.tf\n\
                @@ -9,0 +10,2 @@\n+a\n+b\n--- a/with space.tf\t\n+++ b/with space.tf\t\n@@ -0,0 +3 @@\n+a\n";
    let changed = ChangedLines::read(diff);
    let has = |file: &str, line| changed.has(&cause::Place { file: file.into(), line });
    assert!(has("a \"b\".tf", 1) && has("a \"b\".tf", 11) && has("with space.tf", 3));
    assert!(!has("c.tf", 1) && !has("a \"b\".tf", 12));
    assert_eq!(ChangedLines::arguments("abc", "")[10..], ["abc", "--", "."]);
}

/// With one line between two changes Swift's crashed.
#[test]
fn two_changes_at_every_distance() {
    let old: Vec<String> = (0..12).map(|at| format!("acme-{at}")).collect();
    for first in 0..12 {
        for second in first + 1..12 {
            let mut new = old.clone();
            (new[first], new[second]) = ("globex-a".into(), "globex-b".into());
            let found = lines(&old.join("\n"), &new.join("\n"));
            let of = |is_one: fn(&Line) -> Option<&String>| {
                found.iter().filter_map(is_one).cloned().collect::<Vec<_>>()
            };
            let gone = of(|line| if let Line::Gone(text) = line { Some(text) } else { None });
            let added = of(|line| if let Line::New(text) = line { Some(text) } else { None });
            let same = of(|line| if let Line::Same(text) = line { Some(text) } else { None });
            assert_eq!(gone, [old[first].clone(), old[second].clone()]);
            assert_eq!(added, ["globex-a", "globex-b"]);
            assert!(same.iter().all(|line| line.starts_with("acme")), "{first} {second}");
            let mut once = same.clone();
            once.dedup();
            assert_eq!(once, same, "{first} {second}");
        }
    }
}

#[test]
fn a_long_difference_ends_with_a_gap() {
    let old: Vec<String> = (0..1000).map(|at| format!("acme-{at}")).collect();
    let new: Vec<String> = (0..1000).map(|at| format!("globex-{at}")).collect();
    let found = lines(&old.join("\n"), &new.join("\n"));
    assert_eq!((found.len(), found.last()), (120, Some(&Line::Gap)));
    assert!(lines("a", "a").is_empty());
}

/// Everything that the page says of the plans that secrets are planted in.
#[test]
fn no_secret_is_shown() {
    for json in [REAL, PLANTED] {
        let plan = Plan::read(json).unwrap();
        let chains = Chains::of(&plan, &Sources::default(), &ChangedLines::default());
        let mut said = format!("{chains:?}");
        let shown = Shown { query: Query::read(""), ..Shown::default() };
        for by in [Grouping::Section, Grouping::Module, Grouping::Kind] {
            for group in rows::groups(&plan, rows::rows(&plan, &shown, &chains), by) {
                for row in &group.rows {
                    said.push_str(&format!("{} {}\n", row.address(&plan), row.what(&plan)));
                    for change in row.changes(&plan) {
                        said.push_str(&format!("{:?}\n", Attributes::of(change)));
                    }
                }
            }
        }
        assert_kept_back(&said, &SECRETS);
    }
}

#[test]
fn what_is_filtered_by_a_line_has_a_chain_through_it() {
    let plan = plan(replaced(None), disk());
    let sources = Sources::read([], [("envs/dev.tfvars", "size = 2\n")]);
    let chains = Chains::of(&plan, &sources, &ChangedLines::default());
    let count = |typed: &str| {
        let shown = Shown { query: Query::read(typed), ..Shown::default() };
        rows::rows(&plan, &shown, &chains).len()
    };
    assert_eq!((count("line:dev.tfvars:1"), count("line:dev.tfvars:2")), (1, 0));
    assert_eq!((count("line:dev.tfvars type:disk"), count("line:dev.tfvars type:x")), (1, 0));
}

/// The files as they lie in a checkout: which ones terraform takes by itself and in which
/// order, a module that `init` has installed, and nothing outside.
#[test]
fn a_roots_files_are_found_in_terraforms_order() {
    use overterm_terraform::disk::Checkout;
    let desk = tempfile::tempdir().unwrap();
    let has = |path: &str, text: &str| {
        let path = desk.path().join(path);
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, text).unwrap();
    };
    has("acme/envs/dev/main.tf", MAIN);
    has("acme/envs/dev/a.auto.tfvars", "disks = 1\n");
    has("acme/envs/dev/terraform.tfvars", "disks = 2\n");
    has("acme/net/main.tf", "variable \"size\" {}\nresource \"acme_disk\" \"api\" {\n}\n");
    has("other/main.tf", "resource \"acme_disk\" \"api\" {\n}\n");
    let manifest = json!({"Modules": [
        {"Key": "", "Source": "", "Dir": "."},
        {"Key": "net", "Source": "../../net", "Dir": "../../net"},
        {"Key": "far", "Source": "/", "Dir": "../../../other"},
    ]});
    has("acme/envs/dev/.terraform/modules/modules.json", &manifest.to_string());
    let checkout = Checkout::open(&desk.path().join("acme"), &desk.path().join("home")).unwrap();
    let configuration = json!({"module_calls": {"net": {"module": disk()}}});
    let plan = plan(replaced(Some("module.net")), configuration);
    let last = |chosen: &[&str]| {
        let chosen: Vec<String> = chosen.iter().map(ToString::to_string).collect();
        let sources = checkout.sources("envs/dev", &chosen);
        let block = sources.block(&plan.changes[0]).unwrap();
        assert_eq!(block.place.to_string(), "net/main.tf:2");
        chain(&plan, &sources, "").rsplit("← ").next().unwrap().to_owned()
    };
    assert_eq!(last(&[]), "envs/dev/a.auto.tfvars:1");
    has("acme/envs/dev/b.auto.tfvars.json", "{\n  \"x\": {\"disks\": 1},\n  \"disks\": 4\n}\n");
    assert_eq!(last(&[]), "envs/dev/b.auto.tfvars.json:3");
    has("acme/envs/prod.tfvars", "\n\ndisks = 5\n");
    assert_eq!(last(&["../prod.tfvars"]), "envs/prod.tfvars:3");
    assert_eq!(
        last(&["../../../other/x.tfvars", "missing.tfvars"]),
        "envs/dev/b.auto.tfvars.json:3"
    );
}
