//! A mock server's routes and answers (Swift's `APIMock`), pure: what a
//! collection's saved examples (Bruno's `example` blocks) and, when asked,
//! an OpenAPI document's examples or schemas say each request is answered
//! with. The server only carries bytes to and from here.

use crate::bru::{BruFile, Pair};
use crate::example;
use crate::import::{
    Json, json_equal, parse_json_fragment, percent_decode, pretty_json, serialized, trim_spaces,
};
use crate::openapi::{self, Resolver};
use crate::protobuf::from_base64;

/// Where an example came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    /// A request's `.bru`, Bruno's own block.
    Bru,
    /// An OpenAPI document's `example`/`examples`.
    OpenApi,
    /// Made from an OpenAPI document's schema: no example was given.
    Schema,
}

impl Source {
    pub fn raw(self) -> &'static str {
        match self {
            Source::Bru => "bru",
            Source::OpenApi => "openAPI",
            Source::Schema => "schema",
        }
    }
}

/// What an example's description tells the mock — lines of their own,
/// since Bruno refuses an example with a key it doesn't know:
/// `mock-match: query, headers, body` and `mock-delay: 300` (ms).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Hints {
    pub match_query: bool,
    pub match_headers: bool,
    pub match_body: bool,
    /// Milliseconds before the answer; 0 for none, at most 30 s.
    pub delay: i64,
}

impl Hints {
    pub fn parse(description: &str) -> Hints {
        let mut hints = Hints::default();
        for line in description.split('\n') {
            let lower = trim_spaces(line).to_lowercase();
            if let Some(rest) = lower.strip_prefix("mock-match:") {
                let words: Vec<&str> = rest.split([',', ' ']).filter(|it| !it.is_empty()).collect();
                hints.match_query |= words.contains(&"query");
                hints.match_headers |= words.contains(&"headers") || words.contains(&"header");
                hints.match_body |= words.contains(&"body");
            } else if let Some(rest) = lower.strip_prefix("mock-delay:") {
                let value = trim_spaces(rest);
                let digits = value.strip_suffix("ms").unwrap_or(value);
                if let Ok(ms) = trim_spaces(digits).parse::<i64>() {
                    hints.delay = ms.clamp(0, 30_000);
                }
            }
        }
        hints
    }

    /// How many request parts it asks to match: the more, the more specific.
    pub fn conditions(&self) -> usize {
        [self.match_query, self.match_headers, self.match_body].into_iter().filter(|it| *it).count()
    }
}

/// One example a route can answer with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Example {
    pub name: String,
    pub status: i64,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    pub source: Source,
    pub hints: Hints,
    /// What the request must carry for this example, when its hints say to
    /// match on it: query params, headers, a body.
    pub query: Vec<Pair>,
    pub request_headers: Vec<Pair>,
    pub request_body: Option<String>,
}

impl Example {
    fn plain(name: impl Into<String>, status: i64, source: Source) -> Example {
        Example {
            name: name.into(),
            status,
            headers: Vec::new(),
            body: Vec::new(),
            source,
            hints: Hints::default(),
            query: Vec::new(),
            request_headers: Vec::new(),
            request_body: None,
        }
    }

