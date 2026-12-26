//! Links, the index, renames and writing, on notes that have no files.

mod support;

use std::collections::BTreeMap;

use overterm_notes::index::Index;
use overterm_notes::links::Resolver;
use overterm_notes::obsidian::LinkFormat;
use overterm_notes::rename::{self, Rename};
use overterm_notes::vault::Facts;
use overterm_notes::yaml::Value;
use overterm_notes::{code, parser, sections, slash, writing};
use overterm_text::{Edit, Rope, Selection};
use serde_json::{Value as Json, json};
use support::cases;

fn texts(json: &Json) -> Vec<&str> {
    json.as_array().into_iter().flatten().map(|text| text.as_str().unwrap()).collect()
}

fn format(json: &Json) -> LinkFormat {
    match json.as_str() {
        Some("relative") => LinkFormat::Relative,
        Some("absolute") => LinkFormat::Absolute,
        _ => LinkFormat::Shortest,
    }
}

fn index_of(case: &Json) -> Index {
    let mut index = Index::default();
    for (path, text) in case["notes"].as_object().unwrap() {
        index.set(path, text.as_str().unwrap(), Facts::default());
    }
    for file in texts(&case["files"]) {
        index.set_file(file, Facts::default());
    }
    index
}

#[test]
fn a_link_means_what_obsidian_says_it_does() {
    for case in cases("links.json") {
        let resolver = Resolver::new(texts(&case["files"]));
        for link in case["links"].as_array().unwrap() {
            let found = resolver.resolve(link[0].as_str().unwrap(), link[1].as_str().unwrap());
            assert_eq!(json!(found.map(|it| &**it)), link[2], "{}: {link}", case["name"]);
        }
    }
    for case in cases("link-texts.json") {
        let resolver = Resolver::new(texts(&case["files"]));
        for text in case["texts"].as_array().unwrap() {
            let (path, source) = (text[0].as_str().unwrap(), text[1].as_str().unwrap());
            assert_eq!(resolver.link_text(path, source, format(&text[2])), text[3], "{text}");
        }
    }
}

#[test]
fn a_file_taken_away_is_not_found() {
    let mut resolver = Resolver::new(["Plan.md", "Work/Plan.md"]);
    assert!(!resolver.add("Plan.md".into()));
    assert!(resolver.remove("Plan.md") && !resolver.remove("Plan.md"));
    assert_eq!(resolver.resolve("Plan", "x.md").map(|it| &**it), Some("Work/Plan.md"));
    assert!(resolver.remove("Work/Plan.md"));
    assert_eq!(resolver.resolve("Plan", "x.md"), None);
}

/// What the index says of everything, to compare two of them.
fn told(index: &Index) -> Json {
    let backlinks = |path: &str| -> Json {
        let links = index.backlinks(path).into_iter();
        links.map(|it| json!([it.source, it.link.heading])).collect()
    };
    let paths: BTreeMap<&str, Json> =
        index.files().map(|(path, _)| (path, backlinks(path))).collect();
    let unresolved: BTreeMap<&str, Vec<&str>> = index
        .unresolved()
        .into_iter()
        .map(|(name, links)| (name, links.iter().map(|it| it.source).collect()))
        .collect();
    json!({
        "notes": index.notes().collect::<Vec<_>>(), "backlinks": paths, "unresolved": unresolved,
        "tags": index.tags().into_iter().collect::<BTreeMap<_, _>>(),
        "tasks": index.tasks().map(|(_, task)| &*task.text).collect::<Vec<_>>(),
    })
}

#[test]
fn the_index_answers() {
    for case in cases("index.json") {
        let index = index_of(&case);
        let told = told(&index);
        for (path, links) in case["backlinks"].as_object().into_iter().flatten() {
            assert_eq!(told["backlinks"][path], *links, "{}: {path}", case["name"]);
        }
        for key in ["unresolved", "tags", "tasks"] {
            if !case[key].is_null() {
                assert_eq!(told[key], case[key], "{}: {key}", case["name"]);
            }
        }
        for (tag, notes) in case["tagged"].as_object().into_iter().flatten() {
            assert_eq!(json!(index.tagged(tag)), *notes, "{}: {tag}", case["name"]);
        }
        for (path, links) in case["outgoing"].as_object().into_iter().flatten() {
            let outgoing = index.outgoing(path);
            assert_eq!(json!([outgoing.written, outgoing.unwritten]), *links, "{path}");
        }
        for (query, notes) in case["find"].as_object().into_iter().flatten() {
            assert_eq!(json!(index.find(query, 50)), *notes, "{}: {query}", case["name"]);
        }
        for (path, warning) in case["trash"].as_object().into_iter().flatten() {
            assert_eq!(json!(index.trash_warning(path, 3)), *warning, "{path}");
        }
    }
    let index = index_of(&cases("index.json")[4]);
    assert_eq!(
        index.trash_warning("Projects", 1).unwrap(),
        "It holds 2 notes. 4 notes link into it — “Daily” and 3 more — and those links will break."
    );
    assert_eq!(index.trashed("Projects").1, ["Daily.md", "Log.md", "Welcome.md", "Zed.md"]);
}

