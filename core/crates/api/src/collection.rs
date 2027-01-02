//! A Bruno collection on disk (Swift's `BrunoCollection`): a folder with
//! `bruno.json`, its requests (`*.bru`) in folders of their own
//! (`folder.bru` naming and ordering one), `collection.bru` for what every
//! request shares, and `environments/*.bru`.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};

use regex::Regex;

use crate::bru::BruFile;
use crate::import::{Json, key_order, parse_json, trim_spaces};

pub const CONFIG_NAME: &str = "bruno.json";

/// Dependencies, builds and caches: never a collection, often huge.
pub const SKIPPED: [&str; 12] = [
    "node_modules",
    "build",
    "dist",
    "target",
    "vendor",
    "Pods",
    "DerivedData",
    "coverage",
    "out",
    "tmp",
    "venv",
    "__pycache__",
];

/// A folder or a request in a collection's tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Item {
    pub path: PathBuf,
    pub name: String,
    /// A request's method, upper case; `None` for a folder.
    pub method: Option<String>,
    pub seq: Option<i64>,
    /// A folder's contents; `None` for a request.
    pub children: Option<Vec<Item>>,
    /// Its `docs` block (a folder's, in folder.bru) says something.
    pub has_docs: bool,
}

impl Item {
    pub fn is_folder(&self) -> bool {
        self.children.is_some()
    }

    /// Every request under it, depth first, as listed.
    pub fn all_requests(&self) -> Vec<&Item> {
        match &self.children {
            None => vec![self],
            Some(children) => children.iter().flat_map(Item::all_requests).collect(),
        }
    }

    pub fn find(&self, target: &Path) -> Option<&Item> {
        if self.path == target {
            return Some(self);
        }
        self.children.iter().flatten().find_map(|child| child.find(target))
    }

    /// Requests whose name or file name holds `query`, folders kept around them.
    pub fn filtered(&self, query: &str) -> Option<Item> {
        if query.is_empty() {
            return Some(self.clone());
        }
        let query = query.to_lowercase();
        self.filtered_lower(&query)
    }

    fn filtered_lower(&self, query: &str) -> Option<Item> {
        let holds = |text: &str| text.to_lowercase().contains(query);
        let Some(children) = &self.children else {
            let file_name = self
                .path
                .file_name()
                .map(|it| it.to_string_lossy().into_owned())
                .unwrap_or_default();
            return (holds(&self.name) || holds(&file_name)).then(|| self.clone());
        };
        let kept: Vec<Item> = children.iter().filter_map(|it| it.filtered_lower(query)).collect();
        if kept.is_empty() && !holds(&self.name) {
            return None;
        }
        let mut copy = self.clone();
        copy.children = Some(if kept.is_empty() { children.clone() } else { kept });
        Some(copy)
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EnvironmentRef {
    pub name: String,
    pub path: PathBuf,
}

/// One of bruno.json's `clientCertificates.certs`: the identity a request
/// to `domain` presents — a PEM certificate and key (`type: cert`) or a
/// PKCS#12 bundle (`pfx`), by paths relative to the collection's root.
/// `passphrase` is as written, usually `{{a secret}}`: the value is the
/// environment's secret, in the keychain, never in the file.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ClientCertificate {
    pub domain: String,
    pub kind: String,
    pub cert_file_path: String,
    pub key_file_path: String,
    pub pfx_file_path: String,
    pub passphrase: String,
}

impl ClientCertificate {
    pub fn is_pkcs12(&self) -> bool {
        self.kind.to_lowercase() == "pfx"
    }

    /// `{"enabled": true, "certs": [...]}` read as Bruno reads it; none
    /// when switched off or not there.
    pub fn list(value: Option<&Json>) -> Vec<ClientCertificate> {
        let Some(config) = value.filter(|it| it.is_object()) else { return Vec::new() };
        if config.get("enabled").and_then(Json::as_bool) == Some(false) {
            return Vec::new();
        }
        let field =
            |entry: &Json, key: &str| entry.get(key).and_then(Json::as_str).map(str::to_owned);
        config
            .get("certs")
            .and_then(Json::objects)
            .unwrap_or_default()
            .iter()
            .filter_map(|entry| {
                let domain = field(entry, "domain").filter(|it| !trim_spaces(it).is_empty())?;
                Some(ClientCertificate {
                    domain,
                    kind: field(entry, "type").unwrap_or_else(|| "cert".into()),
                    cert_file_path: field(entry, "certFilePath").unwrap_or_default(),
                    key_file_path: field(entry, "keyFilePath").unwrap_or_default(),
                    pfx_file_path: field(entry, "pfxFilePath").unwrap_or_default(),
                    passphrase: field(entry, "passphrase").unwrap_or_default(),
                })
            })
            .collect()
    }