    /// A saved Bruno example, as the mock serves it.
    pub fn from_bru(example: &example::Example) -> Example {
        let mut headers: Vec<(String, String)> = example
            .response_headers
            .iter()
            .filter(|it| it.enabled)
            .map(|it| (it.key.clone(), it.value.clone()))
            .collect();
        let text = example.body.clone().unwrap_or_default();
        let body = if example.body_type.as_deref() == Some("binary") {
            // `.ignoreUnknownCharacters`: what isn't base64 is skipped.
            let kept: String = text
                .chars()
                .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '/' | '='))
                .collect();
            from_base64(&kept).unwrap_or_default()
        } else {
            text.into_bytes()
        };
        if !headers.iter().any(|(name, _)| name.to_lowercase() == "content-type")
            && let Some(kind) = content_type(example.body_type.as_deref())
        {
            headers.push(("Content-Type".into(), kind.into()));
        }
        Example {
            name: if example.name.is_empty() { "Example".into() } else { example.name.clone() },
            status: example.status.unwrap_or(200),
            headers,
            body,
            source: Source::Bru,
            hints: Hints::parse(&example.description),
            query: example.query_params.iter().filter(|it| it.enabled).cloned().collect(),
            request_headers: example
                .request_headers
                .iter()
                .filter(|it| it.enabled)
                .cloned()
                .collect(),
            request_body: example.request_body.as_ref().map(|it| it.text.clone()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Segment {
    Literal(String),
    /// `:id`, `{id}`, or a segment with a `{{variable}}` in it.
    Wildcard,
}

/// A request the collection has, as the mock routes it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Route {
    /// Upper case.
    pub method: String,
    /// The path as written, `{{baseUrl}}` and the query gone: `/users/:id`.
    pub path: String,
    pub segments: Vec<Segment>,
    /// The request's name (its `meta`), for the log and the 404.
    pub name: String,
    /// Its `.bru`, relative to the collection; `None` for an OpenAPI route.
    pub file: Option<String>,
    pub examples: Vec<Example>,
}

impl Route {
    pub fn new(
        method: &str,
        path: &str,
        name: &str,
        file: Option<String>,
        examples: Vec<Example>,
    ) -> Route {
        Route {
            method: method.to_uppercase(),
            path: path.to_owned(),
            segments: segments(path),
            name: name.to_owned(),
            file,
            examples,
        }
    }

    /// What the 404 and the panel call it.
    pub fn title(&self) -> String {
        format!("{} {}", self.method, self.path)
    }

    /// A request file's route, as the mock walks a collection: its method,
    /// URL and saved examples; `None` for what isn't an HTTP request.
    pub fn of_file(text: &str, item_name: &str, relative: &str) -> Option<Route> {
        let file = BruFile::parse(text);
        if !file.is_request() || file.is_grpc() || file.is_websocket() {
            return None;
        }
        let name = file.name();
        Some(Route::new(
            &file.method(),
            &path_of(&file.url()),
            if name.is_empty() { item_name } else { &name },
            Some(relative.to_owned()),
            file.examples().iter().map(Example::from_bru).collect(),
        ))
    }
}

// MARK: A collection's routes

/// The routes a collection's requests make, in the tree's order: each HTTP
/// request with its saved examples (Swift's `APIMock.routes(in:)`). Reads
/// the files.
pub fn routes_in(collection: &crate::collection::Collection) -> Vec<Route> {
    collection
        .tree
        .all_requests()
        .into_iter()
        .filter(|item| !item.is_folder())
        .filter_map(|item| {
            let text = std::fs::read_to_string(&item.path).ok()?;
            let relative = item.path.strip_prefix(&collection.root).unwrap_or(&item.path);
            // Bruno's way, whatever the system's: `users/Get user.bru`.
            let parts: Vec<String> = relative
                .components()
                .map(|it| it.as_os_str().to_string_lossy().into_owned())
                .collect();
            Route::of_file(&text, &item.name, &parts.join("/"))
        })
        .collect()
}

/// The routes a mock serves: the collection's first, then an OpenAPI
/// document's — its examples where the collection has none for that route,
/// its routes the collection doesn't have (Swift's `mockRoutes`).
pub fn with_openapi(mut routes: Vec<Route>, document: &Json) -> Vec<Route> {
    for route in routes_of_openapi(document) {
        let same =
            routes.iter_mut().find(|it| it.method == route.method && it.segments == route.segments);
        match same {
            Some(it) if it.examples.is_empty() => it.examples = route.examples,
            Some(_) => {}
            None => routes.push(route),
        }
    }
    routes
}

/// The variable a collection's requests put their server in: the one most
/// of their URLs start with (`{{baseUrl}}/…`), else `baseUrl`; a tie goes to
/// the name first in order (Swift's `mockVariable`).
pub fn server_variable<'u>(urls: impl IntoIterator<Item = &'u str>) -> String {
    let mut counts: std::collections::BTreeMap<String, usize> = Default::default();
    for url in urls {
        let url = url.trim();
        let Some(rest) = url.strip_prefix("{{") else { continue };
        let Some(end) = rest.find("}}") else { continue };
        let name = rest[..end].trim();
        if !name.is_empty() && !name.starts_with("process.env") && !name.starts_with('$') {
            *counts.entry(name.to_owned()).or_default() += 1;
        }
    }
    // The most used; of those, the first by name.
    let most = counts.values().copied().max();
    counts
        .into_iter()
        .find(|(_, count)| Some(*count) == most)
        .map_or_else(|| "baseUrl".into(), |(name, _)| name)
}

