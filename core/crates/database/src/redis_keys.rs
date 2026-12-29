//! A Redis database's keys as folders, Redis Insight's way (Swift's
//! `RedisKeyTree`): `user:1:profile` sits in `user`, then `1` — split on a
//! delimiter, `:` unless the connection says otherwise. A folder of one key
//! is only that key; a key that ends at the delimiter, or starts with it, is
//! a leaf. Pure.

use crate::collation::standard_compare;

/// A key and its type, as the browser lists it.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct KeyEntry {
    pub name: String,
    pub kind: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Folder {
    /// Its own segment: `1`.
    pub name: String,
    /// Everything up to it, the delimiter too: `user:1:` — a pattern's start.
    pub prefix: String,
    pub folders: Vec<Folder>,
    pub keys: Vec<KeyEntry>,
    /// Keys anywhere under it.
    pub count: usize,
}

/// The keys as folders under one without a name.
pub fn tree(keys: &[KeyEntry], delimiter: &str) -> Folder {
    let members = keys.iter().map(|it| (it, it.name.as_str())).collect();
    folder("", "", members, delimiter)
}

fn folder(name: &str, prefix: &str, keys: Vec<(&KeyEntry, &str)>, delimiter: &str) -> Folder {
    let count = keys.len();
    let mut leaves: Vec<KeyEntry> = Vec::new();
    let mut groups: Vec<(&str, Vec<(&KeyEntry, &str)>)> = Vec::new();
    for (entry, rest) in keys {
        let split = (!delimiter.is_empty())
            .then(|| rest.find(delimiter))
            .flatten()
            .filter(|at| *at != 0 && at + delimiter.len() != rest.len());
        match split {
            Some(at) => {
                let (head, tail) = (&rest[..at], &rest[at + delimiter.len()..]);
                match groups.iter_mut().find(|(it, _)| *it == head) {
                    Some((_, members)) => members.push((entry, tail)),
                    None => groups.push((head, vec![(entry, tail)])),
                }
            }
            None => leaves.push(entry.clone()),
        }
    }
    let mut folders = Vec::new();
    for (head, members) in groups {
        if let [(only, _)] = members.as_slice() {
            leaves.push((*only).clone());
        } else {
            let prefix = format!("{prefix}{head}{delimiter}");
            folders.push(folder(head, &prefix, members, delimiter));
        }
    }
    folders.sort_by(|a, b| standard_compare(&a.name, &b.name));
    leaves.sort_by(|a, b| standard_compare(&a.name, &b.name));
    Folder { name: name.to_owned(), prefix: prefix.to_owned(), folders, keys: leaves, count }
}

/// What a type's badge says, as Insight's do.
pub fn type_label(kind: &str) -> String {
    match kind {
        "string" => "STRING".into(),
        "hash" => "HASH".into(),
        "list" => "LIST".into(),
        "set" => "SET".into(),
        "zset" => "ZSET".into(),
        "stream" => "STREAM".into(),
        "ReJSON-RL" => "JSON".into(),
        "TSDB-TYPE" => "TS".into(),
        "MBbloom--" => "BLOOM".into(),
        other => other.to_uppercase(),
    }
}
