//! An OpenAPI 3 or Swagger 2 document made into a Bruno collection (Swift's
//! `OpenAPIImporter`): a folder per tag, a request per operation — its path
//! params as Bruno's `:name`, its query and header params (the required
//! ones on), a body from the example or one made from the schema — the
//! servers' first URL as `{{baseUrl}}` in a Local environment, and the
//! security scheme as the collection's auth with its secret in that
//! environment's secrets.

use std::collections::BTreeMap;
use std::sync::OnceLock;

use regex::Regex;

use crate::bru::{BruFile, Pair};
use crate::import::{ApiImport, Environment, Folder, Json, Request, compact_json, pretty_json};
use crate::request::{AuthMode, BodyMode};
use crate::url;

pub const METHODS: [&str; 8] =
    ["get", "post", "put", "patch", "delete", "head", "options", "trace"];

pub fn is_openapi(document: &Json) -> bool {
    document.get("openapi").is_some() || document.get("swagger").is_some()
}

fn string(value: Option<&Json>) -> Option<&str> {
    value.and_then(Json::as_str)
}

fn object(value: Option<&Json>) -> Option<&Json> {
    value.filter(|it| it.is_object())
}

fn entries(value: Option<&Json>) -> &[(String, Json)] {
    match value {
        Some(Json::Object(entries)) => entries,
        _ => &[],
    }
}

/// The keys of an object, sorted as Swift sorts strings.
fn sorted_keys(value: Option<&Json>) -> Vec<&str> {
    let mut keys: Vec<&str> = entries(value).iter().map(|(key, _)| key.as_str()).collect();
    keys.sort_unstable();
    keys.dedup();
    keys
}

/// A value interpolated as Swift interpolates an `Any` it read from JSON.
fn described(value: &Json) -> String {
    match value {
        Json::String(text) => text.clone(),
        Json::Bool(it) => if *it { "1" } else { "0" }.into(),
        other => other.field_text(),
    }
}

/// `while text.hasSuffix(suffix) && text != suffix { drop it }`.
fn trimming_suffix<'a>(mut text: &'a str, suffix: &str) -> &'a str {
    while text.ends_with(suffix) && text != suffix {
        text = &text[..text.len() - suffix.len()];
    }
    text
}

/// `$ref: '#/components/schemas/Pet'` followed, within the document.
pub struct Resolver<'a> {
    pub document: &'a Json,
}

impl<'a> Resolver<'a> {
    pub fn resolve(&self, value: Option<&'a Json>) -> Option<&'a Json> {
        self.resolve_at(value, 0)
    }

    fn resolve_at(&self, value: Option<&'a Json>, depth: usize) -> Option<&'a Json> {
        match object(value).and_then(|it| string(it.get("$ref"))) {
            None => value,
            Some(reference) => self.follow(reference, depth),
        }
    }

    fn follow(&self, reference: &str, depth: usize) -> Option<&'a Json> {
        if depth >= 16 || !reference.starts_with("#/") {
            return None;
        }
        let mut node = Some(self.document);
        for part in reference[2..].split('/').filter(|it| !it.is_empty()) {
            let key = part.replace("~1", "/").replace("~0", "~");
            node = object(node).and_then(|it| it.get(&key));
        }
        self.resolve_at(node, depth + 1)
    }

    /// `resolve` for a value that may not live in the document (a schema
    /// `flatten` made): its `$ref` still names the document.
    fn resolve_dyn(&self, value: Option<&Json>) -> Option<Json> {
        match object(value).and_then(|it| string(it.get("$ref"))) {
            None => value.cloned(),
            Some(reference) => self.follow(reference, 0).cloned(),
        }
    }
}

/// A schema as an editable map.
type Schema = Vec<(String, Json)>;

fn set(schema: &mut Schema, key: &str, value: Option<Json>) {
    let at = schema.iter().position(|(it, _)| it == key);
    match (at, value) {
        (Some(at), Some(value)) => schema[at].1 = value,
        (Some(at), None) => {
            schema.remove(at);
        }
        (None, Some(value)) => schema.push((key.into(), value)),
        (None, None) => {}
    }
}

fn find<'s>(schema: &'s Schema, key: &str) -> Option<&'s Json> {
    schema.iter().find(|(it, _)| it == key).map(|(_, value)| value)
}

