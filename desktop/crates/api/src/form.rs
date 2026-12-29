//! What the request view edits, as Bruno keeps it (Swift's `APIRequestModel`):
//! every edit is one to the file's blocks, so the text the editor holds is the
//! request and nothing is kept beside it. Pure.

use overterm_api::bru::{BruFile, Pair};
use overterm_api::request::{AuthMode, BodyMode, GrpcMessage, WebSocketMessage};
use overterm_api::url;

/// `params:query`, `params:path`.
pub const QUERY: &str = "params:query";
pub const PATH: &str = "params:path";
pub const HEADERS: &str = "headers";
pub const DOCS: &str = "docs";
/// An environment's variables, and the names of its secrets.
pub const VARS: &str = "vars";
pub const SECRETS: &str = "vars:secret";
/// A WebSocket request's message shown: the `body:ws` block marked
/// `selected`, else the first. Not one block's text, so it is read and set
/// through [`text_of`] and [`set_text`].
pub const MESSAGE: &str = "body:ws";

/// A gRPC request's message at a place: `body:grpc:<n>`, the n-th of its
/// `body:grpc` blocks.
pub const GRPC_MESSAGE: &str = "body:grpc:";

pub fn grpc_message_index(block: &str) -> Option<usize> {
    block.strip_prefix(GRPC_MESSAGE)?.parse().ok()
}

/// The address: a gRPC request's in its `grpc` block.
pub fn url_of(file: &BruFile) -> String {
    if file.is_grpc() { file.grpc_url() } else { file.url() }
}

/// The address typed; a gRPC request's has no query to keep in step.
pub fn type_url(file: &mut BruFile, address: &str) {
    if file.is_grpc() {
        file.set_grpc_url(address);
    } else {
        set_url(file, address);
    }
}

/// A gRPC message added after the others, a copy of the last.
pub fn add_grpc_message(file: &mut BruFile) {
    let mut all = file.grpc_messages();
    let content = all.last().map_or("{}".into(), |it| it.content.clone());
    all.push(GrpcMessage { name: format!("message {}", all.len() + 1), content });
    file.set_grpc_messages(&all);
}

/// The gRPC message at `at` taken out; the first always stays.
pub fn remove_grpc_message(file: &mut BruFile, at: usize) {
    let mut all = file.grpc_messages();
    if all.len() > 1 && at < all.len() {
        all.remove(at);
        file.set_grpc_messages(&all);
    }
}

/// A method picked from the server's: its path and kind written, and an
/// empty first message the input's skeleton (Swift's `pick`).
pub fn pick_grpc_method(file: &mut BruFile, path: &str, kind: &str, skeleton: Option<String>) {
    file.set_grpc_method(path);
    file.set_grpc_method_type(kind);
    let all = file.grpc_messages();
    let empty = all.iter().all(|it| matches!(it.content.trim(), "" | "{}"));
    if empty && let Some(skeleton) = skeleton {
        file.set_grpc_messages(&[GrpcMessage { name: "message 1".into(), content: skeleton }]);
    }
}

/// The message shown, by its place among the `body:ws` blocks.
pub fn message_at(file: &BruFile) -> usize {
    file.websocket_messages().iter().position(|it| it.selected).unwrap_or(0)
}

/// The message shown changed: an edit to its `body:ws` block, one made
/// where there is none (Swift's `edit`).
pub fn edit_message(file: &mut BruFile, change: impl FnOnce(&mut WebSocketMessage)) {
    let mut all = file.websocket_messages();
    if all.is_empty() {
        all.push(WebSocketMessage {
            name: "message 1".into(),
            kind: "json".into(),
            content: String::new(),
            selected: true,
        });
    }
    let at = message_at(file).min(all.len() - 1);
    change(&mut all[at]);
    file.set_websocket_messages(&all);
}

/// The message picked is the one shown, as Bruno marks it: `selected: true`.
pub fn select_message(file: &mut BruFile, at: usize) {
    let mut all = file.websocket_messages();
    for (index, message) in all.iter_mut().enumerate() {
        message.selected = index == at;
    }
    file.set_websocket_messages(&all);
}

