//! What a pane has run, as Swift's `CommandLedger`, `PaneCommandList` and
//! `PaneOutputExport` answer it (`Tests/Answers/blocks`).

use std::time::{Duration, SystemTime};

use overterm_answers::{load, text};
use overterm_blocks::export::{self, Decision};
use overterm_blocks::{CommandBlock, CommandLedger, list};
use serde_json::{Map, Value, json};

/// A home no case is under: Swift's test ran with its own Mac's, which no
/// case names.
const HOME: &str = "/nonexistent/home";

/// A number as `JSONSerialization` writes it: a whole one without a point.
fn number(value: f64) -> Value {
    if value.fract() == 0.0 && value.abs() < 9e15 { json!(value as i64) } else { json!(value) }
}

/// A fraction to nine places, as Swift's test writes it: Foundation writes a
/// double in 15 digits, which isn't always the double it was.
fn range(range: Option<(f64, f64)>) -> Value {
    let short = |value: f64| number((value * 1e9).round() / 1e9);
    range.map_or(Value::Null, |(start, end)| json!([short(start), short(end)]))
}

fn block_json(block: &CommandBlock) -> Value {
    json!({
        "id": block.id,
        "command": block.command,
        "startRow": block.start_row,
        "endRow": block.end_row,
        "exit": block.exit,
        "seconds": block.seconds.map(number),
        "finishedAt": block.finished_at.map(|at| at.duration_since(SystemTime::UNIX_EPOCH).expect("after 1970").as_secs()),
        "lost": block.lost,
        "isRunning": block.is_running(),
        "failed": block.failed(),
        "rows": block.rows(),
        "isLocated": block.is_located(),
        "detail": block.detail(),
        "mapLabel": block.map_label(),
    })
}

fn ids(blocks: &[&CommandBlock]) -> Value {
    json!(blocks.iter().map(|block| block.id).collect::<Vec<_>>())
}

fn id(block: Option<&CommandBlock>) -> Value {
    json!(block.map(|block| block.id))
}

fn state(ledger: &CommandLedger) -> Value {
    let fractions = [-0.2, 0.0, 0.1, 0.25, 0.4, 0.5, 0.999, 1.0, 7.0];
    let rows: [u64; 9] = [0, 10, 15, 150, 300, 500, 990, 999, 5_000];
    json!({
        "blocks": ledger.blocks().iter().map(block_json).collect::<Vec<_>>(),
        "total": ledger.total(),
        "offset": ledger.offset(),
        "rows": ledger.rows(),
        "running": id(ledger.running()),
        "lastFinished": id(ledger.last_finished()),
        "failures": ids(&ledger.failures()),
        "locatedFailures": ids(&ledger.located_failures()),
        "framedFailures": ids(&ledger.framed_failures()),
        "positions": ledger.blocks().iter().map(|block| range(ledger.position(block))).collect::<Vec<_>>(),
        "viewport": range(ledger.viewport()),
        "lastOffset": ledger.last_offset(),
        "summary": ledger.accessibility_summary(),
        "rowAt": fractions.map(|it| ledger.row_at_fraction(it)),
        "near": fractions.map(|it| id(ledger.block_near_fraction(it, 0.01))),
        "nearWide": fractions.map(|it| id(ledger.block_near_fraction(it, 0.2))),
        "nextFailure": rows.map(|it| id(ledger.next_failure(it))),
        "linesTo": rows.map(|it| ledger.lines_to_reach(it)),
        "offsetTop": rows.map(|it| ledger.offset_top(it)),
        "offsetCentred": rows.map(|it| ledger.offset_centred_on(it)),
    })
}

fn int(value: &Value, field: &str) -> u64 {
    value[field].as_u64().unwrap_or_else(|| panic!("{field}: {value}"))
}

fn run(operations: &[Value]) -> CommandLedger {
    let mut ledger = CommandLedger::new();
    for operation in operations {
        match text(operation, "op") {
            "scrolled" => ledger.scrolled(
                int(operation, "total"),
                int(operation, "offset"),
                int(operation, "rows"),
            ),
            "at" => {
                let total = int(operation, "rows");
                let screen = operation["screen"].as_u64().unwrap_or(40);
                ledger.scrolled(total, total.saturating_sub(screen), screen.min(total));
            }
            "began" => ledger.began(text(operation, "command")),
            "prompted" => ledger.prompted(),
            "finished" => {
                let at = operation["at"].as_u64().unwrap_or(1_798_000_000);
                ledger.finished(
                    operation["exit"].as_i64(),
                    operation["seconds"].as_f64().expect("seconds"),
                    SystemTime::UNIX_EPOCH + Duration::from_secs(at),
                );
            }
            "title" => {
                let title = text(operation, "title");
                if CommandLedger::is_prompt(title, operation["cwd"].as_str(), HOME) {
                    ledger.prompted();
                } else {
                    ledger.began(title);
                }
            }
            other => panic!("no such operation: {other}"),
        }
    }
    ledger
}

