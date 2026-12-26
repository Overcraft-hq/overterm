//! What is said between a server that does as it should and a text's editors.

mod support;

use std::fs;

use overterm_lsp::{BadWorkspaceEdit, Fault, Status};
use overterm_text::{Change, Rope};
use serde_json::{Value, json};
use support::{bench, until};

#[test]
fn a_text_is_opened_changed_saved_and_closed() {
    let Some(bench) = bench(&[]) else { return };
    let mut editor = bench.open("repo/a.go", "a🎉 b\r\nbad c\n");
    until("running", || editor.is_running());
    editor.put(5, "é");
    editor.edit(vec![Change::new(0..1, ""), Change::new(9..10, "x\ny")]);
    editor.server.saved();
    assert_eq!(editor.served(), editor.text());
    let undone = editor.buffer.undo().unwrap();
    editor.server.changed(&undone.splices, editor.buffer.text());
    assert_eq!(editor.served(), editor.text());
    drop(editor);
    until("closed", || bench.methods().last().is_some_and(|last| last.ends_with("didClose")));

    let methods = bench.methods();
    assert_eq!(methods[..3], ["initialize", "initialized", "textDocument/didOpen"]);
    let opened = &bench.told("textDocument/didOpen")[0]["textDocument"];
    assert_eq!(opened["languageId"], "go");
    let saved = &bench.told("textDocument/didSave")[0];
    assert_eq!(saved["textDocument"]["uri"], opened["uri"]);
    assert!(saved["text"].as_str().unwrap().contains("x\ny"));

    let start = &bench.log()[0];
    let repo = bench.path("repo").canonicalize().unwrap();
    let folder = start["folder"].as_str().unwrap();
    assert_eq!(fs::canonicalize(folder).unwrap(), repo);
    let hello = &bench.told("initialize")[0];
    assert!(hello["rootUri"].as_str().unwrap().ends_with("/repo"));
    assert!(hello.get("initializationOptions").is_none());
}

#[test]
fn what_is_typed_before_it_runs_is_told_at_once() {
    let Some(bench) = bench(&[]) else { return };
    let mut editor = bench.open("repo/a.go", "one");
    for letter in [" ", "t", "w", "o"] {
        let end = editor.buffer.text().len();
        editor.put(end, letter);
    }
    // Asked before the server runs, answered after.
    assert_eq!(editor.served(), "one two");
}

/// The text with a server that counts bytes, one that counts UTF-16, and one
/// that takes whole texts, after edits of every kind.
#[test]
fn every_kind_of_server_has_the_same_text() {
    for arguments in [&["utf8"][..], &[], &["whole"], &["whole", "utf8"]] {
        let Some(bench) = bench(arguments) else { return };
        let mut editor = bench.open("repo/a.go", "é🎉a\r\nbé\n\nç");
        assert_eq!(editor.served(), editor.text());
        editor.put(6, "🎉\r\n");
        let every_line = [0, 12, 19].map(|at| Change::new(at..at, "// ü\n"));
        editor.edit(every_line.to_vec());
        editor.edit(vec![Change::new(5..5, "\r\n\r\n"), Change::new(8..8, "x")]);
        assert_eq!(editor.served(), editor.text(), "{arguments:?}");
        while let Some(undone) = editor.buffer.undo() {
            editor.server.changed(&undone.splices, editor.buffer.text());
        }
        assert_eq!(editor.served(), "é🎉a\r\nbé\n\nç", "{arguments:?}");
        let has_range = |params: &Value| params["contentChanges"][0]["range"].is_object();
        let is_whole = arguments.contains(&"whole");
        assert!(bench.told("textDocument/didChange").iter().any(has_range) != is_whole);
    }
}

#[test]
fn a_place_no_server_can_name_is_told_with_the_whole_text() {
    let Some(bench) = bench(&[]) else { return };
    let mut editor = bench.open("repo/a.go", "a\r\nb");
    // Between the two parts of a line's end, and back.
    editor.put(2, "\n");
    assert_eq!(editor.served(), "a\r\n\nb");
    // A `\r` alone: servers don't agree that it ends a line.
    editor.edit(vec![Change::new(2..4, "")]);
    assert_eq!(editor.text(), "a\rb");
    assert_eq!(editor.served(), "", "it hasn't got the text");
    until("closed", || bench.told("textDocument/didClose").len() == 1);
    editor.put(2, "\n");
    assert_eq!(editor.served(), "a\r\nb");
}

