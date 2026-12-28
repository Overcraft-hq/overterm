//! The lines of the `-json` streams, as Terraform 1.17.1 writes them, of made-up
//! resources. Something secret stands wherever a line has room for it.

mod common;

use overterm_terraform::diagnostic::Own;
use overterm_terraform::hidden::Hidden;
use overterm_terraform::plan::Plan;
use overterm_terraform::stream::{Counts, Lines, Message, Status, Step, TestMessage};
use overterm_terraform::value::Value;
use proptest::prelude::*;
use serde_json::json;

use crate::common::{PLANTED, SECRETS, assert_kept_back};

fn read(line: &str) -> Message {
    Lines::new(&Hidden::default()).read(line.as_bytes())
}

fn hiding(value: &str) -> Lines {
    Lines::new(&Hidden::new([value.to_owned()]))
}

#[test]
fn a_plans_lines() {
    let lines = [
        (
            r#"{"@level":"info","@message":"Terraform 1.17.1","type":"version","terraform":"1.17.1","ui":"1.3"}"#,
            Message::Version { is_tofu: false, version: "1.17.1".into() },
            "Terraform 1.17.1",
        ),
        (
            r#"{"@level":"info","@message":"OpenTofu 1.9.0","type":"version","tofu":"1.9.0","ui":"1.2"}"#,
            Message::Version { is_tofu: true, version: "1.9.0".into() },
            "OpenTofu 1.9.0",
        ),
        (
            r#"{"type":"version","terraform":"9.0.0","ui":"2.0"}"#,
            Message::UnknownFormat("2.0".into()),
            "This Terraform's output is a version Overterm doesn't read (ui 2.0): run it in a terminal.",
        ),
        (
            r#"{"type":"refresh_start","hook":{"resource":{"addr":"terraform_data.acme"},"id_value":"acme-hunter2-SECRET"}}"#,
            Message::Refresh { address: "terraform_data.acme".into(), is_done: false },
            "terraform_data.acme: refreshing state…",
        ),
        (
            r#"{"type":"refresh_complete","hook":{"resource":{"addr":"terraform_data.acme"}}}"#,
            Message::Refresh { address: "terraform_data.acme".into(), is_done: true },
            "terraform_data.acme: refresh complete",
        ),
        (
            r#"{"type":"resource_drift","change":{"resource":{"addr":"terraform_data.acme"},"action":"update"}}"#,
            Message::Drift { address: "terraform_data.acme".into(), action: "update".into() },
            "terraform_data.acme: changed outside Terraform (update)",
        ),
        (
            r#"{"type":"planned_change","change":{"resource":{"addr":"a.b"},"action":"replace","generated_config":"x = \"acme-hunter2-SECRET\""}}"#,
            Message::PlannedChange { address: "a.b".into(), action: "replace".into() },
            "a.b: plan to replace",
        ),
        (
            r#"{"type":"change_summary","changes":{"add":1,"change":0,"import":2,"remove":1,"operation":"plan"}}"#,
            Message::Summary(Counts {
                operation: "plan".into(),
                import: 2,
                add: 1,
                change: 0,
                remove: 1,
            }),
            "Plan: 2 to import, 1 to add, 0 to change, 1 to destroy.",
        ),
        (
            r#"{"type":"acme_new","@level":"warn","@message":"acme","acme_new":"acme-hunter2-SECRET"}"#,
            Message::Other { kind: "acme_new".into(), level: "warn".into(), text: "acme".into() },
            "acme",
        ),
        (
            r#"{"@level":"info","@message":"Outputs: 1","type":"outputs","outputs":{"acme":{"sensitive":false,"type":"string","value":"acme-hunter2-SECRET"}}}"#,
            Message::Other {
                kind: "outputs".into(),
                level: "info".into(),
                text: "Outputs: 1".into(),
            },
            "Outputs: 1",
        ),
        (
            "panic: runtime error",
            Message::Raw("panic: runtime error".into()),
            "panic: runtime error",
        ),
        ("", Message::Raw(String::new()), ""),
    ];
    for (line, expected, said) in lines {
        let message = read(line);
        assert_eq!((message.said().as_ref(), &message), (said, &expected), "{line}");
        assert_eq!(read(&format!("  {line}\r\n")), expected);
        assert_kept_back(&format!("{message:?}"), &SECRETS);
    }
}

