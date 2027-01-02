//! The Swift app's state files as Foundation writes them, for a Rust side
//! that reads and writes the same files (`layouts.json`, `snippets.json`):
//! `JSONEncoder`'s pretty JSON byte for byte ([`encoder_pretty`]), a file
//! written whole ([`write_whole`]), and one that can't be read set aside
//! rather than written over ([`set_aside`], Swift's `UnreadableFile`).

use std::cmp::Ordering;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde_json::Value;

/// `JSONEncoder` with `.prettyPrinted` and `.sortedKeys`: two spaces, ` : `,
/// `/` escaped, an empty line inside an empty list or object, whole numbers without a point,
/// keys in the order Foundation sorts them (case aside, then by their bytes).
pub fn encoder_pretty(value: &Value) -> String {
    let mut out = String::new();
    put(&mut out, value, 0);
    out
}

/// `JSONSerialization.data(withJSONObject:options: [.sortedKeys])`: no space,
/// `/` escaped, whole numbers without a point, keys in the order Foundation
/// sorts them — a request body as the Swift app sends it.
pub fn serialization_sorted(value: &Value) -> String {
    let mut out = String::new();
    put_compact(&mut out, value);
    out
}

fn put_compact(out: &mut String, value: &Value) {
    match value {
        Value::Array(items) => {
            out.push('[');
            for (at, item) in items.iter().enumerate() {
                if at > 0 {
                    out.push(',');
                }
                put_compact(out, item);
            }
            out.push(']');
        }
        Value::Object(map) => {
            let mut pairs: Vec<(&String, &Value)> = map.iter().collect();
            pairs.sort_by(|a, b| key_order(a.0, b.0));
            out.push('{');
            for (at, (key, item)) in pairs.into_iter().enumerate() {
                if at > 0 {
                    out.push(',');
                }
                quote(out, key);
                out.push(':');
                put_compact(out, item);
            }
            out.push('}');
        }
        other => put(out, other, 0),
    }
}

fn indent(out: &mut String, depth: usize) {
    for _ in 0..depth {
        out.push_str("  ");
    }
}

fn key_order(a: &str, b: &str) -> Ordering {
    a.to_lowercase().cmp(&b.to_lowercase()).then_with(|| a.cmp(b))
}

fn put(out: &mut String, value: &Value, depth: usize) {
    match value {
        Value::Null => out.push_str("null"),
        Value::Bool(it) => out.push_str(if *it { "true" } else { "false" }),
        Value::Number(number) => out.push_str(&number_text(number)),
        Value::String(text) => quote(out, text),
        Value::Array(items) if items.is_empty() => {
            out.push_str("[\n\n");
            indent(out, depth);
            out.push(']');
        }
        Value::Array(items) => {
            out.push('[');
            for (at, item) in items.iter().enumerate() {
                if at > 0 {
                    out.push(',');
                }
                out.push('\n');
                indent(out, depth + 1);
                put(out, item, depth + 1);
            }
            out.push('\n');
            indent(out, depth);
            out.push(']');
        }
        Value::Object(map) if map.is_empty() => {
            out.push_str("{\n\n");
            indent(out, depth);
            out.push('}');
        }
        Value::Object(map) => {
            let mut pairs: Vec<(&String, &Value)> = map.iter().collect();
            pairs.sort_by(|a, b| key_order(a.0, b.0));
            out.push('{');
            for (at, (key, item)) in pairs.into_iter().enumerate() {
                if at > 0 {
                    out.push(',');
                }
                out.push('\n');
                indent(out, depth + 1);
                quote(out, key);
                out.push_str(" : ");
                put(out, item, depth + 1);
            }
            out.push('\n');
            indent(out, depth);
            out.push('}');
        }
    }
}

/// A number as Foundation writes it: a whole one without a point, others at
/// their shortest.
fn number_text(number: &serde_json::Number) -> String {
    if let Some(whole) = number.as_i64() {
        return whole.to_string();
    }
    if let Some(whole) = number.as_u64() {
        return whole.to_string();
    }
    let value = number.as_f64().unwrap_or(0.0);
    if value.fract() == 0.0 && value.abs() < 1e15 {
        return format!("{}", value as i64);
    }
    format!("{value}")
}