#[test]
fn diagnostics_stay_with_their_words() {
    let Some(bench) = bench(&[]) else { return };
    let mut editor = bench.open("repo/a.go", "bad 🎉 bad\n");
    bench.woken.recv_timeout(support::LONG).unwrap();
    until("two", || editor.bad() == ["bad", "bad"]);
    // Each is where its word is now, whatever the server says of when.
    for _ in 0..200 {
        editor.put(0, "é ");
        assert_eq!(editor.bad(), ["bad", "bad"]);
    }
    editor.edit(vec![Change::new(400 * 3 / 2..400 * 3 / 2 + 3, "good")]);
    until("one", || editor.bad() == ["bad"]);
    assert_eq!(editor.server.diagnostics()[0].message, "a bad word");
}

#[test]
fn two_editors_of_a_file_share_its_text_and_server() {
    let Some(bench) = bench(&[]) else { return };
    let mut first = bench.open("repo/a.go", "one");
    let second = bench.open("repo/a.go", "one");
    let other = bench.open("repo/b/c.go", "c");
    until("running", || other.is_running());
    first.put(3, " two");
    assert_eq!(second.served(), "one two");
    second.server.changed(&[], &Rope::from_str("else"));
    assert_eq!(first.served(), "else");
    // Its splices aren't of that text.
    first.put(0, "x");
    assert_eq!(second.served(), "xone two");
    drop(first);
    assert_eq!(second.served(), "xone two");
    drop(second);
    assert_eq!(other.served(), "c");
    assert_eq!(bench.starts(), 1);
    assert_eq!(bench.told("textDocument/didOpen").len(), 2);
    assert_eq!(bench.told("textDocument/didClose").len(), 1);
    let versions: Vec<_> = bench
        .told("textDocument/didChange")
        .iter()
        .map(|params| params["textDocument"]["version"].as_i64().unwrap())
        .collect();
    assert_eq!(versions, [2, 3, 4]);
}

#[test]
fn a_server_for_each_checkout_and_language() {
    let Some(bench) = bench(&[]) else { return };
    bench.serve("bash", &["utf8"]);
    fs::create_dir_all(bench.path("other/.git")).unwrap();
    let editors = [
        bench.open("repo/a.go", ""),
        bench.open("repo/b.go", ""),
        bench.open("other/a.go", ""),
        bench.open("repo/run.sh", ""),
    ];
    editors.iter().for_each(|editor| drop(editor.served()));
    assert_eq!(bench.starts(), 3);
    assert_eq!(editors[0].server.server_name().as_deref(), Some("overterm-lsp-fake"));
    let text = Rope::new();
    assert!(bench.servers.open(&bench.path("repo/README.md"), &text, || {}).is_none());
    // Not one that is here for real: this is an isolated run.
    let python = bench.open("repo/a.py", "");
    until("missing", || python.server.status() == Status::Missing);
    assert_eq!(python.server.hover(0).wait(), Err(Fault::NoServer));
}

#[test]
fn a_question_says_why_it_is_asked() {
    let Some(bench) = bench(&[]) else { return };
    let editor = bench.open("repo/a.go", "a.b(c, d)");
    let completed = |typed| {
        let completions = editor.server.completions(2, typed).wait().unwrap();
        assert!(completions.is_incomplete);
        let label = completions.items[0].label.clone();
        serde_json::from_str::<Value>(&label).unwrap()
    };
    let by_letter = json!({"triggerKind": 2, "triggerCharacter": "."});
    assert_eq!(completed(Some('.')), by_letter);
    assert_eq!(completed(Some('b')), json!({"triggerKind": 1}));
    assert_eq!(completed(None), json!({"triggerKind": 1}));
    assert!(editor.server.opens_completion('.') && !editor.server.opens_completion('b'));

    let helped = |typed, is_shown| {
        let help = editor.server.signatures(4, typed, is_shown).wait().unwrap().unwrap();
        serde_json::from_str::<Value>(&help.current().unwrap().label).unwrap()
    };
    let by_letter = |letter: &str, is_shown: bool| json!({"triggerKind": 2, "triggerCharacter": letter, "isRetrigger": is_shown});
    assert_eq!(helped(Some('('), false), by_letter("(", false));
    assert_eq!(helped(Some(','), true), by_letter(",", true));
    assert_eq!(helped(Some(','), false), json!({"triggerKind": 1, "isRetrigger": false}));
    assert_eq!(helped(None, true), json!({"triggerKind": 3, "isRetrigger": true}));
    assert!(!editor.server.opens_signature(',', false));
    assert!(editor.server.opens_signature(',', true));
}