#[test]
fn an_applys_lines() {
    let hook = |kind: &str, hook: serde_json::Value| {
        let mut all = json!({ "resource": { "addr": "a.b" }, "id_value": "acme-hunter2-SECRET" });
        all.as_object_mut().unwrap().extend(hook.as_object().unwrap().clone());
        let message = read(&json!({ "type": kind, "hook": all }).to_string());
        assert_kept_back(&format!("{message:?}"), &SECRETS);
        message
    };
    let said = |kind: &str, fields| hook(kind, fields).said().into_owned();
    assert_eq!(said("apply_start", json!({ "action": "create" })), "a.b: Creating…");
    assert_eq!(
        said("apply_progress", json!({ "action": "delete", "elapsed_seconds": 10 })),
        "a.b: still destroying… [10s elapsed]"
    );
    assert_eq!(said("apply_progress", json!({ "action": "read" })), "a.b: still reading…");
    let complete = hook("apply_complete", json!({ "action": "update", "elapsed_seconds": 3 }));
    assert_eq!(complete.said(), "a.b: Modifications complete after 3s");
    let (address, action) = ("a.b".to_owned(), "update".to_owned());
    let expected = Message::Apply { address, action, step: Step::Complete, seconds: Some(3) };
    assert_eq!(complete, expected);
    assert_eq!(
        said("apply_errored", json!({ "action": "create", "elapsed_seconds": 1 })),
        "a.b: create failed after 1s"
    );
    assert_eq!(said("apply_start", json!({ "action": "émigrer" })), "a.b: Émigrer…");
    let applied = |operation| {
        let changes = json!({ "add": 1, "remove": 2, "operation": operation });
        read(&json!({ "type": "change_summary", "changes": changes }).to_string())
    };
    assert_eq!(applied("apply").said(), "Apply: 1 added, 0 changed, 2 destroyed.");
    assert_eq!(applied("destroy").said(), "Destroy: 1 added, 0 changed, 2 destroyed.");

    let with = |step: &str| said(step, json!({ "provisioner": "local-exec", "output": "hello" }));
    assert_eq!(with("provision_start"), "a.b: provisioning with 'local-exec'…");
    assert_eq!(with("provision_progress"), "a.b (local-exec): hello");
    assert_eq!(with("provision_complete"), "a.b: local-exec done");
    assert_eq!(with("provision_errored"), "a.b: local-exec failed");
}

#[test]
fn a_diagnostic_without_its_snippets_values() {
    let line = json!({
        "@level": "error", "@message": "Error: x acme-hunter2-SECRET", "type": "diagnostic",
        "diagnostic": {
            "severity": "error", "summary": "local-exec provisioner error", "detail": "exit 1",
            "address": "terraform_data.acme",
            "range": { "filename": "main.tf", "start": { "line": 4, "column": 3, "byte": 40 } },
            "snippet": {
                "code": "  input = var.acme",
                "values": [{ "traversal": "var.acme", "statement": "is \"acme-hunter2-SECRET\"" }],
            },
        },
    });
    let message = read(&line.to_string());
    let Message::Diagnostic(found) = &message else { panic!("{message:?}") };
    assert_eq!(found.address.as_deref(), Some("terraform_data.acme"));
    assert_eq!(found.start.map(|start| start.line), Some(4));
    assert_eq!(message.said(), "Error: local-exec provisioner error — exit 1");
    assert_kept_back(&format!("{message:?}"), &SECRETS);
}

