//! The keys a file's Rename…, Move… and Copy… make, and how long a shared
//! link stays good (Swift's `StorageCopy`, its pure part). The questions
//! they ask are the page's.

/// The folder a key is in: `logs/2026/app.log` → `logs/2026/`; `` at the top.
pub fn folder(key: &str) -> String {
    match key.rfind('/') {
        Some(at) => key[..=at].to_owned(),
        None => String::new(),
    }
}

/// The key's last part: its name (`` for a folder's own key).
pub fn name(key: &str) -> String {
    key.rsplit('/').next().unwrap_or(key).to_owned()
}

/// Foundation's `.whitespaces`, trimmed: spaces and tabs, not line breaks.
fn trimmed(text: &str) -> &str {
    text.trim_matches(|c: char| c == '\t' || (c.is_whitespace() && !is_newline(c)))
}

fn is_newline(c: char) -> bool {
    matches!(c, '\n' | '\u{b}' | '\u{c}' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// The same folder, another name; none for a name that is empty or has a slash.
pub fn renamed(key: &str, to: &str) -> Option<String> {
    let name = trimmed(to);
    if name.is_empty() || name.contains('/') {
        return None;
    }
    Some(format!("{}{name}", folder(key)))
}

/// A key as Move… takes it: no leading slash, not a folder.
pub fn moved(to: &str) -> Option<String> {
    let key = trimmed(to).trim_start_matches('/');
    if key.is_empty() || key.ends_with('/') {
        return None;
    }
    Some(key.to_owned())
}

/// Copy…'s first suggestion: `report.csv` → `report copy.csv`.
pub fn copy_name(key: &str) -> String {
    let name = name(key);
    let extension = path_extension(&name);
    let base = if extension.is_empty() {
        name.as_str()
    } else {
        &name[..name.len() - extension.len() - 1]
    };
    let dotted = if extension.is_empty() { String::new() } else { format!(".{extension}") };
    format!("{}{base} copy{dotted}", folder(key))
}

/// `NSString.pathExtension`: after the last dot, unless the name is only
/// that or the dot leads it.
fn path_extension(name: &str) -> &str {
    match name.rfind('.') {
        Some(at) if at > 0 && at + 1 < name.len() => &name[at + 1..],
        _ => "",
    }
}

/// How long a presigned link stays good: SigV4 allows a week at most.
pub const LINK_LIFETIMES: [(&str, f64); 3] =
    [("Valid for 1 Hour", 3600.0), ("Valid for 1 Day", 86_400.0), ("Valid for 7 Days", 604_800.0)];
