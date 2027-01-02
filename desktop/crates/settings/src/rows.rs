//! What a row is made of, without a window: which control a setting has, a
//! typed value read as its kind reads it, a value said in words.

use overterm_settings::follow;
use overterm_settings::keybindings::System;
use overterm_settings::schema::{Choice, Kind, Source, Spec};
use overterm_settings::value::Value;

/// How a row sets its setting.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Control {
    Toggle,
    Choice(&'static [Choice]),
    /// Typed in a line, read by [`read`].
    Typed,
    /// Picked in the gallery above.
    Theme,
    /// Too much for a row: said, and set in `settings.json`.
    InFile,
}

pub fn control(spec: &Spec) -> Control {
    match spec.kind {
        Kind::Toggle => Control::Toggle,
        Kind::Choice(choices) => Control::Choice(choices),
        Kind::DynamicChoice(Source::Themes) => Control::Theme,
        Kind::DynamicChoice(Source::MonospacedFonts)
        | Kind::Integer { .. }
        | Kind::Number { .. }
        | Kind::Text { .. }
        | Kind::Color
        | Kind::Shortcut
        | Kind::File(_) => Control::Typed,
        _ => Control::InFile,
    }
}

/// What was typed as the setting's value, or why it can't be one, in the
/// schema's words. Empty text takes it back to its default (None).
pub fn read(spec: &Spec, text: &str) -> Result<Option<Value>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(None);
    }
    let value = match spec.kind {
        Kind::Integer { .. } => {
            Value::Int(text.parse().map_err(|_| format!("“{text}” isn't a whole number."))?)
        }
        Kind::Number { .. } => {
            Value::Double(text.parse().map_err(|_| format!("“{text}” isn't a number."))?)
        }
        _ => Value::String(text.to_owned()),
    };
    match spec.problem(&value) {
        Some(problem) => Err(problem),
        None => Ok(Some(value)),
    }
}

/// A value as a row says it: a choice by its label.
pub fn said(spec: &Spec, value: Option<&Value>) -> String {
    if let Some(Value::String(now)) = value
        && now == "system"
        && let Some(label) = follow::label(spec.key, System::current())
    {
        return label.to_owned();
    }
    if let (Kind::Choice(choices) | Kind::Order(choices), Some(Value::String(now))) =
        (spec.kind, value)
        && let Some(choice) = choices.iter().find(|it| it.value == now)
    {
        return choice.label.to_owned();
    }
    match value {
        None => "—".to_owned(),
        Some(Value::Bool(on)) => (if *on { "On" } else { "Off" }).to_owned(),
        Some(Value::Int(number)) => number.to_string(),
        Some(Value::Double(number)) => number.to_string(),
        Some(Value::String(text)) if text.is_empty() => "—".to_owned(),
        Some(Value::String(text)) => text.clone(),
        Some(Value::List(items)) => count(items.len(), "item"),
        Some(Value::Entries(entries)) => count(entries.len(), "entry"),
        Some(Value::Records(records)) => count(records.len(), "record"),
    }
}

fn count(count: usize, one: &str) -> String {
    match count {
        0 => "None".to_owned(),
        1 => format!("1 {one}"),
        many if one.ends_with('y') => format!("{many} {}ies", &one[..one.len() - 1]),
        many => format!("{many} {one}s"),
    }
}

/// A choice's label as the page shows it: a row that follows the system names
/// it as this system calls it.
pub fn label(spec: &Spec, choice: &Choice) -> &'static str {
    match choice.value {
        "system" => follow::label(spec.key, System::current()).unwrap_or(choice.label),
        _ => choice.label,
    }
}

/// The text a line starts with: the value as it is written.
pub fn typed(value: Option<&Value>) -> String {
    match value {
        Some(Value::Int(number)) => number.to_string(),
        Some(Value::Double(number)) => number.to_string(),
        Some(Value::String(text)) => text.clone(),
        _ => String::new(),
    }
}

#[cfg(test)]
mod tests {
    use overterm_settings::schema::{SPECS, spec};

    use super::*;

    #[test]
    fn every_setting_has_a_control() {
        let mut in_file = 0;
        for spec in SPECS {
            if control(spec) == Control::InFile {
                in_file += 1;
            }
        }
        assert!(in_file < SPECS.len() / 4, "most are set in place: {in_file}");
        assert_eq!(control(spec("editor.vimMode").unwrap()), Control::Toggle);
        assert_eq!(control(spec("appearance.theme").unwrap()), Control::Theme);
    }

    #[test]
    fn a_typed_number_is_read_within_its_range() {
        let integer = SPECS
            .iter()
            .find(|it| matches!(it.kind, Kind::Integer { min, max, .. } if min > 0 && max < 1_000_000))
            .expect("an integer with a range");
        let Kind::Integer { min, max, .. } = integer.kind else { unreachable!() };
        assert_eq!(read(integer, &min.to_string()), Ok(Some(Value::Int(min))));
        assert!(read(integer, &(max + 1).to_string()).is_err(), "above its range");
        assert!(read(integer, "many").unwrap_err().contains("whole number"));
        assert_eq!(read(integer, "  "), Ok(None), "nothing: its default");
    }

    #[test]
    fn a_value_is_said_as_the_page_says_it() {
        let close = spec("general.confirmClose").unwrap();
        let always = Value::String("always".to_owned());
        assert_eq!(said(close, Some(&always)), "Always");
        assert_eq!(said(close, Some(&Value::List(vec![]))), "None");
        assert_eq!(said(close, Some(&Value::List(vec!["a".into(), "b".into()]))), "2 items");
        assert_eq!(said(close, Some(&Value::Entries(Default::default()))), "None");
    }
}
