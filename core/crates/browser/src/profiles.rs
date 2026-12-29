//! Browser profiles (Swift's `BrowserProfile`, `BrowserProfiles`), as
//! Chrome's: each its own cookies, sign-ins, storage and history. Default
//! always exists and keeps the store every page had before profiles came;
//! the others are each a store of their own UUID, kept with name and colour
//! in `browser.profiles`' entries — `{ "<uuid>": { "name": "Work", "color":
//! "blue" } }`. While Default is the only one, no profile shows. Pure.

use serde_json::{Map, Value, json};

pub const DEFAULT_ID: &str = "default";
pub const KEY: &str = "browser.profiles";
/// `browser.agentProfile`'s "the tab's".
pub const AGENT_FOLLOWS_TAB: &str = "tab";

/// The colours a profile can be: its dot and its pages' mark.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Color {
    Blue,
    Green,
    Orange,
    Purple,
    Pink,
    Red,
    Yellow,
    Teal,
    Gray,
}

impl Color {
    pub const ALL: [Color; 9] = [
        Color::Blue,
        Color::Green,
        Color::Orange,
        Color::Purple,
        Color::Pink,
        Color::Red,
        Color::Yellow,
        Color::Teal,
        Color::Gray,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Color::Blue => "blue",
            Color::Green => "green",
            Color::Orange => "orange",
            Color::Purple => "purple",
            Color::Pink => "pink",
            Color::Red => "red",
            Color::Yellow => "yellow",
            Color::Teal => "teal",
            Color::Gray => "gray",
        }
    }

    pub fn from_name(name: &str) -> Option<Color> {
        Color::ALL.into_iter().find(|it| it.name() == name)
    }

    pub fn label(self) -> String {
        let name = self.name();
        format!("{}{}", name[..1].to_uppercase(), &name[1..])
    }

    /// sRGB, 0…1.
    pub fn rgb(self) -> (f64, f64, f64) {
        match self {
            Color::Blue => (0.25, 0.52, 0.96),
            Color::Green => (0.30, 0.74, 0.39),
            Color::Orange => (0.98, 0.58, 0.20),
            Color::Purple => (0.63, 0.42, 0.90),
            Color::Pink => (0.94, 0.40, 0.66),
            Color::Red => (0.92, 0.30, 0.28),
            Color::Yellow => (0.96, 0.80, 0.22),
            Color::Teal => (0.22, 0.72, 0.76),
            Color::Gray => (0.55, 0.57, 0.60),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Profile {
    /// [`DEFAULT_ID`], or a UUID's string, upper case.
    pub id: String,
    pub name: String,
    pub color: Color,
}

impl Profile {
    pub fn default_profile() -> Profile {
        Profile { id: DEFAULT_ID.into(), name: "Default".into(), color: Color::Gray }
    }

    pub fn is_default(&self) -> bool {
        self.id == DEFAULT_ID
    }

    /// Its store's identifier; none for Default, which keeps the app's, and
    /// for the zero UUID, which WebKit refuses with an exception.
    pub fn store(&self) -> Option<&str> {
        if self.id.bytes().all(|it| it == b'0' || it == b'-') {
            return None;
        }
        (!self.is_default() && is_uuid(&self.id)).then_some(self.id.as_str())
    }
}

/// `UUID(uuidString:)`: 8-4-4-4-12 hexadecimal digits, either case.
pub fn is_uuid(text: &str) -> bool {
    let parts: Vec<&str> = text.split('-').collect();
    parts.len() == 5
        && parts.iter().zip([8, 4, 4, 4, 12]).all(|(part, length)| {
            part.len() == length && part.bytes().all(|it| it.is_ascii_hexdigit())
        })
}

/// The list from `browser.profiles`' entries: Default first, the rest by
/// name. An entry whose key isn't a UUID, or without a name, is passed over.
pub fn list(entries: &Value) -> Vec<Profile> {
    let mut others: Vec<Profile> = entries
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(id, fields)| {
            let name = fields.get("name")?.as_str()?.trim();
            if !is_uuid(id) || name.is_empty() {
                return None;
            }
            let color = fields.get("color").and_then(Value::as_str).and_then(Color::from_name);
            Some(Profile {
                id: id.to_uppercase(),
                name: name.to_owned(),
                color: color.unwrap_or(Color::Blue),
            })
        })
        .collect();
    others.sort_by(|a, b| (a.name.to_lowercase(), &a.id).cmp(&(b.name.to_lowercase(), &b.id)));
    std::iter::once(Profile::default_profile()).chain(others).collect()
}

/// Whether any profile shows: only with two or more.
pub fn shows_profiles(list: &[Profile]) -> bool {
    list.len() > 1
}

/// `id` if it is one of `list`'s, else Default.
pub fn resolve(id: Option<&str>, list: &[Profile]) -> String {
    match id {
        Some(id) if list.iter().any(|it| it.id == id) => id.to_owned(),
        _ => DEFAULT_ID.to_owned(),
    }
}

pub fn profile(id: Option<&str>, list: &[Profile]) -> Profile {
    let id = resolve(id, list);
    list.iter().find(|it| it.id == id).cloned().unwrap_or_else(Profile::default_profile)
}

/// A new profile added under `id` (a fresh UUID's string): the entries
/// with it. Its name trimmed; one already used gets " 2", " 3"…
pub fn adding(name: &str, color: Color, entries: &Value, id: &str) -> Value {
    let taken: Vec<String> = list(entries).iter().map(|it| it.name.to_lowercase()).collect();
    let base = match name.trim() {
        "" => "Profile",
        it => it,
    };
    let mut chosen = base.to_owned();
    let mut number = 2;
    while taken.contains(&chosen.to_lowercase()) {
        chosen = format!("{base} {number}");
        number += 1;
    }
    let mut out = entries.as_object().cloned().unwrap_or_default();
    out.insert(id.to_owned(), json!({"name": chosen, "color": color.name()}));
    Value::Object(out)
}

/// Renamed or recoloured; Default isn't an entry and stays as it is.
pub fn updating(id: &str, name: Option<&str>, color: Option<Color>, entries: &Value) -> Value {
    let mut out = entries.as_object().cloned().unwrap_or_default();
    let Some(key) = out.keys().find(|it| it.eq_ignore_ascii_case(id)).cloned() else {
        return entries.clone();
    };
    if let Some(Value::Object(fields)) = out.get_mut(&key) {
        if let Some(name) = name.map(str::trim).filter(|it| !it.is_empty()) {
            fields.insert("name".into(), json!(name));
        }
        if let Some(color) = color {
            fields.insert("color".into(), json!(color.name()));
        }
    }
    Value::Object(out)
}

/// Without `id`; Default can't go.
pub fn removing(id: &str, entries: &Value) -> Value {
    let out: Map<String, Value> = entries
        .as_object()
        .into_iter()
        .flatten()
        .filter(|(key, _)| !key.eq_ignore_ascii_case(id))
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect();
    Value::Object(out)
}

/// Whether something kept under `profile` (none: Default's) shows under
/// `filter` (none: every profile's).
pub fn matches(profile: Option<&str>, filter: Option<&str>) -> bool {
    filter.is_none_or(|filter| profile.unwrap_or(DEFAULT_ID) == filter)
}

/// `browser.agentProfile`: "tab" — the tab's showing page's, else the one
/// new pages open in — or a profile's id, confining agents to it.
pub fn agent_profile(
    setting: &str,
    showing: Option<&str>,
    new_pages: &str,
    list: &[Profile],
) -> String {
    if setting != AGENT_FOLLOWS_TAB && list.iter().any(|it| it.id == setting) {
        return setting.to_owned();
    }
    resolve(Some(showing.unwrap_or(new_pages)), list)
}

/// The question a deletion asks first: its title and its detail.
pub fn delete_question(profile: &Profile, open_pages: usize) -> (String, String) {
    let pages = match open_pages {
        0 => String::new(),
        1 => " Its open page closes.".to_owned(),
        n => format!(" Its {n} open pages close."),
    };
    (
        format!("Delete the profile “{}”?", profile.name),
        format!(
            "Its cookies, sign-ins, saved passwords, storage, history, saved addresses and recently closed pages are removed for good.{pages} It can't be undone."
        ),
    )
}