/// A JSON string as Foundation writes one, `/` escaped.
fn quote(out: &mut String, text: &str) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '/' => out.push_str("\\/"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            '\u{08}' => out.push_str("\\b"),
            '\u{0C}' => out.push_str("\\f"),
            c if u32::from(c) < 0x20 => out.push_str(&format!("\\u{:04x}", u32::from(c))),
            c => out.push(c),
        }
    }
    out.push('"');
}

/// `bytes` as `file`, whole or not at all: written beside it, then renamed
/// over it, its folder made first. `private`: readable by its owner alone
/// (a person's own commands are in it).
pub fn write_whole(file: &Path, bytes: &[u8], private: bool) -> io::Result<()> {
    if let Some(folder) = file.parent() {
        fs::create_dir_all(folder)?;
    }
    let mut name = file.file_name().unwrap_or_default().to_os_string();
    name.push(".writing");
    let aside = file.with_file_name(name);
    fs::write(&aside, bytes)?;
    #[cfg(unix)]
    if private {
        use std::os::unix::fs::PermissionsExt;
        fs::set_permissions(&aside, fs::Permissions::from_mode(0o600))?;
    }
    #[cfg(not(unix))]
    let _ = private;
    fs::rename(&aside, file)
}

/// A state file that exists but can't be read, moved beside itself rather
/// than written over: `snippets.json` → `snippets.unreadable-2026-09-27-143005.json`,
/// `…-2.json` when one was set aside that second already. Where it went, or
/// `None` when it couldn't be moved.
pub fn set_aside(file: &Path) -> Option<PathBuf> {
    let stamp = jiff::Timestamp::now()
        .to_zoned_datetime(jiff::tz::TimeZone::system())
        .strftime("%Y-%m-%d-%H%M%S")
        .to_string();
    set_aside_at(file, &stamp)
}

/// [`set_aside`] with the moment's stamp given.
pub fn set_aside_at(file: &Path, stamp: &str) -> Option<PathBuf> {
    let folder = file.parent()?;
    let stem = file.file_stem()?.to_string_lossy();
    let extension = file.extension().map(|it| it.to_string_lossy().into_owned());
    let base = format!("{stem}.unreadable-{stamp}");
    let path = |name: &str| match &extension {
        Some(extension) => folder.join(format!("{name}.{extension}")),
        None => folder.join(name),
    };
    // Bounded: a hundred in one second is no hand edit.
    let name = std::iter::once(base.clone())
        .chain((2..=100).map(|n| format!("{base}-{n}")))
        .find(|it| !path(it).exists())
        .unwrap_or(base);
    let aside = path(&name);
    fs::rename(file, &aside).ok()?;
    Some(aside)
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn as_json_encoder_writes_it() {
        let value =
            json!({"name": "a/b", "tabs": [], "Zed": 1, "ratio": 0.3, "whole": 2.0, "inner": {}});
        assert_eq!(
            encoder_pretty(&value),
            "{\n  \"inner\" : {\n\n  },\n  \"name\" : \"a\\/b\",\n  \"ratio\" : 0.3,\n  \"tabs\" : [\n\n  ],\n  \"whole\" : 2,\n  \"Zed\" : 1\n}"
        );
    }

    #[test]
    fn an_unreadable_file_is_set_aside() {
        let folder = tempfile::tempdir().expect("a folder");
        let file = folder.path().join("layouts.json");
        fs::write(&file, "not json").expect("written");
        let first = set_aside_at(&file, "2026-12-27-150000").expect("moved");
        assert_eq!(first.file_name().expect("a name"), "layouts.unreadable-2026-12-27-150000.json");
        fs::write(&file, "again").expect("written");
        let second = set_aside_at(&file, "2026-12-27-150000").expect("moved");
        assert_eq!(
            second.file_name().expect("a name"),
            "layouts.unreadable-2026-12-27-150000-2.json"
        );
        write_whole(&file, b"[]", true).expect("written");
        assert_eq!(fs::read(&file).expect("read"), b"[]");
    }
}