// MARK: Routes

/// A request's URL as the mock routes it: whatever is before the path — a
/// scheme and host, a leading `{{baseUrl}}` — gone, and the query.
pub fn path_of(url: &str) -> String {
    let mut rest = trim_spaces(url);
    if let Some(mark) = rest.find(['?', '#']) {
        rest = &rest[..mark];
    }
    if let Some(scheme) = rest.find("://") {
        rest = &rest[scheme + 3..];
        match rest.find('/') {
            Some(slash) => rest = &rest[slash..],
            None => return "/".into(),
        }
    } else {
        // `{{baseUrl}}/users`, `{{host}}:{{port}}/v1/users`: the variables
        // before the first slash outside one are the server.
        let bytes = rest.as_bytes();
        let mut index = 0;
        let mut depth = 0_usize;
        while index < bytes.len() {
            if rest[index..].starts_with("{{") {
                depth += 1;
                index += 2;
                continue;
            }
            if rest[index..].starts_with("}}") {
                depth = depth.saturating_sub(1);
                index += 2;
                continue;
            }
            if bytes[index] == b'/' && depth == 0 {
                break;
            }
            index += rest[index..].chars().next().map_or(1, char::len_utf8);
        }
        rest = if index < bytes.len() { &rest[index..] } else { "/" };
    }
    let mut path = rest.to_owned();
    if !path.starts_with('/') {
        path.insert(0, '/');
    }
    while path.len() > 1 && path.ends_with('/') {
        path.pop();
    }
    path
}

pub fn segments(path: &str) -> Vec<Segment> {
    path.split('/')
        .filter(|it| !it.is_empty())
        .map(|part| {
            if part.starts_with(':')
                || (part.starts_with('{') && part.ends_with('}'))
                || part.contains("{{")
            {
                Segment::Wildcard
            } else {
                Segment::Literal(percent_decode(part).unwrap_or_else(|| part.to_owned()))
            }
        })
        .collect()
}

/// An OpenAPI document's operations, answered with each response's
/// `example`/`examples`, else a value made from its schema.
fn object_of(value: Option<&Json>) -> Option<&Json> {
    value.filter(|it| it.is_object())
}

