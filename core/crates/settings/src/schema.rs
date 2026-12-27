//! Every setting: its key, where the Settings page shows it, what it may hold
//! and its default (Swift's `SettingsSchema`). Both apps read one
//! settings.json, so they know the same keys, defaults and rules;
//! `Tests/Answers/settings` holds them to it.

mod specs;

pub use specs::SPECS;

use crate::keys::{self, KeyCombo};
use crate::value::{Value, format_g};

/// Settings' sections, as in the list at the page's left.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Section {
    General,
    Appearance,
    Themes,
    Accessibility,
    Terminal,
    Agents,
    Editor,
    Browser,
    Api,
    Notes,
    Database,
    Docker,
    Kubernetes,
    Terraform,
    Activity,
    Disk,
    Clipboard,
    Notifications,
    Shortcuts,
    About,
}

impl Section {
    /// In the page's order.
    pub const ALL: [Section; 20] = [
        Section::General,
        Section::Appearance,
        Section::Themes,
        Section::Accessibility,
        Section::Terminal,
        Section::Agents,
        Section::Editor,
        Section::Browser,
        Section::Api,
        Section::Notes,
        Section::Database,
        Section::Docker,
        Section::Kubernetes,
        Section::Terraform,
        Section::Activity,
        Section::Disk,
        Section::Clipboard,
        Section::Notifications,
        Section::Shortcuts,
        Section::About,
    ];

    /// Its name in the file's keys and in links: `general`, `api`.
    pub fn id(self) -> &'static str {
        match self {
            Section::General => "general",
            Section::Appearance => "appearance",
            Section::Themes => "themes",
            Section::Accessibility => "accessibility",
            Section::Terminal => "terminal",
            Section::Agents => "agents",
            Section::Editor => "editor",
            Section::Browser => "browser",
            Section::Api => "api",
            Section::Notes => "notes",
            Section::Database => "database",
            Section::Docker => "docker",
            Section::Kubernetes => "kubernetes",
            Section::Terraform => "terraform",
            Section::Activity => "activity",
            Section::Disk => "disk",
            Section::Clipboard => "clipboard",
            Section::Notifications => "notifications",
            Section::Shortcuts => "shortcuts",
            Section::About => "about",
        }
    }

    /// As the page's list says it.
    pub fn title(self) -> &'static str {
        match self {
            Section::General => "General",
            Section::Appearance => "Appearance",
            Section::Themes => "Themes",
            Section::Accessibility => "Accessibility",
            Section::Terminal => "Terminal",
            Section::Agents => "Agents",
            Section::Editor => "Editor",
            Section::Browser => "Browser",
            Section::Api => "API Client",
            Section::Notes => "Notes",
            Section::Database => "Database",
            Section::Docker => "Docker",
            Section::Kubernetes => "Kubernetes",
            Section::Terraform => "Terraform",
            Section::Activity => "Activity",
            Section::Disk => "Disk",
            Section::Clipboard => "Clipboard",
            Section::Notifications => "Notifications",
            Section::Shortcuts => "Keyboard Shortcuts",
            Section::About => "About",
        }
    }
}

/// One choice of a setting that picks among fixed values.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Choice {
    pub value: &'static str,
    pub label: &'static str,
    /// For an [`Kind::Order`]: the toggle that shows this one, if it can be hidden.
    pub toggle: Option<&'static str>,
}

/// Where a choice found at run time comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Source {
    MonospacedFonts,
    Themes,
}

/// What a setting is, and so how the page shows it and what the file may hold.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    Toggle,
    Choice(&'static [Choice]),
    /// A choice among values found at run time (installed fonts, themes).
    DynamicChoice(Source),
    Integer {
        min: i64,
        max: i64,
        step: i64,
        unit: &'static str,
    },
    Number {
        min: f64,
        max: f64,
        step: f64,
    },
    Text {
        placeholder: &'static str,
        monospaced: bool,
    },
    /// A colour, written `#rrggbb`; unset, the theme's.
    Color,
    /// One key with its modifiers, written as keybindings.json writes a key
    /// (`alt+space`): a system-wide hot key, so ⌘, ⌃ or ⌥ is in it.
    Shortcut,
    /// A file's path (an image), of these types.
    File(&'static [&'static str]),
    /// Lines of text, one item each (a list in the file).
    Lines {
        placeholder: &'static str,
    },
    /// The options in an order of the person's: a list of their values.
    /// Names it doesn't know are passed over, options it leaves out come
    /// last, so a file from another version still reads.
    Order(&'static [Choice]),
    /// A list of the person's own: paths, names. Empty is none.
    List {
        placeholder: &'static str,
    },
    /// Named entries, a context's own settings say, each holding some of
    /// `fields`. A field that doesn't fit is reported and left out; the rest
    /// of the entry, and the other entries, still apply.
    Entries {
        noun: &'static str,
        fields: &'static [Field],
    },
    /// Small objects, each holding some of the fields (text or choice), the
    /// required ones always: inside an entry only.
    Records(&'static [Field]),
}

/// One field of an entry or a record: its name in the file and what it holds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Field {
    pub name: &'static str,
    pub kind: Kind,
    pub help: Option<&'static str>,
    /// A record's field it must hold.
    pub required: bool,
}

