//! What a site may use (Swift's `BrowserSitePermissions`): the camera, the
//! microphone, screen sharing, notifications, the location — each Ask,
//! Allow or Block per site and per profile, answered on the page's own
//! question; never by an agent: a page an agent drives is refused whatever
//! was decided. Pure.

use crate::url::Url;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Kind {
    Camera,
    Microphone,
    Screen,
    Notifications,
    Location,
}

impl Kind {
    pub const ALL: [Kind; 5] =
        [Kind::Camera, Kind::Microphone, Kind::Screen, Kind::Notifications, Kind::Location];

    pub fn name(self) -> &'static str {
        match self {
            Kind::Camera => "camera",
            Kind::Microphone => "microphone",
            Kind::Screen => "screen",
            Kind::Notifications => "notifications",
            Kind::Location => "location",
        }
    }

    pub fn from_name(name: &str) -> Option<Kind> {
        Kind::ALL.into_iter().find(|it| it.name() == name)
    }

    pub fn title(self) -> &'static str {
        match self {
            Kind::Camera => "Camera",
            Kind::Microphone => "Microphone",
            Kind::Screen => "Screen Sharing",
            Kind::Notifications => "Notifications",
            Kind::Location => "Location",
        }
    }

    /// What the page's question says it wants.
    pub fn noun(self) -> &'static str {
        self.name()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Decision {
    Ask,
    Allow,
    Block,
}

impl Decision {
    pub fn name(self) -> &'static str {
        match self {
            Decision::Ask => "ask",
            Decision::Allow => "allow",
            Decision::Block => "block",
        }
    }

    pub const ALL: [Decision; 3] = [Decision::Ask, Decision::Allow, Decision::Block];

    pub fn title(self) -> &'static str {
        match self {
            Decision::Ask => "Ask",
            Decision::Allow => "Allow",
            Decision::Block => "Block",
        }
    }

    pub fn from_name(name: &str) -> Option<Decision> {
        [Decision::Ask, Decision::Allow, Decision::Block].into_iter().find(|it| it.name() == name)
    }
}

/// What a page's request gets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Grant,
    Deny,
    /// The person is asked; the answer is kept for the site.
    Ask,
    /// An agent drives the page: refused, and the band says so.
    RefusedForAgent,
}

/// A page's request for these decisions' kinds (the camera and the
/// microphone may come together): refused while an agent drives the page;
/// else blocked if any is blocked, granted if all are allowed, asked
/// otherwise.
pub fn outcome(decisions: &[Decision], agent_driving: bool) -> Outcome {
    if agent_driving {
        return Outcome::RefusedForAgent;
    }
    if decisions.contains(&Decision::Block) {
        return Outcome::Deny;
    }
    if !decisions.is_empty() && decisions.iter().all(|it| *it == Decision::Allow) {
        return Outcome::Grant;
    }
    Outcome::Ask
}

/// The band's sentence when a request was refused because an agent drives the page.
pub fn agent_refusal(kind: Kind, site: &str) -> String {
    format!(
        "{site} asked for the {} while an agent was using this page — refused: agents can never grant a permission.",
        kind.noun()
    )
}

/// A site as decisions are kept: `scheme://host[:port]`, the port only when
/// it isn't the scheme's own; none for anything but http and https.
pub fn site_of(url: Option<&Url>) -> Option<String> {
    let url = url?;
    let scheme = url.scheme_lowercased()?;
    if !matches!(scheme.as_str(), "http" | "https") {
        return None;
    }
    let host = url.host()?.to_lowercase();
    if host.is_empty() {
        return None;
    }
    Some(site(&scheme, &host, url.port().unwrap_or(0)))
}

/// A WebKit origin's site.
pub fn site(scheme: &str, host: &str, port: i64) -> String {
    let scheme = scheme.to_lowercase();
    let host = host.to_lowercase();
    let own = match scheme.as_str() {
        "https" => 443,
        "http" => 80,
        _ => 0,
    };
    if port == 0 || port == own {
        format!("{scheme}://{host}")
    } else {
        format!("{scheme}://{host}:{port}")
    }
}

/// One decision, as the list shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub site: String,
    pub kind: Kind,
    pub decision: Decision,
}

/// Every profile's decisions: Ask is no entry.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Book {
    profiles: std::collections::BTreeMap<String, Vec<Entry>>,
}

impl Book {
    pub fn decision(&self, kind: Kind, site: &str, profile: &str) -> Decision {
        let entries = self.profiles.get(profile);
        let found = entries.and_then(|it| it.iter().find(|it| it.site == site && it.kind == kind));
        found.map_or(Decision::Ask, |it| it.decision)
    }

