//! What Device ▸ changes on the device itself (Swift's `SimulatorSetting`),
//! each one documented `simctl` line on the shown device; what `simctl ui`
//! reports; and what a person typed, checked before it becomes an argument.
//! Nothing here runs anything.

use std::time::Duration;

use crate::text;

#[derive(Clone, Debug, PartialEq)]
pub enum Setting {
    Appearance {
        dark: bool,
    },
    ContentSize(ContentSize),
    IncreaseContrast(bool),
    /// The tidy set a screenshot wants: 9:41, full bars, a full battery.
    StatusBarOverride,
    StatusBarClear,
    /// A `.apns` payload's path; the bundle only where the file names none.
    Push {
        file: String,
        bundle: Option<String>,
    },
    Location {
        latitude: f64,
        longitude: f64,
    },
    LocationClear,
    Privacy {
        action: PrivacyAction,
        service: PrivacyService,
        bundle: Option<String>,
    },
    Shutdown,
    Erase,
}

/// `simctl ui <device> content_size`'s categories, smallest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ContentSize {
    ExtraSmall,
    Small,
    Medium,
    Large,
    ExtraLarge,
    ExtraExtraLarge,
    ExtraExtraExtraLarge,
    AccessibilityMedium,
    AccessibilityLarge,
    AccessibilityExtraLarge,
    AccessibilityExtraExtraLarge,
    AccessibilityExtraExtraExtraLarge,
}

impl ContentSize {
    pub const ALL: [ContentSize; 12] = [
        ContentSize::ExtraSmall,
        ContentSize::Small,
        ContentSize::Medium,
        ContentSize::Large,
        ContentSize::ExtraLarge,
        ContentSize::ExtraExtraLarge,
        ContentSize::ExtraExtraExtraLarge,
        ContentSize::AccessibilityMedium,
        ContentSize::AccessibilityLarge,
        ContentSize::AccessibilityExtraLarge,
        ContentSize::AccessibilityExtraExtraLarge,
        ContentSize::AccessibilityExtraExtraExtraLarge,
    ];

    /// As `simctl` writes it.
    pub fn raw(self) -> &'static str {
        match self {
            ContentSize::ExtraSmall => "extra-small",
            ContentSize::Small => "small",
            ContentSize::Medium => "medium",
            ContentSize::Large => "large",
            ContentSize::ExtraLarge => "extra-large",
            ContentSize::ExtraExtraLarge => "extra-extra-large",
            ContentSize::ExtraExtraExtraLarge => "extra-extra-extra-large",
            ContentSize::AccessibilityMedium => "accessibility-medium",
            ContentSize::AccessibilityLarge => "accessibility-large",
            ContentSize::AccessibilityExtraLarge => "accessibility-extra-large",
            ContentSize::AccessibilityExtraExtraLarge => "accessibility-extra-extra-large",
            ContentSize::AccessibilityExtraExtraExtraLarge => {
                "accessibility-extra-extra-extra-large"
            }
        }
    }

    pub fn from_raw(raw: &str) -> Option<ContentSize> {
        ContentSize::ALL.into_iter().find(|it| it.raw() == raw)
    }

    /// "Extra Large", "Accessibility Medium" — and iOS's default said.
    pub fn title(self) -> String {
        let words: Vec<String> = self.raw().split('-').map(capitalized).collect();
        let words = words.join(" ");
        if self == ContentSize::Large { format!("{words} (the default)") } else { words }
    }
}

fn capitalized(word: &str) -> String {
    let mut chars = word.chars();
    chars.next().map(|first| first.to_uppercase().chain(chars).collect()).unwrap_or_default()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrivacyAction {
    Grant,
    Revoke,
    Reset,
}

impl PrivacyAction {
    pub const ALL: [PrivacyAction; 3] =
        [PrivacyAction::Grant, PrivacyAction::Revoke, PrivacyAction::Reset];

    pub fn raw(self) -> &'static str {
        match self {
            PrivacyAction::Grant => "grant",
            PrivacyAction::Revoke => "revoke",
            PrivacyAction::Reset => "reset",
        }
    }

    pub fn from_raw(raw: &str) -> Option<PrivacyAction> {
        PrivacyAction::ALL.into_iter().find(|it| it.raw() == raw)
    }

    pub fn title(self) -> String {
        capitalized(self.raw())
    }

    /// `grant` and `revoke` need an app; `reset` takes one or every app.
    pub fn needs_bundle(self) -> bool {
        self != PrivacyAction::Reset
    }
}

