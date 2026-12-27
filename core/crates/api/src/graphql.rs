//! A GraphQL server's schema, as its introspection answers (Swift's
//! `GraphQLSchema`): the types, their fields and arguments, and what can be
//! written at a place in a query (the fields of the type there, an
//! argument's name, a type after `on`).

use std::collections::BTreeMap;

use crate::import::{Json, parse_json};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TypeRef {
    pub kind: String,
    pub name: Option<String>,
    pub of_type: Vec<TypeRef>,
}

impl TypeRef {
    /// The named type under any lists and non-nulls: `[User!]!` → User.
    pub fn named(&self) -> Option<&str> {
        self.name.as_deref().or_else(|| self.of_type.first().and_then(TypeRef::named))
    }

    /// As a query writes it: `[User!]!`.
    pub fn display(&self) -> String {
        let inner = || self.of_type.first().map_or_else(|| "?".to_owned(), TypeRef::display);
        match self.kind.as_str() {
            "NON_NULL" => format!("{}!", inner()),
            "LIST" => format!("[{}]", inner()),
            _ => self.name.clone().unwrap_or_else(|| "?".into()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Argument {
    pub name: String,
    pub kind: TypeRef,
    pub description: Option<String>,
    pub default_value: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub name: String,
    pub kind: TypeRef,
    pub arguments: Vec<Argument>,
    pub description: Option<String>,
    pub deprecation: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NamedType {
    pub kind: String,
    pub name: String,
    pub description: Option<String>,
    pub fields: Vec<Field>,
    pub input_fields: Vec<Argument>,
    pub enum_values: Vec<String>,
    pub interfaces: Vec<String>,
    pub possible_types: Vec<String>,
}

impl NamedType {
    /// A type a query names a field of: an object, an interface, a union.
    pub fn is_composite(&self) -> bool {
        matches!(self.kind.as_str(), "OBJECT" | "INTERFACE" | "UNION")
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Schema {
    pub query_type: Option<String>,
    pub mutation_type: Option<String>,
    pub subscription_type: Option<String>,
    pub types: BTreeMap<String, NamedType>,
}

/// What the server said instead of a schema.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Failure {
    pub message: String,
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Failure {}

fn string(value: Option<&Json>) -> Option<String> {
    value.and_then(Json::as_str).map(str::to_owned)
}

fn objects(value: Option<&Json>) -> &[Json] {
    value.and_then(Json::objects).unwrap_or_default()
}

fn names(value: Option<&Json>) -> Vec<String> {
    objects(value).iter().filter_map(|it| string(it.get("name"))).collect()
}

fn type_ref(value: Option<&Json>) -> TypeRef {
    let object = value.filter(|it| it.is_object());
    let field = |key: &str| object.and_then(|it| it.get(key));
    TypeRef {
        kind: string(field("kind")).unwrap_or_default(),
        name: string(field("name")),
        // An `ofType` that is there, even null, is one more level.
        of_type: field("ofType").map(|it| vec![type_ref(Some(it))]).unwrap_or_default(),
    }
}

fn argument(object: &Json) -> Argument {
    Argument {
        name: string(object.get("name")).unwrap_or_default(),
        kind: type_ref(object.get("type")),
        description: string(object.get("description")),
        default_value: string(object.get("defaultValue")),
    }
}

fn field(object: &Json) -> Field {
    let deprecated = object.get("isDeprecated").and_then(Json::as_bool) == Some(true);
    Field {
        name: string(object.get("name")).unwrap_or_default(),
        kind: type_ref(object.get("type")),
        arguments: objects(object.get("args")).iter().map(argument).collect(),
        description: string(object.get("description")),
        deprecation: deprecated.then(|| {
            string(object.get("deprecationReason")).unwrap_or_else(|| "deprecated".into())
        }),
    }
}

impl Schema {
    /// From the answer to [`INTROSPECTION_QUERY`]: `{"data": {"__schema": …}}`,
    /// or what the server said instead.
    pub fn parse(data: &[u8]) -> Result<Schema, Failure> {
        let object = std::str::from_utf8(data).ok().and_then(parse_json).filter(Json::is_object);
        let Some(object) = object else {
            let text = String::from_utf8_lossy(&data[..data.len().min(300)]);
            return Err(Failure { message: format!("The server didn't answer with JSON: {text}") });
        };
        let Some(schema) =
            object.get("data").and_then(|it| it.get("__schema")).filter(|it| it.is_object())
        else {
            let errors: Vec<String> = objects(object.get("errors"))
                .iter()
                .filter_map(|it| string(it.get("message")))
                .collect();
            let message = if errors.is_empty() {
                "No schema in the answer — introspection may be off on this server.".to_owned()
            } else {
                errors.join("\n")
            };
            return Err(Failure { message });
        };
        let root = |key: &str| string(schema.get(key).and_then(|it| it.get("name")));
        let mut types = BTreeMap::new();
        for kind in objects(schema.get("types")) {
            let Some(name) = string(kind.get("name")) else { continue };
            let named = NamedType {
                kind: string(kind.get("kind")).unwrap_or_default(),
                name: name.clone(),
                description: string(kind.get("description")),
                fields: objects(kind.get("fields")).iter().map(field).collect(),
                input_fields: objects(kind.get("inputFields")).iter().map(argument).collect(),
                enum_values: names(kind.get("enumValues")),
                interfaces: names(kind.get("interfaces")),
                possible_types: names(kind.get("possibleTypes")),
            };
            types.insert(name, named);
        }
        Ok(Schema {
            query_type: root("queryType"),
            mutation_type: root("mutationType"),
            subscription_type: root("subscriptionType"),
            types,
        })
    }

    /// The types a person reads, not the schema's own (`__Type`…), roots first.
    pub fn browsable(&self) -> Vec<&NamedType> {
        let roots: Vec<&str> = [&self.query_type, &self.mutation_type, &self.subscription_type]
            .into_iter()
            .flatten()
            .map(String::as_str)
            .collect();
        let mut out: Vec<&NamedType> = roots.iter().filter_map(|it| self.types.get(*it)).collect();
        out.extend(
            self.types
                .values()
                .filter(|it| !it.name.starts_with("__") && !roots.contains(&it.name.as_str())),
        );
        out
    }

    /// What can be written where the caret is, given the query up to it:
    /// the type at each `{` the caret is inside, the field the parentheses
    /// it is inside belong to — read from the text alone, strings and
    /// comments skipped, so a query that doesn't parse yet still completes.
    pub fn place(&self, before: &str) -> Place {
        let mut reader = PlaceReader::new(self);
        let chars: Vec<char> = before.chars().collect();
        let mut index = 0;
        while index < chars.len() {
            let c = chars[index];
            if c == '#' {
                reader.flush_word();
                while index < chars.len() && chars[index] != '\n' {
                    index += 1;
                }
                continue;
            }
            if c == '"' {
                reader.flush_word();
                // A block string, or a plain one.
                if index + 2 < chars.len() && chars[index + 1] == '"' && chars[index + 2] == '"' {
                    index += 3;
                    while index + 2 < chars.len()
                        && !(chars[index] == '"'
                            && chars[index + 1] == '"'
                            && chars[index + 2] == '"')
                    {
                        index += 1;
                    }
                    index += 3;
                } else {
                    index += 1;
                    while index < chars.len() && chars[index] != '"' {
                        if chars[index] == '\\' {
                            index += 1;
                        }
                        index += 1;
                    }
                    index += 1;
                }
                continue;
            }
            if is_word(c) {
                reader.word.push(c);
                index += 1;
                continue;
            }
            reader.flush_word();
            reader.punctuation(c);
            index += 1;
        }
        reader.place()
    }

    /// The word being typed, and what may finish it.
    pub fn complete(&self, before: &str) -> (String, Vec<Candidate>) {
        let chars: Vec<char> = before.chars().collect();
        let start = chars.iter().rposition(|c| !is_word(*c)).map_or(0, |at| at + 1);
        let typed: String = chars[start..].iter().collect();
        let head: String = chars[..start].iter().collect();
        let candidate = |label: &str, detail: String| Candidate { label: label.to_owned(), detail };
        let out: Vec<Candidate> = match self.place(&head) {
            Place::Field(kind) => {
                let Some(named) = self.types.get(&kind) else { return (typed, Vec::new()) };
                let mut out: Vec<Candidate> =
                    named.fields.iter().map(|it| candidate(&it.name, it.kind.display())).collect();
                if named.kind != "OBJECT" || !named.possible_types.is_empty() {
                    out.push(candidate("__typename", "String!".into()));
                }
                out
            }
            Place::Argument { kind, field } => self
                .types
                .get(&kind)
                .and_then(|it| it.fields.iter().find(|it| it.name == field))
                .map(|it| {
                    it.arguments.iter().map(|it| candidate(&it.name, it.kind.display())).collect()
                })
                .unwrap_or_default(),
            Place::Type => self
                .browsable()
                .iter()
                .map(|it| candidate(&it.name, it.kind.to_lowercase()))
                .collect(),
            Place::Document => ["query", "mutation", "subscription", "fragment"]
                .iter()
                .map(|it| candidate(it, String::new()))
                .collect(),
        };
        let lower = typed.to_lowercase();
        let matching = if typed.is_empty() {
            out
        } else {
            out.into_iter()
                .filter(|it| it.label.to_lowercase().starts_with(&lower) && it.label != typed)
                .collect()
        };
        (typed, matching)
    }
}

fn is_word(c: char) -> bool {
    c.is_alphabetic() || c.is_numeric() || c == '_'
}

/// What can be written where the caret is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    /// A field of this type (inside its selection set).
    Field(String),
    /// An argument of this field of this type (inside its parentheses).
    Argument { kind: String, field: String },
    /// A type's name (after `on`, or a variable's type).
    Type,
    /// The start of a document: `query`, `mutation`, a `{`.
    Document,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub label: String,
    pub detail: String,
}

struct PlaceReader<'a> {
    schema: &'a Schema,
    stack: Vec<Option<String>>,
    last_field: Option<String>,
    pending_type: Option<String>,
    argument_of: Option<(String, String)>,
    paren_depth: usize,
    after_on: bool,
    operation: Option<String>,
    in_variables: bool,
    expecting_type: bool,
    word: String,
}

impl<'a> PlaceReader<'a> {
    fn new(schema: &'a Schema) -> Self {
        PlaceReader {
            schema,
            stack: Vec::new(),
            last_field: None,
            pending_type: None,
            argument_of: None,
            paren_depth: 0,
            after_on: false,
            operation: None,
            in_variables: false,
            expecting_type: false,
            word: String::new(),
        }
    }

    fn current(&self) -> Option<&String> {
        self.stack.last().and_then(Option::as_ref)
    }

    fn flush_word(&mut self) {
        if self.word.is_empty() {
            return;
        }
        let word = std::mem::take(&mut self.word);
        if self.expecting_type {
            self.expecting_type = false;
            return;
        }
        if self.after_on {
            self.pending_type = Some(word);
            self.after_on = false;
            return;
        }
        if self.paren_depth == 0 && self.stack.is_empty() {
            if matches!(word.as_str(), "query" | "mutation" | "subscription") {
                self.operation = Some(word);
            }
            return;
        }
        if word == "on" {
            self.after_on = true;
            return;
        }
        if self.paren_depth != 0 {
            return;
        }
        let Some(current) = self.current().cloned() else { return };
        // An alias's name comes before a colon; the field is the word after.
        self.pending_type = self
            .schema
            .types
            .get(&current)
            .and_then(|it| it.fields.iter().find(|field| field.name == word))
            .and_then(|it| it.kind.named().map(str::to_owned));
        self.last_field = Some(word);
    }

    fn punctuation(&mut self, c: char) {
        match c {
            '{' => {
                let pending = self.pending_type.take();
                if self.stack.is_empty() {
                    let root = match self.operation.as_deref() {
                        Some("mutation") => self.schema.mutation_type.clone(),
                        Some("subscription") => self.schema.subscription_type.clone(),
                        _ => self.schema.query_type.clone(),
                    };
                    self.stack.push(pending.or(root));
                } else {
                    self.stack.push(pending);
                }
                self.last_field = None;
            }
            '}' => {
                self.stack.pop();
                self.pending_type = None;
            }
            '(' => {
                self.paren_depth += 1;
                if self.stack.is_empty() {
                    self.in_variables = true;
                } else if self.paren_depth == 1
                    && let Some(current) = self.current().cloned()
                    && let Some(field) = self.last_field.clone()
                {
                    self.argument_of = Some((current, field));
                }
            }
            ')' => {
                self.paren_depth = self.paren_depth.saturating_sub(1);
                if self.paren_depth == 0 {
                    self.argument_of = None;
                    self.in_variables = false;
                }
            }
            ':' => {
                if self.in_variables {
                    self.expecting_type = true;
                }
                // `alias: field` — the field comes next; the alias was no field.
                if self.paren_depth == 0 {
                    self.pending_type = None;
                }
            }
            _ => {}
        }
    }

    fn place(self) -> Place {
        if self.after_on || self.expecting_type {
            return Place::Type;
        }
        if self.paren_depth > 0 {
            if self.in_variables {
                return Place::Type;
            }
            if let Some((kind, field)) = self.argument_of.clone() {
                return Place::Argument { kind, field };
            }
        }
        match self.current() {
            Some(current) => Place::Field(current.clone()),
            None => Place::Document,
        }
    }
}

/// The query every GraphQL IDE sends for a schema — seven levels of
/// `ofType`, as GraphiQL's.
pub const INTROSPECTION_QUERY: &str = "query IntrospectionQuery {
  __schema {
    queryType { name }
    mutationType { name }
    subscriptionType { name }
    types { ...FullType }
  }
}
fragment FullType on __Type {
  kind name description
  fields(includeDeprecated: true) { name description args { ...InputValue } type { ...TypeRef } isDeprecated deprecationReason }
  inputFields { ...InputValue }
  interfaces { ...TypeRef }
  enumValues(includeDeprecated: true) { name description isDeprecated deprecationReason }
  possibleTypes { ...TypeRef }
}
fragment InputValue on __InputValue { name description type { ...TypeRef } defaultValue }
fragment TypeRef on __Type {
  kind name
  ofType { kind name ofType { kind name ofType { kind name ofType { kind name ofType { kind name ofType { kind name ofType { kind name } } } } } } }
}";
