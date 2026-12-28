//! What the agents' tools say of a page's dialogs, cookies and stored values,
//! and what `browser_evaluate` masks (Swift's `BrowserAgentTools`, Stage 9):
//! pure, so every rule is checked against Swift's answers.

use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use crate::agent::is_secret_field;
use crate::url::Url;

/// Storage: the most keys read a kind, and a value's length shown.
pub const STORAGE_KEYS: usize = 200;
pub const STORAGE_VALUE_SHOWN: usize = 500;
/// A value shorter than this isn't looked for in a tool's answer: "1" or
/// "en" would mask every digit and word.
pub const SHORTEST_MASKED_VALUE: usize = 6;

/// The tools whose script a page paused on a dialog can't run: they say the
/// dialog instead.
pub const PAUSED_BY_DIALOG: [&str; 13] = [
    "browser_navigate",
    "browser_snapshot",
    "browser_click",
    "browser_type",
    "browser_evaluate",
    "browser_back",
    "browser_reload",
    "browser_scroll",
    "browser_hover",
    "browser_press",
    "browser_select",
    "browser_storage",
    "browser_storage_set",
];

fn cut(text: &str, most: usize) -> String {
    text.chars().take(most).collect()
}

// Dialogs.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DialogKind {
    Alert,
    Confirm,
    Prompt,
    /// One of the questions only the person answers (a password, a file
    /// chooser…): its message is what the agent is told.
    PersonOnly,
}

impl DialogKind {
    pub fn name(self) -> &'static str {
        match self {
            DialogKind::Alert => "alert",
            DialogKind::Confirm => "confirm",
            DialogKind::Prompt => "prompt",
            DialogKind::PersonOnly => "personOnly",
        }
    }
}

/// A JavaScript dialog the page waits on.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Dialog {
    pub kind: DialogKind,
    pub message: String,
    pub default_text: Option<String>,
    /// Who asks: the asking frame's host.
    pub host: String,
}

impl Dialog {
    pub fn new(kind: DialogKind, message: &str, default_text: Option<&str>, host: &str) -> Dialog {
        Dialog {
            kind,
            message: cut(message, 1000),
            default_text: default_text.map(|it| cut(it, 500)),
            host: host.to_owned(),
        }
    }

    /// What an agent reads of it.
    pub fn described(&self) -> String {
        let who = if self.host.is_empty() {
            "The page".to_owned()
        } else {
            format!("The page ({})", self.host)
        };
        let message = &self.message;
        match self.kind {
            DialogKind::Alert => format!(
                "{who} shows an alert: “{message}”. Answer it with browser_dialog accept: true."
            ),
            DialogKind::Confirm => format!(
                "{who} asks to confirm: “{message}”. Answer it with browser_dialog accept: true (OK) or false (Cancel)."
            ),
            DialogKind::Prompt => {
                let default = match self.default_text.as_deref() {
                    Some(it) if !it.is_empty() => format!(" (default “{it}”)"),
                    _ => String::new(),
                };
                format!(
                    "{who} asks with a prompt: “{message}”{default}. Answer it with browser_dialog accept: true and text, or accept: false."
                )
            }
            DialogKind::PersonOnly => message.clone(),
        }
    }

    /// What any other tool says while it is open: the page's script is paused on it.
    pub fn blocking(&self) -> String {
        if self.kind == DialogKind::PersonOnly {
            self.message.clone()
        } else {
            format!("The page is paused on a dialog. {}", self.described())
        }
    }
}

// Cookies.

/// A cookie as an agent reads it: everything but its value.
#[derive(Clone, Debug, PartialEq)]
pub struct Cookie {
    pub name: String,
    pub domain: String,
    pub path: String,
    pub secure: bool,
    pub http_only: bool,
    pub same_site: Option<String>,
    /// Seconds since 1970; none for a session cookie.
    pub expires: Option<f64>,
}

/// Whether a cookie goes with `url`'s requests: its domain and path.
pub fn cookie_applies(cookie: &Cookie, url: &Url) -> bool {
    let Some(host) = url.host().map(|it| it.to_lowercase()) else { return false };
    let mut domain = cookie.domain.to_lowercase();
    let wide = domain.starts_with('.');
    if wide {
        domain.remove(0);
    }
    let under = host.ends_with(&format!(".{domain}"));
    if !(host == domain || (wide || !domain.is_empty()) && under) {
        return false;
    }
    let path = url.path();
    let path = if path.is_empty() { "/".to_owned() } else { path };
    let wanted = &cookie.path;
    wanted.is_empty()
        || wanted == "/"
        || path == *wanted
        || path.starts_with(&if wanted.ends_with('/') {
            wanted.clone()
        } else {
            format!("{wanted}/")
        })
}