/// `simctl privacy`'s services, in its help's order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PrivacyService {
    All,
    Calendar,
    ContactsLimited,
    Contacts,
    Location,
    LocationAlways,
    PhotosAdd,
    Photos,
    MediaLibrary,
    Microphone,
    Motion,
    Reminders,
    Siri,
}

impl PrivacyService {
    pub const ALL: [PrivacyService; 13] = [
        PrivacyService::All,
        PrivacyService::Calendar,
        PrivacyService::ContactsLimited,
        PrivacyService::Contacts,
        PrivacyService::Location,
        PrivacyService::LocationAlways,
        PrivacyService::PhotosAdd,
        PrivacyService::Photos,
        PrivacyService::MediaLibrary,
        PrivacyService::Microphone,
        PrivacyService::Motion,
        PrivacyService::Reminders,
        PrivacyService::Siri,
    ];

    pub fn raw(self) -> &'static str {
        match self {
            PrivacyService::All => "all",
            PrivacyService::Calendar => "calendar",
            PrivacyService::ContactsLimited => "contacts-limited",
            PrivacyService::Contacts => "contacts",
            PrivacyService::Location => "location",
            PrivacyService::LocationAlways => "location-always",
            PrivacyService::PhotosAdd => "photos-add",
            PrivacyService::Photos => "photos",
            PrivacyService::MediaLibrary => "media-library",
            PrivacyService::Microphone => "microphone",
            PrivacyService::Motion => "motion",
            PrivacyService::Reminders => "reminders",
            PrivacyService::Siri => "siri",
        }
    }

    pub fn from_raw(raw: &str) -> Option<PrivacyService> {
        PrivacyService::ALL.into_iter().find(|it| it.raw() == raw)
    }
}

/// The status bar Override sets, as `status_bar override`'s flags.
pub const TIDY_STATUS_BAR: [&str; 16] = [
    "--time",
    "9:41",
    "--dataNetwork",
    "wifi",
    "--wifiMode",
    "active",
    "--wifiBars",
    "3",
    "--cellularMode",
    "active",
    "--cellularBars",
    "4",
    "--batteryState",
    "charged",
    "--batteryLevel",
    "100",
];

impl Setting {
    /// `simctl`'s arguments for it on `udid`.
    pub fn arguments(&self, udid: &str) -> Vec<String> {
        let mut words: Vec<String> = vec!["simctl".into()];
        let mut push = |more: &[&str]| words.extend(more.iter().map(|it| (*it).to_owned()));
        match self {
            Setting::Appearance { dark } => {
                push(&["ui", udid, "appearance", if *dark { "dark" } else { "light" }]);
            }
            Setting::ContentSize(size) => push(&["ui", udid, "content_size", size.raw()]),
            Setting::IncreaseContrast(on) => {
                push(&["ui", udid, "increase_contrast", if *on { "enabled" } else { "disabled" }]);
            }
            Setting::StatusBarOverride => {
                push(&["status_bar", udid, "override"]);
                push(&TIDY_STATUS_BAR);
            }
            Setting::StatusBarClear => push(&["status_bar", udid, "clear"]),
            Setting::Push { file, bundle } => {
                push(&["push", udid]);
                if let Some(bundle) = bundle {
                    push(&[bundle]);
                }
                push(&[file]);
            }
            Setting::Location { latitude, longitude } => {
                let at = format!("{},{}", degrees(*latitude), degrees(*longitude));
                push(&["location", udid, "set", &at]);
            }
            Setting::LocationClear => push(&["location", udid, "clear"]),
            Setting::Privacy { action, service, bundle } => {
                push(&["privacy", udid, action.raw(), service.raw()]);
                if let Some(bundle) = bundle {
                    push(&[bundle]);
                }
            }
            Setting::Shutdown => push(&["shutdown", udid]),
            Setting::Erase => push(&["erase", udid]),
        }
        words
    }