/// Merged in, the keys already there kept.
fn merge_keeping(into: &mut Schema, from: Schema) {
    for (key, value) in from {
        if find(into, &key).is_none() {
            into.push((key, value));
        }
    }
}

/// allOf merged, oneOf/anyOf's first taken, $refs followed.
fn flatten(schema: Option<&Json>, resolver: &Resolver<'_>, depth: usize) -> Schema {
    if depth >= 8 {
        return Vec::new();
    }
    let Some(Json::Object(found)) = resolver.resolve_dyn(schema) else { return Vec::new() };
    let mut schema: Schema = found.clone();
    if let Some(all) = find(&schema, "allOf").and_then(Json::as_array).map(<[Json]>::to_vec) {
        let mut properties: Schema = match find(&schema, "properties") {
            Some(Json::Object(entries)) => entries.clone(),
            _ => Vec::new(),
        };
        for part in &all {
            let flat = flatten(Some(part), resolver, depth + 1);
            if let Some(Json::Object(more)) = find(&flat, "properties") {
                merge_keeping(&mut properties, more.clone());
            }
            if find(&schema, "type").is_none() {
                set(&mut schema, "type", find(&flat, "type").cloned());
            }
        }
        set(&mut schema, "properties", Some(Json::Object(properties)));
        set(&mut schema, "allOf", None);
    }
    for key in ["oneOf", "anyOf"] {
        if let Some(first) =
            find(&schema, key).and_then(Json::as_array).and_then(|it| it.first()).cloned()
        {
            let flat = flatten(Some(&first), resolver, depth + 1);
            merge_keeping(&mut schema, flat);
            set(&mut schema, key, None);
        }
    }
    schema
}

fn properties(schema: Option<&Json>, resolver: &Resolver<'_>) -> Vec<(String, Schema)> {
    let merged = flatten(schema, resolver, 0);
    let properties = find(&merged, "properties").cloned();
    let mut keys: Vec<String> =
        entries(properties.as_ref()).iter().map(|(key, _)| key.clone()).collect();
    keys.sort_unstable();
    keys.dedup();
    keys.into_iter()
        .map(|key| {
            let value = properties.as_ref().and_then(|it| it.get(&key));
            let resolved = match resolver.resolve_dyn(value) {
                Some(Json::Object(entries)) => entries,
                _ => Vec::new(),
            };
            (key, resolved)
        })
        .collect()
}

/// A value the schema allows, for a body to start from.
pub fn sample(schema: Option<&Json>, resolver: &Resolver<'_>, depth: usize) -> Option<Json> {
    if depth >= 6 {
        return None;
    }
    let schema = flatten(schema, resolver, 0);
    if schema.is_empty() {
        return None;
    }
    if let Some(example) = find(&schema, "example") {
        return Some(example.clone());
    }
    if let Some(value) = find(&schema, "default") {
        return Some(value.clone());
    }
    if let Some(first) = find(&schema, "enum").and_then(Json::as_array).and_then(|it| it.first()) {
        return Some(first.clone());
    }
    let kind = match find(&schema, "type").and_then(Json::as_str) {
        Some(kind) => kind,
        None if find(&schema, "properties").is_some() => "object",
        None if find(&schema, "items").is_some() => "array",
        None => "string",
    };
    Some(match kind {
        "object" => {
            let whole = Json::Object(schema.clone());
            let mut object = Vec::new();
            for (name, property) in properties(Some(&whole), resolver) {
                if find(&property, "readOnly").and_then(Json::as_bool) == Some(true) {
                    continue;
                }
                let value = sample(Some(&Json::Object(property)), resolver, depth + 1)
                    .unwrap_or(Json::Null);
                object.push((name, value));
            }
            Json::Object(object)
        }
        "array" => {
            Json::Array(sample(find(&schema, "items"), resolver, depth + 1).into_iter().collect())
        }
        "integer" | "number" => Json::Integer("0".into()),
        "boolean" => Json::Bool(true),
        _ => Json::String(
            match find(&schema, "format").and_then(Json::as_str) {
                Some("date-time") => "2024-01-01T00:00:00Z",
                Some("date") => "2024-01-01",
                Some("email") => "user@example.com",
                Some("uuid") => "00000000-0000-0000-0000-000000000000",
                Some("uri" | "url") => "https://example.com",
                _ => "string",
            }
            .into(),
        ),
    })
}

