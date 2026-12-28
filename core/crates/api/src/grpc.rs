//! A gRPC request as it is sent (Swift's `GRPCPlan`): the address, the
//! method, the metadata — the collection's and folders' headers, the
//! request's own, its auth — its messages as JSON, the .proto files it is
//! read by and the client certificate bruno.json names for its host, every
//! `{{variable}}` filled in as an HTTP request's are. Nothing is sent or
//! read: the call is `overterm-api-script`'s.

use std::path::{Component, Path, PathBuf};

use crate::bru::{BruFile, Pair};
use crate::collection::{ClientCertificate, Collection};
use crate::import::{Json, parse_json_fragment};
use crate::plan::{self, Context};
use crate::protobuf::base64;
use crate::request::AuthMode;

/// Where a gRPC address points.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Endpoint {
    pub host: String,
    pub port: u16,
    pub tls: bool,
    /// A path before every method's, `/api` in `grpc://host/api`.
    pub prefix: String,
}

/// `grpc://host:port` is h2c, `grpcs://` TLS; with neither, TLS unless the
/// host is this machine — as Bruno reads an address.
pub fn endpoint(address: &str) -> Option<Endpoint> {
    let mut text = address.trim_matches([' ', '\t']).to_owned();
    let mut tls = None;
    for (scheme, secure) in
        [("grpcs://", true), ("https://", true), ("grpc://", false), ("http://", false)]
    {
        if text.to_lowercase().starts_with(scheme) {
            tls = Some(secure);
            text = text[scheme.len()..].to_owned();
        }
    }
    let mut prefix = String::new();
    if let Some(slash) = text.find('/') {
        let rest = text[slash..].trim_matches('/');
        prefix = if rest.is_empty() { String::new() } else { format!("/{rest}") };
        text.truncate(slash);
    }
    // Credentials before the host are no part of it, as `URLComponents`
    // reads `user@host`.
    if let Some(at) = text.rfind('@') {
        text = text[at + 1..].to_owned();
    }
    let (host, port) = match text.strip_prefix('[') {
        Some(rest) => {
            let close = rest.find(']')?;
            let after = &rest[close + 1..];
            (format!("[{}]", &rest[..close]), after.strip_prefix(':'))
        }
        None => match text.rsplit_once(':') {
            Some((host, port)) => (host.to_owned(), Some(port)),
            None => (text.clone(), None),
        },
    };
    if host.is_empty() || host.contains(['@', ' ']) {
        return None;
    }
    let local = ["localhost", "127.0.0.1", "::1", "[::1]"].contains(&host.to_lowercase().as_str());
    let secure = tls.unwrap_or(!local);
    let port = match port {
        Some(digits) if !digits.is_empty() => digits.parse().ok()?,
        _ if secure => 443,
        _ => 80,
    };
    Some(Endpoint { host, port, tls: secure, prefix })
}

/// mTLS: where the client certificate bruno.json names for a host comes
/// from (Swift's `GRPCClientIdentity.Source`), its paths resolved against
/// the collection and its passphrase filled in. Read only when the call
/// connects (`overterm-api-script`'s `identity`).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct IdentitySource {
    /// bruno.json's `domain`, as written.
    pub domain: String,
    pub certificate: Option<PathBuf>,
    pub key: Option<PathBuf>,
    pub bundle: Option<PathBuf>,
    pub passphrase: String,
}

impl IdentitySource {
    /// What the request view says it presents: the files' names.
    pub fn summary(&self) -> String {
        let name = |path: &PathBuf| {
            path.file_name().map(|it| it.to_string_lossy().into_owned()).unwrap_or_default()
        };
        if let Some(bundle) = &self.bundle {
            return name(bundle);
        }
        [&self.certificate, &self.key]
            .into_iter()
            .flatten()
            .map(name)
            .collect::<Vec<_>>()
            .join(" + ")
    }
}

/// A path with `.` and `..` taken out as `standardizedFileURL` does.
fn standardized(path: &Path) -> PathBuf {
    let mut out = PathBuf::new();
    for component in path.components() {
        match component {
            Component::CurDir => {}
            Component::ParentDir => {
                if !out.pop() {
                    out.push("..");
                }
            }
            other => out.push(other),
        }
    }
    out
}