#[test]
fn a_server_is_asked_only_what_it_can() {
    let Some(bench) = bench(&["can={}"]) else { return };
    let editor = bench.open("repo/a.go", "a");
    let server = &editor.server;
    assert!(server.completions(0, None).wait().unwrap().items.is_empty());
    assert_eq!(server.hover(0).wait(), Ok(None));
    assert_eq!(server.signatures(0, None, false).wait(), Ok(None));
    assert_eq!(server.definitions(0).wait(), Ok(vec![]));
    assert_eq!(server.references(0, true).wait(), Ok(vec![]));
    assert_eq!(server.symbols().wait(), Ok(vec![]));
    assert_eq!(server.folds().wait(), Ok(vec![]));
    assert_eq!(server.formatting(4, true).wait(), Ok(vec![]));
    assert_eq!(server.rename(0, "b").wait().unwrap_err(), Fault::Unable);
    // Nothing was asked, so nothing says that it has read all.
    until("told of the text", || bench.methods().len() >= 3);
    let methods = bench.methods();
    assert_eq!(methods, ["initialize", "initialized", "textDocument/didOpen"]);
}

#[test]
fn answers_are_in_the_texts_bytes() {
    let Some(bench) = bench(&["answers=FILEanswers"]) else { return };
    let range = |line, start, end| {
        json!({
            "start": {"line": line, "character": start}, "end": {"line": line, "character": end},
        })
    };
    let there = bench.write("repo/there.go", "ü there\n");
    let uri = if cfg!(windows) {
        format!("file:///{}", there.display().to_string().replace('\\', "/"))
    } else {
        format!("file://{}", there.display())
    };
    let answers = json!({
        "textDocument/definition": {"uri": uri, "range": range(0, 2, 7)},
        "textDocument/references": [{"uri": uri, "range": range(0, 0, 1)}, {"odd": 1}],
        "textDocument/documentSymbol":
            [{"name": "b", "kind": 12, "range": range(1, 0, 1), "selectionRange": range(1, 0, 1)}],
        "textDocument/foldingRange": [{"startLine": 0, "endLine": 1}],
        "textDocument/formatting": [
            {"range": range(0, 3, 3), "newText": ";"},
            {"range": range(0, 0, 2), "newText": ""},
        ],
    });
    bench.write("answers", &answers.to_string());
    let mut editor = bench.open("repo/a.go", "🎉a\nb");
    let server = &editor.server;
    let place = &server.definitions(0).wait().unwrap()[0];
    assert_eq!(place.path, there);
    let text = Rope::from_str("ü there\n");
    assert_eq!(text.slice(place.bytes(&text)).to_string(), "there");
    assert_eq!(server.references(0, true).wait().unwrap().len(), 1);
    assert_eq!(server.symbols().wait().unwrap()[0].range, 6..7);
    assert_eq!(server.folds().wait().unwrap()[0].last_line, 1);
    let changes = server.formatting(2, true).wait().unwrap();
    assert_eq!(changes, [Change::new(0..4, ""), Change::new(5..5, ";")]);
    editor.edit(changes);
    assert_eq!(editor.text(), "a;\nb");
    let options = &bench.told("textDocument/formatting")[0]["options"];
    assert_eq!(*options, json!({"tabSize": 2, "insertSpaces": true}));
}

#[test]
fn a_rename_is_checked_and_made_by_the_editor() {
    let Some(bench) = bench(&["utf8"]) else { return };
    let mut editor = bench.open("repo/a.go", "é old\nold(old)\n");
    let edit = editor.server.rename(4, "new").wait().unwrap();
    assert_eq!(edit.files.len(), 1);
    let file = &edit.files[0];
    assert!(file.is_open());
    let changes = file.changes(editor.buffer.text()).unwrap();
    editor.edit(changes);
    assert_eq!(editor.text(), "é new\nnew(new)\n");
    assert_eq!(editor.served(), editor.text());
    assert_eq!(file.changes(editor.buffer.text()), None, "not a second time");
}

#[test]
fn a_rename_that_leaves_the_checkout_is_none() {
    let Some(bench) = bench(&["answers=FILEanswers"]) else { return };
    let outside = bench.write("outside.go", "old");
    let place = json!({"line": 0, "character": 0});
    let edit = json!([{"range": {"start": place, "end": place}, "newText": "x"}]);
    let slash = if cfg!(windows) { "/" } else { "" };
    let uri = format!("file://{slash}{}", outside.display().to_string().replace('\\', "/"));
    let mut answers = json!({"textDocument/rename": {"changes": {uri: edit}}});
    let hello = json!({"capabilities": {"renameProvider": true, "textDocumentSync": 2}});
    answers["initialize"] = hello;
    bench.write("answers", &answers.to_string());
    let editor = bench.open("repo/a.go", "old");
    let refused = editor.server.rename(0, "x").wait().unwrap_err();
    assert_eq!(refused, Fault::Edit(BadWorkspaceEdit::Outside(outside.clone())));
    assert_eq!(fs::read_to_string(outside).unwrap(), "old");
}

