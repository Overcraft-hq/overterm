//! What the request view edits, as Bruno keeps it (Swift's `APIRequestModel`):
//! every edit is one to the file's blocks, so the text the editor holds is the
//! request and nothing is kept beside it. Pure.

use overterm_api::bru::{BruFile, Pair};
use overterm_api::request::{AuthMode, BodyMode};
use overterm_api::url;

/// `params:query`, `params:path`.
pub const QUERY: &str = "params:query";
pub const PATH: &str = "params:path";
pub const HEADERS: &str = "headers";
pub const DOCS: &str = "docs";
/// An environment's variables, and the names of its secrets.
pub const VARS: &str = "vars";
pub const SECRETS: &str = "vars:secret";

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
            Tab::Settings => vec![pairs("settings")],
            Tab::Schema => Vec::new(),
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
        Kind::Request => file.auth_mode(),
        Kind::Folder | Kind::Collection | Kind::Environment => file.default_auth_mode(),
    }
}

pub fn set_auth_mode(file: &mut BruFile, kind: Kind, mode: AuthMode) {
    match kind {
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
    file.set_text_unless_empty(block, Some(text));
}

#[cfg(test)]
mod tests {
    use super::*;

    const FILE: &str = "meta {\n  name: Users\n  type: http\n  seq: 1\n}\n\nget {\n  url: {{baseUrl}}/users\n  body: none\n  auth: none\n}\n";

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
