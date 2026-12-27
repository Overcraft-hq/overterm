//! A Postman collection (v2.0, v2.1) made into a Bruno one (Swift's
//! `PostmanImporter`): folders, requests, auth, collection variables, and
//! scripts with Postman's `pm.` calls turned into Bruno's.

use std::sync::OnceLock;

use regex::Regex;

use crate::bru::{BruFile, Pair};
use crate::import::{ApiImport, Folder, Json, Request};
use crate::request::{AuthMode, BodyMode, METHODS};
use crate::url;

pub fn is_postman(document: &Json) -> bool {
    let Some(info) = document.get("info").filter(|it| it.is_object()) else { return false };
    info.get("schema").and_then(Json::as_str).unwrap_or_default().contains("getpostman")
        || info.get("_postman_id").is_some()
        || document.get("item").and_then(Json::as_array).is_some()
}

fn text_of(value: Option<&Json>) -> String {
    value.map(Json::field_text).unwrap_or_default()
}

fn enabled(value: &Json) -> bool {
    value.get("disabled").and_then(Json::as_bool) != Some(true)
}

/// `[{key, value, disabled}]` → pairs; an entry without a key left out.
fn pairs(value: Option<&Json>) -> Vec<Pair> {
    value
        .and_then(Json::objects)
        .unwrap_or_default()
        .iter()
        .filter_map(|pair| {
            let key = pair.get("key")?.as_str()?;
            let mut out = Pair::new(key, text_of(pair.get("value")));
            out.enabled = enabled(pair);
            Some(out)
        })
        .collect()
}

fn describe(value: Option<&Json>) -> Option<String> {
    let value = value?;
    let text = value.as_str().or_else(|| value.get("content").and_then(Json::as_str))?;
    (!text.is_empty()).then(|| text.to_owned())
}

fn set_auth_block(file: &mut BruFile, mode: &str) {
    file.set_pairs("auth", vec![Pair::new("mode", mode)], false);
}

pub fn make(document: &Json) -> ApiImport {
    let info = document.get("info");
    let name = info
        .and_then(|it| it.get("name"))
        .and_then(Json::as_str)
        .filter(|it| !it.is_empty())
        .unwrap_or("Postman Collection")
        .to_owned();
    let mut notes = Vec::new();
    let mut collection = BruFile::new();
    if let Some(auth) = document.get("auth").filter(|it| it.is_object())
        && let Some((mode, fields)) = auth_of(auth)
    {
        set_auth_block(&mut collection, mode.raw());
        collection.set_auth(mode, fields);
    }
    let variables = pairs(document.get("variable"));
    if !variables.is_empty() {
        collection.set_pairs("vars:pre-request", variables, false);
    }
    apply_events(document.get("event"), &mut collection, &mut notes, "the collection");
    if let Some(description) = describe(info.and_then(|it| it.get("description"))) {
        collection.set_text_unless_empty("docs", Some(&description));
    }
    let items = document.get("item").and_then(Json::objects).unwrap_or_default();
    let root = folder(&name, items, &mut notes);
    let has_blocks = collection.blocks().next().is_some();
    let collection_file = has_blocks.then_some(collection);
    ApiImport { name, root, collection_file, environments: Vec::new(), notes }
}

fn folder(name: &str, items: &[Json], notes: &mut Vec<String>) -> Folder {
    let mut folder = Folder::new(name);
    for item in items {
        let item_name = item.get("name").and_then(Json::as_str).unwrap_or("Untitled");
        if let Some(children) = item.get("item").and_then(Json::objects) {
            let mut child = self::folder(item_name, children, notes);
            let mut settings = BruFile::new();
            if let Some(auth) = item.get("auth").filter(|it| it.is_object()) {
                if let Some((mode, fields)) = auth_of(auth) {
                    set_auth_block(&mut settings, mode.raw());
                    settings.set_auth(mode, fields);
                } else if auth.get("type").and_then(Json::as_str) == Some("noauth") {
                    // An explicit stop: what is above isn't sent from here down.
                    set_auth_block(&mut settings, "none");
                }
            }
            apply_events(item.get("event"), &mut settings, notes, item_name);
            if let Some(description) = describe(item.get("description")) {
                settings.set_text_unless_empty("docs", Some(&description));
            }
            let has_blocks = settings.blocks().next().is_some();
            child.settings = has_blocks.then_some(settings);
            folder.folders.push(child);
        } else if let Some(request) = item.get("request") {
            folder.requests.push(Request { file: self::request(item_name, request, item, notes) });
        }
    }
    folder
}

