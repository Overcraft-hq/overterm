//! The list: a checkout's collections, their folders and requests in Bruno's
//! order (the collection's own reading, `overterm-api`). Pure.

use std::collections::HashSet;
use std::path::{Path, PathBuf};

use overterm_api::collection::{Collection, Item};

/// What a line is of.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Node {
    /// A collection, by its root.
    Collection(PathBuf),
    Folder(PathBuf),
    Request(PathBuf),
}

impl Node {
    pub fn path(&self) -> &Path {
        match self {
            Node::Collection(path) | Node::Folder(path) | Node::Request(path) => path,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub node: Node,
    pub depth: usize,
    pub words: String,
    /// A request's method, upper case.
    pub method: Option<String>,
    /// Open or folded; `None` for a request.
    pub is_open: Option<bool>,
    /// Its docs say something.
    pub has_docs: bool,
}

/// The lines: every collection, its folders open unless folded; with a
/// filter, only the requests that match and the folders around them, all
/// open.
pub fn lines(collections: &[Collection], folded: &HashSet<PathBuf>, filter: &str) -> Vec<Line> {
    let filter = filter.trim();
    let mut lines = Vec::new();
    for collection in collections {
        let Some(tree) = collection.tree.filtered(filter) else { continue };
        let is_open = !filter.is_empty() || !folded.contains(&collection.root);
        lines.push(Line {
            node: Node::Collection(collection.root.clone()),
            depth: 0,
            words: collection.name.clone(),
            method: None,
            is_open: Some(is_open),
            has_docs: tree.has_docs,
        });
        if is_open {
            for child in tree.children.iter().flatten() {
                walk(child, 1, folded, !filter.is_empty(), &mut lines);
            }
        }
    }
    lines
}

fn walk(item: &Item, depth: usize, folded: &HashSet<PathBuf>, all_open: bool, out: &mut Vec<Line>) {
    let Some(children) = &item.children else {
        out.push(Line {
            node: Node::Request(item.path.clone()),
            depth,
            words: item.name.clone(),
            method: item.method.clone(),
            is_open: None,
            has_docs: item.has_docs,
        });
        return;
    };
    let is_open = all_open || !folded.contains(&item.path);
    out.push(Line {
        node: Node::Folder(item.path.clone()),
        depth,
        words: item.name.clone(),
        method: None,
        is_open: Some(is_open),
        has_docs: item.has_docs,
    });
    if is_open {
        for child in children {
            walk(child, depth + 1, folded, all_open, out);
        }
    }
}

/// The collection a path is in: the one whose root is the longest above it.
pub fn collection_of<'a>(collections: &'a [Collection], path: &Path) -> Option<&'a Collection> {
    collections
        .iter()
        .filter(|it| path.starts_with(&it.root))
        .max_by_key(|it| it.root.components().count())
}

/// A method's short name for the list, as Bruno's sidebar writes it.
pub fn short_method(method: &str) -> &str {
    match method {
        "DELETE" => "DEL",
        "OPTIONS" => "OPT",
        "PATCH" => "PATCH",
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn collection(root: &Path) -> Collection {
        let write = |path: &str, text: &str| {
            let path = root.join(path);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap();
        };
        write("bruno.json", r#"{"version":"1","name":"Shop","type":"collection"}"#);
        write("users/folder.bru", "meta {\n  name: Users\n}\n\ndocs {\n  About users.\n}\n");
        write(
            "users/list.bru",
            "meta {\n  name: List users\n  type: http\n  seq: 1\n}\n\nget {\n  url: /users\n}\n",
        );
        write(
            "health.bru",
            "meta {\n  name: Health\n  type: http\n  seq: 1\n}\n\ndelete {\n  url: /health\n}\n",
        );
        Collection::load(root).unwrap()
    }

    #[test]
    fn folders_first_then_requests() {
        let folder = tempfile::tempdir().unwrap();
        let collections = vec![collection(folder.path())];
        let lines = lines(&collections, &HashSet::new(), "");
        let words: Vec<&str> = lines.iter().map(|it| it.words.as_str()).collect();
        assert_eq!(words, ["Shop", "Users", "List users", "Health"]);
        assert!(lines[1].has_docs);
        assert_eq!(lines[3].method.as_deref(), Some("DELETE"));
        assert_eq!(lines[2].depth, 2);
        let folded = HashSet::from([folder.path().join("users")]);
        let words: Vec<String> =
            super::lines(&collections, &folded, "").into_iter().map(|it| it.words).collect();
        assert_eq!(words, ["Shop", "Users", "Health"]);
        let words: Vec<String> =
            super::lines(&collections, &folded, "list").into_iter().map(|it| it.words).collect();
        assert_eq!(words, ["Shop", "Users", "List users"], "a filter opens what it finds");
        let found = collection_of(&collections, &folder.path().join("users/list.bru"));
        assert_eq!(found.map(|it| it.name.as_str()), Some("Shop"));
    }
}