    /// What the note line says once `simctl` did it, on the device named.
    pub fn done(&self, name: &str) -> String {
        match self {
            Setting::Appearance { dark } => {
                format!("{name}: {} appearance", if *dark { "dark" } else { "light" })
            }
            Setting::ContentSize(size) => format!("{name}: content size {}", size.raw()),
            Setting::IncreaseContrast(on) => {
                format!("{name}: Increase Contrast {}", if *on { "on" } else { "off" })
            }
            Setting::StatusBarOverride => {
                format!("{name}: status bar overridden — 9:41, full bars, full battery")
            }
            Setting::StatusBarClear => format!("{name}: status bar overrides cleared"),
            Setting::Push { file, .. } => format!("{name}: pushed {}", last_component(file)),
            Setting::Location { latitude, longitude } => {
                format!("{name}: location set to {}, {}", degrees(*latitude), degrees(*longitude))
            }
            Setting::LocationClear => format!("{name}: simulated location cleared"),
            Setting::Privacy { action, service, bundle } => format!(
                "{name}: {} {} — {}",
                action.raw(),
                service.raw(),
                bundle.as_deref().unwrap_or("every app")
            ),
            Setting::Shutdown => format!("{name} shut down"),
            Setting::Erase => format!("{name} erased"),
        }
    }

    /// What the note line says when `simctl` refused it, before its words.
    pub fn failure(&self) -> String {
        match self {
            Setting::Appearance { .. } => "Couldn't change the appearance".to_owned(),
            Setting::ContentSize(_) => "Couldn't change the content size".to_owned(),
            Setting::IncreaseContrast(_) => "Couldn't change Increase Contrast".to_owned(),
            Setting::StatusBarOverride => "Couldn't override the status bar".to_owned(),
            Setting::StatusBarClear => "Couldn't clear the status bar".to_owned(),
            Setting::Push { file, .. } => format!("Couldn't push {}", last_component(file)),
            Setting::Location { .. } => "Couldn't set the location".to_owned(),
            Setting::LocationClear => "Couldn't clear the location".to_owned(),
            Setting::Privacy { action, service, .. } => {
                format!("Couldn't {} {}", action.raw(), service.raw())
            }
            Setting::Shutdown => "Couldn't shut down".to_owned(),
            Setting::Erase => "Couldn't erase".to_owned(),
        }
    }

    /// How long `simctl` gets before it is stopped.
    pub fn timeout(&self) -> Duration {
        Duration::from_secs(match self {
            Setting::Erase => 120,
            Setting::Shutdown => 60,
            _ => 20,
        })
    }

    /// Erase takes a device that is shut down — `simctl` refuses a booted
    /// one — and everything else one that is booted.
    pub fn needs_booted(&self) -> bool {
        *self != Setting::Erase
    }

    /// The device list is worth reading again after it.
    pub fn changes_devices(&self) -> bool {
        matches!(self, Setting::Shutdown | Setting::Erase)
    }

    /// One of `simctl ui`'s values changed: the menu's ticks are read again.
    pub fn changes_ui(&self) -> bool {
        matches!(
            self,
            Setting::Appearance { .. } | Setting::ContentSize(_) | Setting::IncreaseContrast(_)
        )
    }
}

/// `NSString.lastPathComponent` of a path as written.
fn last_component(path: &str) -> String {
    let trimmed = path.trim_end_matches('/');
    if trimmed.is_empty() {
        return if path.is_empty() { String::new() } else { "/".to_owned() };
    }
    trimmed.rsplit('/').next().unwrap_or(trimmed).to_owned()
}

/// The three values `simctl ui <device> <option>` prints with no argument.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reading {
    Appearance,
    ContentSize,
    IncreaseContrast,
}

impl Reading {
    pub const ALL: [Reading; 3] =
        [Reading::Appearance, Reading::ContentSize, Reading::IncreaseContrast];