/// A sample as a field's text: a string as it is, a boolean as a word,
/// anything else as JSON.
fn sample_string(value: Option<&Json>) -> String {
    match value {
        None | Some(Json::Null) => String::new(),
        Some(Json::String(text)) => text.clone(),
        Some(Json::Bool(it)) => it.to_string(),
        Some(Json::Integer(digits)) => digits.clone(),
        Some(Json::Float(value)) => value.to_string(),
        Some(other) => compact_json(other),
    }
}

fn sample_value(parameter: &Json, resolver: &Resolver<'_>) -> String {
    if let Some(example) = parameter.get("example") {
        return sample_string(Some(example));
    }
    let schema = object(resolver.resolve(parameter.get("schema"))).unwrap_or(parameter);
    if let Some(example) = schema.get("example") {
        return sample_string(Some(example));
    }
    if let Some(value) = schema.get("default") {
        return sample_string(Some(value));
    }
    if let Some(first) = schema.get("enum").and_then(Json::as_array).and_then(|it| it.first()) {
        return sample_string(Some(first));
    }
    String::new()
}

fn example(media: &Json, resolver: &Resolver<'_>) -> Option<Json> {
    if let Some(example) = media.get("example") {
        return Some(example.clone());
    }
    let examples = object(media.get("examples"));
    if let Some(first) = sorted_keys(examples).first()
        && let Some(value) = object(resolver.resolve(examples.and_then(|it| it.get(first))))
            .and_then(|it| it.get("value"))
    {
        return Some(value.clone());
    }
    sample(resolver.resolve(media.get("schema")), resolver, 0)
}

/// Written as the body's JSON: indented, keys sorted; `{}` when there's nothing.
fn body_json(value: Option<Json>) -> String {
    pretty_json(&value.unwrap_or(Json::Object(Vec::new())))
}

/// `servers[0].url` with its variables' defaults; Swagger 2's scheme, host and basePath.
pub fn server_url(document: &Json) -> Option<String> {
    let server = document.get("servers").and_then(Json::objects).and_then(|it| it.first());
    if let Some(server) = server
        && let Some(address) = string(server.get("url"))
    {
        let mut address = address.to_owned();
        let variables = server.get("variables").filter(|it| it.is_object());
        let all_objects = entries(variables).iter().all(|(_, value)| value.is_object());
        if all_objects {
            for (name, variable) in entries(variables) {
                let value = variable.get("default").map(described).unwrap_or_default();
                address = address.replace(&format!("{{{name}}}"), &value);
            }
        }
        return Some(address);
    }
    let Some(host) = string(document.get("host")) else {
        return string(document.get("basePath")).map(str::to_owned);
    };
    let scheme = document
        .get("schemes")
        .and_then(Json::strings)
        .and_then(|it| it.first().copied())
        .unwrap_or("https");
    Some(format!("{scheme}://{host}{}", string(document.get("basePath")).unwrap_or_default()))
}

struct Auth<'a> {
    schemes: &'a Json,
    resolver: &'a Resolver<'a>,
    secrets: Vec<&'static str>,
    notes: Vec<String>,
}

impl Auth<'_> {
    fn secret(&mut self, name: &'static str) {
        if !self.secrets.contains(&name) {
            self.secrets.push(name);
        }
    }

    fn of(&mut self, requirement: &[Json]) -> Option<(AuthMode, Vec<Pair>)> {
        let first = *sorted_keys(requirement.first()).first()?;
        let scheme = object(self.resolver.resolve(self.schemes.get(first)))?;
        let kind = string(scheme.get("type")).unwrap_or_default().to_lowercase();
        let basic = string(scheme.get("scheme")).unwrap_or_default().to_lowercase() == "basic";
        match kind.as_str() {
            "http" if basic => self.basic(),
            "basic" => self.basic(),
            "http" | "oauth2" | "openidconnect" => {
                if kind != "http" {
                    let said = scheme.get("type").map_or_else(|| kind.clone(), described);
                    self.notes.push(format!(
                        "{first} is {said}: sent as a bearer token — get one and put it in token."
                    ));
                }
                self.secret("token");
                Some((AuthMode::Bearer, vec![Pair::new("token", "{{token}}")]))
            }
            "apikey" => {
                let place = string(scheme.get("in")).unwrap_or("header").to_lowercase();
                if place == "cookie" {
                    self.notes
                        .push(format!("{first} is a cookie: sent as a header named after it."));
                }
                self.secret("apiKey");
                Some((
                    AuthMode::Apikey,
                    vec![
                        Pair::new("key", string(scheme.get("name")).unwrap_or("X-API-Key")),
                        Pair::new("value", "{{apiKey}}"),
                        Pair::new(
                            "placement",
                            if place == "query" { "queryparams" } else { "header" },
                        ),
                    ],
                ))
            }
            _ => None,
        }
    }

    fn basic(&mut self) -> Option<(AuthMode, Vec<Pair>)> {
        self.secret("password");
        Some((
            AuthMode::Basic,
            vec![Pair::new("username", "{{username}}"), Pair::new("password", "{{password}}")],
        ))
    }
}

