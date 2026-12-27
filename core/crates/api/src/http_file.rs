//! The REST Client / JetBrains `.http` format (Swift's `HTTPFileImporter`):
//! requests apart by `###`, a request line, its headers, a blank line, its
//! body; `@name = value` lines are variables; `# @name` names a request.

use crate::bru::{BruFile, Pair};
use crate::curl::form_pairs;
use crate::import::{ApiImport, Environment, Folder, Request, trim_spaces};
use crate::request::{BodyMode, METHODS};
use crate::url;

const HANDLER_NOTE: &str = "Response handler scripts (> {% … %}) aren't carried over.";

fn is_comment(line: &str) -> bool {
    line.starts_with('#') || line.starts_with("//")
}

pub fn make(text: &str, name: &str) -> ApiImport {
    let mut variables: Vec<Pair> = Vec::new();
    let mut requests: Vec<Request> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    // Written on Windows, each line ended in \r: no blank line was blank,
    // and the headers ran into the body.
    let text = text.replace("\r\n", "\n");
    let lines: Vec<&str> = text.split('\n').collect();
    for block in lines.split(|line| line.starts_with("###")) {
        let mut lines = block;
        let mut title: Option<String> = None;
        // Variables and comments before the request line.
        while let Some(line) = lines.first() {
            let trimmed = trim_spaces(line);
            if let Some(rest) = trimmed.strip_prefix('@')
                && let Some(equals) = rest.find('=')
            {
                variables.push(Pair::new(
                    trim_spaces(&rest[..equals]),
                    trim_spaces(&rest[equals + 1..]),
                ));
            } else if is_comment(trimmed) {
                let comment = trim_spaces(trimmed.trim_start_matches(['#', '/']));
                if let Some(named) = comment.strip_prefix("@name ") {
                    title = Some(trim_spaces(named).to_owned());
                }
            } else if !trimmed.is_empty() {
                break;
            }
            lines = &lines[1..];
        }
        let Some(request_line) =
            lines.first().map(|it| trim_spaces(it)).filter(|it| !it.is_empty())
        else {
            continue;
        };
        lines = &lines[1..];
        let mut parts: Vec<&str> = request_line.split(' ').filter(|it| !it.is_empty()).collect();
        if parts.last().is_some_and(|it| it.starts_with("HTTP/")) {
            parts.pop();
        }
        let method = if parts.len() > 1 && METHODS.contains(&parts[0].to_lowercase().as_str()) {
            parts.remove(0).to_lowercase()
        } else {
            "get".to_owned()
        };
        let mut address = parts.join(" ");
        let mut headers: Vec<Pair> = Vec::new();
        while let Some(line) = lines.first() {
            let trimmed = trim_spaces(line);
            if trimmed.is_empty() {
                break;
            }
            lines = &lines[1..];
            if is_comment(trimmed) {
                continue;
            }
            if trimmed.starts_with('?') || trimmed.starts_with('&') {
                // A query continued on its own line belongs to the URL.
                if trimmed.starts_with('&') && !address.contains('?') {
                    address.push('?');
                    address.push_str(&trimmed[1..]);
                } else {
                    address.push_str(trimmed);
                }
                continue;
            }
            if let Some(colon) = trimmed.find(':') {
                headers.push(Pair::new(
                    trim_spaces(&trimmed[..colon]),
                    trim_spaces(&trimmed[colon + 1..]),
                ));
            }
        }
        let start = lines.iter().position(|it| !trim_spaces(it).is_empty()).unwrap_or(lines.len());
        let mut body_lines = &lines[start..];
        if let Some(handler) =
            body_lines.iter().position(|it| it.starts_with("> {%") || it.starts_with("> "))
        {
            notes.push(HANDLER_NOTE.into());
            body_lines = &body_lines[..handler];
        }
        let joined = body_lines.join("\n");
        let body = joined.trim();
        let title = title
            .unwrap_or_else(|| format!("{} {}", method.to_uppercase(), display_path(&address)));
        let mut file = BruFile::new_request(&title, &method, &address, 1);
        let kind = headers
            .iter()
            .find(|it| it.key.to_lowercase() == "content-type")
            .map(|it| it.value.to_lowercase())
            .unwrap_or_default();
        file.set_pairs(
            "headers",
            headers.into_iter().filter(|it| it.key.to_lowercase() != "content-length").collect(),
            false,
        );
        file.set_pairs("params:query", url::query_pairs(&address), false);
        file.set_pairs(
            "params:path",
            url::path_param_names(&address).into_iter().map(|it| Pair::new(it, "")).collect(),
            false,
        );
        if !body.is_empty() {
            if kind.contains("x-www-form-urlencoded") {
                file.set_body_mode(BodyMode::FormUrlEncoded);
                file.set_pairs("body:form-urlencoded", form_pairs(body), false);
            } else if kind.contains("json") || body.starts_with('{') || body.starts_with('[') {
                file.set_body_mode(BodyMode::Json);
                file.set_body(BodyMode::Json, Some(body));
            } else if kind.contains("xml") {
                file.set_body_mode(BodyMode::Xml);
                file.set_body(BodyMode::Xml, Some(body));
            } else {
                file.set_body_mode(BodyMode::Text);
                file.set_body(BodyMode::Text, Some(body));
            }
        }
        requests.push(Request { file });
    }
    notes.dedup();
    let environments = if variables.is_empty() {
        Vec::new()
    } else {
        let mut file = BruFile::new();
        file.set_pairs("vars", variables, false);
        vec![Environment { name: "Local".into(), file }]
    };
    let mut root = Folder::new(name);
    root.requests = requests;
    ApiImport { name: name.into(), root, collection_file: None, environments, notes }
}

/// `{{host}}/items?x=1` or `https://h/items` → `/items`: a request's name
/// when nothing names it.
pub fn display_path(address: &str) -> String {
    let mut rest = address;
    if rest.starts_with("{{")
        && let Some(close) = rest.find("}}")
    {
        rest = &rest[close + 2..];
    } else if let Some(scheme) = rest.find("://") {
        rest = &rest[scheme + 3..];
        rest = rest.find('/').map_or("/", |at| &rest[at..]);
    }
    if let Some(query) = rest.find(['?', '#']) {
        rest = &rest[..query];
    }
    if rest.is_empty() { "/".into() } else { rest.into() }
}