/// Changed one at a time, in any order, it says what one read whole does.
#[test]
fn an_index_followed_change_by_change_is_the_same_as_a_new_one() {
    let texts = [
        "[[Plan]] #a",
        "[[Work/Plan]] [[plan#X]]",
        "",
        "![[img.png]] [x](Plan.md)",
        "[[Notes]]",
        "[[A]] [[Plan]]\n- [ ] t",
        "---\ntags: [b]\nup: \"[[Plan]]\"\n---\n",
        "[[/Plan]] [[../Plan]]",
    ];
    let paths = [
        "Plan.md",
        "Work/Plan.md",
        "Home/plan.md",
        "Home/Deep/Plan.md",
        "A.md",
        "Work/A.md",
        "img.png",
        "Work/img.png",
        "Notes.md",
        "x.canvas",
    ];
    let canvas = r#"{"nodes": [
        {"id": "1", "type": "file", "file": "Plan.md", "x": 0, "y": 0, "width": 1, "height": 1},
        {"id": "2", "type": "text", "text": "[[Plan]]", "x": 0, "y": 0, "width": 1, "height": 1}]}"#;
    let mut index = Index::default();
    let mut there: BTreeMap<&str, &str> = BTreeMap::new();
    let mut seed = 7usize;
    let mut next = |most: usize| {
        seed = seed.wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1_442_695_040_888_963_407);
        (seed >> 33) % most
    };
    let put = |index: &mut Index, path: &str, text: &str| {
        if path.ends_with(".png") {
            index.set_file(path, Facts::default());
        } else {
            index.set(path, text, Facts::default());
        }
    };
    for step in 0..2_000 {
        let path = paths[next(paths.len())];
        if next(3) == 0 {
            assert_eq!(index.remove(path), there.remove(path).is_some());
        } else {
            let text = if path.ends_with(".canvas") { canvas } else { texts[next(texts.len())] };
            put(&mut index, path, text);
            there.insert(path, text);
        }
        if step % 10 == 0 {
            let mut new = Index::default();
            for (path, text) in &there {
                put(&mut new, path, text);
            }
            assert_eq!(told(&index), told(&new), "after {step}: {there:?}");
        }
    }
}

#[test]
fn a_rename_writes_only_the_links_it_would_break() {
    for case in cases("rename.json") {
        let index = index_of(&case);
        let (from, to) = (case["from"].as_str().unwrap(), case["to"].as_str().unwrap());
        let rename = Rename::new(&index, from, to, format(&case["format"]));
        let written: BTreeMap<&str, String> = rename
            .sources()
            .map(|path| {
                let text = case["notes"][path].as_str().unwrap();
                (path, rename::applied(text, &rename.changes(path, text)))
            })
            .collect();
        assert_eq!(json!(written), case["written"], "{}", case["name"]);
        // Nobody else has anything to write.
        for (path, text) in case["notes"].as_object().unwrap() {
            if !written.contains_key(&**path) {
                assert_eq!(rename.changes(path, text.as_str().unwrap()), [], "{path}");
            }
        }
    }
}

/// A link that is typed and not saved yet is followed too.
#[test]
fn links_not_saved_are_written_again() {
    let mut index = Index::default();
    index.set("Plan.md", "", Facts::default());
    index.set("A.md", "nothing yet", Facts::default());
    let rename = Rename::new(&index, "Plan.md", "Roadmap.md", LinkFormat::Shortest);
    assert_eq!(rename.sources().len(), 0);
    let text = "now [[Plan]]";
    assert_eq!(rename::applied(text, &rename.changes("A.md", text)), "now [[Roadmap]]");
}

#[test]
fn a_drop_goes_into_a_folder_or_nowhere() {
    let dropped = |path, folder| rename::dropped(path, folder);
    assert_eq!(dropped("Inbox/Plan.md", "Projects").as_deref(), Some("Projects/Plan.md"));
    assert_eq!(dropped("Archive", "Projects").as_deref(), Some("Projects/Archive"));
    assert_eq!(dropped("Projects/Plan.md", "").as_deref(), Some("Plan.md"));
    assert_eq!(dropped("Projects", "Projects"), None, "onto itself");
    assert_eq!(dropped("Projects", "Projects/Old"), None, "into its own folder");
    assert_eq!(dropped("Projects/Plan.md", "Projects"), None, "already there");
    assert_eq!(dropped("", "Projects"), None, "the vault itself");
    assert_eq!(dropped("Projects2/a.md", "Projects2"), None);
    assert_eq!(dropped("Projects2", "Projects").as_deref(), Some("Projects/Projects2"));
}

