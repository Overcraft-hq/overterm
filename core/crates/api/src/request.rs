//! What a request file says (Swift's `BruFile` request extension), read and
//! written through its blocks, so every edit is one Bruno makes the same way.

use crate::bru::{BruFile, Content, Pair};

/// Bruno's methods, as their blocks are named.
pub const METHODS: [&str; 9] =
    ["get", "post", "put", "patch", "delete", "options", "head", "connect", "trace"];

/// The body kinds Bruno knows, as `body:` says them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BodyMode {
    None,
    Json,
    Text,
    Xml,
    Sparql,
    FormUrlEncoded,
    MultipartForm,
    File,
    Graphql,
}

impl BodyMode {
    pub const ALL: [BodyMode; 9] = [
        BodyMode::None,
        BodyMode::Json,
        BodyMode::Text,
        BodyMode::Xml,
        BodyMode::Sparql,
        BodyMode::FormUrlEncoded,
        BodyMode::MultipartForm,
        BodyMode::File,
        BodyMode::Graphql,
    ];

    pub fn parse(bru: &str) -> BodyMode {
        match bru {
            "formUrlEncoded" | "form-urlencoded" => BodyMode::FormUrlEncoded,
            "multipartForm" | "multipart-form" => BodyMode::MultipartForm,
            other => {
                BodyMode::ALL.into_iter().find(|mode| mode.raw() == other).unwrap_or(BodyMode::None)
            }
        }
    }

    /// As the file writes it.
    pub fn raw(self) -> &'static str {
        match self {
            BodyMode::None => "none",
            BodyMode::Json => "json",
            BodyMode::Text => "text",
            BodyMode::Xml => "xml",
            BodyMode::Sparql => "sparql",
            BodyMode::FormUrlEncoded => "formUrlEncoded",
            BodyMode::MultipartForm => "multipartForm",
            BodyMode::File => "file",
            BodyMode::Graphql => "graphql",
        }
    }

    /// Its block.
    pub fn block(self) -> Option<String> {
        match self {
            BodyMode::None => None,
            BodyMode::FormUrlEncoded => Some("body:form-urlencoded".into()),
            BodyMode::MultipartForm => Some("body:multipart-form".into()),
            other => Some(format!("body:{}", other.raw())),
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            BodyMode::None => "No Body",
            BodyMode::Json => "JSON",
            BodyMode::Text => "Text",
            BodyMode::Xml => "XML",
            BodyMode::Sparql => "SPARQL",
            BodyMode::FormUrlEncoded => "Form URL Encoded",
            BodyMode::MultipartForm => "Multipart Form",
            BodyMode::File => "File",
            BodyMode::Graphql => "GraphQL",
        }
    }

    /// The Content-Type Bruno sends for it unless a header says otherwise.
    pub fn content_type(self) -> Option<&'static str> {
        match self {
            BodyMode::Json | BodyMode::Graphql => Some("application/json"),
            BodyMode::Text => Some("text/plain"),
            BodyMode::Xml => Some("application/xml"),
            BodyMode::Sparql => Some("application/sparql-query"),
            BodyMode::FormUrlEncoded => Some("application/x-www-form-urlencoded"),
            BodyMode::None | BodyMode::MultipartForm | BodyMode::File => None,
        }
    }
}

/// The auth kinds of `auth:`; `inherit` takes the folder's or the collection's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthMode {
    None,
    Inherit,
    Bearer,
    Basic,
    Apikey,
    Digest,
    Oauth2,
    Awsv4,
    Ntlm,
    Wsse,
}

impl AuthMode {
    pub const ALL: [AuthMode; 10] = [
        AuthMode::None,
        AuthMode::Inherit,
        AuthMode::Bearer,
        AuthMode::Basic,
        AuthMode::Apikey,
        AuthMode::Digest,
        AuthMode::Oauth2,
        AuthMode::Awsv4,
        AuthMode::Ntlm,
        AuthMode::Wsse,
    ];

