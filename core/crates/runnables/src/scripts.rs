//! The scripts of `package.json`, and which program runs them.

use std::path::Path;

use serde_json::Value;

use crate::{Runnable, Tool};

const LOCKS: [(&str, Tool); 6] = [
    ("pnpm-lock.yaml", Tool::Pnpm),
    ("yarn.lock", Tool::Yarn),
    ("bun.lockb", Tool::Bun),
    ("bun.lock", Tool::Bun),
    ("package-lock.json", Tool::Npm),
    ("npm-shrinkwrap.json", Tool::Npm),
];

/// By their names. `prebuild` isn't one where there is a `build`, which runs it.
pub(crate) fn scripts(text: &str, tool: Tool) -> Vec<Runnable> {
    let Ok(package) = serde_json::from_str::<Value>(text) else { return Vec::new() };
    let Some(scripts) = package.get("scripts").and_then(Value::as_object) else {
        return Vec::new();
    };
    let is_of_another = |name: &str| {
        let of = name.strip_prefix("pre").or_else(|| name.strip_prefix("post"));
        of.is_some_and(|of| scripts.get(of).is_some_and(Value::is_string))
    };
    let mut all: Vec<(&String, &str)> =
        scripts.iter().filter_map(|(name, does)| Some((name, does.as_str()?))).collect();
    all.sort_unstable();
    let all = all.into_iter().filter(|(name, _)| !is_of_another(name));
    all.filter_map(|(name, does)| Runnable::new(tool, name, does)).collect()
}

/// By the lock file beside it, or else by what it says itself; or by those of the
/// folders above, where a workspace has its own.
pub(crate) fn runner(folders: &[&Path], package: impl Fn(&Path) -> Option<String>) -> Tool {
    let of = |folder: &&Path| {
        let is_there = |name: &str| folder.join(name).symlink_metadata().is_ok();
        let lock = LOCKS.iter().find(|(name, _)| is_there(name));
        lock.map(|(_, tool)| *tool).or_else(|| said(&package(folder)?))
    };
    folders.iter().find_map(of).unwrap_or(Tool::Npm)
}

/// `"packageManager": "pnpm@9.1.0"`.
fn said(text: &str) -> Option<Tool> {
    let package: Value = serde_json::from_str(text).ok()?;
    match package.get("packageManager")?.as_str()?.split('@').next()? {
        "npm" => Some(Tool::Npm),
        "pnpm" => Some(Tool::Pnpm),
        "yarn" => Some(Tool::Yarn),
        "bun" => Some(Tool::Bun),
        _ => None,
    }
}