/// A message added after the others, a copy of the one shown, and shown.
pub fn add_message(file: &mut BruFile) {
    let mut all = file.websocket_messages();
    let shown = all.get(message_at(file)).cloned();
    for message in &mut all {
        message.selected = false;
    }
    all.push(WebSocketMessage {
        name: format!("message {}", all.len() + 1),
        kind: shown.as_ref().map_or("json".into(), |it| it.kind.clone()),
        content: shown.map_or("{}".into(), |it| it.content),
        selected: true,
    });
    file.set_websocket_messages(&all);
}

/// The message shown taken out; the one after it (or before) shown.
pub fn remove_message(file: &mut BruFile) {
    let mut all = file.websocket_messages();
    let at = message_at(file);
    if at >= all.len() {
        return;
    }
    all.remove(at);
    if !all.is_empty() {
        let next = at.min(all.len() - 1);
        all[next].selected = true;
    }
    file.set_websocket_messages(&all);
}

/// A text part's text: a block's, or the message shown.
pub fn text_of(file: &BruFile, block: &str) -> String {
    if let Some(at) = grpc_message_index(block) {
        let all = file.grpc_messages();
        return all.get(at).map_or_else(|| "{}".into(), |it| it.content.clone());
    }
    if block == MESSAGE {
        let all = file.websocket_messages();
        return all.get(message_at(file)).map(|it| it.content.clone()).unwrap_or_default();
    }
    file.text_block(block).unwrap_or_default().to_owned()
}

/// A variable made a secret: its name into `vars:secret`, out of `vars`, so
/// no value stays in the file; the value is the caller's to keep.
pub fn make_secret(file: &mut BruFile, name: &str) -> Option<String> {
    let mut vars = file.pairs(VARS);
    let at = vars.iter().position(|it| it.key == name)?;
    let value = vars.remove(at).value;
    file.set_pairs(VARS, vars, false);
    let mut names = file.secret_names();
    if !names.iter().any(|it| it == name) {
        names.push(name.to_owned());
    }
    file.set_list(SECRETS, names);
    Some(value)
}

/// A credential typed into an auth field as it is, which Move to a Secret
/// offers to keep in the store instead (Swift's `SecretOffer`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SecretOffer {
    /// The auth block and its field: `auth:bearer`'s `token`.
    pub block: String,
    pub field: String,
    /// The name it would be kept by, before any clash is settled.
    pub name: String,
    /// `None`: no environment picked, so nowhere to keep it — said so.
    pub environment: Option<String>,
}

/// A value typed as it is, no `{{variable}}`, in a field whose name says
/// it holds a secret, long enough to be one — or shaped like one (a JWT,
/// `ghp_…`, a blob).
pub fn looks_like_credential(value: &str, field: &str) -> bool {
    let value = value.trim();
    if value.is_empty() || value.contains("{{") || !overterm_masking::names::is_secret(field) {
        return false;
    }
    value.chars().count() >= 8 || overterm_masking::scrub(value) != value
}

/// A header's name as a variable's: what Bruno allows in one.
pub fn variable_name(text: &str) -> Option<String> {
    let kept: String =
        text.chars().filter(|c| c.is_ascii_alphanumeric() || "_-.".contains(*c)).collect();
    (!kept.is_empty()).then_some(kept)
}

/// The offer under the Token (bearer) or the API key's Value, when what is
/// typed there looks like a credential.
pub fn secret_offer(
    file: &BruFile,
    mode: AuthMode,
    environment: Option<String>,
) -> Option<SecretOffer> {
    let block = format!("auth:{}", mode.raw());
    let (field, name, said) = match mode {
        AuthMode::Bearer => ("token", "token".to_owned(), "token"),
        AuthMode::Apikey => {
            let key = file.value("key", &block).unwrap_or_default();
            ("value", variable_name(&key).unwrap_or_else(|| "apiKey".into()), "apiKey")
        }
        _ => return None,
    };
    let value = file.value(field, &block).unwrap_or_default();
    looks_like_credential(&value, said).then(|| SecretOffer {
        block,
        field: field.into(),
        name,
        environment,
    })
}