/// A stream ends where the program is killed, in the middle of a line too.
#[test]
fn of_a_line_broken_off_only_its_length_is_kept() {
    let line = r#"{"type":"apply_complete","hook":{"resource":{"addr":"a.b"},"id_value":"acme-hunter2-SECRET","elapsed_seconds":3}}"#;
    for end in 1..line.len() {
        assert_eq!(read(&line[..end]), Message::Unread(end), "{end}");
    }
    let deep = format!(r#"{{"type":"x","y":{}{}}}"#, "[".repeat(200), "]".repeat(200));
    assert_eq!(read(&deep), Message::Unread(deep.len()));
    let long = format!("acme-hunter2-SECRET {}", "x".repeat(2 << 20));
    let message = read(&long);
    assert_eq!(message, Message::Unread(long.len()));
    assert_eq!(message.said(), "(a line of 2097172 bytes that Overterm can't read)");
}

#[test]
fn a_plans_secrets_are_looked_for_in_what_a_program_prints() {
    let (_, hidden) = Plan::read_with_hidden(PLANTED).unwrap();
    let lines = Lines::new(&hidden);
    // The third of them stands in the plan where only its attribute's name says so.
    for secret in ["acme-hunter2-SECRET", "globex-BKPW"] {
        let output = format!("connected with {secret} to it");
        let progress = json!({ "type": "provision_progress", "hook": { "output": output } });
        let diagnostic = json!({ "type": "diagnostic", "diagnostic": { "detail": output } });
        let other = json!({ "type": "log", "@message": output, "@level": secret });
        for line in [progress.to_string(), diagnostic.to_string(), other.to_string(), output] {
            let message = lines.read(line.as_bytes());
            assert_kept_back(&format!("{message:?} {}", message.said()), &[secret]);
            assert!(message.said().contains("connected with •••••• to it"), "{message:?}");
        }
    }
}

#[test]
fn a_secret_of_several_lines_is_hidden_line_by_line() {
    let key = "-----BEGIN ACME KEY-----\r\nabcdefgh12345678\r\n  second-line-87654321\n}\n";
    let lines = hiding(key);
    for (line, said) in [
        ("+ abcdefgh12345678", "+ ••••••"),
        ("second-line-87654321.", "••••••."),
        ("}", "}"),
        ("a plain line", "a plain line"),
    ] {
        assert_eq!(lines.read(line.as_bytes()), Message::Raw(said.into()));
    }
}

/// What is cut is masked before: a part of a secret isn't found any more.
#[test]
fn no_secret_is_cut_in_two() {
    let lines = hiding("acme-hunter2-SECRET");
    for before in 16 * 1024 - 25..16 * 1024 + 5 {
        let output = format!("{}acme-hunter2-SECRET", "x".repeat(before));
        let line = json!({ "type": "provision_progress", "hook": { "output": output } });
        let message = lines.read(line.to_string().as_bytes());
        assert!(!message.said().contains("acme"), "{before}");
        assert!(message.said().chars().count() < 16 * 1024 + 20);
    }
}

#[test]
fn a_credential_that_nobody_marked() {
    // In two parts, so that this file never has all of it.
    let token = format!("ghp{}", "_0123456789abcdefghij0123456789abcdef");
    let output = format!("token={token}");
    for line in [
        json!({ "type": "provision_progress", "hook": { "output": output } }).to_string(),
        json!({ "type": "planned_change", "change": { "action": output } }).to_string(),
        format!("panic: {output}"),
    ] {
        assert!(!format!("{:?}", read(&line)).contains(&token), "{line}");
    }
}

#[test]
fn a_tests_lines() {
    let path = "tests/acme.tftest.hcl";
    let line = |kind: &str, body: serde_json::Value| {
        let message = read(&json!({ "type": kind, kind: body, "@testfile": path }).to_string());
        assert_kept_back(&format!("{message:?}"), &SECRETS);
        message.said().into_owned()
    };
    let files = json!({ path: ["acme_named", "acme_upper"], "b.tftest.hcl": 7 });
    assert_eq!(line("test_abstract", files.clone()), "Found 2 files and 2 run blocks");
    let message = read(&json!({ "type": "test_abstract", "test_abstract": files }).to_string());
    let runs = vec!["acme_named".to_owned(), "acme_upper".to_owned()];
    let found = vec![("b.tftest.hcl".to_owned(), Vec::new()), (path.to_owned(), runs)];
    assert_eq!(message, Message::Test(TestMessage::Found(found)));

    let file = json!({ "path": path, "progress": "starting" });
    assert_eq!(line("test_file", file), "tests/acme.tftest.hcl… starting");
    let run =
        json!({ "path": path, "run": "acme_upper", "progress": "complete", "status": "fail" });
    assert_eq!(line("test_run", run), "tests/acme.tftest.hcl: run \"acme_upper\"… fail");
    let plan = json!({ "variables": { "acme": { "value": "acme-hunter2-SECRET" } } });
    assert_eq!(line("test_plan", plan), "test_plan");
    let summary = json!({ "status": "fail", "passed": 1, "failed": 1, "errored": 0, "skipped": 2 });
    assert_eq!(line("test_summary", summary), "Failure! 1 passed, 1 failed, 2 skipped.");
    let left = json!({ "failed_resources": [
        { "instance": "aws_s3_bucket.acme" }, { "instance": "aws_vpc.acme", "deposed_key": "1b" },
    ] });
    let said = "Left behind: aws_s3_bucket.acme, aws_vpc.acme";
    assert_eq!(line("test_cleanup", left), said);
    let left = json!({
        "states": { "acme_named": [{ "instance": "aws_s3_bucket.acme" }] },
        "planned": ["aws_vpc.acme"],
    });
    assert_eq!(line("test_interrupt", left), said);
    let later = read(r#"{"type":"test_run","test_run":{"progress":"complete","status":"acme"}}"#);
    let Message::Test(TestMessage::Run { status, .. }) = later else { panic!("{later:?}") };
    assert_eq!(status, Some(Status::Error), "a word nobody knows is no pass");

    let failed = json!({
        "type": "diagnostic", "@testfile": path, "@testrun": "acme_upper",
        "diagnostic": {
            "severity": "error", "summary": "Test assertion failed", "detail": "upper-cased",
            "range": { "filename": path, "start": { "line": 16, "column": 21, "byte": 252 } },
            "snippet": {
                "code": "condition = output.acme == \"ACME\"",
                "values": [{ "statement": "is \"acme-hunter2-SECRET\"" }],
                "test_assertion_expr": { "lhs": "\"acme-hunter2-SECRET\"", "rhs": "\"ACME\"" },
            },
        },
    });
    let message = read(&failed.to_string());
    assert_kept_back(&format!("{message:?}"), &SECRETS);
    let place = "(tests/acme.tftest.hcl run \"acme_upper\")";
    assert_eq!(message.said(), format!("Error: Test assertion failed — upper-cased {place}"));
}

#[test]
fn a_querys_lines() {
    let found = json!({
        "type": "list_resource_found",
        "list_resource_found": {
            "address": "list.aws_instance.all", "display_name": "acme-web",
            "resource_type": "aws_instance",
            "identity": { "id": "i-0abc", "region": "eu-west-1", "auth_token": "acme-hunter2-SECRET" },
            "resource_object": { "password": "acme-hunter2-SECRET", "id": "i-0abc" },
            "config": "resource \"aws_instance\" \"all_0\" {\n  password = \"acme-hunter2-SECRET\"\n}",
        },
    });
    let message = read(&found.to_string());
    assert_kept_back(&format!("{message:?}"), &SECRETS);
    assert_eq!(message.said(), "list.aws_instance.all: found aws_instance acme-web");
    let Message::ListFound(found) = message else { panic!() };
    let text = |text: &str| Value::Text(text.to_owned());
    let expected = vec![
        ("auth_token".to_owned(), Value::Sensitive),
        ("id".to_owned(), text("i-0abc")),
        ("region".to_owned(), text("eu-west-1")),
    ];
    assert_eq!(found.identity, expected);
    // Of a secret's name nothing is written, though Swift would write it as it came.
    assert_eq!(found.refusal, Some("its identity holds what looks like a secret"));
    assert_eq!(found.masked, ["password"]);
    assert_eq!(found.suggested_name.as_deref(), Some("all_0"));
    let of = |kind: &str| {
        let body = json!({ "address": "list.a.all", "resource_type": "a", "total": 3 });
        read(&json!({ "type": kind, kind: body }).to_string()).said().into_owned()
    };
    assert_eq!(of("list_start"), "list.a.all: listing…");
    assert_eq!(of("list_complete"), "list.a.all: 3 found");
}

const KINDS: [&str; 16] = [
    "version",
    "planned_change",
    "resource_drift",
    "refresh_start",
    "apply_complete",
    "provision_progress",
    "change_summary",
    "diagnostic",
    "test_abstract",
    "test_run",
    "test_summary",
    "test_cleanup",
    "test_interrupt",
    "list_start",
    "list_resource_found",
    "acme",
];

proptest! {
    /// Whatever stands where something else is expected.
    #[test]
    fn any_line_is_read(
        kind in prop::sample::select(&KINDS[..]),
        body in prop::sample::select(vec![
            "null", "7", "-1.5e300", "\"a\"", "[]", "[1,{}]", "{}", "{\"resource\":[]}",
            "{\"resource\":{\"addr\":7}}", "{\"range\":{\"start\":{\"line\":-1}}}",
            "{\"states\":{\"a\":[7]},\"planned\":[null]}", "{\"add\":\"many\",\"operation\":null}", "{\"identity\":[null]}", "{\"a\":{\"b\":[]}}",
        ]),
        end in 0usize..400,
    ) {
        let line = format!(
            r#"{{"type":"{kind}","hook":{body},"change":{body},"changes":{body},"{kind}":{body},"ui":{body}}}"#
        );
        let _ = read(&line).said();
        let _ = read(&line[..end.min(line.len())]).said();
    }

    #[test]
    fn any_bytes_are_read(line in prop::collection::vec(any::<u8>(), 0..60)) {
        let _ = Lines::new(&Hidden::default()).read(&line).said();
    }
}

#[test]
fn what_may_have_a_value_in_it_is_held_back() {
    let read =
        |line: serde_json::Value| Lines::new(&Hidden::default()).read(line.to_string().as_bytes());
    let resource = json!({"addr": "acme_disk.a"});
    let provision = |step: &str| {
        json!({"type": format!("provision_{step}"), "hook": {"resource": resource,
            "provisioner": "local-exec", "output": "acme-hunter2"}})
    };
    let diagnostic = |summary: &str, detail: &str| {
        json!({"type": "diagnostic", "diagnostic": {"severity": "error", "summary": summary,
            "detail": detail, "snippet": {"code": "key = \"acme-hunter2\""}}})
    };
    for (line, is_shown) in [
        (provision("progress"), false),
        (json!({"type": "log", "@message": "acme-hunter2"}), false),
        (diagnostic("No room", "acme-hunter2 was refused"), true),
        (diagnostic("CREATE USER a PASSWORD 'acme-hunter2'", ""), true),
    ] {
        let (shown, is_whole) = read(line).held_back();
        assert_eq!((shown.is_some(), is_whole), (is_shown, false));
        assert!(!format!("{shown:?}").contains("hunter2"), "{shown:?}");
    }
    let own = read(diagnostic(Own::NotInTheBackend.text(), "")).held_back().0;
    let is_own = |it: &Message| matches!(it, Message::Diagnostic(it) if it.own.is_some());
    assert!(own.is_some_and(|own| is_own(&own) && own.said().contains("Failed to persist")));
    let start = json!({"type": "apply_start", "hook": {"resource": resource, "action": "create"}});
    assert!(read(start).held_back().1);
    // Who has a lock stands in an error's detail.
    let lock =
        "state blob is already locked\n\nLock Info:\n  ID:        abc\n  Who:       a@acme\n";
    let (shown, is_whole) = read(diagnostic("Error acquiring the state lock", lock)).held_back();
    assert!(is_whole && format!("{shown:?}").contains("a@acme"));
}

/// Nobody's secret takes terraform's own words from whoever has to act on them.
#[test]
fn a_secret_that_is_a_word_of_terraforms_hides_none_of_its_own() {
    for own in [Own::NotSaved, Own::NotInAFile, Own::Locked, Own::Overrides] {
        let line = json!({"type": "diagnostic", "diagnostic": {"severity": "error",
            "summary": own.text(), "detail": "the state of acme"}});
        let read = hiding("state").read(line.to_string().as_bytes());
        let Message::Diagnostic(read) = read else { panic!("{read:?}") };
        assert_eq!((read.own, &*read.summary), (Some(own), own.text()));
        assert!(!read.detail.contains("state"), "{}", read.detail);
    }
}