/// One setting.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spec {
    pub key: &'static str,
    pub section: Section,
    pub group: &'static str,
    pub title: &'static str,
    pub help: Option<&'static str>,
    pub kind: Kind,
    /// The default as the file writes it (JSON); `None` is unset: for
    /// Ghostty's settings, the person's own Ghostty config decides.
    pub default: Option<&'static str>,
    /// The Ghostty option this sets, written to the overrides file when set.
    pub ghostty: Option<&'static str>,
    /// Greyed out unless this toggle is on.
    pub requires: Option<&'static str>,
    /// A security setting: what makes something production, writable, or an
    /// agent's to change. Any agent can write settings.json, so a change made
    /// there outside the page is held until the person confirms it.
    pub held: bool,
    /// The command `help`'s `%@` names: its title and its id, its key said as
    /// bound now, never written into the help.
    pub help_command: Option<(&'static str, &'static str)>,
    /// A list setting's only names: any other in the file is left out.
    pub allowed_items: Option<&'static [&'static str]>,
}

/// The setting of `key`.
pub fn spec(key: &str) -> Option<&'static Spec> {
    SPECS.iter().find(|spec| spec.key == key)
}

/// The security settings: changed outside the page, held.
pub fn held_keys() -> impl Iterator<Item = &'static str> {
    SPECS.iter().filter(|spec| spec.held).map(|spec| spec.key)
}

/// The settings of `section`, in the page's order.
pub fn in_section(section: Section) -> impl Iterator<Item = &'static Spec> {
    SPECS.iter().filter(move |spec| spec.section == section)
}

impl Spec {
    /// Its default, read.
    pub fn default_value(&self) -> Option<Value> {
        let json = serde_json::from_str(self.default?).ok()?;
        Value::from_json(&json)
    }

    /// Why `value` is not one this setting can hold; `None` when it is. In
    /// the words the Swift app says it.
    pub fn problem(&self, value: &Value) -> Option<String> {
        problem(self.key, &self.kind, value)
    }

    /// `value` with what doesn't fit left out, and why: an allow-listed
    /// list's other names, an entry's fields it doesn't know or can't use.
    /// A typo in one field must not drop a context's hand-set class with it;
    /// anything else comes back as it is.
    pub fn fitted(&self, value: Value) -> (Value, Vec<String>) {
        if let (Kind::List { .. }, Some(allowed), Some(items)) =
            (&self.kind, self.allowed_items, value.as_list())
        {
            let unknown: Vec<&String> =
                items.iter().filter(|it| !allowed.contains(&it.as_str())).collect();
            if unknown.is_empty() {
                return (value, Vec::new());
            }
            let problems = unknown
                .iter()
                .map(|name| {
                    format!(
                        "\"{}\": \"{name}\" isn't one of the names it takes; it is ignored.",
                        self.key
                    )
                })
                .collect();
            let kept = items.iter().filter(|it| allowed.contains(&it.as_str())).cloned().collect();
            return (Value::List(kept), problems);
        }
        let (Kind::Entries { fields, .. }, Some(entries)) = (&self.kind, value.as_entries()) else {
            return (value, Vec::new());
        };
        let mut kept = std::collections::BTreeMap::new();
        let mut problems = Vec::new();
        for (name, values) in entries {
            let mut taken = std::collections::BTreeMap::new();
            for (field, field_value) in values {
                let place = format!("\"{}\" › \"{name}\": \"{field}\"", self.key);
                let Some(spec) = fields.iter().find(|it| it.name == field.as_str()) else {
                    problems.push(format!(
                        "{place} isn't a field Overterm knows; it is left as it is."
                    ));
                    continue;
                };
                if let Some(problem) = problem(self.key, &spec.kind, field_value) {
                    problems.push(format!("{place} {problem}; it is left out."));
                    continue;
                }
                taken.insert(field.clone(), field_value.clone());
            }
            kept.insert(name.clone(), taken);
        }
        (Value::Entries(kept), problems)
    }
}