/// The name a secret is kept by: `name`, else `name2`… — one the
/// environment doesn't hold another value by, and nothing above it (a
/// session's value, a request's or folder's own variable) shadows.
pub fn free_secret_name(
    name: &str,
    value: &str,
    plain: &std::collections::BTreeMap<String, String>,
    secret_names: &[String],
    stored: impl Fn(&str) -> Option<String>,
    above: &std::collections::BTreeMap<String, String>,
) -> Result<String, String> {
    let free = |candidate: &str| {
        if above.get(candidate).is_some_and(|it| it != value) {
            return false;
        }
        if secret_names.iter().any(|it| it == candidate) {
            // Declared but empty, or already this value: it is this one.
            let current = stored(candidate).unwrap_or_default();
            return current.is_empty() || current == value;
        }
        plain.get(candidate).is_none_or(|it| it == value)
    };
    std::iter::once(name.to_owned())
        .chain((2..100).map(|n| format!("{name}{n}")))
        .find(|it| free(it))
        .ok_or_else(|| {
            format!(
                "Every name from {{{{{name}}}}} to {{{{{name}99}}}} is taken in this environment."
            )
        })
}

/// A secret made a variable again, with `value` in the file.
pub fn make_plain(file: &mut BruFile, name: &str, value: &str) {
    let names: Vec<String> = file.secret_names().into_iter().filter(|it| it != name).collect();
    if names.is_empty() {
        file.remove(SECRETS);
    } else {
        file.set_list(SECRETS, names);
    }
    let mut vars = file.pairs(VARS);
    vars.push(Pair::new(name, value));
    file.set_pairs(VARS, vars, false);
}

/// The URL typed: its query becomes the enabled query params (the switched-off
/// ones stay), and `:name` segments become path params (Swift's `setURL`).
pub fn set_url(file: &mut BruFile, address: &str) {
    file.set_url(address);
    let mut params = url::query_pairs(address);
    params.extend(file.pairs(QUERY).into_iter().filter(|it| !it.enabled));
    file.set_pairs(QUERY, params, false);
    let existing = file.pairs(PATH);
    let path = url::path_param_names(address)
        .into_iter()
        .map(|name| {
            existing
                .iter()
                .find(|it| it.key == name)
                .cloned()
                .unwrap_or_else(|| Pair::new(name, ""))
        })
        .collect();
    file.set_pairs(PATH, path, false);
}

/// The query params edited: the URL's query is rebuilt from the enabled ones
/// (Swift's `setQueryParams`).
pub fn set_query_params(file: &mut BruFile, pairs: Vec<Pair>) {
    let enabled: Vec<Pair> = pairs.iter().filter(|it| it.enabled).cloned().collect();
    let address = url::with_query(&file.url(), &enabled);
    file.set_pairs(QUERY, pairs, false);
    file.set_url(&address);
}

/// What a file is to the view: a request, or the settings of a folder or of
/// the collection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Request,
    Folder,
    Collection,
    /// A file of a collection's `environments` folder: its variables.
    Environment,
}

impl Kind {
    pub fn of(path: &std::path::Path) -> Kind {
        let parent = path.parent().and_then(|it| it.file_name()).and_then(|it| it.to_str());
        match path.file_name().and_then(|it| it.to_str()) {
            Some("folder.bru") => Kind::Folder,
            Some("collection.bru") => Kind::Collection,
            _ if parent == Some("environments") => Kind::Environment,
            _ => Kind::Request,
        }
    }
}

/// The request view's tabs, in Swift's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tab {
    /// A WebSocket request's message composer; a gRPC request's messages.
    Message,
    /// A gRPC request's metadata.
    Metadata,
    Params,
    Body,
    /// A GraphQL request's: its server's schema.
    Schema,
    Headers,
    Auth,
    Vars,
    Script,
    Assert,
    Tests,
    Docs,
    Settings,
}