    pub fn raw(self) -> &'static str {
        match self {
            AuthMode::None => "none",
            AuthMode::Inherit => "inherit",
            AuthMode::Bearer => "bearer",
            AuthMode::Basic => "basic",
            AuthMode::Apikey => "apikey",
            AuthMode::Digest => "digest",
            AuthMode::Oauth2 => "oauth2",
            AuthMode::Awsv4 => "awsv4",
            AuthMode::Ntlm => "ntlm",
            AuthMode::Wsse => "wsse",
        }
    }

    /// `None` for what isn't one.
    pub fn parse(raw: &str) -> Option<AuthMode> {
        AuthMode::ALL.into_iter().find(|mode| mode.raw() == raw)
    }

    pub fn title(self) -> &'static str {
        match self {
            AuthMode::None => "No Auth",
            AuthMode::Inherit => "Inherit",
            AuthMode::Bearer => "Bearer Token",
            AuthMode::Basic => "Basic Auth",
            AuthMode::Apikey => "API Key",
            AuthMode::Digest => "Digest Auth",
            AuthMode::Oauth2 => "OAuth 2.0",
            AuthMode::Awsv4 => "AWS Sig v4",
            AuthMode::Ntlm => "NTLM",
            AuthMode::Wsse => "WSSE",
        }
    }

    /// Sent by Overterm; the rest are kept in the file and run by `bru`.
    pub fn is_supported(self) -> bool {
        matches!(
            self,
            AuthMode::None
                | AuthMode::Inherit
                | AuthMode::Bearer
                | AuthMode::Basic
                | AuthMode::Apikey
                | AuthMode::Awsv4
        )
    }
}

/// A gRPC request's message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GrpcMessage {
    pub name: String,
    pub content: String,
}

/// A WebSocket request's message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebSocketMessage {
    pub name: String,
    /// `json`, `text` or `xml`; every one goes as a text frame.
    pub kind: String,
    pub content: String,
    /// The one Bruno's composer shows.
    pub selected: bool,
}

