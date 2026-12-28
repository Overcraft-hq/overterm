//! GraphQL's Prettify against what Swift answered (`Tests/Answers/api`,
//! `APIGraphQLFormatAnswerTests`): the tokens, and the layout once and again.

use overterm_answers::{load, text};
use overterm_api::graphql_format::{self, Token};
use serde_json::{Value as Json, json};

fn token(token: &Token) -> Json {
    match token {
        Token::Name(text) => json!({"name": text}),
        Token::Value(text) => json!({"value": text}),
        Token::Punctuator(text) => json!({"punctuator": text}),
        Token::Comment(text) => json!({"comment": text}),
    }
}

#[test]
fn tokens() {
    let answers = load("api", "graphql-tokens");
    answers.check(|input| {
        json!(graphql_format::tokens(text(input, "text")).iter().map(token).collect::<Vec<_>>())
    });
    answers.survives("text", 256, graphql_format::tokens);
}

#[test]
fn format() {
    let answers = load("api", "graphql-format");
    answers.check(|input| {
        let once = graphql_format::format(text(input, "text"));
        let twice = graphql_format::format(&once);
        json!({"once": once, "twice": twice})
    });
    answers.survives("text", 256, graphql_format::format);
}