/// The first of `certificates` for `host:port`, its paths and passphrase
/// filled by `fill` (the request's variables) and resolved against `root`
/// (`~` against `home`); `None` when none is for it.
pub fn identity_source(
    host: &str,
    port: u16,
    certificates: &[ClientCertificate],
    root: Option<&Path>,
    home: Option<&Path>,
    fill: &dyn Fn(&str) -> String,
) -> Option<IdentitySource> {
    let entry = certificates.iter().find(|it| it.matches(host, port, Some(&fill(&it.domain))))?;
    let path = |written: &str| -> Option<PathBuf> {
        let filled = fill(written);
        let mut text = filled.trim_matches(is_space).to_owned();
        if let Some(home) = home {
            if text == "~" {
                text = home.to_string_lossy().into_owned();
            } else if let Some(rest) = text.strip_prefix("~/") {
                text = home.join(rest).to_string_lossy().into_owned();
            }
        }
        if text.is_empty() {
            return None;
        }
        match root {
            Some(root) if !text.starts_with('/') => Some(standardized(&root.join(text))),
            _ => Some(standardized(Path::new(&text))),
        }
    };
    let passphrase = fill(&entry.passphrase);
    let domain = entry.domain.clone();
    if entry.is_pkcs12() {
        return Some(IdentitySource {
            domain,
            bundle: path(&entry.pfx_file_path),
            passphrase,
            ..IdentitySource::default()
        });
    }
    Some(IdentitySource {
        domain,
        certificate: path(&entry.cert_file_path),
        key: path(&entry.key_file_path),
        bundle: None,
        passphrase,
    })
}

/// A gRPC request as it is sent.
#[derive(Clone, Debug, PartialEq)]
pub struct Plan {
    pub address: String,
    pub method: String,
    pub metadata: Vec<(String, String)>,
    pub messages: Vec<Json>,
    /// The request's .proto, else the collection's; none: reflection.
    pub proto_files: Vec<PathBuf>,
    pub import_paths: Vec<PathBuf>,
    /// mTLS: the identity bruno.json's `clientCertificates` names for the
    /// address's host, if any.
    pub client_certificate: Option<IdentitySource>,
    /// Whether the server's certificate is checked: as Settings and the
    /// collection's TLS exceptions say for its host.
    pub verify_tls: bool,
}

impl Plan {
    /// A plan of these alone: no .proto, no certificate, checked TLS.
    pub fn new(
        address: &str,
        method: &str,
        metadata: Vec<(String, String)>,
        messages: Vec<Json>,
    ) -> Plan {
        Plan {
            address: address.into(),
            method: method.into(),
            metadata,
            messages,
            proto_files: Vec::new(),
            import_paths: Vec::new(),
            client_certificate: None,
            verify_tls: true,
        }
    }

    /// Where its methods come from: its .proto files, else its server.
    pub fn schema_key(&self) -> String {
        if self.proto_files.is_empty() {
            format!("reflection:{}", self.address)
        } else {
            let paths: Vec<_> =
                self.proto_files.iter().map(|it| it.to_string_lossy().into_owned()).collect();
            format!("proto:{}", paths.join(","))
        }
    }
}

/// Why a request can't be made into a call, in words for the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub message: String,
}

