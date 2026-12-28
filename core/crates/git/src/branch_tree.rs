//! The branch list as rows (Swift's `BranchNode`, `BranchTree`,
//! `CheckOutRows`): `feature/a` and `feature/b` under a `feature` folder, as
//! the file tree does it, flattened to rows; the search over them; ⌘K's
//! Check Out rows.

use std::collections::{BTreeSet, HashMap, HashSet};

use crate::order;
use crate::refs::Branch;

/// One row: a branch, or the folder a `/` makes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BranchNode {
    /// The path so far — `feature` or `feature/x` — or a branch's id.
    pub id: String,
    /// The last component, which the row shows.
    pub name: String,
    pub depth: usize,
    /// None for a folder.
    pub branch: Option<Branch>,
    /// A folder: how many branches are under it.
    pub count: usize,
}

/// A branch's id in a list: local or a remote's, then its name.
pub fn id(branch: &Branch) -> String {
    format!("{}{}", if branch.remote { "remote:" } else { "local:" }, branch.name)
}

/// The last component, for a tree row: `x` of `feature/x`.
pub fn leaf(name: &str) -> &str {
    name.split('/').rfind(|it| !it.is_empty()).unwrap_or(name)
}

/// The branches whose name holds every word of `query`, any case, any
/// order: `pay fix` finds `fix/payments`. Empty: all of them.
pub fn matching(branches: &[Branch], query: &str) -> Vec<Branch> {
    let query = query.to_lowercase();
    let words: Vec<&str> = query.split_whitespace().collect();
    if words.is_empty() {
        return branches.to_vec();
    }
    branches
        .iter()
        .filter(|branch| {
            let name = branch.name.to_lowercase();
            words.iter().all(|word| name.contains(word))
        })
        .cloned()
        .collect()
}

/// Every folder the branches sit in — open while a search shows them.
pub fn folders(branches: &[Branch]) -> BTreeSet<String> {
    let mut folders = BTreeSet::new();
    for branch in branches {
        let parts: Vec<&str> = branch.name.split('/').filter(|it| !it.is_empty()).collect();
        let mut path = String::new();
        for part in &parts[..parts.len().saturating_sub(1)] {
            path = if path.is_empty() { (*part).to_owned() } else { format!("{path}/{part}") };
            folders.insert(path.clone());
        }
    }
    folders
}

/// The rows: folders first in Finder's order, an open one's rows under it,
/// then the branches here.
pub fn rows(branches: &[Branch], expanded: &HashSet<String>) -> Vec<BranchNode> {
    rows_under(branches, expanded, 0, "")
}

fn rows_under(
    branches: &[Branch],
    expanded: &HashSet<String>,
    depth: usize,
    prefix: &str,
) -> Vec<BranchNode> {
    let mut folders: HashMap<String, Vec<Branch>> = HashMap::new();
    let mut folder_order: Vec<String> = Vec::new();
    let mut leaves: Vec<&Branch> = Vec::new();
    let skip = if prefix.is_empty() { 0 } else { prefix.chars().count() + 1 };
    for branch in branches {
        let rest: String = branch.name.chars().skip(skip).collect();
        let Some(slash) = rest.find('/') else {
            leaves.push(branch);
            continue;
        };
        let folder = rest[..slash].to_owned();
        if !folders.contains_key(&folder) {
            folder_order.push(folder.clone());
        }
        folders.entry(folder).or_default().push(branch.clone());
    }
    folder_order.sort_by(|a, b| order::standard(a, b));
    leaves.sort_by(|a, b| order::standard(&a.name, &b.name));
    let mut rows = Vec::new();
    for folder in folder_order {
        let children = folders.remove(&folder).unwrap_or_default();
        let path = if prefix.is_empty() { folder.clone() } else { format!("{prefix}/{folder}") };
        rows.push(BranchNode {
            id: path.clone(),
            name: folder,
            depth,
            branch: None,
            count: children.len(),
        });
        if expanded.contains(&path) {
            rows.extend(rows_under(&children, expanded, depth + 1, &path));
        }
    }
    for branch in leaves {
        rows.push(BranchNode {
            id: id(branch),
            name: leaf(&branch.name).to_owned(),
            depth,
            branch: Some(branch.clone()),
            count: 0,
        });
    }
    rows
}

/// ⌘K's Check Out rows: the local branches but the one checked out, then
/// each remote branch no local branch has the name of. A remote's `HEAD` is
/// left out.
pub fn check_out_rows(branches: &[Branch], current: Option<&str>) -> Vec<Branch> {
    let locals: Vec<&Branch> = branches.iter().filter(|it| !it.remote).collect();
    let names: HashSet<&str> = locals.iter().map(|it| it.name.as_str()).collect();
    let remotes = branches.iter().filter(|branch| {
        let Some(slash) = branch.name.find('/').filter(|_| branch.remote) else { return false };
        let name = &branch.name[slash + 1..];
        name != "HEAD" && !name.is_empty() && !names.contains(name)
    });
    locals
        .iter()
        .filter(|it| Some(it.name.as_str()) != current)
        .copied()
        .chain(remotes)
        .cloned()
        .collect()
}
