//! A request as it will go out (Swift's `APIRequestPlan`): what the file
//! says, the folders' and the collection's headers and auth around it,
//! every `{{variable}}` filled in, the body made. Nothing is sent, so tests
//! and Copy as cURL see exactly what Send would.

use std::collections::BTreeSet;

use crate::bru::{BruFile, Pair};
use crate::request::{AuthMode, BodyMode};
use crate::url;
use crate::variables::Variables;

/// What goes out.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub method: String,
    pub url: String,
    /// In order, names as written; a later one replaces an earlier one of
    /// the same name, case aside.
    pub headers: Vec<(String, String)>,
    pub body: Option<Vec<u8>>,
    /// The parts of a multipart body, kept for display and cURL.
    pub multipart: Vec<MultipartPart>,
    /// Variables the request uses that nothing defines.
    pub unresolved: Vec<String>,
}

/// A part of a multipart body.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct MultipartPart {
    pub name: String,
    pub value: Option<String>,
    /// A file's path and its bytes, read by whoever makes the plan.
    pub file: Option<(String, Vec<u8>)>,
    pub content_type: Option<String>,
}

/// Why a request can't be made.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    BadUrl(String),
    UnsupportedAuth(String),
    MissingFile(String),
    BadGraphQlVariables(String),
    AwsProfile(String),
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Problem::AwsProfile(name) => write!(
                f,
                "Overterm doesn't read AWS profiles (“{name}”) — put the access key and secret in the request's auth, from the environment's secrets, or run this request with bru."
            ),
            Problem::BadUrl(url) => write!(f, "“{url}” isn't a URL."),
            Problem::UnsupportedAuth(mode) => {
                write!(f, "Overterm doesn't send {mode} auth yet — run this request with bru.")
            }
            Problem::MissingFile(path) => write!(f, "The file {path} isn't there."),
            Problem::BadGraphQlVariables(detail) => {
                write!(f, "The GraphQL variables aren't JSON: {detail}")
            }
        }
    }
}

impl std::error::Error for Problem {}

/// Reads a body's file by its resolved path; `None` when it isn't there.
pub type ReadFile = fn(&str) -> Option<Vec<u8>>;

/// Everything around a request file that decides how it is sent.
#[derive(Clone, Debug, Default)]
pub struct Context {
    /// collection.bru, then each folder.bru from the outside in.
    pub collection_file: Option<BruFile>,
    pub folder_files: Vec<BruFile>,
    pub variables: Variables,
    /// Headers a pre-request script deleted (lower case): gone even when the
    /// collection or a folder sets them.
    pub removed_headers: BTreeSet<String>,
    /// Reads a file a body names, by its path as resolved; `None` when it
    /// isn't there.
    pub read_file: Option<ReadFile>,
    /// Where a relative path is resolved.
    pub collection_root: Option<String>,
    /// When AWS Sig v4 signs it; `None`, now. A test's fixed moment.
    pub signed_at: Option<jiff::Timestamp>,
}

