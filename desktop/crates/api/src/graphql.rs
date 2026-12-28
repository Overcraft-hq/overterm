//! A GraphQL request's Schema tab (Swift's `GraphQLSchemaView` and
//! `loadGraphQLSchema`): the schema read by introspection from the request's
//! own URL, headers and auth, kept by that URL for the session, and shown as
//! the types a person reads.

use overterm_api::graphql::{INTROSPECTION_QUERY, Schema};
use overterm_api::import::{Json, serialized};
use overterm_api::plan::{self, Plan};

use crate::hub::Ask;

/// What is known of a server's schema.
#[derive(Clone, Debug, PartialEq)]
pub enum Known {
    Reading,
    Read(Box<Schema>),
    Failed(String),
}

/// The request as Send would make it — its URL, headers, auth — with the
/// introspection query for its body.
pub fn introspection(
    ask: &Ask,
    setup: &overterm_api_script::execution::Setup,
) -> Result<Plan, String> {
    let context = crate::send::context(setup);
    let mut plan = plan::make(&ask.file, &context, &setup.boundary).map_err(|it| it.to_string())?;
    plan.method = "POST".into();
    let body = Json::Object(vec![
        ("query".into(), Json::String(INTROSPECTION_QUERY.into())),
        ("operationName".into(), Json::String("IntrospectionQuery".into())),
    ]);
    plan.body = Some(serialized(&body).into_bytes());
    plan.multipart.clear();
    plan.headers.retain(|(name, _)| !name.eq_ignore_ascii_case("content-type"));
    plan.headers.push(("Content-Type".into(), "application/json".into()));
    Ok(plan)
}

/// What came back, as a schema or why not.
pub fn read(status: u16, body: &[u8]) -> Known {
    if status >= 400 {
        let text = String::from_utf8_lossy(&body[..body.len().min(300)]).into_owned();
        return Known::Failed(format!("The server answered {status}: {text}"));
    }
    match Schema::parse(body) {
        Ok(schema) => Known::Read(Box::new(schema)),
        Err(failure) => Known::Failed(failure.message),
    }
}

/// The schema as a person reads it: its types, roots first, each with its
/// fields and their arguments, as GraphQL's own language writes them. Pure.
pub fn text(schema: &Schema) -> String {
    let mut out = Vec::new();
    for named in schema.browsable() {
        let keyword = match named.kind.as_str() {
            "OBJECT" => "type",
            "INTERFACE" => "interface",
            "UNION" => "union",
            "ENUM" => "enum",
            "INPUT_OBJECT" => "input",
            "SCALAR" => "scalar",
            _ => "type",
        };
        if let Some(description) = named.description.as_deref().filter(|it| !it.is_empty()) {
            out.push(format!("\"\"\"{description}\"\"\""));
        }
        match named.kind.as_str() {
            "SCALAR" => out.push(format!("scalar {}", named.name)),
            "UNION" => {
                out.push(format!("union {} = {}", named.name, named.possible_types.join(" | ")))
            }
            "ENUM" => {
                out.push(format!("enum {} {{", named.name));
                out.extend(named.enum_values.iter().map(|it| format!("  {it}")));
                out.push("}".into());
            }
            "INPUT_OBJECT" => {
                out.push(format!("input {} {{", named.name));
                for field in &named.input_fields {
                    out.push(format!("  {}: {}", field.name, field.kind.display()));
                }
                out.push("}".into());
            }
            _ => {
                let implements = if named.interfaces.is_empty() {
                    String::new()
                } else {
                    format!(" implements {}", named.interfaces.join(" & "))
                };
                out.push(format!("{keyword} {}{implements} {{", named.name));
                for field in &named.fields {
                    let arguments = if field.arguments.is_empty() {
                        String::new()
                    } else {
                        let each: Vec<String> = field
                            .arguments
                            .iter()
                            .map(|it| format!("{}: {}", it.name, it.kind.display()))
                            .collect();
                        format!("({})", each.join(", "))
                    };
                    let deprecated = field
                        .deprecation
                        .as_ref()
                        .map(|it| {
                            format!(
                                " @deprecated(reason: {})",
                                serialized(&Json::String(it.clone()))
                            )
                        })
                        .unwrap_or_default();
                    out.push(format!(
                        "  {}{arguments}: {}{deprecated}",
                        field.name,
                        field.kind.display()
                    ));
                }
                out.push("}".into());
            }
        }
        out.push(String::new());
    }
    out.join("\n").trim_end().to_owned()
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub const ANSWER: &str = r#"{"data":{"__schema":{"queryType":{"name":"Query"},"mutationType":null,"subscriptionType":null,"types":[{"kind":"OBJECT","name":"Query","fields":[{"name":"users","args":[{"name":"first","type":{"kind":"SCALAR","name":"Int","ofType":null}}],"type":{"kind":"NON_NULL","name":null,"ofType":{"kind":"LIST","name":null,"ofType":{"kind":"OBJECT","name":"User","ofType":null}}}}],"interfaces":[]},{"kind":"OBJECT","name":"User","fields":[{"name":"id","args":[],"type":{"kind":"SCALAR","name":"ID","ofType":null}},{"name":"nick","args":[],"isDeprecated":true,"deprecationReason":"Use name","type":{"kind":"SCALAR","name":"String","ofType":null}}],"interfaces":[]},{"kind":"ENUM","name":"Role","enumValues":[{"name":"ADMIN"},{"name":"GUEST"}]},{"kind":"OBJECT","name":"__Type","fields":[]}]}}}"#;

    #[test]
    fn a_schema_as_a_person_reads_it() {
        let Known::Read(schema) = read(200, ANSWER.as_bytes()) else { panic!("read") };
        let text = text(&schema);
        assert!(text.starts_with("type Query {\n  users(first: Int): [User]!\n}"), "{text}");
        assert!(text.contains("  nick: String @deprecated(reason: \"Use name\")"), "{text}");
        assert!(text.contains("enum Role {\n  ADMIN\n  GUEST\n}"), "{text}");
        assert!(!text.contains("__Type"), "the schema's own types left out");
        let Known::Failed(why) = read(500, b"boom") else { panic!("failed") };
        assert_eq!(why, "The server answered 500: boom");
    }
}
