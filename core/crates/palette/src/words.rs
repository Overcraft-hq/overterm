//! What a row says (Swift's `PaletteCommands`' pure parts).

use std::sync::LazyLock;

use overterm_settings::value::Value;
use regex::Regex;

/// A title as rows and commands are compared: case, an ellipsis and the
/// spaces around it aside.
pub fn normalized(title: &str) -> String {
    let lowered = title.to_lowercase().replace('…', "").replace("...", "");
    crate::trim_spaces(&lowered).to_owned()
}

/// A key written at a subtitle's end: ⌃⌥⇧⌘ and a key, or an F key.
static KEY_AT_END: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"\s*(?:[⌃⌥⇧⌘]+\S+|[⌃⌥⇧⌘]*F\d{1,2})$").expect("a pattern"));

/// `subtitle` without a key written at its end: "Worktree + branch + agent
/// ⇧⌘N" is "Worktree + branch + agent".
pub fn stripping_key(subtitle: &str) -> &str {
    match KEY_AT_END.find(subtitle) {
        Some(found) => &subtitle[..found.start()],
        None => subtitle,
    }
}

/// A subtitle with the key bound now in place of any written in it; none
/// when nothing is left.
pub fn subtitle(subtitle: Option<&str>, key: Option<&str>) -> Option<String> {
    let text = subtitle.map(stripping_key).unwrap_or("");
    let parts: Vec<&str> =
        [text, key.unwrap_or("")].into_iter().filter(|it| !it.is_empty()).collect();
    (!parts.is_empty()).then(|| parts.join("  "))
}

/// A setting's value as its row says it.
pub fn describe(value: Option<&Value>) -> String {
    match value {
        Some(Value::Bool(on)) => (if *on { "On" } else { "Off" }).to_owned(),
        Some(Value::Int(number)) => number.to_string(),
        Some(Value::Double(number)) if *number == number.round() => (*number as i64).to_string(),
        Some(Value::Double(number)) => number.to_string(),
        Some(Value::String(text)) if text.is_empty() => "—".to_owned(),
        Some(Value::String(text)) if text.chars().count() > 40 => {
            format!("{}…", text.chars().take(40).collect::<String>())
        }
        Some(Value::String(text)) => text.clone(),
        Some(Value::List(items)) if items.is_empty() => "none".to_owned(),
        Some(Value::List(items)) => {
            let shown = items.iter().take(3).map(String::as_str).collect::<Vec<_>>().join(", ");
            let more =
                if items.len() > 3 { format!(" +{}", items.len() - 3) } else { String::new() };
            shown + &more
        }
        Some(Value::Entries(entries)) => {
            format!("{} {}", entries.len(), if entries.len() == 1 { "entry" } else { "entries" })
        }
        Some(Value::Records(records)) => records.len().to_string(),
        None => "—".to_owned(),
    }
}