/// - `base_url`: where the API is, when it was found serving (overrides
///   `servers`, and makes a relative server URL absolute).
pub fn make(document: &Json, base_url: Option<&str>) -> ApiImport {
    let info = document.get("info");
    let name = string(info.and_then(|it| it.get("title")))
        .filter(|it| !it.is_empty())
        .unwrap_or("API")
        .to_owned();
    let resolver = Resolver { document };

    // {{baseUrl}}
    let mut notes = Vec::new();
    let mut base = server_url(document).unwrap_or_default();
    if let Some(found) = base_url {
        // Found serving here, it is here: a production server named in the
        // document keeps only its path — Local must not point elsewhere.
        let path = if base.contains("://") {
            url::host_and_path(&base).map(|(_, path)| path).unwrap_or_default()
        } else {
            base.clone()
        };
        base = format!(
            "{}{}",
            trimming_suffix(found, "/"),
            if path.starts_with('/') { path.as_str() } else { "" }
        );
    } else if base.is_empty() || base.starts_with('/') {
        notes.push(
            "The document names no server: baseUrl in the Local environment is http://localhost:3000 — set it to where the API runs."
                .to_owned(),
        );
        base = format!("http://localhost:3000{}", if base == "/" { "" } else { base.as_str() });
    }
    let base = trimming_suffix(&base, "/").to_owned();

    // Auth, from the document's security (the first scheme it asks for).
    let mut collection = BruFile::new();
    let mut environment = BruFile::new();
    let mut variables = vec![Pair::new("baseUrl", base)];
    let empty = Json::Object(Vec::new());
    let schemes = object(document.get("components").and_then(|it| it.get("securitySchemes")))
        .or_else(|| object(document.get("securityDefinitions")))
        .unwrap_or(&empty);
    let mut auth = Auth { schemes, resolver: &resolver, secrets: Vec::new(), notes };
    let document_auth = document.get("security").and_then(Json::objects).and_then(|it| auth.of(it));
    if let Some((mode, fields)) = &document_auth {
        collection.set_pairs("auth", vec![Pair::new("mode", mode.raw())], false);
        collection.set_auth(*mode, fields.clone());
    }

    // A folder per tag, in the document's order of tags, then the rest.
    let mut folders: BTreeMap<String, Folder> = BTreeMap::new();
    let mut root_requests = Vec::new();
    let paths = object(document.get("paths"));
    for path in sorted_keys(paths) {
        let Some(item) = object(resolver.resolve(paths.and_then(|it| it.get(path)))) else {
            continue;
        };
        let shared = item.get("parameters").and_then(Json::as_array).unwrap_or_default();
        for method in METHODS {
            let Some(operation) = object(item.get(method)) else { continue };
            let mut file =
                request(method, path, operation, shared, document, &resolver, &mut auth.notes);
            // An operation's own security over the document's; [] is none.
            if let Some(own) = operation.get("security").and_then(Json::objects) {
                if own.is_empty() || own.iter().all(|it| entries(Some(it)).is_empty()) {
                    file.set_auth_mode(AuthMode::None);
                } else if let Some((mode, fields)) = auth.of(own)
                    && document_auth.as_ref().is_none_or(|(theirs, their_fields)| {
                        mode != *theirs || fields != *their_fields
                    })
                {
                    // Another scheme of the same kind — a key in the query
                    // where the document's is a header — is its own too.
                    file.set_auth_mode(mode);
                    file.set_auth(mode, fields);
                }
            }
            let tag = operation
                .get("tags")
                .and_then(Json::strings)
                .and_then(|it| it.first().map(|tag| tag.to_string()));
            match tag {
                Some(tag) => folders
                    .entry(tag.clone())
                    .or_insert_with(|| Folder::new(tag))
                    .requests
                    .push(Request { file }),
                None => root_requests.push(Request { file }),
            }
        }
    }
    let tag_order: Vec<&str> = document
        .get("tags")
        .and_then(Json::objects)
        .unwrap_or_default()
        .iter()
        .filter_map(|it| string(it.get("name")))
        .collect();
    let mut ordered: Vec<&str> =
        tag_order.iter().copied().filter(|it| folders.contains_key(*it)).collect();
    ordered.extend(folders.keys().map(String::as_str).filter(|it| !tag_order.contains(it)));
    let mut root = Folder::new(name.clone());
    root.folders = ordered.iter().filter_map(|it| folders.get(*it).cloned()).collect();
    root.requests = root_requests;
    let Auth { secrets, notes, .. } = auth;
    if !secrets.is_empty() {
        environment.set_list("vars:secret", secrets.iter().map(|it| it.to_string()).collect());
    }
    if secrets.contains(&"password") {
        variables.push(Pair::new("username", ""));
    }
    environment.set_pairs("vars", variables, false);
    if let Some(description) =
        string(info.and_then(|it| it.get("description"))).filter(|it| !it.is_empty())
    {
        collection.set_text_unless_empty("docs", Some(description));
    }
    let has_blocks = collection.blocks().next().is_some();
    ApiImport {
        name,
        root,
        collection_file: has_blocks.then_some(collection),
        environments: vec![Environment { name: "Local".into(), file: environment }],
        notes,
    }
}

