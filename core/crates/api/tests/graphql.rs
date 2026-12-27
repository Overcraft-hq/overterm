//! A GraphQL schema read from introspection and what a query completes to,
//! against Swift's `GraphQLSchema` (`Tests/Answers/api`, `APIGraphQLAnswerTests`).

use overterm_answers::{load, text};
use overterm_api::graphql::{Argument, INTROSPECTION_QUERY, Place, Schema, TypeRef};
use serde_json::{Value, json};

fn reference(it: &TypeRef) -> Value {
    json!({
        "kind": it.kind, "name": it.name, "ofType": it.of_type.iter().map(reference).collect::<Vec<_>>(),
        "display": it.display(), "named": it.named(),
    })
}

fn argument(it: &Argument) -> Value {
    json!({ "name": it.name, "type": reference(&it.kind), "description": it.description, "defaultValue": it.default_value })
}

fn model(schema: &Schema) -> Value {
    json!({
        "queryType": schema.query_type, "mutationType": schema.mutation_type, "subscriptionType": schema.subscription_type,
        "browsable": schema.browsable().iter().map(|it| it.name.clone()).collect::<Vec<_>>(),
        "types": schema.types.values().map(|kind| json!({
            "kind": kind.kind, "name": kind.name, "description": kind.description, "isComposite": kind.is_composite(),
            "fields": kind.fields.iter().map(|field| json!({
                "name": field.name, "type": reference(&field.kind), "arguments": field.arguments.iter().map(argument).collect::<Vec<_>>(),
                "description": field.description, "deprecation": field.deprecation,
            })).collect::<Vec<_>>(),
            "inputFields": kind.input_fields.iter().map(argument).collect::<Vec<_>>(), "enumValues": kind.enum_values,
            "interfaces": kind.interfaces, "possibleTypes": kind.possible_types,
        })).collect::<Vec<_>>(),
    })
}

#[test]
fn introspection_read() {
    load("api", "graphql-schema").check(|input| {
        match Schema::parse(text(input, "text").as_bytes()) {
            Ok(schema) => model(&schema),
            Err(failure) => json!({ "error": failure.message }),
        }
    });
}

#[test]
fn the_introspection_query() {
    load("api", "graphql-query").check(|_| json!(INTROSPECTION_QUERY));
}

#[test]
fn what_a_query_completes_to() {
    let schemas = load("api", "graphql-schema");
    let echo = text(&schemas.cases()[0].input, "text");
    let schema = Schema::parse(echo.as_bytes()).expect("the echo server's schema");
    load("api", "graphql-complete").check(|input| {
        let before = text(input, "before");
        let place = match schema.place(before) {
            Place::Field(kind) => json!({ "field": kind }),
            Place::Argument { kind, field } => json!({ "argument": [kind, field] }),
            Place::Type => json!("type"),
            Place::Document => json!("document"),
        };
        let (typed, candidates) = schema.complete(before);
        json!({
            "place": place, "typed": typed,
            "candidates": candidates.iter().map(|it| json!([it.label, it.detail])).collect::<Vec<_>>(),
        })
    });
}