/// A time as ISO 8601 says it, in UTC to the second.
pub fn iso8601(seconds: f64) -> String {
    let whole = seconds.floor() as i64;
    let (days, of_day) = (whole.div_euclid(86_400), whole.rem_euclid(86_400));
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let of_era = z - era * 146_097;
    let year_of_era = (of_era - of_era / 1460 + of_era / 36_524 - of_era / 146_096) / 365;
    let of_year = of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * of_year + 2) / 153;
    let day = of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 { month_index + 3 } else { month_index - 9 };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    format!(
        "{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z",
        of_day / 3600,
        of_day % 3600 / 60,
        of_day % 60
    )
}

/// `browser_cookies`' answer: names, domains, flags, expiry; never a value;
/// HttpOnly ones counted, not listed.
pub fn cookies_text(cookies: &[Cookie], page: &str, now: f64) -> String {
    let mut readable: Vec<&Cookie> = cookies.iter().filter(|it| !it.http_only).collect();
    readable.sort_by(|a, b| (&a.domain, &a.name).cmp(&(&b.domain, &b.name)));
    let hidden = cookies.len() - readable.len();
    let mut out = format!("Cookies sent to {page}: {}", readable.len());
    if hidden > 0 {
        out.push_str(&format!(", and {hidden} HttpOnly not listed"));
    }
    out.push_str(". Values are never shown.");
    for cookie in readable.iter().take(200) {
        let mut flags = Vec::new();
        if cookie.secure {
            flags.push("Secure".to_owned());
        }
        if let Some(same) = cookie.same_site.as_deref().filter(|it| !it.is_empty()) {
            flags.push(format!("SameSite={same}"));
        }
        match cookie.expires {
            Some(at) if at < now => flags.push("expired".to_owned()),
            Some(at) => flags.push(format!("expires {}", iso8601(at))),
            None => flags.push("session".to_owned()),
        }
        out.push_str(&format!(
            "\n- {} — {}{} · {}",
            cookie.name,
            cookie.domain,
            cookie.path,
            flags.join(" · ")
        ));
    }
    if readable.len() > 200 {
        out.push_str(&format!("\n… {} more", readable.len() - 200));
    }
    if hidden > 0 {
        out.push_str("\nHttpOnly cookies are the server's: no tool reads them.");
    }
    out
}

// Storage.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StorageKind {
    Local,
    Session,
}

impl StorageKind {
    pub fn from_word(word: &str) -> Option<StorageKind> {
        match word {
            "local" => Some(StorageKind::Local),
            "session" => Some(StorageKind::Session),
            _ => None,
        }
    }

    pub fn word(self) -> &'static str {
        match self {
            StorageKind::Local => "local",
            StorageKind::Session => "session",
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            StorageKind::Local => "localStorage",
            StorageKind::Session => "sessionStorage",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StorageItem {
    pub key: String,
    /// None when values weren't read.
    pub value: Option<String>,
    /// The value's length in characters.
    pub length: usize,
}

/// One storage of a page's origin as the page's script read it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Storage {
    pub kind: StorageKind,
    pub items: Vec<StorageItem>,
    /// How many keys it holds (more than `items` past the bound).
    pub count: usize,
    /// Why it couldn't be read (a sandboxed frame, storage off).
    pub error: Option<String>,
}

/// A stored key whose name says its value is secret.
pub fn is_secret_key(key: &str) -> bool {
    overterm_masking::names::is_secret(key) || is_secret_field(key)
}

/// A value as an agent reads it: masked whole where its key says it is
/// secret, credentials in it masked, cut to [`STORAGE_VALUE_SHOWN`].
pub fn shown_value(key: &str, value: &str) -> String {
    if is_secret_key(key) {
        return overterm_masking::names::mask(value);
    }
    let scrubbed = overterm_masking::names::mask_urls(&overterm_masking::scrub(value));
    let count = scrubbed.chars().count();
    if count > STORAGE_VALUE_SHOWN {
        format!("{}… ({count} characters)", cut(&scrubbed, STORAGE_VALUE_SHOWN))
    } else {
        scrubbed
    }
}

/// `browser_storage`'s answer: each storage's keys and sizes; values masked
/// by [`shown_value`] when they were read.
pub fn storage_text(
    storages: &[Storage],
    origin: &str,
    values_read: bool,
    only: Option<&str>,
) -> String {
    let mut out = format!(
        "Storage of {origin}{}.",
        if values_read { "" } else { " — keys only; values: true reads the values (asked)" }
    );
    for storage in storages {
        let name = storage.kind.name();
        if let Some(error) = &storage.error {
            out.push_str(&format!("\n\n{name}: couldn't be read ({error})."));
            continue;
        }
        let items: Vec<&StorageItem> = match only {
            Some(wanted) => storage.items.iter().filter(|it| it.key == wanted).collect(),
            None => storage.items.iter().collect(),
        };
        let head = match only {
            None => format!("{} keys", storage.count),
            Some(key) if items.is_empty() => format!("no key “{key}”"),
            Some(_) => String::new(),
        };
        out.push_str(&format!("\n\n{name}: {head}"));
        for item in items {
            out.push_str(&format!("\n- {} ({} characters)", item.key, item.length));
            if values_read && let Some(value) = &item.value {
                out.push_str(&format!(": {}", shown_value(&item.key, value)));
            }
        }
        if only.is_none() && storage.count > storage.items.len() {
            out.push_str(&format!("\n… {} more keys", storage.count - storage.items.len()));
        }
    }
    out
}

/// A question for the person, as a confirmation sheet asks it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Confirmation {
    pub title: String,
    pub scope: String,
    pub production: bool,
    pub detail: String,
    pub button: String,
    pub cancel: String,
    pub destroys: bool,
}