// Writing

/// `|` is a caret, and `«` and `»` go around a selection.
fn marked(marked: &str) -> (String, Vec<Selection>) {
    let mut text = String::new();
    let mut selections = Vec::new();
    let mut start = 0;
    for char in marked.chars() {
        match char {
            '|' => selections.push(text.len()..text.len()),
            '«' => start = text.len(),
            '»' => selections.push(start..text.len()),
            char => text.push(char),
        }
    }
    (text, selections)
}

fn shown(text: &str, edit: &Edit) -> String {
    let mut text = rename::applied(text, &edit.changes);
    for selection in edit.selections.iter().rev() {
        if selection.is_empty() {
            text.insert(selection.start, '|');
        } else {
            text.insert(selection.end, '»');
            text.insert(selection.start, '«');
        }
    }
    text
}

#[test]
fn keys_write_markdown() {
    for case in cases("writing.json") {
        let (text, selections) = marked(case["text"].as_str().unwrap());
        let rope = Rope::from_str(&text);
        let edit = match case["do"].as_str().unwrap() {
            "newline" => writing::newline(&rope, &selections),
            "toggle" => writing::toggle_tasks(&rope, &selections),
            "bold" => Some(writing::emphasize(&rope, &selections, "**")),
            "italic" => Some(writing::emphasize(&rope, &selections, "_")),
            paste => writing::paste_link(&rope, &selections[0], &paste["paste ".len()..]),
        };
        let shown = edit.map(|edit| shown(&text, &edit));
        assert_eq!(json!(shown), case["is"], "{}", case["name"]);
    }
}

#[test]
fn a_task_is_ticked_where_it_is_now() {
    let text = "- [ ] a\n- [x] b\n\n- [ ] a\n- [/] c";
    let ticked = |line, words| {
        writing::tick(text, line, words).map(|change| rename::applied(text, &[change]))
    };
    assert_eq!(ticked(0, None).unwrap(), "- [x] a\n- [x] b\n\n- [ ] a\n- [/] c");
    assert_eq!(ticked(1, None).unwrap(), "- [ ] a\n- [ ] b\n\n- [ ] a\n- [/] c");
    assert_eq!(ticked(4, None).unwrap(), "- [ ] a\n- [x] b\n\n- [ ] a\n- [x] c");
    assert_eq!(ticked(2, None), None);
    assert_eq!(ticked(4, Some("a")).unwrap(), "- [ ] a\n- [x] b\n\n- [x] a\n- [/] c");
    assert_eq!(ticked(0, Some("gone")), None);
}

#[test]
fn a_property_is_written_and_the_others_are_kept() {
    let set = |text: &str, name: &str, value: Option<Value>| {
        let change = writing::set_property(text, name, value.as_ref())?;
        Some(rename::applied(text, &[change]))
    };
    let word = |text: &str| Some(Value::Text(text.to_owned()));
    let text = "---\n# mine\nstatus:   open  # still\ntags:\n  - a\n  - b\n\n\"due\": 2026-01-02\n---\nBody";
    assert_eq!(
        set(text, "status", word("done")).unwrap(),
        "---\n# mine\nstatus: done\ntags:\n  - a\n  - b\n\n\"due\": 2026-01-02\n---\nBody"
    );
    assert_eq!(
        set(text, "tags", Some(Value::List(vec![Value::Text("c: d".into())]))).unwrap(),
        "---\n# mine\nstatus:   open  # still\ntags:\n  - \"c: d\"\n\n\"due\": 2026-01-02\n---\nBody"
    );
    assert_eq!(
        set(text, "due", None).unwrap(),
        "---\n# mine\nstatus:   open  # still\ntags:\n  - a\n  - b\n\n---\nBody"
    );
    assert_eq!(
        set(text, "count", Some(Value::Integer(3))).unwrap(),
        text.replace("---\nBody", "count: 3\n---\nBody")
    );
    assert_eq!(set(text, "status", word("open")), None, "it says so already");
    assert_eq!(set(text, "gone", None), None);
    assert_eq!(set("Body", "a", word("yes, no")).unwrap(), "---\na: \"yes, no\"\n---\nBody");
    assert_eq!(
        set("---\r\na: 1\r\n---\r\n", "b", word("2")).unwrap(),
        "---\r\na: 1\r\nb: \"2\"\r\n---\r\n"
    );
    assert_eq!(set("---\na: [1\n---\n", "a", word("x")), None, "what can't be read is left");
    assert_eq!(set("---\n{a: 1, b: 2}\n---\n", "a", word("x")), None);
    // Whatever is written is read back.
    for value in [
        "",
        " a",
        "true",
        "1",
        "- x",
        "a: b",
        "\"q\"",
        "null",
        "~",
        "#x",
        "çay",
        "[[A]]",
        "a\nb",
        "2026-01-02",
    ] {
        let text = set("---\nz: 1\n---\n", "a", word(value)).unwrap();
        assert_eq!(parser::parse(&text).property("a"), word(value).as_ref(), "{text}");
    }
}