    pub fn raw(self) -> &'static str {
        match self {
            Reading::Appearance => "appearance",
            Reading::ContentSize => "content_size",
            Reading::IncreaseContrast => "increase_contrast",
        }
    }

    pub fn arguments(self, udid: &str) -> Vec<String> {
        ["simctl", "ui", udid, self.raw()].iter().map(|it| (*it).to_owned()).collect()
    }

    /// How long a reading may take.
    pub const TIMEOUT: Duration = Duration::from_secs(10);
}

/// What the menu ticks: each as `simctl` printed it, none when unread —
/// "unknown" and "unsupported" tick nothing either.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct UiState {
    pub appearance: Option<String>,
    pub content_size: Option<String>,
    pub increase_contrast: Option<String>,
}

impl UiState {
    pub fn is_dark(&self) -> Option<bool> {
        match self.appearance.as_deref() {
            Some("dark") => Some(true),
            Some("light") => Some(false),
            _ => None,
        }
    }

    pub fn size(&self) -> Option<ContentSize> {
        self.content_size.as_deref().and_then(ContentSize::from_raw)
    }

    pub fn contrast(&self) -> Option<bool> {
        match self.increase_contrast.as_deref() {
            Some("enabled") => Some(true),
            Some("disabled") => Some(false),
            _ => None,
        }
    }

    /// What `simctl` printed for `reading`, none when it said nothing.
    pub fn set(&mut self, reading: Reading, printed: Option<&str>) {
        let value = printed.and_then(value);
        match reading {
            Reading::Appearance => self.appearance = value,
            Reading::ContentSize => self.content_size = value,
            Reading::IncreaseContrast => self.increase_contrast = value,
        }
    }
}

/// One word off `simctl ui`'s output: its first line, none for nothing or for
/// what isn't a single word.
pub fn value(printed: &str) -> Option<String> {
    let line = first_line(printed);
    (!line.is_empty() && !line.contains(' ') && text::count(&line) <= 60).then_some(line)
}

/// The first line of what `simctl` wrote, short enough for the note.
pub fn first_line(said: &str) -> String {
    for line in text::lines(said) {
        let line = line.trim_matches(text::is_space);
        if line.is_empty() {
            continue;
        }
        return text::shortened(line, 200);
    }
    String::new()
}

/// A bundle identifier as typed: letters, digits, `.`, `-` and `_`,
/// beginning with a letter or digit — so never an option to `simctl`.
pub fn bundle_identifier(typed: &str) -> Option<String> {
    let text = text::trimmed(typed);
    let first = text.chars().next()?;
    if text::count(text) > 155 || !first.is_ascii_alphanumeric() {
        return None;
    }
    text.chars()
        .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_'))
        .then(|| text.to_owned())
}

/// "41.0082, 28.9784" (a comma, a space or both between them; `.` the
/// decimal separator): a latitude within ±90 and a longitude within ±180.
pub fn coordinate(typed: &str) -> Option<(f64, f64)> {
    let parts: Vec<&str> =
        typed.split(|c: char| c == ',' || c.is_whitespace()).filter(|it| !it.is_empty()).collect();
    let [latitude, longitude] = parts.as_slice() else { return None };
    let (latitude, longitude) = (number(latitude)?, number(longitude)?);
    ((-90.0..=90.0).contains(&latitude) && (-180.0..=180.0).contains(&longitude))
        .then_some((latitude, longitude))
}

/// Digits with a sign and one `.` — not `1e3`, `nan`, `0x10` or `infinity`.
fn number(text: &str) -> Option<f64> {
    let digits = text.strip_prefix(['-', '+']).unwrap_or(text);
    if digits.is_empty()
        || digits.chars().count() > 20
        || !digits.chars().all(|c| c.is_ascii_digit() || c == '.')
        || digits.matches('.').count() > 1
        || digits == "."
    {
        return None;
    }
    text.parse().ok()
}

/// A coordinate as `simctl location set` reads it: `.` whatever the Mac's
/// locale, six places at most, no exponent.
pub fn degrees(value: f64) -> String {
    let mut text = format!("{value:.6}");
    while text.ends_with('0') {
        text.pop();
    }
    if text.ends_with('.') {
        text.pop();
    }
    if text == "-0" { "0".to_owned() } else { text }
}