impl Plan {
    pub fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .rev()
            .find(|(it, _)| it.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    /// The request as a cURL command, one option a line.
    pub fn curl(&self) -> String {
        let quote = |text: &str| format!("'{}'", text.replace('\'', "'\\''"));
        let mut lines = vec![format!("curl -X {} {}", self.method, quote(&self.url))];
        for (name, value) in &self.headers {
            if name.to_lowercase() == "content-type" && !self.multipart.is_empty() {
                continue;
            }
            lines.push(format!("-H {}", quote(&format!("{name}: {value}"))));
        }
        if !self.multipart.is_empty() {
            for part in &self.multipart {
                match &part.file {
                    Some((path, _)) => {
                        lines.push(format!("-F {}", quote(&format!("{}=@{path}", part.name))))
                    }
                    None => lines.push(format!(
                        "-F {}",
                        quote(&format!("{}={}", part.name, part.value.as_deref().unwrap_or("")))
                    )),
                }
            }
        } else if let Some(body) = &self.body {
            let text = String::from_utf8(body.clone())
                .unwrap_or_else(|_| format!("<{} bytes>", body.len()));
            lines.push(format!("--data-raw {}", quote(&text)));
        }
        lines.join(" \\\n  ")
    }
}

fn add(headers: &mut Vec<(String, String)>, pairs: &[Pair], fill: &dyn Fn(&str) -> String) {
    for pair in pairs.iter().filter(|pair| pair.enabled) {
        headers.retain(|(name, _)| !name.eq_ignore_ascii_case(&pair.key));
        headers.push((pair.key.clone(), fill(&pair.value)));
    }
}

fn has_content_type(headers: &[(String, String)]) -> bool {
    headers.iter().any(|(name, _)| name.eq_ignore_ascii_case("Content-Type"))
}

/// The request made.
pub fn make(file: &BruFile, context: &Context, boundary: &str) -> Result<Plan, Problem> {
    let vars = layered(file, context);
    let fill = |text: &str| vars.interpolate(text);
    let address = address_text(file, &vars);

    // Headers: the collection's, each folder's, the request's, and auth.
    let mut headers = Vec::new();
    if let Some(collection) = &context.collection_file {
        add(&mut headers, &collection.pairs("headers"), &fill);
    }
    for folder in &context.folder_files {
        add(&mut headers, &folder.pairs("headers"), &fill);
    }
    add(&mut headers, &file.pairs("headers"), &fill);
    headers.retain(|(name, _)| !context.removed_headers.contains(&name.to_lowercase()));

    let (auth_file, auth_mode) = effective_auth(file, context);
    let auth = |key: &str, block: &str| fill(&auth_file.value(key, block).unwrap_or_default());
    match auth_mode {
        AuthMode::None | AuthMode::Inherit => {}
        AuthMode::Bearer => {
            let token = auth("token", "auth:bearer");
            if !token.is_empty() {
                add(
                    &mut headers,
                    &[Pair::new("Authorization", format!("Bearer {token}"))],
                    &|it| it.to_owned(),
                );
            }
        }
        AuthMode::Basic => {
            let credentials =
                format!("{}:{}", auth("username", "auth:basic"), auth("password", "auth:basic"));
            add(
                &mut headers,
                &[Pair::new("Authorization", format!("Basic {}", base64(credentials.as_bytes())))],
                &|it| it.to_owned(),
            );
        }
        AuthMode::Apikey => {
            let key = auth("key", "auth:apikey");
            if !key.is_empty()
                && auth_file.value("placement", "auth:apikey").as_deref() != Some("queryparams")
            {
                add(&mut headers, &[Pair::new(key, auth("value", "auth:apikey"))], &|it| {
                    it.to_owned()
                });
            }
        }
        AuthMode::Awsv4 => {
            let key = auth("accessKeyId", "auth:awsv4");
            let profile = auth("profileName", "auth:awsv4");
            if key.is_empty() && !profile.is_empty() {
                return Err(Problem::AwsProfile(profile));
            }
        }
        other => return Err(Problem::UnsupportedAuth(other.title().to_owned())),
    }

    let Some(placed) = placed_url(file, &address, &vars, &auth_file, auth_mode) else {
        return Err(Problem::BadUrl(address));
    };

    let mut body = None;
    let mut parts = Vec::new();
    let mode = file.body_mode();
    match mode {
        BodyMode::None => {}
        BodyMode::Json | BodyMode::Text | BodyMode::Xml | BodyMode::Sparql => {
            body = Some(fill(&file.body(mode).unwrap_or_default()).into_bytes())
        }
        BodyMode::Graphql => {
            let query = fill(&file.body(BodyMode::Graphql).unwrap_or_default());
            let variables =
                fill(&file.text_block("body:graphql:vars").map(str::to_owned).unwrap_or_default());
            let variables = variables.trim();
            let mut payload = format!("{{\"query\":{}", json_string(&query));
            if !variables.is_empty() {
                let value: serde_json::Value = serde_json::from_str(variables)
                    .map_err(|_| Problem::BadGraphQlVariables(JSON_ERROR.to_owned()))?;
                payload.push_str(&format!(",\"variables\":{value}"));
            }
            payload.push('}');
            body = Some(payload.into_bytes());
        }
        BodyMode::FormUrlEncoded => {
            let fields = file.pairs("body:form-urlencoded");
            let encoded: Vec<String> = fields
                .iter()
                .filter(|pair| pair.enabled)
                .map(|pair| {
                    format!(
                        "{}={}",
                        url::form_encode(&fill(&pair.key)),
                        url::form_encode(&fill(&pair.value))
                    )
                })
                .collect();
            body = Some(encoded.join("&").into_bytes());
        }
        BodyMode::MultipartForm => {
            for field in file.pairs("body:multipart-form").iter().filter(|pair| pair.enabled) {
                let (value, kind) = split_content_type(&field.value);
                match file_path(&value) {
                    Some(path) => {
                        let resolved = resolve(&fill(&path), context.collection_root.as_deref());
                        let bytes = context
                            .read_file
                            .and_then(|read| read(&resolved))
                            .ok_or_else(|| Problem::MissingFile(resolved.clone()))?;
                        let kind = kind.unwrap_or_else(|| mime_type(&resolved).to_owned());
                        parts.push(MultipartPart {
                            name: fill(&field.key),
                            file: Some((resolved, bytes)),
                            content_type: Some(kind),
                            value: None,
                        });
                    }
                    None => parts.push(MultipartPart {
                        name: fill(&field.key),
                        value: Some(fill(&value)),
                        file: None,
                        content_type: kind,
                    }),
                }
            }
        }
        BodyMode::File => {
            if let Some(chosen) = file.pairs("body:file").into_iter().find(|pair| pair.enabled) {
                let (value, kind) = split_content_type(&chosen.value);
                if let Some(path) = file_path(&value) {
                    let resolved = resolve(&fill(&path), context.collection_root.as_deref());
                    body = Some(
                        context
                            .read_file
                            .and_then(|read| read(&resolved))
                            .ok_or(Problem::MissingFile(resolved))?,
                    );
                    if let Some(kind) = kind
                        && !has_content_type(&headers)
                    {
                        headers.push(("Content-Type".into(), kind));
                    }
                }
            }
        }
    }

    if !parts.is_empty() || mode == BodyMode::MultipartForm {
        headers.retain(|(name, _)| !name.eq_ignore_ascii_case("Content-Type"));
        headers.push(("Content-Type".into(), format!("multipart/form-data; boundary={boundary}")));
        body = Some(multipart_body(&parts, boundary));
    } else if let Some(kind) = mode.content_type()
        && !has_content_type(&headers)
    {
        headers.push(("Content-Type".into(), kind.into()));
    }

    if auth_mode == AuthMode::Awsv4 {
        let value = |key: &str| crate::import::trim_spaces(&auth(key, "auth:awsv4")).to_owned();
        let date = context.signed_at.unwrap_or_else(jiff::Timestamp::now);
        headers = sign_aws(headers, &file.method(), &placed, body.as_deref(), &value, date);
    }

    Ok(Plan {
        method: file.method(),
        url: placed,
        headers,
        body,
        multipart: parts,
        unresolved: unresolved_with(file, &vars),
    })
}

/// AWS Signature Version 4 over the request as it will go: Bruno's
/// `auth:awsv4` — access key, secret, session token, service, region —
/// through the storage's signer, the path encoded twice as AWS signs for
/// every service but S3. With no access key, left unsigned: the server says
/// so.
pub fn sign_aws(
    headers: Vec<(String, String)>,
    method: &str,
    url: &str,
    body: Option<&[u8]>,
    value: &dyn Fn(&str) -> String,
    date: jiff::Timestamp,
) -> Vec<(String, String)> {
    use overterm_database::s3;
    let key_id = value("accessKeyId");
    if key_id.is_empty() {
        return headers;
    }
    let Some(address) = s3::Url::parse(url) else { return headers };
    let or =
        |text: String, fallback: &str| if text.is_empty() { fallback.to_owned() } else { text };
    let token = value("sessionToken");
    let service = or(value("service"), "execute-api");
    let signer = s3::Signer {
        access_key: key_id,
        secret_key: value("secretAccessKey"),
        session_token: (!token.is_empty()).then_some(token),
        region: or(value("region"), "us-east-1"),
        path_encoded_twice: service != "s3",
        service,
    };
    // What the signature covers: these headers, as they are sent; those it
    // adds replace any of the same name.
    let added =
        ["authorization", "x-amz-date", "x-amz-content-sha256", "x-amz-security-token", "host"];
    let unsigned: Vec<(String, String)> = headers
        .into_iter()
        .filter(|(name, _)| !added.contains(&name.to_lowercase().as_str()))
        .collect();
    let given: std::collections::BTreeMap<String, String> = unsigned.iter().cloned().collect();
    let signed = signer.sign(
        &method.to_uppercase(),
        &address,
        &given,
        &s3::sha256(body.unwrap_or_default()),
        date,
    );
    let mut out = unsigned.clone();
    for (name, value) in signed {
        if !unsigned.iter().any(|(it, _)| *it == name) {
            out.push((name, value));
        }
    }
    out
}

/// Foundation's words for JSON it can't read.
const JSON_ERROR: &str = "The data couldn’t be read because it isn’t in the correct format.";

fn json_string(text: &str) -> String {
    serde_json::Value::String(text.to_owned()).to_string()
}

/// Where Send would go, worked out without making the body.
pub fn url(file: &BruFile, context: &Context) -> Option<String> {
    let vars = layered(file, context);
    let (auth_file, auth_mode) = effective_auth(file, context);
    placed_url(file, &address_text(file, &vars), &vars, &auth_file, auth_mode)
}

/// The variables `make` fills the request in with.
pub fn variables(file: &BruFile, context: &Context) -> Variables {
    layered(file, context)
}

fn layered(file: &BruFile, context: &Context) -> Variables {
    let mut vars = context.variables.clone();
    vars.collection = Variables::map(
        &context
            .collection_file
            .as_ref()
            .map(|it| it.pairs("vars:pre-request"))
            .unwrap_or_default(),
    );
    vars.folders = context
        .folder_files
        .iter()
        .map(|it| Variables::map(&it.pairs("vars:pre-request")))
        .collect();
    vars.request = Variables::map(&file.pairs("vars:pre-request"));
    vars
}

fn trim_spaces(text: &str) -> &str {
    text.trim_matches(|c: char| c == ' ' || c == '\t')
}

fn address_text(file: &BruFile, vars: &Variables) -> String {
    let mut address = trim_spaces(&vars.interpolate(&file.url())).to_owned();
    for param in file.pairs("params:path").iter().filter(|pair| pair.enabled) {
        address = replace_path_param(&param.key, &vars.interpolate(&param.value), &address);
    }
    if !address.is_empty() && !address.contains("://") {
        address = format!("http://{address}");
    }
    address
}

fn placed_url(
    file: &BruFile,
    address: &str,
    vars: &Variables,
    auth_file: &BruFile,
    auth_mode: AuthMode,
) -> Option<String> {
    let made = url::make(address, file.encodes_url())?;
    if auth_mode != AuthMode::Apikey
        || auth_file.value("placement", "auth:apikey").as_deref() != Some("queryparams")
    {
        return Some(made);
    }
    let key = vars.interpolate(&auth_file.value("key", "auth:apikey").unwrap_or_default());
    let value = vars.interpolate(&auth_file.value("value", "auth:apikey").unwrap_or_default());
    if key.is_empty() {
        return Some(made);
    }
    Some(url::with_query_item(&made, &key, &value))
}

/// The variables the URL and headers use that nothing defines.
pub fn unresolved(file: &BruFile, context: &Context) -> Vec<String> {
    unresolved_with(file, &layered(file, context))
}

fn unresolved_with(file: &BruFile, vars: &Variables) -> Vec<String> {
    let mut unresolved = vars.unresolved(&file.url());
    for pair in file.pairs("headers").iter().filter(|pair| pair.enabled) {
        for name in vars.unresolved(&pair.value) {
            if !unresolved.contains(&name) {
                unresolved.push(name);
            }
        }
    }
    unresolved
}

/// The request's auth, or for `inherit` the nearest folder's that says one,
/// else the collection's.
pub fn effective_auth(file: &BruFile, context: &Context) -> (BruFile, AuthMode) {
    if file.auth_mode() != AuthMode::Inherit {
        return (file.clone(), file.auth_mode());
    }
    for folder in context.folder_files.iter().rev().filter(|it| it.block("auth").is_some()) {
        let mode = folder.default_auth_mode();
        if mode != AuthMode::Inherit {
            return (folder.clone(), mode);
        }
    }
    if let Some(collection) =
        context.collection_file.as_ref().filter(|it| it.block("auth").is_some())
    {
        return (collection.clone(), collection.default_auth_mode());
    }
    (file.clone(), AuthMode::None)
}

/// `/users/:id` with `id` → `/users/42`; only whole path segments.
pub fn replace_path_param(name: &str, value: &str, address: &str) -> String {
    let query_start = address.find(['?', '#']).unwrap_or(address.len());
    let (path, rest) = address.split_at(query_start);
    let marker = format!(":{name}");
    let segments: Vec<&str> =
        path.split('/').map(|segment| if segment == marker { value } else { segment }).collect();
    segments.join("/") + rest
}

/// `@file(path)` → path.
pub fn file_path(value: &str) -> Option<String> {
    let trimmed = trim_spaces(value);
    trimmed.strip_prefix("@file(")?.strip_suffix(')').map(str::to_owned)
}

/// `value @contentType(type)` → (value, type).
pub fn split_content_type(value: &str) -> (String, Option<String>) {
    match value.find(" @contentType(") {
        Some(marker) if value.ends_with(')') && marker + 14 < value.len() => {
            (value[..marker].to_owned(), Some(value[marker + 14..value.len() - 1].to_owned()))
        }
        _ => (value.to_owned(), None),
    }
}

/// A body file's path: absolute, `~`-less (home isn't read here), else
/// under the collection.
pub fn resolve(path: &str, root: Option<&str>) -> String {
    if path.starts_with('/') {
        return path.to_owned();
    }
    format!("{}/{path}", root.unwrap_or("."))
}

/// A file's MIME type by its extension, for the common ones.
pub fn mime_type(path: &str) -> &'static str {
    let extension = path.rsplit_once('.').map(|(_, it)| it.to_lowercase()).unwrap_or_default();
    match extension.as_str() {
        "json" => "application/json",
        "txt" => "text/plain",
        "html" | "htm" => "text/html",
        "xml" => "application/xml",
        "csv" => "text/csv",
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "pdf" => "application/pdf",
        "zip" => "application/zip",
        _ => "application/octet-stream",
    }
}