#[test]
fn a_slash_offers_what_can_be_put_there() {
    let now = "2026-03-07T09:05:00[UTC]".parse().unwrap();
    let labels = |typed: &str| {
        slash::commands(typed, &now).into_iter().map(|it| it.label).collect::<Vec<_>>()
    };
    assert_eq!(labels("tab")[0], "Table");
    assert!(labels("run").contains(&"Runnable Shell Block"));
    assert!(labels("dataview").contains(&"Notes Table"));
    assert_eq!(labels("").len(), 21);
    let command = |typed: &str| slash::commands(typed, &now).remove(0);
    assert_eq!(command("runnable").text, "```bash\n\n```");
    assert_eq!(command("runnable").caret, 8);
    assert_eq!((&*command("today").text, command("today").caret), ("2026-03-07", 10));
    assert_eq!(command("time").detail, "09:05");
    assert!(code::is_in_block(&Rope::from_str("```bash\n/usr"), 8));
    assert!(!code::is_in_block(&Rope::from_str("text\n/tab"), 5));
}

#[test]
fn headings_fold_what_is_under_them() {
    let text = "# A\nintro\n## B\nb text\n## C\nc\n# D\nd";
    let folds = sections::sections(&parser::parse(text), text.len());
    let keys: Vec<_> = folds.iter().map(|it| (it.key.0, &*it.key.1, it.key.2)).collect();
    assert_eq!(keys, [(1, "A", 0), (2, "B", 0), (2, "C", 0), (1, "D", 0)]);
    assert_eq!(&text[folds[0].body.clone()], "intro\n## B\nb text\n## C\nc\n");
    assert_eq!(&text[folds[1].body.clone()], "b text\n");
    let at = |caret| sections::section_at(&folds, caret).map(|it| &*it.key.1);
    assert_eq!(at(text.find("b text").unwrap()), Some("B"), "the nearest heading above");
    assert_eq!(at(1), Some("A"), "on the heading's line");
}

#[test]
fn a_part_of_a_note_is_what_an_embed_names() {
    let text = "---\na: 1\n---\nIntro ^top\n# One\ntext\nmore ^b1\n\n- item\n- other ^b2\n## Under\nu\n# Two\n| a |\n| - |\n\n^t1\n";
    let part = |anchor| sections::part(text, anchor);
    assert!(part(None).unwrap().starts_with("Intro"));
    assert_eq!(part(Some("one")).unwrap().lines().next_back(), Some("u"));
    assert_eq!(part(Some("One#Under")), Some("## Under\nu"));
    assert_eq!(part(Some("^b1")), Some("text\nmore"));
    assert_eq!(part(Some("^b2")), Some("- other"));
    assert_eq!(part(Some("^t1")), Some("| a |\n| - |"));
    assert_eq!(part(Some("^top")), Some("Intro"));
    assert_eq!((part(Some("Nope")), part(Some("^nope"))), (None, None));
}

#[test]
fn a_shell_block_is_a_command() {
    let note = "# Deploy\n```bash\nmake build\nmake ship\n```\n\n```console\n$ ls -la\ntotal 0\n$ echo hi\nhi\n```\n```python\nprint(1)\n```";
    assert_eq!(code::command_opening_at(note, 1).as_deref(), Some("make build\nmake ship"));
    assert_eq!(code::command_opening_at(note, 6).as_deref(), Some("ls -la\necho hi"));
    assert_eq!(code::command_opening_at(note, 12), None, "not a shell's");
    assert_eq!(code::command_opening_at(note, 0), None);
    assert_eq!(code::command_around(note, 3).as_deref(), Some("make build\nmake ship"));
    assert_eq!(code::command_around(note, 4).as_deref(), Some("make build\nmake ship"));
    assert_eq!((code::command_around(note, 0), code::command_around(note, 5)), (None, None));
    assert_eq!(code::command_around("~~~sh\nls", 1).as_deref(), Some("ls"), "never closed");
}
