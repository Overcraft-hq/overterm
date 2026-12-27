//! What ⌘K offers beside its own rows (Swift's `PaletteCommands`,
//! `PaletteSettings`): every command with the key bound to it now, and every
//! setting a row saying where it is and what it is now.

use overterm_settings::keybindings::{Command, KeyFile, Keybindings};
use overterm_settings::schema::{Choice, Kind, SPECS, Spec};
use overterm_settings::value::Value;

/// A command's key as its row says it: its own as bound now, else the two
/// steps that do it.
pub fn key_of<F: KeyFile>(keys: &Keybindings<F>, command: &Command) -> Option<String> {
    if let Some(key) = keys.key_for(command) {
        return Some(key.display());
    }
    keys.sequences().into_iter().find(|it| it.command == command.id).map(|it| it.sequence.display())
}

/// The toggles that aren't held yet still keep something safe: an agent's
/// reach, a question before a dangerous step, what leaves the computer.
/// Turned only on their row, where the help says what they do.
pub const GUARDED: &[&str] = &[
    "terminal.pasteProtection",
    "terminal.secureKeyboardEntry",
    "browser.downloadsAsk",
    "browser.extensions",
    "notes.remoteImages",
    "notes.keepChanges",
    "api.verifyTLS",
    "database.confirmDestructive",
    "database.countBeforeWrite",
    "docker.checkPorts",
    "activity.everyone",
    "agents.gitAccess",
    "agents.sandboxLoopback",
    "general.confirmClose",
    "terminal.clipboardRead",
    "browser.isolation",
    "docker.domainsScheme",
    "agents.checkpoints",
    "general.usageBudgetStop",
    "terraform.enabled",
];

/// Whether `spec` is a security setting: held, listed, or an agent's or
/// production's.
pub fn is_guarded(spec: &Spec) -> bool {
    if spec.held || GUARDED.contains(&spec.key) {
        return true;
    }
    let name = spec.key.rsplit('.').next().unwrap_or(spec.key).to_lowercase();
    name.starts_with("agent") || name.contains("production")
}

/// A setting's value now, the default where the file has none.
pub type Values<'a> = &'a dyn Fn(&str) -> Option<Value>;

/// Whether what `key` says is in effect: on, not empty, not the default.
pub fn is_in_effect(key: &str, values: Values) -> bool {
    match values(key) {
        Some(Value::Bool(flag)) => flag,
        Some(Value::String(text)) => !text.is_empty(),
        Some(value @ (Value::Int(_) | Value::Double(_))) => {
            let default = overterm_settings::schema::spec(key).and_then(Spec::default_value);
            value.as_number() != default.and_then(|it| it.as_number())
        }
        Some(Value::List(items)) => !items.is_empty(),
        Some(Value::Entries(entries)) => !entries.is_empty(),
        Some(Value::Records(records)) => !records.is_empty(),
        None => false,
    }
}

fn required(spec: &Spec, values: Values) -> bool {
    spec.requires.is_none_or(|it| is_in_effect(it, values))
}

/// Whether ⌘K may turn it on or off in place: a toggle, no security
/// setting, what it requires in effect, its value a plain true or false.
pub fn toggles_in_place(spec: &Spec, values: Values) -> bool {
    matches!(spec.kind, Kind::Toggle)
        && !is_guarded(spec)
        && required(spec, values)
        && values(spec.key).is_some_and(|it| it.as_bool().is_some())
}

/// The values ⌘K may list for it, by the same rules: its value now one of them.
pub fn chooses_in_place(spec: &Spec, values: Values) -> Option<&'static [Choice]> {
    let Kind::Choice(options) = spec.kind else { return None };
    if is_guarded(spec) || !required(spec, values) {
        return None;
    }
    let now = values(spec.key)?;
    let now = now.as_str()?;
    options.iter().any(|it| it.value == now).then_some(options)
}

/// What a row says a setting is now: a choice by its label, as Settings does.
pub fn now(spec: &Spec, values: Values) -> String {
    let value = values(spec.key);
    if let Kind::Choice(options) = spec.kind
        && let Some(choice) =
            options.iter().find(|it| Some(it.value) == value.as_ref().and_then(Value::as_str))
    {
        return choice.label.to_owned();
    }
    crate::words::describe(value.as_ref())
}

/// One setting's row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SettingRow {
    pub key: &'static str,
    pub id: String,
    pub title: &'static str,
    pub subtitle: String,
    pub keywords: String,
    /// What Return does, when not opening it; what ⌥Return does then.
    pub verb: Option<&'static str>,
    pub alternate: Option<&'static str>,
    pub toggles: bool,
    pub chooses: bool,
}

/// Every setting a row, in the schema's order.
pub fn setting_rows(values: Values) -> Vec<SettingRow> {
    SPECS
        .iter()
        .map(|spec| {
            let toggles = toggles_in_place(spec, values);
            let chooses = chooses_in_place(spec, values).is_some();
            let on = values(spec.key).and_then(|it| it.as_bool()).unwrap_or(false);
            let verb = if toggles {
                Some(if on { "turn it off" } else { "turn it on" })
            } else if chooses {
                Some("choose its value")
            } else {
                None
            };
            SettingRow {
                key: spec.key,
                id: format!("setting.{}", spec.key),
                title: spec.title,
                subtitle: format!(
                    "{} ▸ {} — {}",
                    spec.section.title(),
                    spec.group,
                    now(spec, values)
                ),
                keywords: [Some(spec.key), spec.ghostty]
                    .into_iter()
                    .flatten()
                    .collect::<Vec<_>>()
                    .join(" "),
                verb,
                alternate: (toggles || chooses).then_some("open it in Settings"),
                toggles,
                chooses,
            }
        })
        .collect()
}