pub(crate) fn path_braces() -> &'static Regex {
    static BRACES: OnceLock<Regex> = OnceLock::new();
    BRACES.get_or_init(|| Regex::new(r"\{([^}/]+)\}").expect("a pattern"))
}

fn request(
    method: &str,
    path: &str,
    operation: &Json,
    shared: &[Json],
    document: &Json,
    resolver: &Resolver<'_>,
    notes: &mut Vec<String>,
) -> BruFile {
    let title = string(operation.get("summary"))
        .filter(|it| !it.is_empty())
        .or_else(|| string(operation.get("operationId")))
        .map_or_else(|| format!("{} {path}", method.to_uppercase()), str::to_owned);
    // `{id}` → `:id`, Bruno's path params.
    let bruno_path = path_braces().replace_all(path, ":${1}");
    let title: String = title.chars().take(120).collect();
    let mut file = BruFile::new_request(&title, method, &format!("{{{{baseUrl}}}}{bruno_path}"), 1);

    // Parameters: the path item's, replaced by the operation's of the same name and place.
    let own = operation.get("parameters").and_then(Json::as_array).unwrap_or_default();
    let mut parameters: Vec<&Json> = Vec::new();
    for raw in shared.iter().chain(own) {
        let Some(parameter) = object(resolver.resolve(Some(raw))) else { continue };
        let key = |it: &Json| {
            (string(it.get("name")).map(str::to_owned), string(it.get("in")).map(str::to_owned))
        };
        let this = key(parameter);
        parameters.retain(|it| key(it) != this);
        parameters.push(parameter);
    }
    let mut query = Vec::new();
    let mut path_params = Vec::new();
    let mut headers = Vec::new();
    let mut form_fields: Vec<Pair> = Vec::new();
    let mut body_schema: Option<&Json> = None;
    for parameter in parameters {
        let name = string(parameter.get("name")).unwrap_or_default();
        let value = sample_value(parameter, resolver);
        let required = parameter.get("required").and_then(Json::as_bool).unwrap_or(false);
        let with = |enabled: bool, value: String| {
            let mut pair = Pair::new(name, value);
            pair.enabled = enabled;
            pair
        };
        match string(parameter.get("in")) {
            Some("query") => query.push(with(required, value)),
            Some("path") => path_params.push(Pair::new(name, value)),
            Some("header")
                if !["content-type", "accept", "authorization"]
                    .contains(&name.to_lowercase().as_str()) =>
            {
                headers.push(with(required, value));
            }
            Some("cookie") => notes.push(format!(
                "{} {path}: the cookie parameter {name} isn't carried over.",
                method.to_uppercase()
            )),
            Some("body") => body_schema = parameter.get("schema"),
            Some("formData") => {
                let is_file = string(parameter.get("type")) == Some("file");
                form_fields.push(with(required, if is_file { "@file()".into() } else { value }));
            }
            _ => {}
        }
    }
    let enabled: Vec<Pair> = query.iter().filter(|it| it.enabled).cloned().collect();
    file.set_pairs("params:query", query, false);
    file.set_pairs("params:path", path_params, false);
    file.set_pairs("headers", headers, false);
    if !enabled.is_empty() {
        let address = url::with_query(&file.url(), &enabled);
        file.set_url(&address);
    }

    // The body.
    let body = object(resolver.resolve(operation.get("requestBody")));
    let content = body.and_then(|it| object(it.get("content")));
    if let Some(content) = content {
        let types = sorted_keys(Some(content));
        let media = |kind: &str| object(content.get(kind));
        let json = types.iter().find(|it| it.contains("json")).and_then(|it| media(it));
        let form = types
            .iter()
            .find(|it| it.contains("x-www-form-urlencoded") || it.contains("multipart"))
            .and_then(|it| media(it).map(|media| (*it, media)));
        if let Some(media) = json {
            file.set_body_mode(BodyMode::Json);
            file.set_body(BodyMode::Json, Some(&body_json(example(media, resolver))));
        } else if let Some((kind, media)) = form {
            let fields: Vec<Pair> = properties(resolver.resolve(media.get("schema")), resolver)
                .into_iter()
                .map(|(name, schema)| {
                    let binary = find(&schema, "format").and_then(Json::as_str) == Some("binary");
                    let value = if binary {
                        "@file()".into()
                    } else {
                        sample_string(sample(Some(&Json::Object(schema)), resolver, 0).as_ref())
                    };
                    Pair::new(name, value)
                })
                .collect();
            if kind.contains("multipart") {
                file.set_body_mode(BodyMode::MultipartForm);
                file.set_pairs("body:multipart-form", fields, false);
            } else {
                file.set_body_mode(BodyMode::FormUrlEncoded);
                file.set_pairs("body:form-urlencoded", fields, false);
            }
        } else if let Some(xml) = types.iter().find(|it| it.contains("xml")) {
            file.set_body_mode(BodyMode::Xml);
            file.set_body(
                BodyMode::Xml,
                Some(string(media(xml).and_then(|it| it.get("example"))).unwrap_or_default()),
            );
        } else if let Some(text) = types.iter().find(|it| it.starts_with("text/")) {
            file.set_body_mode(BodyMode::Text);
            file.set_body(
                BodyMode::Text,
                Some(string(media(text).and_then(|it| it.get("example"))).unwrap_or_default()),
            );
        }
    } else if let Some(schema) = body_schema {
        file.set_body_mode(BodyMode::Json);
        file.set_body(
            BodyMode::Json,
            Some(&body_json(sample(resolver.resolve(Some(schema)), resolver, 0))),
        );
    } else if !form_fields.is_empty() {
        let consumes = operation
            .get("consumes")
            .and_then(Json::strings)
            .or_else(|| document.get("consumes").and_then(Json::strings))
            .unwrap_or_default()
            .concat();
        if consumes.contains("multipart") || form_fields.iter().any(|it| it.value == "@file()") {
            file.set_body_mode(BodyMode::MultipartForm);
            file.set_pairs("body:multipart-form", form_fields, false);
        } else {
            file.set_body_mode(BodyMode::FormUrlEncoded);
            file.set_pairs("body:form-urlencoded", form_fields, false);
        }
    }

    let mut docs = Vec::new();
    if let Some(description) = string(operation.get("description")).filter(|it| !it.is_empty()) {
        docs.push(description);
    }
    if operation.get("deprecated").and_then(Json::as_bool) == Some(true) {
        docs.push("Deprecated.");
    }
    if !docs.is_empty() {
        file.set_text_unless_empty("docs", Some(&docs.join("\n\n")));
    }
    file
}