    /// Whether it is for `host` (with `port`): Bruno's domain, `*` any run
    /// of characters, against the host or host:port — the whole of it.
    pub fn matches(&self, host: &str, port: u16, written: Option<&str>) -> bool {
        let pattern = trim_spaces(written.unwrap_or(&self.domain)).to_lowercase();
        if pattern.is_empty() {
            return false;
        }
        let expression = format!("^{}$", regex::escape(&pattern).replace("\\*", ".*"));
        let Ok(regex) = Regex::new(&expression) else { return false };
        let host = host.to_lowercase();
        [host.clone(), format!("{host}:{port}")].iter().any(|candidate| regex.is_match(candidate))
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Collection {
    pub root: PathBuf,
    pub name: String,
    /// Folder names `bruno.json` says to skip, beside the usual ones.
    pub ignore: BTreeSet<String>,
    /// The collection itself as a folder: its requests and folders.
    pub tree: Item,
    pub environments: Vec<EnvironmentRef>,
    /// `scripts.flow` in bruno.json: "sandwich" (the default) runs the
    /// collection's script around the folder's around the request's.
    pub script_flow: String,
    /// My Requests: Overterm's own, not the checkout's.
    pub is_personal: bool,
    /// bruno.json's `protobuf`: the .proto files gRPC requests read, and
    /// the folders their imports are found in — relative to the root.
    pub proto_files: Vec<String>,
    pub proto_import_paths: Vec<String>,
    /// bruno.json's `clientCertificates`, when `enabled`.
    pub client_certificates: Vec<ClientCertificate>,
}

fn file_name(path: &Path) -> String {
    path.file_name().map(|it| it.to_string_lossy().into_owned()).unwrap_or_default()
}

fn read_bru(path: &Path) -> Option<BruFile> {
    fs::read_to_string(path).ok().map(|text| BruFile::parse(&text))
}

/// A folder's entries as `contentsOfDirectory(…, .skipsHiddenFiles)` gives
/// them: whether each is a folder itself (a link isn't one).
fn entries(folder: &Path, hidden: bool) -> Vec<(PathBuf, bool)> {
    let Ok(read) = fs::read_dir(folder) else { return Vec::new() };
    read.filter_map(Result::ok)
        .filter(|entry| hidden || !entry.file_name().to_string_lossy().starts_with('.'))
        .map(|entry| {
            let is_folder = entry.file_type().is_ok_and(|it| it.is_dir());
            (entry.path(), is_folder)
        })
        .collect()
}

impl Collection {
    /// Reads the collection at `root`; `None` when it has no bruno.json.
    pub fn load(root: &Path) -> Option<Collection> {
        let config = fs::read(root.join(CONFIG_NAME)).ok()?;
        let json = std::str::from_utf8(&config).ok().and_then(parse_json).filter(Json::is_object);
        let field = |key: &str| json.as_ref().and_then(|it| it.get(key));
        let mut ignore: BTreeSet<String> = field("ignore")
            .and_then(Json::strings)
            .unwrap_or_default()
            .into_iter()
            .map(str::to_owned)
            .collect();
        ignore.extend(["node_modules".to_owned(), ".git".to_owned()]);
        let name =
            field("name").and_then(Json::as_str).map_or_else(|| file_name(root), str::to_owned);
        let script_flow = field("scripts")
            .and_then(|it| it.get("flow"))
            .and_then(Json::as_str)
            .unwrap_or("sandwich")
            .to_owned();
        let tree = folder(root, root, &ignore, Some(&name));
        let protobuf = field("protobuf");
        let paths = |key: &str, enabled_only: bool| -> Vec<String> {
            protobuf
                .and_then(|it| it.get(key))
                .and_then(Json::objects)
                .unwrap_or_default()
                .iter()
                .filter(|it| {
                    !enabled_only || it.get("enabled").and_then(Json::as_bool) != Some(false)
                })
                .filter_map(|it| it.get("path").and_then(Json::as_str).map(str::to_owned))
                .collect()
        };
        Some(Collection {
            root: root.to_path_buf(),
            name,
            ignore,
            tree,
            environments: environment_files(root),
            script_flow,
            is_personal: false,
            proto_files: paths("protoFiles", false),
            proto_import_paths: paths("importPaths", true),
            client_certificates: ClientCertificate::list(field("clientCertificates")),
        })
    }

    /// My Requests at `root` (Swift's `personalCollection`): the person's
    /// own, in Overterm's folder — made the first time it is asked for,
    /// with a Local environment.
    pub fn personal(root: &Path) -> Option<Collection> {
        let config = root.join(CONFIG_NAME);
        if !config.exists() {
            let environments = root.join("environments");
            fs::create_dir_all(&environments).ok()?;
            let json = "{\n  \"ignore\" : [\n    \"node_modules\",\n    \".git\"\n  ],\n  \"name\" : \"My Requests\",\n  \"type\" : \"collection\",\n  \"version\" : \"1\"\n}";
            fs::write(&config, json).ok()?;
            let mut local = BruFile::new();
            local.set_pairs(
                "vars",
                vec![crate::bru::Pair::new("baseUrl", "http://localhost:3000")],
                false,
            );
            fs::write(environments.join("Local.bru"), local.text()).ok()?;
        }
        let mut collection = Collection::load(root)?;
        collection.is_personal = true;
        Some(collection)
    }

    /// My Requests and the person's other collections beside it — the
    /// folders there with a bruno.json, by name.
    pub fn personal_all(my_requests: &Path) -> Vec<Collection> {
        let mut out: Vec<Collection> = Collection::personal(my_requests).into_iter().collect();
        let Some(parent) = my_requests.parent() else { return out };
        let mut others: Vec<PathBuf> = entries(parent, false)
            .into_iter()
            .map(|(path, _)| path)
            .filter(|path| path != my_requests && path.join(CONFIG_NAME).exists())
            .collect();
        others.sort_by(|a, b| key_order(&file_name(a), &file_name(b)));
        out.extend(others.iter().filter_map(|it| Collection::load(it)).map(|mut it| {
            it.is_personal = true;
            it
        }));
        out
    }

    /// The collections under `checkout`: bruno.json at most `depth` folders
    /// down, never inside another collection, node_modules or a dot folder.
    /// Six down: a monorepo's docs app keeps one at frontend/apps/docs/api/bruno.
    pub fn find(checkout: &Path, depth: usize) -> Vec<PathBuf> {
        fn walk(folder: &Path, level: usize, depth: usize, found: &mut Vec<PathBuf>) {
            if folder.join(CONFIG_NAME).exists() {
                found.push(folder.to_path_buf());
                return;
            }
            if level >= depth {
                return;
            }
            let mut children: Vec<PathBuf> = entries(folder, false)
                .into_iter()
                .filter(|(path, is_folder)| {
                    *is_folder && !SKIPPED.contains(&file_name(path).as_str())
                })
                .map(|(path, _)| path)
                .collect();
            children.sort_by_key(|it| file_name(it));
            for child in children {
                walk(&child, level + 1, depth, found);
                if found.len() >= 20 {
                    return;
                }
            }
        }
        let mut found = Vec::new();
        walk(checkout, 0, depth, &mut found);
        found
    }

    /// Every request, in the order the runner takes them.
    pub fn requests(&self) -> Vec<&Item> {
        self.tree.all_requests()
    }

    pub fn item(&self, path: &Path) -> Option<&Item> {
        self.tree.find(path)
    }

    /// The folders from the collection down to the one holding `path`,
    /// outermost first, the collection's own folder not among them.
    pub fn folders_containing(&self, path: &Path) -> Vec<PathBuf> {
        let mut folders = Vec::new();
        let mut folder = path.parent();
        // Bounded, and stopped at the root: never a walk up past "/".
        for _ in 0..64 {
            let Some(current) = folder else { break };
            if current == self.root || !current.starts_with(&self.root) {
                break;
            }
            folders.insert(0, current.to_path_buf());
            folder = current.parent();
        }
        folders
    }

    /// `collection.bru`, if it has one.
    pub fn collection_file(&self) -> Option<BruFile> {
        read_bru(&self.root.join("collection.bru"))
    }

    pub fn folder_file(folder: &Path) -> Option<BruFile> {
        read_bru(&folder.join("folder.bru"))
    }

    /// The `.env` beside bruno.json, which `{{process.env.NAME}}` reads first.
    pub fn dot_env(&self) -> BTreeMap<String, String> {
        fs::read_to_string(self.root.join(".env")).map(|it| parse_dot_env(&it)).unwrap_or_default()
    }
}

fn folder(path: &Path, root: &Path, ignore: &BTreeSet<String>, name: Option<&str>) -> Item {
    let is_root = path == root;
    let meta = read_bru(&path.join(if is_root { "collection.bru" } else { "folder.bru" }));
    let mut folders = Vec::new();
    let mut requests = Vec::new();
    for (child, is_folder) in entries(path, false) {
        let child_name = file_name(&child);
        if is_folder {
            if ignore.contains(&child_name) || (is_root && child_name == "environments") {
                continue;
            }
            folders.push(folder(&child, root, ignore, None));
        } else if child.extension().is_some_and(|it| it == "bru")
            && child_name != "folder.bru"
            && child_name != "collection.bru"
        {
            let Some(file) = read_bru(&child) else { continue };
            if !file.is_request() {
                continue;
            }
            let file_title = file.name();
            let stem =
                child.file_stem().map(|it| it.to_string_lossy().into_owned()).unwrap_or_default();
            let method = if file.is_grpc() {
                "GRPC".to_owned()
            } else if file.is_websocket() {
                "WS".to_owned()
            } else {
                file.method()
            };
            requests.push(Item {
                path: child.clone(),
                name: if file_title.is_empty() { stem } else { file_title },
                method: Some(method),
                seq: file.seq(),
                children: None,
                has_docs: file.text_block("docs").is_some_and(|it| !it.is_empty()),
            });
        }
    }
    // Bruno's sidebar: folders first, each list by seq, then name.
    let mut children = sorted(folders);
    children.extend(sorted(requests));
    let title = meta
        .as_ref()
        .map(BruFile::name)
        .filter(|it| !it.is_empty())
        .or_else(|| name.map(str::to_owned))
        .unwrap_or_else(|| file_name(path));
    Item {
        path: path.to_path_buf(),
        name: title,
        method: None,
        seq: meta.as_ref().and_then(BruFile::seq),
        children: Some(children),
        has_docs: meta
            .as_ref()
            .and_then(|it| it.text_block("docs").map(|docs| !docs.is_empty()))
            .unwrap_or(false),
    }
}

/// The tree's order of one list: by seq, then name as Finder orders names.
pub fn sorted(mut items: Vec<Item>) -> Vec<Item> {
    items.sort_by(|a, b| match (a.seq, b.seq) {
        (Some(x), Some(y)) if x != y => x.cmp(&y),
        (Some(_), None) => Ordering::Less,
        (None, Some(_)) => Ordering::Greater,
        _ => key_order(&a.name, &b.name),
    });
    items
}

fn environment_files(root: &Path) -> Vec<EnvironmentRef> {
    let mut found: Vec<EnvironmentRef> = entries(&root.join("environments"), true)
        .into_iter()
        .filter(|(path, _)| path.extension().is_some_and(|it| it == "bru"))
        .map(|(path, _)| EnvironmentRef {
            name: path.file_stem().map(|it| it.to_string_lossy().into_owned()).unwrap_or_default(),
            path,
        })
        .collect();
    found.sort_by(|a, b| key_order(&a.name, &b.name));
    found
}

/// `.env`: `NAME=value` lines, `export` allowed, `#` comments, quotes taken off.
pub fn parse_dot_env(text: &str) -> BTreeMap<String, String> {
    let mut values = BTreeMap::new();
    let newline = |c: char| {
        matches!(c, '\n' | '\u{0B}' | '\u{0C}' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
    };
    for raw in text.split(newline) {
        let mut line = trim_spaces(raw);
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(rest) = line.strip_prefix("export ") {
            line = trim_spaces(rest);
        }
        let Some(equals) = line.find('=') else { continue };
        let key = trim_spaces(&line[..equals]);
        let mut value = trim_spaces(&line[equals + 1..]).to_owned();
        let quote = value.chars().next();
        if let Some(quote) = quote.filter(|it| matches!(it, '"' | '\''))
            && value.chars().count() >= 2
            && value.ends_with(quote)
        {
            value = value[1..value.len() - 1].to_owned();
            if quote == '"' {
                value = value.replace("\\n", "\n");
            }
        } else if let Some(comment) = value.find(" #") {
            value = trim_spaces(&value[..comment]).to_owned();
        }
        if key.is_empty() {
            continue;
        }
        values.insert(key.to_owned(), value);
    }
    values
}