fn request(name: &str, raw: &Json, item: &Json, notes: &mut Vec<String>) -> BruFile {
    let wrapped;
    let request = if raw.is_object() {
        raw
    } else {
        wrapped = Json::Object(vec![("url".into(), raw.clone())]);
        &wrapped
    };
    let method = request.get("method").and_then(Json::as_str).unwrap_or("GET").to_lowercase();
    let method = if METHODS.contains(&method.as_str()) { method.as_str() } else { "get" };
    let mut file = BruFile::new_request(name, method, "", 1);

    // The URL: a string, or Postman's object with its raw form.
    let address = request.get("url");
    let object = address.filter(|it| it.is_object());
    let url = address
        .and_then(Json::as_str)
        .or_else(|| object.and_then(|it| it.get("raw")).and_then(Json::as_str))
        .unwrap_or_default()
        .to_owned();
    file.set_url(&url);
    match object.and_then(|it| it.get("query")).filter(|it| it.objects().is_some()) {
        Some(query) => file.set_pairs("params:query", pairs(Some(query)), false),
        None => file.set_pairs("params:query", url::query_pairs(&url), false),
    }
    let path_variables: Vec<Pair> = object
        .and_then(|it| it.get("variable"))
        .and_then(Json::objects)
        .unwrap_or_default()
        .iter()
        .filter_map(|variable| {
            Some(Pair::new(variable.get("key")?.as_str()?, text_of(variable.get("value"))))
        })
        .collect();
    let path_params = url::path_param_names(&url)
        .into_iter()
        .map(|name| {
            path_variables
                .iter()
                .find(|it| it.key == name)
                .cloned()
                .unwrap_or_else(|| Pair::new(name, ""))
        })
        .collect();
    file.set_pairs("params:path", path_params, false);
    file.set_pairs("headers", pairs(request.get("header")), false);

    if let Some(body) = request.get("body").filter(|it| it.is_object()) {
        match body.get("mode").and_then(Json::as_str) {
            Some("raw") => {
                let text = body.get("raw").and_then(Json::as_str).unwrap_or_default();
                let language = body
                    .get("options")
                    .and_then(|it| it.get("raw"))
                    .and_then(|it| it.get("language"))
                    .and_then(Json::as_str);
                let mode = match language {
                    Some("xml" | "html") => BodyMode::Xml,
                    Some("text" | "javascript") => BodyMode::Text,
                    Some("json") => BodyMode::Json,
                    _ if text.trim().starts_with(['{', '[']) => BodyMode::Json,
                    _ => BodyMode::Text,
                };
                file.set_body_mode(mode);
                file.set_body(mode, Some(text));
            }
            Some("urlencoded") => {
                file.set_body_mode(BodyMode::FormUrlEncoded);
                file.set_pairs("body:form-urlencoded", pairs(body.get("urlencoded")), false);
            }
            Some("formdata") => {
                file.set_body_mode(BodyMode::MultipartForm);
                let fields = body
                    .get("formdata")
                    .and_then(Json::objects)
                    .unwrap_or_default()
                    .iter()
                    .filter_map(|field| {
                        let key = field.get("key")?.as_str()?;
                        let is_file = field.get("type").and_then(Json::as_str) == Some("file");
                        let value = if is_file {
                            let source = field.get("src");
                            let source = source
                                .and_then(Json::as_str)
                                .or_else(|| {
                                    source
                                        .and_then(Json::strings)
                                        .and_then(|it| it.first().copied())
                                })
                                .unwrap_or_default();
                            format!("@file({source})")
                        } else {
                            text_of(field.get("value"))
                        };
                        let mut pair = Pair::new(key, value);
                        pair.enabled = enabled(field);
                        Some(pair)
                    })
                    .collect();
                file.set_pairs("body:multipart-form", fields, false);
            }
            Some("graphql") => {
                let graphql = body.get("graphql");
                let field = |key: &str| graphql.and_then(|it| it.get(key)).and_then(Json::as_str);
                file.set_body_mode(BodyMode::Graphql);
                file.set_body(BodyMode::Graphql, Some(field("query").unwrap_or_default()));
                if let Some(variables) = field("variables").filter(|it| !it.is_empty()) {
                    file.set_text("body:graphql:vars", Some(variables));
                }
            }
            Some("file") => {
                if let Some(source) =
                    body.get("file").and_then(|it| it.get("src")).and_then(Json::as_str)
                {
                    file.set_body_mode(BodyMode::File);
                    file.set_pairs(
                        "body:file",
                        vec![Pair::new("file", format!("@file({source})"))],
                        false,
                    );
                }
            }
            _ => {}
        }
    }
    if let Some(auth) = request.get("auth").filter(|it| it.is_object()) {
        if let Some((mode, fields)) = auth_of(auth) {
            file.set_auth_mode(mode);
            file.set_auth(mode, fields);
        } else if auth.get("type").and_then(Json::as_str) == Some("noauth") {
            file.set_auth_mode(AuthMode::None);
        } else {
            let kind = auth.get("type").map_or_else(|| "its".to_owned(), Json::field_text);
            notes.push(format!("{name}: {kind} auth isn't carried over."));
        }
    }
    apply_events(item.get("event"), &mut file, notes, name);
    if let Some(description) = describe(request.get("description")) {
        file.set_text_unless_empty("docs", Some(&description));
    }
    file
}