pub fn routes_of_openapi(document: &Json) -> Vec<Route> {
    let object = object_of;
    let resolver = Resolver { document };
    let base = openapi::server_url(document).map_or_else(|| "/".to_owned(), |it| path_of(&it));
    let prefix = if base == "/" { "" } else { base.as_str() };
    let sorted_keys = |value: Option<&Json>| -> Vec<String> {
        let mut keys: Vec<String> = match value {
            Some(Json::Object(entries)) => entries.iter().map(|(key, _)| key.clone()).collect(),
            _ => Vec::new(),
        };
        keys.sort_unstable();
        keys.dedup();
        keys
    };
    let mut found = Vec::new();
    let paths = object(document.get("paths"));
    for raw_path in sorted_keys(paths) {
        let Some(item) = object(resolver.resolve(paths.and_then(|it| it.get(&raw_path)))) else {
            continue;
        };
        for method in openapi::METHODS {
            let Some(operation) = object(item.get(method)) else { continue };
            let name = operation
                .get("summary")
                .and_then(Json::as_str)
                .filter(|it| !it.is_empty())
                .or_else(|| operation.get("operationId").and_then(Json::as_str))
                .map_or_else(|| format!("{} {raw_path}", method.to_uppercase()), str::to_owned);
            let mut examples = Vec::new();
            let responses = object(operation.get("responses"));
            for code in sorted_keys(responses) {
                let status = code.parse::<i64>().unwrap_or_else(|_| {
                    if code == "default" {
                        500
                    } else {
                        code.chars()
                            .next()
                            .and_then(|c| c.to_digit(10))
                            .map_or(200, |it| i64::from(it) * 100)
                    }
                });
                let Some(response) =
                    object(resolver.resolve(responses.and_then(|it| it.get(&code))))
                else {
                    continue;
                };
                let content = object(response.get("content"));
                let types = sorted_keys(content);
                // Swagger 2: `examples` by media type, else the schema.
                if types.is_empty() {
                    let by_type = object(response.get("examples"));
                    if let Some(kind) = sorted_keys(by_type).first() {
                        let value = by_type.and_then(|it| it.get(kind));
                        examples.push(example_of(
                            &format!("{code} {kind}"),
                            status,
                            kind,
                            value,
                            Source::OpenApi,
                        ));
                    } else if let Some(schema) = response.get("schema") {
                        let sample = openapi::sample(resolver.resolve(Some(schema)), &resolver, 0);
                        examples.push(example_of(
                            &code,
                            status,
                            "application/json",
                            sample.as_ref(),
                            Source::Schema,
                        ));
                    } else {
                        examples.push(Example::plain(code.clone(), status, Source::OpenApi));
                    }
                    continue;
                }
                let kind = types
                    .iter()
                    .find(|it| it.contains("json"))
                    .or_else(|| types.first())
                    .cloned()
                    .unwrap_or_else(|| "application/json".into());
                let media = object(content.and_then(|it| it.get(&kind)));
                let named = object(media.and_then(|it| it.get("examples")))
                    .filter(|it| !sorted_keys(Some(it)).is_empty());
                if let Some(named) = named {
                    for key in sorted_keys(Some(named)) {
                        let value = object(resolver.resolve(named.get(&key)))
                            .and_then(|it| it.get("value"));
                        examples.push(example_of(&key, status, &kind, value, Source::OpenApi));
                    }
                } else if let Some(value) = media.and_then(|it| it.get("example")) {
                    examples.push(example_of(&code, status, &kind, Some(value), Source::OpenApi));
                } else {
                    let schema = resolver.resolve(media.and_then(|it| it.get("schema")));
                    let sample = openapi::sample(schema, &resolver, 0);
                    examples.push(example_of(
                        &code,
                        status,
                        &kind,
                        sample.as_ref(),
                        Source::Schema,
                    ));
                }
            }
            let bruno_path = openapi::path_braces().replace_all(&raw_path, ":${1}");
            found.push(Route::new(method, &format!("{prefix}{bruno_path}"), &name, None, examples));
        }
    }
    found
}

fn example_of(
    name: &str,
    status: i64,
    kind: &str,
    value: Option<&Json>,
    source: Source,
) -> Example {
    let body = match value {
        Some(Json::String(text)) if !kind.contains("json") => text.clone().into_bytes(),
        Some(value) => pretty_json(value).into_bytes(),
        None => Vec::new(),
    };
    let mut example = Example::plain(name, status, source);
    if !body.is_empty() {
        example.headers.push(("Content-Type".into(), kind.into()));
    }
    example.body = body;
    example
}

/// The Content-Type a Bruno example's body type means.
pub fn content_type(body_type: Option<&str>) -> Option<&'static str> {
    match body_type?.to_lowercase().as_str() {
        "json" => Some("application/json"),
        "xml" => Some("application/xml"),
        "html" => Some("text/html; charset=utf-8"),
        "text" => Some("text/plain; charset=utf-8"),
        "binary" => Some("application/octet-stream"),
        _ => None,
    }
}

// MARK: Answering

/// A request the mock was sent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Request {
    pub method: String,
    /// The path and query as sent: `/users/7?full=1`.
    pub target: String,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

