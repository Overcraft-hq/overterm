//! A snippet about a file (Swift's `FileSnippets`): `{{file}}`, `{{line}}`
//! and `{{selection}}` filled from where Run… was chosen — the file tree's
//! row, the editor's caret and selection — each quoted for the shell; any
//! other placeholder is still asked.

use std::collections::BTreeMap;

use overterm_command_line::quote::quoted_path;

use crate::tokens;

/// The three fields Run… fills itself.
pub const FIELDS: [&str; 3] = ["file", "line", "selection"];

/// Placeholder names in `command`, in order, without repeats.
pub fn placeholders(command: &str) -> Vec<String> {
    let mut names: Vec<String> = Vec::new();
    for (name, _) in tokens(command) {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

/// Whether a snippet is about a file: it has one of the three fields.
pub fn is_about_a_file(command: &str) -> bool {
    placeholders(command).iter().any(|it| FIELDS.contains(&it.as_str()))
}

/// A path with `.` and `..` taken out as written, links left as they are
/// (Foundation's `standardizedFileURL`).
fn standardized(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                parts.pop();
            }
            part => parts.push(part),
        }
    }
    if path.starts_with('/') { format!("/{}", parts.join("/")) } else { parts.join("/") }
}

/// `file` as `ShellPaths.relativePath` says it from `cwd`: `.` for the
/// folder itself, relative inside it, else whole.
fn relative(file: &str, cwd: Option<&str>) -> String {
    let path = standardized(file);
    let Some(cwd) = cwd.map(standardized) else { return path };
    if path == cwd {
        return ".".into();
    }
    match path.strip_prefix(&format!("{cwd}/")) {
        Some(inside) => inside.to_string(),
        None => path,
    }
}

/// The fields' values: the path relative to the checkout, the 1-based line,
/// the selected text — each quoted where the shell would read it otherwise.
/// A field with nothing to fill it (no line from the tree, nothing selected)
/// is left out, so it is asked.
pub fn values(
    file: &str,
    root: Option<&str>,
    line: Option<i64>,
    selection: Option<&str>,
) -> BTreeMap<String, String> {
    let mut values = BTreeMap::new();
    values.insert("file".to_string(), quoted_path(&relative(file, root)));
    if let Some(line) = line.filter(|it| *it > 0) {
        values.insert("line".to_string(), line.to_string());
    }
    if let Some(selection) = selection.filter(|it| !it.is_empty()) {
        values.insert("selection".to_string(), quoted_path(selection));
    }
    values
}

/// The placeholders `values` doesn't fill, to be asked.
pub fn unfilled(command: &str, values: &BTreeMap<String, String>) -> Vec<String> {
    placeholders(command).into_iter().filter(|it| !values.contains_key(it)).collect()
}

/// `command` with each `{{name}}` that `values` has replaced, in one pass: a
/// value that itself holds `{{…}}` (a file named so) is never read again as
/// a placeholder. Missing ones are left as they are.
pub fn fill(command: &str, values: &BTreeMap<String, String>) -> String {
    let mut result = String::new();
    let mut cursor = 0;
    for (name, range) in tokens(command) {
        let Some(value) = values.get(&name) else { continue };
        result.push_str(&command[cursor..range.start]);
        result.push_str(value);
        cursor = range.end;
    }
    result.push_str(&command[cursor..]);
    result
}

/// A path's links resolved where it exists, else as it is written
/// (Foundation's `resolvingSymlinksInPath` over a standardized path).
fn resolved(path: &str) -> String {
    let path = standardized(path);
    match std::fs::canonicalize(&path) {
        Ok(real) => real.to_string_lossy().into_owned(),
        Err(_) => path,
    }
}

/// The line typed for a command relative to the checkout `root`, into a
/// shell in `cwd`: as it is there, else in a subshell that goes there first —
/// so the shell's own folder is left as it was.
pub fn typed(command: &str, root: &str, cwd: Option<&str>) -> String {
    if cwd.map(resolved).as_deref() == Some(resolved(root).as_str()) {
        return command.to_string();
    }
    format!("(cd {} && {command})", quoted_path(&standardized(root)))
}