#[test]
fn a_servers_own_questions_are_answered_and_change_nothing() {
    let Some(bench) = bench(&["asks"]) else { return };
    let editor = bench.open("repo/a.go", "a");
    assert_eq!(editor.served(), "a");
    let replies = || -> Vec<Value> {
        let log = bench.log().into_iter();
        log.filter(|line| line["method"].is_null() && !line["id"].is_null()).collect()
    };
    until("replies", || replies().len() == 5);
    let reply = |id: Value| replies().into_iter().find(|reply| reply["id"] == id).unwrap();
    assert_eq!(reply(json!(7))["result"], json!([null, null]));
    assert!(reply(json!("folders"))["result"][0]["uri"].as_str().unwrap().ends_with("/repo"));
    assert_eq!(reply(json!("edit"))["result"], json!({"applied": false}));
    assert_eq!(reply(json!("window"))["result"], Value::Null);
    assert_eq!(reply(json!("odd"))["error"]["code"], -32601);
}

#[test]
fn a_terraform_server_gets_its_options_and_no_credential() {
    let Some(bench) = bench(&[]) else { return };
    bench.serve("terraform", &[]);
    bench.servers.set_terraform(Some("/opt/acme/terraform".into()));
    let editor = bench.open("repo/main.tf", "x");
    assert_eq!(editor.served(), "x");
    let options = &bench.told("initialize")[0]["initializationOptions"];
    assert_eq!(options["terraform"]["path"], "/opt/acme/terraform");
    assert_eq!(options["experimentalFeatures"]["validateOnSave"], false);
    let start = &bench.log()[0];
    let has = |name: &str| start["environment"].as_array().unwrap().contains(&name.into());
    assert!(!has("AWS_PROFILE") && has("TF_CLI_CONFIG_FILE") && has("CHECKPOINT_DISABLE"));
    let home = start["home"].as_str().unwrap();
    assert_eq!(fs::read_dir(home).unwrap().count(), 0);

    let go = bench.open("repo/a.go", "x");
    go.served();
    let starts: Vec<_> =
        bench.log().into_iter().filter(|line| !line["started"].is_null()).collect();
    let environment = starts[1]["environment"].as_array().unwrap();
    assert!(environment.contains(&"AWS_PROFILE".into()));
}

#[test]
fn files_it_asked_for_are_told() {
    let Some(bench) = bench(&[r#"watch=[{"globPattern": "**/*.go"}]"#]) else { return };
    let editor = bench.open("repo/a.go", "a");
    assert_eq!(editor.served(), "a");
    let told = || bench.told("workspace/didChangeWatchedFiles");
    // Its folder is watched a moment later; where it can't be yet, that is
    // said.
    let limit = std::time::Instant::now() + support::LONG;
    let mut count = 0;
    while told().is_empty() {
        if editor.server.log().iter().any(|line| line.contains("Windows yet")) {
            return;
        }
        assert!(std::time::Instant::now() < limit, "{:?}", editor.server.log());
        bench.write(&format!("repo/new{count}.go"), "");
        bench.write("repo/new.txt", "");
        count += 1;
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
    let changes: Vec<Value> =
        told().iter().flat_map(|told| told["changes"].as_array().unwrap().clone()).collect();
    let root = bench.told("initialize")[0]["rootUri"].as_str().unwrap().to_owned();
    for change in &changes {
        let uri = change["uri"].as_str().unwrap();
        // By the name the server knows, not `/private/var`.
        assert!(uri.starts_with(&format!("{root}/")) && uri.ends_with(".go"), "{uri}");
        assert!([1, 2].contains(&change["type"].as_u64().unwrap()));
    }
}

/// A library's folder beside the checkout, which the server knows by a link.
#[cfg(unix)]
#[test]
fn a_folder_elsewhere_is_told_by_the_servers_own_name_for_it() {
    let watch =
        r#"watch=[{"globPattern": {"baseUri": "file://FILElinked", "pattern": "**/*.go"}}]"#;
    let Some(bench) = bench(&[watch]) else { return };
    bench.write("library/there.go", "");
    std::os::unix::fs::symlink(bench.path("library"), bench.path("linked")).unwrap();
    let editor = bench.open("repo/a.go", "a");
    assert_eq!(editor.served(), "a");
    let told = || bench.told("workspace/didChangeWatchedFiles");
    let count = std::cell::Cell::new(0);
    until("told", || {
        bench.write("repo/not_asked_for.go", "");
        bench.write(&format!("library/new{}.go", count.replace(count.get() + 1)), "");
        std::thread::sleep(std::time::Duration::from_millis(50));
        !told().is_empty()
    });
    let named = format!("file://{}/", bench.path("linked").display());
    for told in told() {
        for change in told["changes"].as_array().unwrap() {
            let uri = change["uri"].as_str().unwrap();
            assert!(uri.starts_with(&named), "{uri}, not {named}");
        }
    }
}
