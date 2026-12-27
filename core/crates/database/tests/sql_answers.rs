//! `overterm_database::sql` against what Swift's `SQLText` answered
//! (`Tests/Answers/database`, `DatabaseSQLAnswerTests`).

use overterm_answers::text;
use overterm_database::sql::{self, CompletionContext, Token};
use serde_json::{Value, json};

fn range(range: &std::ops::Range<usize>) -> Value {
    json!([range.start, range.end - range.start])
}

fn token(token: &Token) -> Value {
    match token {
        Token::Word(word) => json!(["word", word]),
        Token::Quoted(name) => json!(["quoted", name]),
        Token::String => json!(["string"]),
        Token::Symbol(symbol) => json!(["symbol", symbol.to_string()]),
    }
}

#[test]
fn what_a_statement_says_and_does() {
    let answers = overterm_answers::load("database", "sql-text");
    answers.check(|input| {
        let text = text(input, "text");
        json!({
            "statements": sql::statements(text).iter().map(|it| json!({"range": range(it), "text": sql::substring(text, it)})).collect::<Vec<_>>(),
            "placeholders": sql::placeholders(text).iter().map(|it| json!({"name": it.name, "range": range(&it.range)})).collect::<Vec<_>>(),
            "replaced": sql::replacing_placeholders(text, |name| (!name.starts_with('n')).then(|| format!("<{name}>"))),
            "verb": sql::verb(text),
            "only-reads": sql::only_reads(text),
            "danger": sql::danger(text),
            "stripped": sql::stripped(text),
            "agent-reads": sql::agent_reads(text),
            "agent-text": sql::agent_text(text),
            "reads-alike": sql::reads_alike(text),
            "is-one": sql::is_one(text),
            "tokens": sql::tokens(text, sql::TOKEN_LIMIT).iter().map(token).collect::<Vec<_>>(),
            "first-tokens": sql::tokens(text, 3).iter().map(token).collect::<Vec<_>>(),
            "tables": sql::tables(text).iter().map(|it| json!({"name": it.name, "schema": it.schema, "alias": it.alias})).collect::<Vec<_>>(),
        })
    });
    answers.survives("text", 64, |text| {
        (
            sql::statements(text),
            sql::placeholders(text),
            sql::danger(text),
            sql::agent_reads(text),
            sql::tokens(text, 100),
            sql::tables(text),
        )
    });
}

#[test]
fn the_statement_at_the_caret() {
    overterm_answers::load("database", "statement-at").check(|input| {
        let caret = input["caret"].as_u64().unwrap_or(0) as usize;
        sql::statement_at(caret, text(input, "text")).as_ref().map_or(Value::Null, range)
    });
}

#[test]
fn what_the_caret_is_writing() {
    let answers = overterm_answers::load("database", "completion-context");
    answers.check(|input| match sql::completion_context(text(input, "before")) {
        CompletionContext::Table { schema, prefix } => {
            json!({"table": {"schema": schema, "prefix": prefix}})
        }
        CompletionContext::QualifiedColumn { table, prefix } => {
            json!({"qualified-column": {"table": table, "prefix": prefix}})
        }
        CompletionContext::Any { prefix } => json!({"any": {"prefix": prefix}}),
    });
    answers.survives("before", 64, sql::completion_context);
}

#[test]
fn many_brackets_are_read_once() {
    let started = std::time::Instant::now();
    assert!(sql::agent_reads(&format!("SELECT {}1]", "[".repeat(200_000))));
    assert!(started.elapsed().as_secs() < 5);
}