impl std::fmt::Display for Problem {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for Problem {}

/// What Foundation's `JSONDecoder` says of text that isn't JSON.
/// Foundation's `.whitespaces`: spaces and tabs, no line breaks.
fn is_space(c: char) -> bool {
    c == '\t'
        || (c.is_whitespace()
            && !matches!(c, '\n' | '\r' | '\u{b}' | '\u{c}' | '\u{85}' | '\u{2028}' | '\u{2029}'))
}

const NOT_JSON: &str = "The data couldn’t be read because it isn’t in the correct format.";

fn add(metadata: &mut Vec<(String, String)>, pairs: &[Pair], fill: &dyn Fn(&str) -> String) {
    for pair in pairs.iter().filter(|it| it.enabled) {
        metadata.retain(|(name, _)| !name.eq_ignore_ascii_case(&pair.key));
        metadata.push((pair.key.clone(), fill(&pair.value)));
    }
}

/// The request in `file` made into a call: `context` the collection's and
/// folders' files and the variables around it, `collection` its bruno.json
/// (the .proto files, the client certificates), `home` what `~` in a
/// certificate's path is.
pub fn make(
    file: &BruFile,
    context: &Context,
    collection: Option<&Collection>,
    home: Option<&Path>,
) -> Result<Plan, Problem> {
    let vars = plan::variables(file, context);
    let fill = |text: &str| vars.interpolate(text);

    let mut metadata = Vec::new();
    if let Some(collection) = &context.collection_file {
        add(&mut metadata, &collection.pairs("headers"), &fill);
    }
    for folder in &context.folder_files {
        add(&mut metadata, &folder.pairs("headers"), &fill);
    }
    add(&mut metadata, &file.pairs("metadata"), &fill);

    // Auth: the request's (in its grpc block), or the nearest folder's.
    let mut auth_file = file;
    let mut mode = file.grpc_auth_mode();
    if mode == AuthMode::Inherit {
        mode = AuthMode::None;
        if let Some(folder) =
            context.folder_files.iter().rev().find(|it| {
                it.block("auth").is_some() && it.default_auth_mode() != AuthMode::Inherit
            })
        {
            (auth_file, mode) = (folder, folder.default_auth_mode());
        } else if let Some(collection) =
            context.collection_file.as_ref().filter(|it| it.block("auth").is_some())
        {
            (auth_file, mode) = (collection, collection.default_auth_mode());
        }
    }
    let value = |key: &str, block: &str| fill(&auth_file.value(key, block).unwrap_or_default());
    match mode {
        AuthMode::None | AuthMode::Inherit => {}
        AuthMode::Bearer => {
            let token = value("token", "auth:bearer");
            if !token.is_empty() {
                add(&mut metadata, &[Pair::new("authorization", format!("Bearer {token}"))], &fill);
            }
        }
        AuthMode::Basic => {
            let user = value("username", "auth:basic");
            let password = value("password", "auth:basic");
            let encoded = base64(format!("{user}:{password}").as_bytes());
            add(&mut metadata, &[Pair::new("authorization", format!("Basic {encoded}"))], &fill);
        }
        AuthMode::Apikey => {
            let key = value("key", "auth:apikey");
            if !key.is_empty() {
                add(&mut metadata, &[Pair::new(&key, value("value", "auth:apikey"))], &fill);
            }
        }
        other => {
            return Err(Problem {
                message: format!(
                    "{} isn't sent with gRPC here — Bearer, Basic or an API key are.",
                    other.title()
                ),
            });
        }
    }

    let mut messages = Vec::new();
    for message in file.grpc_messages() {
        let text = fill(&message.content);
        let text = text.trim();
        if text.is_empty() {
            messages.push(Json::Object(Vec::new()));
            continue;
        }
        match parse_json_fragment(text) {
            Some(json) => messages.push(json),
            None => {
                return Err(Problem {
                    message: format!("“{}” isn't JSON: {NOT_JSON}", message.name),
                });
            }
        }
    }

    let mut proto_files = Vec::new();
    let mut import_paths = Vec::new();
    let root = collection
        .map(|it| it.root.clone())
        .or_else(|| context.collection_root.as_ref().map(PathBuf::from));
    if let Some(root) = &root {
        let proto_path = file.proto_path();
        let named: Vec<String> = if proto_path.is_empty() {
            collection.map(|it| it.proto_files.clone()).unwrap_or_default()
        } else {
            vec![proto_path]
        };
        proto_files = named.iter().map(|it| standardized(&root.join(it))).collect();
        import_paths = collection
            .map(|it| {
                it.proto_import_paths.iter().map(|path| standardized(&root.join(path))).collect()
            })
            .unwrap_or_default();
    }
    let address = fill(&file.grpc_url()).trim_matches(is_space).to_owned();
    // A client certificate only over TLS, as Bruno presents one.
    let client_certificate = match (endpoint(&address), collection) {
        (Some(endpoint), Some(collection))
            if endpoint.tls && !collection.client_certificates.is_empty() =>
        {
            identity_source(
                &endpoint.host,
                endpoint.port,
                &collection.client_certificates,
                Some(&collection.root),
                home,
                &fill,
            )
        }
        _ => None,
    };
    Ok(Plan {
        address,
        method: file.grpc_method(),
        metadata,
        messages,
        proto_files,
        import_paths,
        client_certificate,
        verify_tls: true,
    })
}