    pub fn set(&mut self, decision: Decision, kind: Kind, site: &str, profile: &str) {
        let mut entries = self.profiles.remove(profile).unwrap_or_default();
        entries.retain(|it| !(it.site == site && it.kind == kind));
        if decision != Decision::Ask {
            entries.push(Entry { site: site.to_owned(), kind, decision });
        }
        entries.sort_by(|a, b| (&a.site, a.kind.name()).cmp(&(&b.site, b.kind.name())));
        if !entries.is_empty() {
            self.profiles.insert(profile.to_owned(), entries);
        }
    }

    /// A site's every decision forgotten, in one profile.
    pub fn forget(&mut self, site: &str, profile: &str) {
        if let Some(entries) = self.profiles.get_mut(profile) {
            entries.retain(|it| it.site != site);
            if entries.is_empty() {
                self.profiles.remove(profile);
            }
        }
    }

    pub fn entries(&self, profile: &str) -> &[Entry] {
        self.profiles.get(profile).map_or(&[], Vec::as_slice)
    }

    /// Every profile's decisions, by profile.
    pub fn all(&self) -> impl Iterator<Item = (&String, &Vec<Entry>)> {
        self.profiles.iter()
    }

    /// A deleted profile's decisions go with it.
    pub fn forget_profile(&mut self, profile: &str) {
        self.profiles.remove(profile);
    }

    /// The sites a profile has decided for, in order, each with its decisions.
    pub fn sites(&self, profile: &str) -> Vec<(String, Vec<Entry>)> {
        let mut out: Vec<(String, Vec<Entry>)> = Vec::new();
        for entry in self.entries(profile) {
            match out.iter_mut().find(|(site, _)| *site == entry.site) {
                Some((_, entries)) => entries.push(entry.clone()),
                None => out.push((entry.site.clone(), vec![entry.clone()])),
            }
        }
        out
    }

    /// The notifications' state a page starts with, per site: "granted",
    /// "denied"; a site not listed is "default".
    pub fn notification_states(
        &self,
        profile: &str,
    ) -> std::collections::BTreeMap<String, &'static str> {
        self.entries(profile)
            .iter()
            .filter(|it| it.kind == Kind::Notifications)
            .map(|it| {
                (it.site.clone(), if it.decision == Decision::Allow { "granted" } else { "denied" })
            })
            .collect()
    }

    /// The sites whose screen sharing is blocked.
    pub fn screen_blocked(&self, profile: &str) -> Vec<String> {
        let entries = self.entries(profile).iter();
        entries
            .filter(|it| it.kind == Kind::Screen && it.decision == Decision::Block)
            .map(|it| it.site.clone())
            .collect()
    }

    /// The file it is kept in, as Swift's encoder writes it: `{"profiles":
    /// {"<profile>": [{"decision", "kind", "site"}…]}}`, keys sorted.
    pub fn to_json(&self) -> String {
        let profiles: serde_json::Map<String, serde_json::Value> = self
            .profiles
            .iter()
            .map(|(profile, entries)| {
                let entries = entries.iter().map(|it| {
                    serde_json::json!({"decision": it.decision.name(), "kind": it.kind.name(), "site": it.site})
                });
                (profile.clone(), serde_json::Value::Array(entries.collect()))
            })
            .collect();
        let file = serde_json::json!({ "profiles": profiles });
        serde_json::to_string_pretty(&file).unwrap_or_default()
    }

    /// The file read back; none for one that isn't such a file. An entry
    /// of a kind or decision this doesn't know is passed over.
    pub fn from_json(text: &str) -> Option<Book> {
        let file: serde_json::Value = serde_json::from_str(text).ok()?;
        let mut book = Book::default();
        for (profile, entries) in file.get("profiles")?.as_object()? {
            for entry in entries.as_array()? {
                let (Some(site), Some(kind), Some(decision)) = (
                    entry.get("site").and_then(serde_json::Value::as_str),
                    entry.get("kind").and_then(serde_json::Value::as_str).and_then(Kind::from_name),
                    entry
                        .get("decision")
                        .and_then(serde_json::Value::as_str)
                        .and_then(Decision::from_name),
                ) else {
                    continue;
                };
                book.set(decision, kind, site, profile);
            }
        }
        Some(book)
    }
}

/// What a page's `Notification.permission` says for a decision.
pub fn notification_state(decision: Decision) -> &'static str {
    match decision {
        Decision::Ask => "default",
        Decision::Allow => "granted",
        Decision::Block => "denied",
    }
}