fn quoted_list(choices: &[Choice]) -> String {
    choices.iter().map(|choice| format!("\"{}\"", choice.value)).collect::<Vec<_>>().join(", ")
}

fn problem(key: &str, kind: &Kind, value: &Value) -> Option<String> {
    let said = |text: &str| Some(text.to_owned());
    match kind {
        Kind::Toggle => value.as_bool().is_none().then(|| "must be true or false".to_owned()),
        Kind::Choice(choices) => match value.as_str() {
            Some(text) if choices.iter().any(|choice| choice.value == text) => None,
            _ => Some(format!("must be one of {}", quoted_list(choices))),
        },
        Kind::DynamicChoice(_) | Kind::Text { .. } | Kind::File(_) => {
            let Some(text) = value.as_str() else { return said("must be a string") };
            // One that doesn't compile would silently mark nothing.
            if key == "terraform.productionPattern"
                && !text.is_empty()
                && regex::Regex::new(text).is_err()
            {
                return said("isn't a regular expression, so it marks nothing production");
            }
            None
        }
        Kind::Color => match value.as_str() {
            Some(text) if is_color(text) => None,
            _ => said("must be a colour like \"#1e90ff\""),
        },
        Kind::Shortcut => {
            let combo = value.as_str().and_then(KeyCombo::parse);
            match combo {
                Some(combo) if (combo.command || combo.control || combo.option) && combo.has_key_code() => {
                    keys::refuses_hot_key(&combo).then(|| {
                        "is a key every app needs (copy, paste, quit, switching apps…); pick another".to_owned()
                    })
                }
                _ => said("must be a key with cmd, ctrl or alt, like \"alt+space\""),
            }
        }
        Kind::Order(_) => value
            .as_list()
            .is_none()
            .then(|| "must be a list of names, like [\"files\", \"git\"]".to_owned()),
        Kind::Lines { .. } => value.as_list().is_none().then(|| {
            "must be a list of strings, like [\"~/Projects/prod-* = Red Alert\"]".to_owned()
        }),
        Kind::List { .. } => value
            .as_list()
            .is_none()
            .then(|| "must be a list of strings, like [\"a\", \"b\"]".to_owned()),
        Kind::Entries { noun, .. } => value
            .as_entries()
            .is_none()
            .then(|| format!("must be an object of {noun}s, like {{ \"name\": {{ … }} }}")),
        Kind::Records(fields) => records_problem(key, fields, value),
        Kind::Integer { min, max, .. } => match value {
            Value::Int(number) if (min..=max).contains(&number) => None,
            _ => Some(format!("must be a whole number from {min} to {max}")),
        },
        Kind::Number { min, max, .. } => match value.as_number() {
            Some(number) if (*min..=*max).contains(&number) => None,
            _ => Some(format!("must be a number from {} to {}", format_g(*min), format_g(*max))),
        },
    }
}

fn records_problem(key: &str, fields: &[Field], value: &Value) -> Option<String> {
    let Some(records) = value.as_records() else {
        let names: Vec<String> =
            fields.iter().map(|field| format!("\"{}\": …", field.name)).collect();
        return Some(format!("must be a list of objects, like [{{ {} }}]", names.join(", ")));
    };
    for (index, record) in records.iter().enumerate() {
        let item = format!("item {}", index + 1);
        if let Some(name) =
            record.keys().find(|name| !fields.iter().any(|field| field.name == name.as_str()))
        {
            let known: Vec<&str> = fields.iter().map(|field| field.name).collect();
            return Some(format!(
                "{item} has \"{name}\", which isn't a field Overterm knows ({})",
                known.join(", ")
            ));
        }
        for field in fields {
            let Some(text) = record.get(field.name) else {
                if field.required {
                    return Some(format!("{item} has no \"{}\"", field.name));
                }
                continue;
            };
            if field.required && text.trim().is_empty() {
                return Some(format!("{item}'s \"{}\" is empty", field.name));
            }
            if let Some(problem) = problem(key, &field.kind, &Value::String(text.clone())) {
                return Some(format!("{item}'s \"{}\" {problem}", field.name));
            }
        }
    }
    None
}

/// `#rrggbb`, or the six digits alone, space around them allowed.
pub fn is_color(text: &str) -> bool {
    let hex = crate::trim_spaces(text);
    let hex = hex.strip_prefix('#').unwrap_or(hex);
    hex.chars().count() == 6 && u32::from_str_radix(hex, 16).is_ok()
}

#[cfg(test)]
mod tests;