impl Tab {
    pub const ALL: [Tab; 11] = [
        Tab::Params,
        Tab::Body,
        Tab::Schema,
        Tab::Headers,
        Tab::Auth,
        Tab::Vars,
        Tab::Script,
        Tab::Assert,
        Tab::Tests,
        Tab::Docs,
        Tab::Settings,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Tab::Message => "Message",
            Tab::Metadata => "Metadata",
            Tab::Params => "Params",
            Tab::Body => "Body",
            Tab::Schema => "Schema",
            Tab::Headers => "Headers",
            Tab::Auth => "Auth",
            Tab::Vars => "Vars",
            Tab::Script => "Script",
            Tab::Assert => "Assert",
            Tab::Tests => "Tests",
            Tab::Docs => "Docs",
            Tab::Settings => "Settings",
        }
    }

    /// The tabs a file has: Schema only a GraphQL request's; a folder's and
    /// the collection's what Bruno gives them.
    pub fn of(kind: Kind, file: &BruFile) -> Vec<Tab> {
        match kind {
            Kind::Request if file.is_grpc() => {
                vec![Tab::Message, Tab::Metadata, Tab::Auth, Tab::Docs]
            }
            Kind::Request if file.is_websocket() => {
                vec![Tab::Message, Tab::Headers, Tab::Auth, Tab::Docs]
            }
            Kind::Request => {
                let graphql = is_graphql(file);
                Tab::ALL.into_iter().filter(|it| *it != Tab::Schema || graphql).collect()
            }
            Kind::Folder | Kind::Collection => {
                vec![Tab::Headers, Tab::Auth, Tab::Vars, Tab::Script, Tab::Tests, Tab::Docs]
            }
            Kind::Environment => vec![Tab::Vars],
        }
    }

    /// Where a file opens: a request with a body on it, else its params; a
    /// folder or the collection on its headers.
    pub fn first(file: &BruFile, kind: Kind) -> Tab {
        match kind {
            Kind::Request if file.is_websocket() || file.is_grpc() => Tab::Message,
            Kind::Request if file.body_mode() != BodyMode::None => Tab::Body,
            Kind::Request => Tab::Params,
            Kind::Folder | Kind::Collection => Tab::Headers,
            Kind::Environment => Tab::Vars,
        }
    }

    /// How many of what it holds are on: shown beside its title (Swift's `count`).
    pub fn count(self, file: &BruFile) -> usize {
        let on = |name: &str| file.pairs(name).iter().filter(|it| it.enabled).count();
        let has = |name: &str| file.text_block(name).is_some_and(|it| !it.is_empty());
        match self {
            Tab::Params => on(QUERY) + file.pairs(PATH).len(),
            Tab::Headers => on(HEADERS),
            Tab::Vars => on("vars:pre-request") + on("vars:post-response"),
            Tab::Assert => on("assert"),
            Tab::Script => {
                usize::from(has("script:pre-request")) + usize::from(has("script:post-response"))
            }
            Tab::Tests => usize::from(has("tests")),
            Tab::Docs => usize::from(has(DOCS)),
            Tab::Message if file.is_grpc() => {
                Some(file.grpc_messages().len()).filter(|it| *it > 1).unwrap_or(0)
            }
            Tab::Message => Some(file.websocket_messages().len()).filter(|it| *it > 1).unwrap_or(0),
            Tab::Metadata => on("metadata"),
            Tab::Body | Tab::Auth | Tab::Settings | Tab::Schema => 0,
        }
    }

    /// What it edits of the file, in order.
    pub fn parts(self, file: &BruFile, kind: Kind) -> Vec<Part> {
        let pairs = |name: &str| Part::Pairs(name.to_owned());
        let text = |name: &str| Part::Text(name.to_owned());
        match self {
            Tab::Params => vec![pairs(QUERY), pairs(PATH)],
            Tab::Headers => vec![pairs(HEADERS)],
            Tab::Vars if kind == Kind::Environment => vec![pairs(VARS), Part::Secrets],
            Tab::Vars => vec![pairs("vars:pre-request"), pairs("vars:post-response")],
            Tab::Assert => vec![pairs("assert")],
            Tab::Script => vec![text("script:pre-request"), text("script:post-response")],
            Tab::Tests => vec![text("tests")],
            Tab::Docs => vec![text(DOCS)],
            // A form of its own (`RequestView::settings_part`).
            Tab::Settings => Vec::new(),
            Tab::Schema => Vec::new(),
            Tab::Message if file.is_grpc() => {
                let count = file.grpc_messages().len().max(1);
                (0..count).map(|at| Part::Text(format!("{GRPC_MESSAGE}{at}"))).collect()
            }
            Tab::Message => vec![text(MESSAGE)],
            Tab::Metadata => vec![pairs("metadata")],
            Tab::Body => match file.body_mode() {
                BodyMode::FormUrlEncoded => vec![pairs("body:form-urlencoded")],
                BodyMode::MultipartForm => vec![pairs("body:multipart-form")],
                mode if is_text_body(mode) => mode.block().map(Part::Text).into_iter().collect(),
                _ => Vec::new(),
            },
            Tab::Auth => {
                let mode = auth_mode(file, kind);
                match mode {
                    AuthMode::None | AuthMode::Inherit => Vec::new(),
                    mode => vec![pairs(&format!("auth:{}", mode.raw()))],
                }
            }
        }
    }
}

