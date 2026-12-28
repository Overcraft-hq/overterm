//! A `.apns` payload read before it is pushed (Swift's `SimulatorPush`):
//! `simctl push` takes a JSON object with an `aps` key, 4096 bytes at most,
//! and the app either from its "Simulator Target Bundle" key or as an
//! argument; and the checkout's `.apns` files Device ▸ Push offers.

use std::path::{Component, Path, PathBuf};

use serde_json::Value;

use crate::setting;

/// `simctl push`'s limit on a payload.
pub const MAX_BYTES: usize = 4096;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Problem {
    TooLarge(usize),
    NotAnObject,
    NoAps,
}

impl Problem {
    /// After the file's name: "order.apns is 5000 bytes — …".
    pub fn said(&self) -> String {
        match self {
            Problem::TooLarge(bytes) => {
                format!("is {bytes} bytes — a push payload is {MAX_BYTES} at most")
            }
            Problem::NotAnObject => "isn't a JSON object".to_owned(),
            Problem::NoAps => "has no \"aps\" key".to_owned(),
        }
    }
}

/// The payload's own target, none when it names none — then the bundle
/// identifier is asked.
pub fn target_bundle(data: &[u8]) -> Result<Option<String>, Problem> {
    if data.len() > MAX_BYTES {
        return Err(Problem::TooLarge(data.len()));
    }
    let Ok(Value::Object(object)) = serde_json::from_slice::<Value>(data) else {
        return Err(Problem::NotAnObject);
    };
    if !object.contains_key("aps") {
        return Err(Problem::NoAps);
    }
    Ok(object
        .get("Simulator Target Bundle")
        .and_then(Value::as_str)
        .and_then(setting::bundle_identifier))
}

/// How far the search for a checkout's `.apns` files goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    pub depth: usize,
    pub entries: usize,
    pub files: usize,
}

impl Default for Limits {
    fn default() -> Self {
        Limits { depth: 6, entries: 20_000, files: 50 }
    }
}

/// Folders never worth a look: dependencies and build output.
pub const SKIPPED: [&str; 8] =
    ["node_modules", "Pods", "Carthage", "DerivedData", "build", "vendor", "dist", "target"];

/// The checkout's `.apns` files, by path: downwards only, never through a
/// link or a hidden folder, bounded in depth, entries and results — and
/// nothing at all for `/`, the home folder or a folder above it, which are
/// no checkout. `home` is the person's (`Platform::folders`). It reads the
/// disk: off the interface's thread.
pub fn files(checkout: &Path, home: &Path, limits: Limits) -> Vec<PathBuf> {
    let (Some(root), Some(home)) = (standardized(checkout), standardized(home)) else {
        return Vec::new();
    };
    if root.parent().is_none() || root == home || home.starts_with(&root) {
        return Vec::new();
    }
    let mut found = Vec::new();
    let mut seen = 0;
    let mut level = vec![root];
    'search: for _ in 0..=limits.depth {
        let mut next = Vec::new();
        for folder in &level {
            let Ok(entries) = std::fs::read_dir(folder) else { continue };
            let mut entries: Vec<_> = entries.filter_map(Result::ok).collect();
            // The disk's order is nobody's: the budget is spent by name.
            entries.sort_by_key(|it| it.file_name());
            for entry in entries {
                let name = entry.file_name();
                let name = name.to_string_lossy();
                if name.starts_with('.') {
                    continue;
                }
                seen += 1;
                if seen > limits.entries {
                    break 'search;
                }
                // The entry itself, never what a link leads to.
                let Ok(kind) = entry.file_type() else { continue };
                if kind.is_symlink() {
                    continue;
                }
                if kind.is_dir() {
                    if !SKIPPED.contains(&name.as_ref()) {
                        next.push(entry.path());
                    }
                } else if Path::new(name.as_ref())
                    .extension()
                    .is_some_and(|it| it.eq_ignore_ascii_case("apns"))
                {
                    found.push(entry.path());
                    if found.len() >= limits.files {
                        break 'search;
                    }
                }
            }
        }
        if next.is_empty() {
            break;
        }
        level = next;
    }
    found.sort();
    found
}

/// An absolute path with its `.` and `..` taken out, as
/// `standardizedFileURL` does; none for a relative one.
fn standardized(path: &Path) -> Option<PathBuf> {
    if !path.is_absolute() {
        return None;
    }
    let mut out = PathBuf::new();
    for part in path.components() {
        match part {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other),
        }
    }
    Some(out)
}