impl Request {
    pub fn new(
        method: &str,
        target: &str,
        headers: Vec<(String, String)>,
        body: Vec<u8>,
    ) -> Request {
        Request { method: method.to_uppercase(), target: target.to_owned(), headers, body }
    }

    pub fn path(&self) -> &str {
        let end = self.target.find(['?', '#']).unwrap_or(self.target.len());
        if end == 0 { "/" } else { &self.target[..end] }
    }

    /// The query's items, as `URLComponents` reads them: each decoded where
    /// it can be.
    pub fn query(&self) -> Vec<(String, String)> {
        let Some(mark) = self.target.find('?') else { return Vec::new() };
        let mut query = &self.target[mark + 1..];
        if let Some(hash) = query.find('#') {
            query = &query[..hash];
        }
        let decode = |text: &str| percent_decode(text).unwrap_or_else(|| text.to_owned());
        query
            .split('&')
            .map(|item| match item.split_once('=') {
                Some((name, value)) => (decode(name), decode(value)),
                None => (decode(item), String::new()),
            })
            .collect()
    }

    pub fn header(&self, name: &str) -> Option<&str> {
        let name = name.to_lowercase();
        self.headers
            .iter()
            .find(|(it, _)| it.to_lowercase() == name)
            .map(|(_, value)| value.as_str())
    }
}

/// What the mock answers, and why — the log says it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Answer {
    pub status: i64,
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
    /// Milliseconds to wait before answering.
    pub delay: i64,
    /// The route it matched.
    pub route: Option<String>,
    /// The example served.
    pub example: Option<String>,
    /// Why that example — "the only one", "asked by X-Mock-Example"…
    pub reason: String,
}

/// The routes a path matches, most specific first (literal segments before
/// wildcards, from the left).
pub fn matching<'r>(routes: &'r [Route], method: &str, path: &str) -> Vec<&'r Route> {
    let parts: Vec<String> = path
        .split('/')
        .filter(|it| !it.is_empty())
        .map(|it| percent_decode(it).unwrap_or_else(|| it.to_owned()))
        .collect();
    let method = method.to_uppercase();
    let mut candidates: Vec<(usize, &Route)> = routes
        .iter()
        .enumerate()
        .filter(|(_, route)| {
            route.method == method
                && route.segments.len() == parts.len()
                && route.segments.iter().zip(&parts).all(|(segment, part)| match segment {
                    Segment::Literal(literal) => literal == part,
                    Segment::Wildcard => !part.is_empty(),
                })
        })
        .collect();
    // Specific first: segment by segment, a literal beating a wildcard.
    candidates.sort_by(|(left_at, left), (right_at, right)| {
        for (a, b) in left.segments.iter().zip(&right.segments) {
            match (a, b) {
                (Segment::Literal(_), Segment::Wildcard) => return std::cmp::Ordering::Less,
                (Segment::Wildcard, Segment::Literal(_)) => return std::cmp::Ordering::Greater,
                _ => {}
            }
        }
        left_at.cmp(right_at)
    });
    candidates.into_iter().map(|(_, route)| route).collect()
}