/// A part of a tab: a dictionary block shown as rows, or a text block in an
/// editor of its own.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Part {
    Pairs(String),
    Text(String),
    /// An environment's `vars:secret`: names, their values in the store.
    Secrets,
}

impl Part {
    pub fn block(&self) -> &str {
        match self {
            Part::Pairs(block) | Part::Text(block) => block,
            Part::Secrets => SECRETS,
        }
    }

    /// What it is called over its rows or its text.
    pub fn title(&self) -> &'static str {
        match self.block() {
            QUERY => "Query",
            PATH => "Path",
            "vars:pre-request" => "Pre Request",
            "vars:post-response" => "Post Response",
            "script:pre-request" => "Pre Request",
            "script:post-response" => "Post Response",
            VARS => "Variables",
            SECRETS => "Secrets — their values in the keychain, never in the file",
            _ => "",
        }
    }
}

/// A request's is its method block's `auth:`; a folder's and the
/// collection's, `auth { mode: }`.
pub fn auth_mode(file: &BruFile, kind: Kind) -> AuthMode {
    match kind {
        Kind::Request if file.is_grpc() => file.grpc_auth_mode(),
        Kind::Request => file.auth_mode(),
        Kind::Folder | Kind::Collection | Kind::Environment => file.default_auth_mode(),
    }
}

pub fn set_auth_mode(file: &mut BruFile, kind: Kind, mode: AuthMode) {
    match kind {
        Kind::Request if file.is_grpc() => file.set_grpc_auth_mode(mode),
        Kind::Request => file.set_auth_mode(mode),
        Kind::Folder | Kind::Collection | Kind::Environment => file.set_default_auth_mode(mode),
    }
}

/// The modes offered: the collection has nothing above it to inherit from.
pub fn auth_modes(kind: Kind) -> Vec<AuthMode> {
    AuthMode::ALL
        .into_iter()
        .filter(|it| kind != Kind::Collection || *it != AuthMode::Inherit)
        .collect()
}

/// A GraphQL request: its Schema tab, its body the query.
pub fn is_graphql(file: &BruFile) -> bool {
    file.request_type() == "graphql" || file.body_mode() == BodyMode::Graphql
}

/// A body edited as text, not as rows.
pub fn is_text_body(mode: BodyMode) -> bool {
    matches!(
        mode,
        BodyMode::Json | BodyMode::Text | BodyMode::Xml | BodyMode::Sparql | BodyMode::Graphql
    )
}

/// The syntax a text part is coloured as: the message shown by its type.
pub fn language_in(file: &BruFile, block: &str) -> Option<&'static str> {
    if grpc_message_index(block).is_some() {
        return Some("json");
    }
    if block == MESSAGE {
        let kind = file.websocket_messages().get(message_at(file)).map(|it| it.kind.clone());
        return match kind.as_deref() {
            Some("json") => Some("json"),
            Some("xml") => Some("xml"),
            _ => None,
        };
    }
    language_of(block)
}

/// The syntax a text block is coloured as.
pub fn language_of(block: &str) -> Option<&'static str> {
    match block {
        "body:json" => Some("json"),
        "body:xml" => Some("xml"),
        "body:graphql" => Some("graphql"),
        "tests" | "script:pre-request" | "script:post-response" => Some("javascript"),
        "docs" => Some("markdown"),
        _ => None,
    }
}

/// Rows set back into their block: a block of query params keeps the URL in
/// step.
pub fn set_pairs(file: &mut BruFile, block: &str, pairs: Vec<Pair>) {
    if block == QUERY {
        set_query_params(file, pairs);
    } else {
        file.set_pairs(block, pairs, false);
    }
}