/// The question before an agent reads an origin's storage values.
pub fn read_question(origin: &str, doing: &str, production: bool) -> Confirmation {
    let again = if production {
        " This tab is pinned to production: asked every time.".to_owned()
    } else {
        format!(" Allowed, it isn't asked again for {origin} until Overterm quits.")
    };
    Confirmation {
        title: "Let the agent read this site's stored values?".to_owned(),
        scope: origin.to_owned(),
        production,
        detail: format!(
            "It wants to {doing} on {origin}. localStorage and sessionStorage often hold sign-in tokens; values whose key looks secret, and token-shaped text, are masked.{again}"
        ),
        button: "Allow Reading".to_owned(),
        cancel: "Don't Allow".to_owned(),
        destroys: false,
    }
}

/// The question before an agent's storage write: every time.
pub fn write_question(
    origin: &str,
    kind: StorageKind,
    key: &str,
    value: Option<&str>,
    production: bool,
) -> Confirmation {
    let name = kind.name();
    let (title, detail, button) = match value {
        None => (
            "Let the agent remove a stored key?",
            format!("It wants to remove “{key}” from {name} on {origin}."),
            "Remove",
        ),
        Some(value) => {
            let shown = overterm_masking::tokens::mask_tokens(&shown_value(key, value)).0;
            (
                "Let the agent change a stored value?",
                format!("It wants to set “{key}” in {name} on {origin} to “{shown}”."),
                "Set Value",
            )
        }
    };
    Confirmation {
        title: title.to_owned(),
        scope: origin.to_owned(),
        production,
        detail,
        button: button.to_owned(),
        cancel: "Cancel".to_owned(),
        destroys: value.is_none(),
    }
}

pub fn storage_declined(origin: &str) -> String {
    format!(
        "The person didn't allow reading the stored values of {origin} this session: nothing was read. Keys stay readable with browser_storage."
    )
}

// browser_evaluate and stored data.

/// Whether a script names what holds cookies or stored values: such a
/// `browser_evaluate` is asked as reading the origin's storage is.
pub fn touches_storage(script: &str) -> bool {
    static NAMES: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(cookie|cookieStore|localStorage|sessionStorage|indexedDB|caches|webkitStorageInfo)\b|\bStorage\.prototype")
            .expect("a pattern")
    });
    NAMES.is_match(script)
}

/// A value as JSON.stringify writes it inside quotes.
fn json_escaped(value: &str) -> String {
    let text = Value::String(value.to_owned()).to_string();
    text[1..text.len() - 1].to_owned()
}

/// `text` with each of `values` found in it masked whole, longest first, so
/// a value inside another goes with it; and how many were masked.
pub fn masking(text: &str, values: &[String]) -> (String, usize) {
    let mut candidates: Vec<&String> =
        values.iter().filter(|it| it.chars().count() >= SHORTEST_MASKED_VALUE).collect();
    candidates.sort();
    candidates.dedup();
    candidates.sort_by_key(|it| std::cmp::Reverse(it.chars().count()));
    let mut out = text.to_owned();
    let mut count = 0;
    for value in candidates {
        for form in [value.clone(), json_escaped(value)] {
            if out.contains(&form) {
                count += out.matches(&form).count();
                out = out.replace(&form, &overterm_masking::names::mask(value));
            }
        }
    }
    (out, count)
}

/// Said under an evaluate's value when something was masked in it.
pub fn masked_note(count: usize) -> String {
    format!(
        "\n\n({count} cookie or stored value{} masked: cookie values never reach agents; stored values only once browser_storage's question is allowed.)",
        if count == 1 { "" } else { "s" }
    )
}

/// An origin as the gate keys it: scheme, host and port.
pub fn origin(url: Option<&Url>) -> Option<String> {
    let url = url?;
    let scheme = url.scheme_lowercased()?;
    if !matches!(scheme.as_str(), "http" | "https") {
        return None;
    }
    let host = url.host()?.to_lowercase();
    let port = url.port().map(|it| format!(":{it}")).unwrap_or_default();
    Some(format!("{scheme}://{host}{port}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_time_as_iso_8601() {
        assert_eq!(iso8601(0.0), "1970-01-01T00:00:00Z");
        assert_eq!(iso8601(1_798_416_000.5), "2026-12-28T00:00:00Z");
    }
}