/// Postman's auth blocks: `{type: bearer, bearer: [{key, value}]}`.
fn auth_of(auth: &Json) -> Option<(AuthMode, Vec<Pair>)> {
    let kind = auth.get("type").and_then(Json::as_str).unwrap_or_default();
    let value = |key: &str| {
        let list = auth.get(kind).and_then(Json::objects).unwrap_or_default();
        text_of(
            list.iter()
                .find(|it| it.get("key").and_then(Json::as_str) == Some(key))
                .and_then(|it| it.get("value")),
        )
    };
    match kind {
        "bearer" => Some((AuthMode::Bearer, vec![Pair::new("token", value("token"))])),
        "basic" => Some((
            AuthMode::Basic,
            vec![
                Pair::new("username", value("username")),
                Pair::new("password", value("password")),
            ],
        )),
        "apikey" => Some((
            AuthMode::Apikey,
            vec![
                Pair::new("key", value("key")),
                Pair::new("value", value("value")),
                Pair::new(
                    "placement",
                    if value("in") == "query" { "queryparams" } else { "header" },
                ),
            ],
        )),
        _ => None,
    }
}

fn apply_events(events: Option<&Json>, file: &mut BruFile, notes: &mut Vec<String>, place: &str) {
    for event in events.and_then(Json::objects).unwrap_or_default() {
        let exec = event.get("script").and_then(|it| it.get("exec"));
        let lines: Vec<&str> = exec
            .and_then(Json::strings)
            .or_else(|| exec.and_then(Json::as_str).map(|it| vec![it]))
            .unwrap_or_default();
        let joined = lines.join("\n");
        let source = joined.trim();
        if source.is_empty() {
            continue;
        }
        let translated = translate(source);
        if translated.contains("pm.") || translated.contains("postman.") {
            notes.push(format!(
                "{place}: some Postman script calls have no Bruno equivalent — they are kept as they were."
            ));
        }
        match event.get("listen").and_then(Json::as_str) {
            Some("prerequest") => {
                file.set_text_unless_empty("script:pre-request", Some(&translated))
            }
            Some("test") => file.set_text_unless_empty("tests", Some(&translated)),
            _ => {}
        }
    }
}

fn patterns() -> &'static [(Regex, &'static str)] {
    static PATTERNS: OnceLock<Vec<(Regex, &'static str)>> = OnceLock::new();
    PATTERNS.get_or_init(|| {
        [
            // headers.add takes {key, value}; req.setHeader a name and a value.
            (
                r"pm\.request\.headers\.(?:add|upsert)\(\s*\{\s*key\s*:\s*([^,}]+?)\s*,\s*value\s*:\s*([^}]+?)\s*\}\s*\)",
                "req.setHeader(${1}, ${2})",
            ),
            (r"pm\.request\.headers\.(?:add|upsert)\(\s*([A-Za-z_$][\w$]*)\s*\)", "req.setHeader(${1}.key, ${1}.value)"),
            (r"pm\.response\.to\.have\.status\(\s*(\d+)\s*\)", "expect(res.getStatus()).to.equal(${1})"),
            (r"pm\.response\.to\.be\.ok\b", "expect(res.getStatus()).to.be.within(200, 299)"),
        ]
        .into_iter()
        .filter_map(|(pattern, template)| Regex::new(pattern).ok().map(|it| (it, template)))
        .collect()
    })
}

const REPLACEMENTS: &[(&str, &str)] = &[
    ("pm.environment.get(", "bru.getEnvVar("),
    ("pm.environment.set(", "bru.setEnvVar("),
    ("pm.collectionVariables.get(", "bru.getVar("),
    ("pm.collectionVariables.set(", "bru.setVar("),
    ("pm.variables.get(", "bru.getVar("),
    ("pm.variables.set(", "bru.setVar("),
    ("pm.globals.get(", "bru.getVar("),
    ("pm.globals.set(", "bru.setVar("),
    ("postman.setEnvironmentVariable(", "bru.setEnvVar("),
    ("postman.getEnvironmentVariable(", "bru.getEnvVar("),
    ("postman.setNextRequest(", "bru.setNextRequest("),
    ("pm.setNextRequest(", "bru.setNextRequest("),
    ("pm.response.json()", "res.getBody()"),
    ("pm.response.text()", "JSON.stringify(res.getBody())"),
    ("pm.response.code", "res.getStatus()"),
    ("pm.response.responseTime", "res.getResponseTime()"),
    ("pm.response.headers.get(", "res.getHeader("),
    ("pm.test(", "test("),
    ("pm.expect(", "expect("),
];

/// Postman's script API, in Bruno's words.
pub fn translate(script: &str) -> String {
    let mut text = script.to_owned();
    for (pattern, template) in patterns() {
        text = pattern.replace_all(&text, *template).into_owned();
    }
    for (from, to) in REPLACEMENTS {
        text = text.replace(from, to);
    }
    text
}
