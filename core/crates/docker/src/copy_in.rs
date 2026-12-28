//! What a copy into a container sends: the items picked on this computer,
//! each named as it is here, a folder with everything in it, as one tar
//! archive (`tar::headers`). Hidden files go too; `.DS_Store` stays, and so
//! do sockets, pipes, devices and links that point above the copy (the
//! engine refuses the whole archive for one). Swift's `DockerTar.Plan.make`,
//! made whole in memory: a copy past [`LIMIT`] is refused, for `docker cp` in
//! a tab. Reads the disk: called off the interface's thread.

use std::fs;
use std::path::{Path, PathBuf};

use crate::tar::{self, Item, ItemKind};

/// The most a copy made here holds.
pub const LIMIT: i64 = 512 << 20;

/// One item, and the file its data is read from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Planned {
    pub item: Item,
    pub source: Option<PathBuf>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Plan {
    pub items: Vec<Planned>,
    /// The names picked, as they go in.
    pub tops: Vec<String>,
    /// What stays here: its name in the archive.
    pub skipped: Vec<String>,
}

impl Plan {
    /// Every item's bytes together.
    pub fn bytes(&self) -> i64 {
        self.items.iter().map(|it| tar::length(&it.item)).sum::<i64>() + 1024
    }
}

fn seconds(metadata: &fs::Metadata) -> i64 {
    let modified = metadata.modified().ok();
    let since = modified.and_then(|it| it.duration_since(std::time::UNIX_EPOCH).ok());
    since.map_or(0, |it| i64::try_from(it.as_secs()).unwrap_or(0))
}

#[cfg(unix)]
fn mode(metadata: &fs::Metadata) -> i64 {
    use std::os::unix::fs::PermissionsExt as _;
    i64::from(metadata.permissions().mode() & 0o7777)
}

#[cfg(not(unix))]
fn mode(metadata: &fs::Metadata) -> i64 {
    if metadata.is_dir() { 0o755 } else { 0o644 }
}

/// One item from its own metadata (a link's, not its target's): true for a
/// folder, which the walk goes into.
fn add(name: &str, path: &Path, plan: &mut Plan) -> Result<bool, String> {
    let metadata = fs::symlink_metadata(path).map_err(|_| format!("“{name}” can't be read."))?;
    let (mode, modified) = (mode(&metadata), seconds(&metadata));
    let kind = metadata.file_type();
    if kind.is_dir() {
        let item =
            Item { name: format!("{name}/"), kind: ItemKind::Directory, size: 0, mode, modified };
        plan.items.push(Planned { item, source: None });
        return Ok(true);
    }
    if kind.is_file() {
        let size = i64::try_from(metadata.len()).unwrap_or(i64::MAX);
        let item = Item { name: name.to_owned(), kind: ItemKind::File, size, mode, modified };
        plan.items.push(Planned { item, source: Some(path.to_owned()) });
        return Ok(false);
    }
    if kind.is_symlink() {
        let target = fs::read_link(path).map_err(|_| format!("“{name}” can't be read."))?;
        let target = target.to_string_lossy().into_owned();
        if tar::escapes(&target, name) {
            plan.skipped.push(name.to_owned());
        } else {
            let kind = ItemKind::Symlink(target);
            let item = Item { name: name.to_owned(), kind, size: 0, mode: 0o777, modified };
            plan.items.push(Planned { item, source: None });
        }
        return Ok(false);
    }
    plan.skipped.push(name.to_owned());
    Ok(false)
}

fn walk(name: &str, folder: &Path, plan: &mut Plan) -> Result<(), String> {
    let mut entries: Vec<_> = fs::read_dir(folder)
        .map_err(|_| format!("“{name}” can't be read."))?
        .filter_map(Result::ok)
        .collect();
    entries.sort_by_key(|it| it.file_name());
    for entry in entries {
        let own = entry.file_name().to_string_lossy().into_owned();
        if own == ".DS_Store" {
            continue;
        }
        let name = format!("{name}/{own}");
        if add(&name, &entry.path(), plan)? {
            walk(&name, &entry.path(), plan)?;
        }
        if plan.bytes() > LIMIT {
            return Err(too_big());
        }
    }
    Ok(())
}

fn too_big() -> String {
    "That is more than 512 MB: copy it with docker cp in a tab.".to_owned()
}

/// What copying `paths` sends.
pub fn plan(paths: &[PathBuf]) -> Result<Plan, String> {
    let mut plan = Plan::default();
    for path in paths {
        let Some(top) = path.file_name().map(|it| it.to_string_lossy().into_owned()) else {
            continue;
        };
        if top == ".DS_Store" {
            continue;
        }
        if plan.tops.contains(&top) {
            return Err(format!("Two of the items are named “{top}”: copy them one at a time."));
        }
        let before = plan.items.len();
        let is_folder = add(&top, path, &mut plan)?;
        if plan.items.len() > before {
            plan.tops.push(top.clone());
        }
        if is_folder {
            walk(&top, path, &mut plan)?;
        }
    }
    if plan.bytes() > LIMIT {
        return Err(too_big());
    }
    Ok(plan)
}

/// The plan's archive, its files read now.
pub fn archive(plan: &Plan) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    for planned in &plan.items {
        let name = &planned.item.name;
        let mut headers = tar::headers(&planned.item)
            .ok_or_else(|| format!("“{name}” can't go into an archive."))?;
        out.append(&mut headers);
        if let Some(source) = &planned.source {
            let data = fs::read(source).map_err(|_| format!("“{name}” can't be read."))?;
            if i64::try_from(data.len()).ok() != Some(planned.item.size) {
                return Err(format!("“{name}” changed while it was copied."));
            }
            let pad = tar::padding(data.len());
            out.extend(data);
            out.resize(out.len() + pad, 0);
        }
    }
    out.resize(out.len() + 1024, 0);
    Ok(out)
}
