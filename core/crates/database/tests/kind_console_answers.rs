//! `overterm_database::console::kind` against what Swift's `DatabaseKind`
//! routing answered (`Tests/Answers/database`, `DatabaseKindConsoleAnswerTests`).

use overterm_answers::text;
use overterm_database::connection::Kind;
use overterm_database::console::kind;
use overterm_database::result::QueryResult;
use serde_json::{Value, json};

fn units(text: &str) -> Vec<u16> {
    text.encode_utf16().collect()
}

fn range(range: &std::ops::Range<usize>) -> Value {
    json!([range.start, range.end - range.start])
}

#[test]
fn every_kinds_console() {
    overterm_answers::load("database", "kind-console").check(|input| {
        let k = Kind::from_raw(text(input, "kind")).expect("a kind");
        let text = text(input, "text");
        let ranges = kind::statements(k, text);
        let all = units(text);
        let first = ranges.first().map_or_else(|| text.to_string(), |it| String::from_utf16_lossy(&all[it.start..it.end]));
        let length = all.len();
        let at: Vec<Option<Value>> = [0, length / 2, length].iter().map(|caret| kind::statement_at(k, *caret, text).map(|it| range(&it))).collect();
        json!({
            "statements": ranges.iter().map(range).collect::<Vec<_>>(),
            "at": at,
            "verb": kind::verb(k, &first), "reads": kind::only_reads(k, &first), "agent": kind::agent_reads(k, &first),
            "danger": kind::danger(k, &first), "subject": kind::subject(k, &first), "typed": kind::typed_name(k, &first),
            "preview": kind::preview(k, &first), "note": kind::preview_note(k, &first),
        })
    });
    overterm_answers::load("database", "kind-console-settings").check(|input| {
        let k = Kind::from_raw(text(input, "kind")).expect("a kind");
        json!({
            "terminator": kind::terminator(k), "completesSQL": kind::completes_sql(k), "help": kind::help(k),
            "previewText": kind::preview_text(k, &QueryResult::default()),
        })
    });
}
