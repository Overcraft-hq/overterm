//! Bruno's files against what Swift's `BruFile` answered
//! (`Tests/Answers/api`, `BruFileAnswerTests`).

use overterm_answers::{load, text};
use overterm_api::bru::{Block, BruFile, Content, Pair, Segment};
use serde_json::{Value, json};

fn segment(segment: &Segment) -> Value {
    match segment {
        Segment::Gap(text) => json!({"gap": text}),
        Segment::Block(block) => {
            let content = match &block.content {
                Content::Dictionary(pairs) => {
                    json!({"pairs": pairs.iter().map(|it| json!([it.key, it.value, it.enabled, it.multiline])).collect::<Vec<_>>()})
                }
                Content::Text(text) => json!({"text": text}),
                Content::List(items) => json!({"list": items}),
            };
            json!({"block": block.name, "content": content, "source": block.source(), "written": block.written()})
        }
    }
}

fn pairs(value: &Value) -> Vec<Pair> {
    value
        .as_array()
        .expect("pairs")
        .iter()
        .map(|it| {
            let mut pair =
                Pair::new(it[0].as_str().expect("a key"), it[1].as_str().expect("a value"));
            if let Some(enabled) = it.get(2).and_then(Value::as_bool) {
                pair.enabled = enabled;
            }
            pair
        })
        .collect()
}

fn apply(file: &mut BruFile, op: &Value) {
    let name = op["name"].as_str().expect("a name");
    match op["op"].as_str().expect("an op") {
        "setValue" => file.set_value(text(op, "value"), text(op, "key"), name),
        "removeValue" => file.remove_value(text(op, "key"), name),
        "setText" => file.set_text(name, op["text"].as_str()),
        "setList" => file.set_list(name, overterm_answers::texts(op, "items")),
        "setPairs" => {
            file.set_pairs(name, pairs(&op["pairs"]), op["keepEmpty"].as_bool().unwrap_or(false))
        }
        "rename" => file.rename(name, text(op, "to")),
        "remove" => file.remove(name),
        "setBlocks" => file
            .set_blocks(name, op["blocks"].as_array().expect("blocks").iter().map(pairs).collect()),
        "append" => file.append(Block::new(name, Content::Dictionary(pairs(&op["pairs"])))),
        other => panic!("no op {other}"),
    }
}

#[test]
fn files_read_and_written_back() {
    let answers = load("api", "bru-read");
    answers.check(|input| {
        let file = BruFile::parse(text(input, "text"));
        json!({"text": file.text(), "lineEnding": file.line_ending(), "segments": file.segments().iter().map(segment).collect::<Vec<_>>()})
    });
    answers.survives("text", 256, |text| BruFile::parse(text).text());
}

#[test]
fn files_edited() {
    load("api", "bru-edit").check(|input| {
        let mut file = BruFile::parse(text(input, "text"));
        for op in input["ops"].as_array().expect("ops") {
            apply(&mut file, op);
        }
        json!({"text": file.text(), "segments": file.segments().iter().map(segment).collect::<Vec<_>>()})
    });
}

#[test]
fn a_garbled_file_reads_back_as_it_was() {
    // Whatever it holds, nothing changed is the same bytes.
    for case in load("api", "bru-read").cases() {
        let original = text(&case.input, "text");
        for seed in 0..128 {
            let garbled = overterm_answers::garble(original, seed);
            // Both line endings in one file: a bare one in a gap is written as
            // the file's, as Swift's BruFile writes it too (a known slip).
            let mixed = garbled.contains("\r\n") && garbled.replace("\r\n", "").contains('\n');
            if !mixed {
                assert_eq!(
                    BruFile::parse(&garbled).text(),
                    garbled,
                    "line {} seed {seed}",
                    case.line
                );
            }
        }
    }
}
