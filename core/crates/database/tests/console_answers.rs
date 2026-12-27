//! `overterm_database::console` against what Swift's `KindConsoleText` kinds
//! answered (`Tests/Answers/database`, `DatabaseConsoleAnswerTests`).

use overterm_answers::text;
use overterm_database::console::duck;
use serde_json::json;

#[test]
fn duckdb() {
    let answers = overterm_answers::load("database", "console-duck");
    answers.check(|input| {
        let statement = text(input, "statement");
        json!({
            "only-reads": duck::only_reads(statement),
            "agent-reads": duck::agent_reads(statement),
            "outside": duck::outside(statement),
            "subject": duck::subject(statement),
        })
    });
    answers.survives("statement", 64, |it| (duck::agent_reads(it), duck::outside(it)));
}