pub fn multipart_body(parts: &[MultipartPart], boundary: &str) -> Vec<u8> {
    let mut data = Vec::new();
    for part in parts {
        data.extend(format!("--{boundary}\r\n").bytes());
        let name = part.name.replace('"', "%22");
        match &part.file {
            Some((path, bytes)) => {
                let file_name = path.rsplit('/').next().unwrap_or(path);
                data.extend(format!("Content-Disposition: form-data; name=\"{name}\"; filename=\"{file_name}\"\r\n").bytes());
                data.extend(
                    format!(
                        "Content-Type: {}\r\n\r\n",
                        part.content_type.as_deref().unwrap_or("application/octet-stream")
                    )
                    .bytes(),
                );
                data.extend(bytes);
            }
            None => {
                data.extend(format!("Content-Disposition: form-data; name=\"{name}\"\r\n").bytes());
                if let Some(kind) = &part.content_type {
                    data.extend(format!("Content-Type: {kind}\r\n").bytes());
                }
                data.extend(b"\r\n");
                data.extend(part.value.as_deref().unwrap_or("").bytes());
            }
        }
        data.extend(b"\r\n");
    }
    data.extend(format!("--{boundary}--\r\n").bytes());
    data
}

fn base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let n = chunk.iter().enumerate().fold(0u32, |n, (i, b)| n | u32::from(*b) << (16 - 8 * i));
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(ALPHABET[(n >> (18 - 6 * i) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base64_as_foundation_writes_it() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"a"), "YQ==");
        assert_eq!(base64(b"ab"), "YWI=");
        assert_eq!(base64(b"ada:s3cret"), "YWRhOnMzY3JldA==");
    }
}