/// A text block set back: an empty one taken out, as Bruno does.
pub fn set_text(file: &mut BruFile, block: &str, text: &str) {
    if let Some(at) = grpc_message_index(block) {
        let mut all = file.grpc_messages();
        while all.len() <= at {
            all.push(GrpcMessage {
                name: format!("message {}", all.len() + 1),
                content: "{}".into(),
            });
        }
        all[at].content = text.to_owned();
        return file.set_grpc_messages(&all);
    }
    if block == MESSAGE {
        return edit_message(file, |it| it.content = text.to_owned());
    }
    file.set_text_unless_empty(block, Some(text));
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "meta {\n  name: Users\n  type: http\n  seq: 1\n}\n\nget {\n  url: {{baseUrl}}/users\n  body: none\n  auth: none\n}\n";

    #[test]
    fn a_credential_typed_as_it_is_is_offered_a_secret() {
        let mut file = BruFile::parse(FILE);
        file.set_auth_mode(AuthMode::Bearer);
        file.set_value("eyJhbGciOiJIUzI1NiJ9.x.y", "token", "auth:bearer");
        let offer = secret_offer(&file, AuthMode::Bearer, Some("Local".into())).unwrap();
        assert_eq!(
            (offer.block.as_str(), offer.field.as_str(), offer.name.as_str()),
            ("auth:bearer", "token", "token")
        );
        file.set_value("{{token}}", "token", "auth:bearer");
        assert!(secret_offer(&file, AuthMode::Bearer, None).is_none(), "a variable is no literal");
        file.set_value("X-Api Key!", "key", "auth:apikey");
        file.set_value("sk_live_1234567890", "value", "auth:apikey");
        assert_eq!(secret_offer(&file, AuthMode::Apikey, None).unwrap().name, "X-ApiKey");
        assert!(!looks_like_credential("short", "token"));
        assert!(!looks_like_credential("a-long-enough-value", "name"));
    }

    #[test]
    fn a_secrets_name_is_the_first_one_free() {
        use std::collections::BTreeMap;
        let plain = BTreeMap::from([("token".to_owned(), "other".to_owned())]);
        let none = |_: &str| None;
        let free = |above: &BTreeMap<String, String>, names: &[String]| {
            free_secret_name("token", "v", &plain, names, none, above)
        };
        assert_eq!(
            free(&BTreeMap::new(), &[]),
            Ok("token2".into()),
            "the environment holds another"
        );
        let above = BTreeMap::from([("token2".to_owned(), "x".to_owned())]);
        assert_eq!(free(&above, &[]), Ok("token3".into()), "a request's own shadows it");
        let declared = ["token".to_owned()];
        let empty = BTreeMap::new();
        assert_eq!(
            free_secret_name("token", "v", &empty, &declared, |_| Some("v".into()), &empty),
            Ok("token".into()),
            "already this value: it is this one"
        );
    }

    #[test]
    fn a_query_typed_becomes_params() {
        let mut file = BruFile::parse(FILE);
        set_url(&mut file, "{{baseUrl}}/users/:id?limit=5&sort=name");
        assert_eq!(file.url(), "{{baseUrl}}/users/:id?limit=5&sort=name");
        let keys: Vec<String> = file.pairs(QUERY).into_iter().map(|it| it.key).collect();
        assert_eq!(keys, ["limit", "sort"]);
        assert_eq!(file.pairs(PATH)[0].key, "id");
        assert!(file.text().starts_with("meta {\n  name: Users"), "{}", file.text());
    }

    #[test]
    fn params_edited_rewrite_the_url() {
        let mut file = BruFile::parse(FILE);
        set_url(&mut file, "{{baseUrl}}/users?limit=5");
        let mut pairs = file.pairs(QUERY);
        pairs[0].enabled = false;
        pairs.push(Pair::new("page", "2"));
        set_query_params(&mut file, pairs);
        assert_eq!(file.url(), "{{baseUrl}}/users?page=2");
        // The switched-off one stays when the URL is typed again.
        set_url(&mut file, "{{baseUrl}}/users?page=3");
        let pairs = file.pairs(QUERY);
        assert_eq!(pairs.len(), 2);
        assert!(!pairs[1].enabled && pairs[1].key == "limit");
    }

    #[test]
    fn a_variable_made_a_secret_leaves_the_file() {
        let mut file = BruFile::parse("vars {\n  baseUrl: http://h\n  token: s3cret\n}\n");
        assert_eq!(make_secret(&mut file, "token").as_deref(), Some("s3cret"));
        assert_eq!(file.text(), "vars {\n  baseUrl: http://h\n}\n\nvars:secret [\n  token\n]\n");
        make_plain(&mut file, "token", "again");
        assert_eq!(file.text(), "vars {\n  baseUrl: http://h\n  token: again\n}\n");
        assert_eq!(make_secret(&mut file, "missing"), None);
        let kind = Kind::of(std::path::Path::new("/c/environments/Local.bru"));
        assert_eq!(kind, Kind::Environment);
        assert_eq!(Tab::of(kind, &file), [Tab::Vars]);
    }

    #[test]
    fn a_websockets_messages_are_edited_in_their_blocks() {
        let mut file = BruFile::new_websocket_request("Chat", "ws://h/chat", 1);
        assert_eq!(
            Tab::of(Kind::Request, &file),
            [Tab::Message, Tab::Headers, Tab::Auth, Tab::Docs]
        );
        assert_eq!(Tab::first(&file, Kind::Request), Tab::Message);
        let before = file.text();
        set_text(&mut file, MESSAGE, "{\"hi\":1}");
        assert_eq!(text_of(&file, MESSAGE), "{\"hi\":1}");
        add_message(&mut file);
        assert_eq!(message_at(&file), 1);
        set_text(&mut file, MESSAGE, "second");
        select_message(&mut file, 0);
        assert_eq!(text_of(&file, MESSAGE), "{\"hi\":1}");
        assert_eq!(Tab::Message.count(&file), 2);
        remove_message(&mut file);
        assert_eq!(text_of(&file, MESSAGE), "second");
        assert_eq!(file.websocket_messages().len(), 1);
        // The blocks around the messages are as they were.
        let head = |text: &str| text.split("body:ws").next().unwrap_or_default().to_owned();
        assert_eq!(head(&file.text()), head(&before));
    }

    #[test]
    fn a_grpc_requests_messages_are_its_blocks() {
        let mut file = BruFile::new_grpc_request("Echo", "grpc://127.0.0.1:1", 1);
        assert_eq!(
            Tab::of(Kind::Request, &file),
            [Tab::Message, Tab::Metadata, Tab::Auth, Tab::Docs]
        );
        type_url(&mut file, "grpc://h:2");
        assert_eq!(url_of(&file), "grpc://h:2");
        let skeleton = Some("{\n  \"text\": \"\"\n}".to_owned());
        pick_grpc_method(&mut file, "/test.Echoer/Echo", "unary", skeleton);
        assert_eq!(file.grpc_method(), "/test.Echoer/Echo");
        assert_eq!(text_of(&file, "body:grpc:0"), "{\n  \"text\": \"\"\n}");
        add_grpc_message(&mut file);
        set_text(&mut file, "body:grpc:1", "{\"text\":\"b\"}");
        let parts = Tab::Message.parts(&file, Kind::Request);
        assert_eq!(parts.len(), 2);
        // A method picked again keeps messages that were written.
        pick_grpc_method(&mut file, "/test.Echoer/Other", "server-streaming", Some("{}".into()));
        assert_eq!(text_of(&file, "body:grpc:1"), "{\"text\":\"b\"}");
        remove_grpc_message(&mut file, 1);
        assert_eq!(file.grpc_messages().len(), 1);
        set_auth_mode(&mut file, Kind::Request, AuthMode::Bearer);
        assert_eq!(file.grpc_auth_mode(), AuthMode::Bearer);
    }

    #[test]
    fn a_file_opens_on_what_it_has() {
        let file = BruFile::parse(FILE);
        assert_eq!(Tab::first(&file, Kind::Request), Tab::Params);
        assert_eq!(Tab::first(&file, Kind::Folder), Tab::Headers);
        assert_eq!(Kind::of(std::path::Path::new("/c/a/folder.bru")), Kind::Folder);
        assert!(!Tab::of(Kind::Collection, &file).contains(&Tab::Params));
        assert!(!Tab::of(Kind::Request, &file).contains(&Tab::Schema));
        let graphql = BruFile::new_graphql_request("Q", "http://h/graphql", 1);
        assert!(Tab::of(Kind::Request, &graphql).contains(&Tab::Schema));
    }
}
