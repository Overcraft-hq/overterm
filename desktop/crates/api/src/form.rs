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
}

impl Kind {
    pub fn of(path: &std::path::Path) -> Kind {
        match path.file_name().and_then(|it| it.to_str()) {
            Some("folder.bru") => Kind::Folder,
            Some("collection.bru") => Kind::Collection,
            _ => Kind::Request,
        }
    }
}

/// The request view's tabs, in Swift's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tab {
    Params,
    Body,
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
    pub const ALL: [Tab; 10] = [
        Tab::Params,
        Tab::Body,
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

    /// The tabs a file has: a folder's and the collection's what Bruno gives
    /// them.
    pub fn of(kind: Kind) -> Vec<Tab> {
        match kind {
            Kind::Request => Tab::ALL.to_vec(),
            Kind::Folder | Kind::Collection => {
                vec![Tab::Headers, Tab::Auth, Tab::Vars, Tab::Script, Tab::Tests, Tab::Docs]
            }
        }
    }

    /// Where a file opens: a request with a body on it, else its params; a
    /// folder or the collection on its headers.
    pub fn first(file: &BruFile, kind: Kind) -> Tab {
        match kind {
            Kind::Request if file.body_mode() != BodyMode::None => Tab::Body,
            Kind::Request => Tab::Params,
            Kind::Folder | Kind::Collection => Tab::Headers,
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
            Tab::Body | Tab::Auth | Tab::Settings => 0,
        }
    }

    /// What it edits of the file, in order.
    pub fn parts(self, file: &BruFile, kind: Kind) -> Vec<Part> {
        let pairs = |name: &str| Part::Pairs(name.to_owned());
        let text = |name: &str| Part::Text(name.to_owned());
        match self {
            Tab::Params => vec![pairs(QUERY), pairs(PATH)],
            Tab::Headers => vec![pairs(HEADERS)],
            Tab::Vars => vec![pairs("vars:pre-request"), pairs("vars:post-response")],
            Tab::Assert => vec![pairs("assert")],
            Tab::Script => vec![text("script:pre-request"), text("script:post-response")],
            Tab::Tests => vec![text("tests")],
            Tab::Docs => vec![text(DOCS)],
            Tab::Settings => vec![pairs("settings")],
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
}

impl Part {
    pub fn block(&self) -> &str {
        match self {
            Part::Pairs(block) | Part::Text(block) => block,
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
            _ => "",
        }
    }
}

/// A request's is its method block's `auth:`; a folder's and the
/// collection's, `auth { mode: }`.
pub fn auth_mode(file: &BruFile, kind: Kind) -> AuthMode {
    match kind {
        Kind::Request => file.auth_mode(),
        Kind::Folder | Kind::Collection => file.default_auth_mode(),
    }
}

pub fn set_auth_mode(file: &mut BruFile, kind: Kind, mode: AuthMode) {
    match kind {
        Kind::Request => file.set_auth_mode(mode),
        Kind::Folder | Kind::Collection => file.set_default_auth_mode(mode),
    }
}

/// The modes offered: the collection has nothing above it to inherit from.
pub fn auth_modes(kind: Kind) -> Vec<AuthMode> {
    AuthMode::ALL
        .into_iter()
        .filter(|it| kind != Kind::Collection || *it != AuthMode::Inherit)
        .collect()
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
    fn a_file_opens_on_what_it_has() {
        let file = BruFile::parse(FILE);
        assert_eq!(Tab::first(&file, Kind::Request), Tab::Params);
        assert_eq!(Tab::first(&file, Kind::Folder), Tab::Headers);
        assert_eq!(Kind::of(std::path::Path::new("/c/a/folder.bru")), Kind::Folder);
        assert!(!Tab::of(Kind::Collection).contains(&Tab::Params));
    }
}