#[test]
fn the_ledger() {
    load("blocks", "ledger")
        .check(|input| state(&run(input["operations"].as_array().expect("operations"))));
}

#[test]
fn a_title_that_is_the_prompt() {
    let answers = load("blocks", "is-prompt");
    answers.check(|input| {
        json!(CommandLedger::is_prompt(text(input, "title"), input["cwd"].as_str(), HOME))
    });
    answers
        .survives("title", 64, |title| CommandLedger::is_prompt(title, Some("/repo/acme"), HOME));
}

#[test]
fn a_title_said_in_full() {
    load("blocks", "completes").check(|input| {
        json!(CommandLedger::completes(text(input, "running"), text(input, "title")))
    });
}

fn block(input: &Value) -> CommandBlock {
    CommandBlock::new(
        input["id"].as_i64().expect("id"),
        text(input, "command"),
        int(input, "startRow"),
        int(input, "endRow"),
    )
    .ended(input["exit"].as_i64(), input["seconds"].as_f64())
}

fn blocks(input: &Value) -> Vec<CommandBlock> {
    input["blocks"].as_array().expect("blocks").iter().map(block).collect()
}

#[test]
fn the_list() {
    load("blocks", "rows").check(|input| {
        let rows = list::rows(
            &blocks(input),
            input["failuresOnly"].as_bool().expect("failuresOnly"),
            text(input, "filter"),
        );
        json!(rows.iter().map(|block| block.id).collect::<Vec<_>>())
    });
    load("blocks", "distinct").check(|input| {
        json!(list::distinct(&blocks(input)).iter().map(block_json).collect::<Vec<_>>())
    });
    load("blocks", "normalized")
        .check(|input| json!(list::normalized(input.as_str().expect("text"))));
}

#[test]
fn each_commands_output() {
    let answers = load("blocks", "outputs");
    answers.check(|input| {
        let outputs = list::outputs(text(input, "whole"), &blocks(input));
        Value::Object(
            outputs
                .into_iter()
                .map(|(id, output)| (id.to_string(), json!(output)))
                .collect::<Map<_, _>>(),
        )
    });
    let made = [
        CommandBlock::new(0, "make test", 1, 12).ended(Some(2), Some(1.0)),
        CommandBlock::new(1, "ls", 13, 14),
    ];
    answers.survives("whole", 64, |whole| list::outputs(whole, &made));
}

#[test]
fn what_is_said() {
    load("blocks", "said").check(|input| {
        let block = block(input);
        let copied = ["", "a", "a\nb\nc", "a\n", "a\r\nb"].map(|text| list::copied(text, &block));
        json!({
            "block": block_json(&block),
            "question": list::question(&block),
            "withheld": list::withheld(&block),
            "copied": copied,
        })
    });
    load("blocks", "short").check(|input| json!(list::short(input.as_str().expect("text"))));
    load("blocks", "bounded").check(|input| {
        json!(list::bounded(
            text(input, "output"),
            input["lines"].as_i64().expect("lines"),
            usize::try_from(int(input, "characters")).expect("characters"),
        ))
    });
}

#[test]
fn the_whole_output() {
    load("blocks", "export").check(|input| {
        match export::decide(
            input["text"].as_str(),
            input["terraformSensitive"].as_bool().expect("terraformSensitive"),
            |text| format!("scrubbed:{text}"),
        ) {
            Decision::Text(text) => json!({ "text": text }),
            Decision::Refused(why) => json!({ "refused": why }),
        }
    });
}

#[test]
fn the_file_it_is_saved_to() {
    load("blocks", "file-name").check(|input| {
        let at: jiff::civil::DateTime = input["at"].as_str().expect("at").parse().expect("a time");
        json!(export::file_name(input["title"].as_str().expect("title"), at))
    });
}