/// The answer to `request`.
pub fn answer(request: &Request, routes: &[Route]) -> Answer {
    // HEAD answers as GET does, without a body.
    let mut matched = matching(routes, &request.method, request.path());
    if matched.is_empty() && request.method == "HEAD" {
        matched = matching(routes, "GET", request.path());
    }
    let Some(route) =
        matched.iter().find(|it| !it.examples.is_empty()).or(matched.first()).copied()
    else {
        return not_found(request, routes);
    };
    if route.examples.is_empty() {
        return json_answer(
            501,
            object(vec![
                ("error", Json::String(format!("“{}” has no saved example to answer with.", route.name))),
                ("hint", Json::String("Send the request in Overterm's API client, then Save as Example on its response.".into())),
                ("route", Json::String(route.title())),
            ]),
            Some(route.title()),
            "no example saved".into(),
        );
    }
    let (example, reason) = choose(&route.examples, request);
    let Some(example) = example else {
        return json_answer(
            404,
            object(vec![
                (
                    "error",
                    Json::String(format!("No example of “{}” matches this request.", route.name)),
                ),
                ("route", Json::String(route.title())),
                (
                    "examples",
                    Json::Array(
                        route.examples.iter().map(|it| Json::String(it.name.clone())).collect(),
                    ),
                ),
            ]),
            Some(route.title()),
            reason,
        );
    };
    let mut headers = example.headers.clone();
    headers.push(("X-Mock-Example".into(), example.name.clone()));
    Answer {
        status: example.status,
        headers,
        body: if request.method == "HEAD" { Vec::new() } else { example.body.clone() },
        delay: example.hints.delay,
        route: Some(route.title()),
        example: Some(example.name.clone()),
        reason,
    }
}

/// Which example answers: the one the request names (`X-Mock-Example:
/// <name>`, `Prefer: example=<name>`), else one with the status it asks for
/// (`X-Mock-Status: 404`, `Prefer: code=404`), among those whose conditions
/// (`Hints`) the request meets; else the most specific of those, a success
/// before others, then the file's order.
pub fn choose<'e>(examples: &'e [Example], request: &Request) -> (Option<&'e Example>, String) {
    let eligible: Vec<(usize, &Example)> =
        examples.iter().enumerate().filter(|(_, it)| meets(it, request)).collect();
    let prefer = preferences(request);
    let find =
        |key: &str| prefer.iter().rev().find(|(it, _)| it == key).map(|(_, value)| value.clone());
    let header = request.header("X-Mock-Example").map(str::to_owned);
    if let Some(name) = header.clone().or_else(|| find("example")) {
        let lower = name.to_lowercase();
        if let Some(named) = examples.iter().find(|it| it.name.to_lowercase() == lower) {
            let by = if header.is_some() { "X-Mock-Example" } else { "Prefer: example" };
            return (Some(named), format!("named by the request ({by})"));
        }
        return (None, format!("the request named “{name}”, which isn't one of its examples"));
    }
    let wanted = request.header("X-Mock-Status").map(str::to_owned).or_else(|| find("code"));
    if let Some(wanted) = wanted.and_then(|it| trim_spaces(&it).parse::<i64>().ok()) {
        let found = eligible
            .iter()
            .map(|(_, it)| *it)
            .find(|it| it.status == wanted)
            .or_else(|| examples.iter().find(|it| it.status == wanted));
        return match found {
            Some(found) => (Some(found), format!("the status the request asked for ({wanted})")),
            None => (None, format!("the request asked for status {wanted}, which no example has")),
        };
    }
    if eligible.is_empty() {
        return (None, "no example's conditions (mock-match) are met".into());
    }
    if eligible.len() == 1 {
        let only = eligible[0].1;
        let why = if only.hints.conditions() > 0 {
            "the one whose conditions the request meets"
        } else {
            "the only one that applies"
        };
        return (Some(only), why.into());
    }
    let rank = |(offset, example): &(usize, &Example)| {
        (
            example.hints.conditions(),
            usize::from((200..300).contains(&example.status)),
            std::cmp::Reverse(*offset),
        )
    };
    let best =
        eligible.iter().max_by_key(|it| rank(it)).map(|(_, it)| *it).unwrap_or(eligible[0].1);
    let why = if best.hints.conditions() > 0 {
        "its conditions met, the most specific".to_owned()
    } else {
        format!("the first success of {} — name one with X-Mock-Example", eligible.len())
    };
    (Some(best), why)
}

/// `Prefer: example=ok, code=200` as its pairs, in order: parts apart by
/// a comma or a semicolon.
fn preferences(request: &Request) -> Vec<(String, String)> {
    let mut found = Vec::new();
    for (name, value) in &request.headers {
        if name.to_lowercase() != "prefer" {
            continue;
        }
        for part in value.split([',', ';']) {
            let pieces: Vec<&str> = part.splitn(2, '=').collect();
            let [key, value] = pieces[..] else { continue };
            if key.is_empty() || value.is_empty() {
                continue;
            }
            let (key, value) = (trim_spaces(key), trim_spaces(value));
            found.push((key.to_lowercase(), value.trim_matches('"').to_owned()));
        }
    }
    found
}