/// A whole number as Swift's `Int(_:)` reads one.
fn whole(text: &str) -> Option<i64> {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    (!digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
        .then(|| text.parse().ok())
        .flatten()
}

fn trimmed(text: &str) -> &str {
    text.trim_matches(|c: char| c == ' ' || c == '\t')
}

fn pair_value(pairs: &[Pair], key: &str) -> String {
    pairs.iter().find(|pair| pair.key == key).map(|pair| pair.value.clone()).unwrap_or_default()
}

impl BruFile {
    // meta

    pub fn name(&self) -> String {
        self.value("name", "meta").unwrap_or_default()
    }

    pub fn set_name(&mut self, name: &str) {
        self.set_value(name, "name", "meta");
    }

    /// `http`, `graphql`, `grpc`, `ws`.
    pub fn request_type(&self) -> String {
        self.value("type", "meta").unwrap_or_else(|| "http".into())
    }

    pub fn seq(&self) -> Option<i64> {
        self.value("seq", "meta").and_then(|it| whole(&it))
    }

    pub fn set_seq(&mut self, seq: Option<i64>) {
        match seq {
            Some(seq) => self.set_value(&seq.to_string(), "seq", "meta"),
            None => self.remove_value("seq", "meta"),
        }
    }

    /// A request file has a method block; folder.bru, collection.bru and environments don't.
    pub fn is_request(&self) -> bool {
        self.method_block().is_some() || self.is_grpc() || self.is_websocket()
    }

    // gRPC

    pub fn is_grpc(&self) -> bool {
        self.block("grpc").is_some()
    }

    pub fn grpc_url(&self) -> String {
        self.value("url", "grpc").unwrap_or_default()
    }

    pub fn set_grpc_url(&mut self, url: &str) {
        self.set_value(url, "url", "grpc");
    }

    /// `/package.Service/Method`.
    pub fn grpc_method(&self) -> String {
        self.value("method", "grpc").unwrap_or_default()
    }

    pub fn set_grpc_method(&mut self, method: &str) {
        if method.is_empty() {
            self.remove_value("method", "grpc")
        } else {
            self.set_value(method, "method", "grpc")
        }
    }

    pub fn grpc_method_type(&self) -> String {
        self.value("methodType", "grpc").unwrap_or_else(|| "unary".into())
    }

    pub fn set_grpc_method_type(&mut self, kind: &str) {
        self.set_value(kind, "methodType", "grpc");
    }

    /// A .proto of the collection's; empty: reflection.
    pub fn proto_path(&self) -> String {
        self.value("protoPath", "grpc").unwrap_or_default()
    }

    pub fn set_proto_path(&mut self, path: &str) {
        if path.is_empty() {
            self.remove_value("protoPath", "grpc")
        } else {
            self.set_value(path, "protoPath", "grpc")
        }
    }

    pub fn grpc_auth_mode(&self) -> AuthMode {
        AuthMode::parse(&self.value("auth", "grpc").unwrap_or_else(|| "none".into()))
            .unwrap_or(AuthMode::None)
    }

    pub fn set_grpc_auth_mode(&mut self, mode: AuthMode) {
        self.set_value(mode.raw(), "auth", "grpc");
    }

    pub fn grpc_messages(&self) -> Vec<GrpcMessage> {
        self.blocks_named("body:grpc")
            .map(|block| match &block.content {
                Content::Dictionary(pairs) => GrpcMessage {
                    name: pair_value(pairs, "name"),
                    content: pair_value(pairs, "content"),
                },
                _ => GrpcMessage { name: String::new(), content: String::new() },
            })
            .collect()
    }

    pub fn set_grpc_messages(&mut self, messages: &[GrpcMessage]) {
        let blocks = messages
            .iter()
            .map(|message| {
                // In triple quotes, as Bruno writes a message: a line of one too.
                let mut content = Pair::new("content", message.content.clone());
                content.multiline = true;
                vec![Pair::new("name", message.name.clone()), content]
            })
            .collect();
        self.set_blocks("body:grpc", blocks);
    }

    // WebSocket

    pub fn is_websocket(&self) -> bool {
        self.block("ws").is_some() && !self.is_grpc() && self.method_block().is_none()
    }

    pub fn websocket_messages(&self) -> Vec<WebSocketMessage> {
        self.blocks_named("body:ws")
            .map(|block| match &block.content {
                Content::Dictionary(pairs) => WebSocketMessage {
                    name: pair_value(pairs, "name"),
                    kind: pair_value(pairs, "type"),
                    content: pair_value(pairs, "content"),
                    selected: pair_value(pairs, "selected") == "true",
                },
                _ => WebSocketMessage {
                    name: String::new(),
                    kind: String::new(),
                    content: String::new(),
                    selected: false,
                },
            })
            .collect()
    }

    pub fn set_websocket_messages(&mut self, messages: &[WebSocketMessage]) {
        let blocks = messages
            .iter()
            .map(|message| {
                // Bruno's order: name, type when there is one, selected only
                // when true, the content in triple quotes.
                let mut pairs = vec![Pair::new("name", message.name.clone())];
                if !message.kind.is_empty() {
                    pairs.push(Pair::new("type", message.kind.clone()));
                }
                if message.selected {
                    pairs.push(Pair::new("selected", "true"));
                }
                let mut content = Pair::new("content", message.content.clone());
                content.multiline = true;
                pairs.push(content);
                pairs
            })
            .collect();
        self.set_blocks("body:ws", blocks);
    }

    /// A ping every so many milliseconds while connected; `None` for none.
    pub fn keep_alive_interval(&self) -> Option<i64> {
        self.value("keepAliveInterval", "settings")
            .and_then(|it| whole(trimmed(&it)))
            .filter(|it| *it > 0)
    }

    // The method block

    fn method_block(&self) -> Option<String> {
        self.blocks()
            .find(|block| METHODS.contains(&block.name.as_str()))
            .map(|block| block.name.clone())
    }

    /// Upper case, as shown; the block is named in lower case.
    pub fn method(&self) -> String {
        self.method_block().unwrap_or_else(|| "get".into()).to_uppercase()
    }

    pub fn set_method(&mut self, method: &str) {
        let new = method.to_lowercase();
        if !METHODS.contains(&new.as_str()) {
            return;
        }
        match self.method_block() {
            Some(old) => self.rename(&old, &new),
            None => self.set_pairs(&new, vec![Pair::new("url", "")], true),
        }
    }

    /// The block the URL, body mode and auth are in: the method's, or a WebSocket request's `ws`.
    fn method_name(&self) -> String {
        self.method_block()
            .unwrap_or_else(|| if self.is_websocket() { "ws".into() } else { "get".into() })
    }

    pub fn url(&self) -> String {
        self.value("url", &self.method_name()).unwrap_or_default()
    }

    pub fn set_url(&mut self, url: &str) {
        let name = self.method_name();
        self.set_value(url, "url", &name);
    }

    pub fn body_mode(&self) -> BodyMode {
        BodyMode::parse(&self.value("body", &self.method_name()).unwrap_or_else(|| "none".into()))
    }

    pub fn set_body_mode(&mut self, mode: BodyMode) {
        let name = self.method_name();
        self.set_value(mode.raw(), "body", &name);
    }

    fn auth_block(&self) -> String {
        if self.is_grpc() { "grpc".into() } else { self.method_name() }
    }

    /// The method block's `auth:`; a gRPC request's is in its `grpc` block.
    pub fn auth_mode(&self) -> AuthMode {
        AuthMode::parse(&self.value("auth", &self.auth_block()).unwrap_or_else(|| "none".into()))
            .unwrap_or(AuthMode::None)
    }

    pub fn set_auth_mode(&mut self, mode: AuthMode) {
        let name = self.auth_block();
        self.set_value(mode.raw(), "auth", &name);
    }

    /// Folder and collection files keep their auth mode in `auth { mode: }`.
    pub fn default_auth_mode(&self) -> AuthMode {
        AuthMode::parse(&self.value("mode", "auth").unwrap_or_else(|| "none".into()))
            .unwrap_or(AuthMode::None)
    }

    pub fn set_default_auth_mode(&mut self, mode: AuthMode) {
        self.set_value(mode.raw(), "mode", "auth");
    }

    // Parts: a dictionary block's pairs, read and set by name.

    /// The fields of `auth:<mode>`.
    pub fn auth(&self, mode: AuthMode) -> Vec<Pair> {
        self.pairs(&format!("auth:{}", mode.raw()))
    }

    pub fn set_auth(&mut self, mode: AuthMode, fields: Vec<Pair>) {
        self.set_pairs(&format!("auth:{}", mode.raw()), fields, false);
    }

    /// The text of the body block for `mode`.
    pub fn body(&self, mode: BodyMode) -> Option<String> {
        mode.block().and_then(|block| self.text_block(&block).map(str::to_owned))
    }

    pub fn set_body(&mut self, mode: BodyMode, text: Option<&str>) {
        if let Some(block) = mode.block() {
            self.set_text(&block, text);
        }
    }

    /// A script, the tests or the docs: an empty one removes the block.
    pub fn set_text_unless_empty(&mut self, name: &str, text: Option<&str>) {
        self.set_text(name, text.filter(|it| !it.is_empty()));
    }

    /// `settings { encodeUrl: … }`; Bruno's default for new requests is true.
    pub fn encodes_url(&self) -> bool {
        self.value("encodeUrl", "settings").is_none_or(|it| it == "true")
    }

    pub fn set_encodes_url(&mut self, encodes: bool) {
        self.set_value(if encodes { "true" } else { "false" }, "encodeUrl", "settings");
    }

    /// The request's own timeout in milliseconds; `None` when it takes the app's.
    pub fn request_timeout(&self) -> Option<i64> {
        self.value("timeout", "settings").and_then(|it| whole(trimmed(&it))).filter(|it| *it > 0)
    }

    pub fn set_request_timeout(&mut self, timeout: Option<i64>) {
        match timeout.filter(|it| *it > 0) {
            Some(timeout) => self.set_value(&timeout.to_string(), "timeout", "settings"),
            None => self.remove_setting("timeout"),
        }
    }

    /// `followRedirects`, or `maxRedirects: 0` for "don't"; `None` when it takes the app's.
    pub fn follows_redirects(&self) -> Option<bool> {
        if let Some(follow) = self.value("followRedirects", "settings") {
            return Some(trimmed(&follow) == "true");
        }
        (self.value("maxRedirects", "settings").as_deref().map(trimmed) == Some("0"))
            .then_some(false)
    }

    pub fn set_follows_redirects(&mut self, follows: Option<bool>) {
        if follows != Some(false)
            && self.value("maxRedirects", "settings").as_deref().map(trimmed) == Some("0")
        {
            self.remove_setting("maxRedirects");
        }
        match follows {
            Some(follows) => self.set_value(
                if follows { "true" } else { "false" },
                "followRedirects",
                "settings",
            ),
            None => self.remove_setting("followRedirects"),
        }
    }

    /// A key out of `settings`, the block with it when it was the last.
    fn remove_setting(&mut self, key: &str) {
        self.remove_value(key, "settings");
        if self.block("settings").is_some() && self.pairs("settings").is_empty() {
            self.remove("settings");
        }
    }

    /// `vars:secret [ … ]`: names whose values live outside the file.
    pub fn secret_names(&self) -> Vec<String> {
        self.list("vars:secret")
    }

    // New files, laid out as Bruno writes them.

    pub fn new_request(name: &str, method: &str, url: &str, seq: i64) -> BruFile {
        let mut file = BruFile::new();
        file.set_pairs(
            "meta",
            vec![
                Pair::new("name", name),
                Pair::new("type", "http"),
                Pair::new("seq", seq.to_string()),
            ],
            false,
        );
        file.set_pairs(
            &method.to_lowercase(),
            vec![Pair::new("url", url), Pair::new("body", "none"), Pair::new("auth", "inherit")],
            true,
        );
        file.set_pairs("settings", vec![Pair::new("encodeUrl", "true")], false);
        file
    }

    pub fn new_graphql_request(name: &str, url: &str, seq: i64) -> BruFile {
        let mut file = BruFile::new();
        file.set_pairs(
            "meta",
            vec![
                Pair::new("name", name),
                Pair::new("type", "graphql"),
                Pair::new("seq", seq.to_string()),
            ],
            false,
        );
        file.set_pairs(
            "post",
            vec![Pair::new("url", url), Pair::new("body", "graphql"), Pair::new("auth", "inherit")],
            true,
        );
        file.set_text("body:graphql", Some("query {\n  \n}"));
        file.set_pairs("settings", vec![Pair::new("encodeUrl", "true")], false);
        file
    }

    pub fn new_grpc_request(name: &str, url: &str, seq: i64) -> BruFile {
        let mut file = BruFile::new();
        file.set_pairs(
            "meta",
            vec![
                Pair::new("name", name),
                Pair::new("type", "grpc"),
                Pair::new("seq", seq.to_string()),
            ],
            false,
        );
        file.set_pairs(
            "grpc",
            vec![
                Pair::new("url", url),
                Pair::new("body", "grpc"),
                Pair::new("auth", "inherit"),
                Pair::new("methodType", "unary"),
            ],
            true,
        );
        file.set_grpc_messages(&[GrpcMessage { name: "message 1".into(), content: "{}".into() }]);
        file
    }

    pub fn new_websocket_request(name: &str, url: &str, seq: i64) -> BruFile {
        let mut file = BruFile::new();
        file.set_pairs(
            "meta",
            vec![
                Pair::new("name", name),
                Pair::new("type", "ws"),
                Pair::new("seq", seq.to_string()),
            ],
            false,
        );
        file.set_pairs(
            "ws",
            vec![Pair::new("url", url), Pair::new("body", "ws"), Pair::new("auth", "inherit")],
            true,
        );
        file.set_websocket_messages(&[WebSocketMessage {
            name: "message 1".into(),
            kind: "json".into(),
            content: "{}".into(),
            selected: true,
        }]);
        file.set_pairs(
            "settings",
            vec![Pair::new("encodeUrl", "true"), Pair::new("timeout", "0")],
            false,
        );
        file
    }
}