/// Whether the request meets what the example's hints say to match on. A
/// `{{variable}}` in an expected value matches anything.
pub fn meets(example: &Example, request: &Request) -> bool {
    let same = |expected: &str, actual: Option<&str>| {
        actual.is_some_and(|actual| expected.contains("{{") || expected == actual)
    };
    if example.hints.match_query {
        let query = request.query();
        for pair in &example.query {
            if !query
                .iter()
                .any(|(name, value)| *name == pair.key && same(&pair.value, Some(value)))
            {
                return false;
            }
        }
    }
    if example.hints.match_headers {
        for pair in &example.request_headers {
            if !same(&pair.value, request.header(&pair.key)) {
                return false;
            }
        }
    }
    if example.hints.match_body
        && let Some(expected) = &example.request_body
    {
        let actual = String::from_utf8_lossy(&request.body);
        match (parse_json_fragment(expected), parse_json_fragment(&actual)) {
            (Some(a), Some(b)) => {
                if !json_equal(&a, &b) {
                    return false;
                }
            }
            _ => {
                if expected.trim() != actual.trim() {
                    return false;
                }
            }
        }
    }
    true
}

/// 404, with the routes nearest the request in its body.
pub fn not_found(request: &Request, routes: &[Route]) -> Answer {
    let near = nearest(request, routes, 3);
    let near = near
        .iter()
        .map(|it| {
            object(vec![
                ("method", Json::String(it.method.clone())),
                ("path", Json::String(it.path.clone())),
                ("request", Json::String(it.name.clone())),
            ])
        })
        .collect();
    json_answer(
        404,
        object(vec![
            (
                "error",
                Json::String(format!("No mock route for {} {}.", request.method, request.path())),
            ),
            ("nearest", Json::Array(near)),
        ]),
        None,
        "no route matches".into(),
    )
}

/// The `limit` routes nearest a request: by edit distance between the
/// paths, a route of the same method a little nearer.
pub fn nearest<'r>(request: &Request, routes: &'r [Route], limit: usize) -> Vec<&'r Route> {
    let wanted: Vec<char> = request.path().chars().collect();
    let mut scored: Vec<(usize, usize, &Route)> = routes
        .iter()
        .enumerate()
        .map(|(offset, route)| {
            let path: Vec<char> = route.path.chars().collect();
            let distance =
                edit_distance(&wanted, &path) + if route.method == request.method { 0 } else { 3 };
            (distance, offset, route)
        })
        .collect();
    scored.sort_by_key(|(distance, offset, _)| (*distance, *offset));
    scored.into_iter().take(limit).map(|(_, _, route)| route).collect()
}

pub fn edit_distance(a: &[char], b: &[char]) -> usize {
    if a.is_empty() {
        return b.len();
    }
    if b.is_empty() {
        return a.len();
    }
    let mut previous: Vec<usize> = (0..=b.len()).collect();
    for (i, x) in a.iter().enumerate() {
        let mut current = vec![i + 1; b.len() + 1];
        for (j, y) in b.iter().enumerate() {
            current[j + 1] =
                (previous[j + 1] + 1).min(current[j] + 1).min(previous[j] + usize::from(x != y));
        }
        previous = current;
    }
    previous[b.len()]
}

fn object(entries: Vec<(&str, Json)>) -> Json {
    Json::Object(entries.into_iter().map(|(key, value)| (key.to_owned(), value)).collect())
}

fn json_answer(status: i64, body: Json, route: Option<String>, reason: String) -> Answer {
    Answer {
        status,
        headers: vec![("Content-Type".into(), "application/json".into())],
        body: serialized(&body).into_bytes(),
        delay: 0,
        route,
        example: None,
        reason,
    }
}
