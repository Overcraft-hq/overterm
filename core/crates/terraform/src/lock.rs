//! Who holds a state's lock, as Terraform says it when it can't have it. Its own
//! words alone: a `.lock.info` file is no lock, for it stays behind when a program
//! ends. HCP Terraform's locks are said otherwise and aren't read here.

use jiff::{Timestamp, ZonedDateTime};

use crate::diagnostic::Diagnostic;
use crate::hidden::Hidden;
use crate::read::Reader;
use crate::said::escaped;

const SUMMARY: &str = "Error acquiring the state lock";

/// How long a field is kept, and how many lines are looked at.
const LONGEST: usize = 300;
const MOST_LINES: usize = 200;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lock {
    /// What `force-unlock` is given.
    pub id: String,
    /// Where the state is, as its backend writes it.
    pub path: Option<String>,
    /// `OperationTypeApply`.
    pub operation: Option<String>,
    /// `user@host`.
    pub who: Option<String>,
    /// Of the Terraform, or the OpenTofu, that holds it.
    pub version: Option<String>,
    pub created: Option<Timestamp>,
    pub info: Option<String>,
    /// The http backend's, whose `force-unlock` takes away whichever lock is there.
    pub is_http: bool,
}

impl Lock {
    /// The one that a plan's or an apply's stream says is in its way.
    pub fn of(diagnostic: &Diagnostic) -> Option<Self> {
        diagnostic.summary.starts_with(SUMMARY).then(|| Self::read(diagnostic.detail.lines()))?
    }

    /// The same in what Terraform writes for people, in its box or without one.
    pub fn in_text(text: &str) -> Option<Self> {
        let hidden = Hidden::default();
        let text = Reader::new(&hidden).text(text);
        let mut lines = text.lines().take(MOST_LINES).map(unboxed);
        lines.find(|line| error(line).is_some_and(|summary| summary.starts_with(SUMMARY)))?;
        Self::read(lines.take_while(|line| error(line).is_none()))
    }

    fn read<'t>(lines: impl Iterator<Item = &'t str>) -> Option<Self> {
        let mut lines = lines.take(MOST_LINES);
        // A terminal ends its lines where it has no more room.
        let before = lines.by_ref().take_while(|line| line.trim() != "Lock Info:");
        let before = before.flat_map(str::split_whitespace).collect::<Vec<_>>().join(" ");
        let short_id = || {
            let (_, after) = before.split_once("already locked: ID=")?;
            after.split([',', ' ']).next().filter(|id| !id.is_empty()).map(str::to_owned)
        };
        // As far as the empty line after them; the first of a name is Terraform's.
        let fields: Vec<(&str, &str)> = lines
            .map_while(|line| line.split_once(':'))
            .map(|(name, value)| (name.trim(), value.trim()))
            .collect();
        let field = |wanted| {
            let (_, value) = fields.iter().find(|(name, _)| *name == wanted)?;
            (!value.is_empty()).then(|| value.chars().take(LONGEST).collect::<String>())
        };
        Some(Self {
            id: field("ID").or_else(short_id)?,
            path: field("Path"),
            operation: field("Operation"),
            who: field("Who"),
            version: field("Version"),
            created: field("Created").and_then(|text| time(&text)),
            info: field("Info"),
            is_http: before.contains("HTTP remote state already locked"),
        })
    }

    /// "an apply", "a plan", or the word that Terraform has for it.
    pub fn operation_said(&self) -> Option<String> {
        let operation = self.operation.as_deref()?;
        Some(match operation.strip_prefix("OperationType") {
            Some("Apply") => "an apply".to_owned(),
            Some("Plan") => "a plan".to_owned(),
            Some("Refresh") => "a refresh".to_owned(),
            Some("Invalid") => return None,
            Some(other) => escaped(other).to_lowercase(),
            None => escaped(operation).into_owned(),
        })
    }

    /// "Locked by ci@globex-runner-7 since 09:00 (an apply, version 1.17.1)", in
    /// `now`'s time zone.
    pub fn said(&self, now: &ZonedDateTime) -> String {
        let mut said = format!("Locked by {}", escaped(self.who.as_deref().unwrap_or("someone")));
        if let Some(created) = self.created {
            let created = created.to_zoned_datetime(now.time_zone().clone());
            let is_today = created.date() == now.date();
            let format = if is_today { "%H:%M" } else { "%Y-%m-%d %H:%M" };
            said.push_str(&format!(" since {}", created.strftime(format)));
        }
        let version =
            self.version.as_deref().map(|version| format!("version {}", escaped(version)));
        let about: Vec<String> = self.operation_said().into_iter().chain(version).collect();
        if !about.is_empty() {
            said.push_str(&format!(" ({})", about.join(", ")));
        }
        said
    }

    /// How long it has been held: "12 min", "3 h".
    pub fn age(&self, now: Timestamp) -> Option<String> {
        let seconds = now.duration_since(self.created?).as_secs().max(0);
        Some(match seconds {
            0..120 => format!("{seconds} s"),
            120..7_200 => format!("{} min", seconds / 60),
            7_200..172_800 => format!("{} h", seconds / 3_600),
            _ => format!("{} days", seconds / 86_400),
        })
    }

    /// Whether `user` on this computer, called `host`, took it: then what holds it may
    /// still run here. A computer's name has its network's behind it or not.
    pub fn is_of(&self, user: &str, host: &str) -> bool {
        let Some((who, machine)) = self.who.as_deref().and_then(|who| who.rsplit_once('@')) else {
            return false;
        };
        let short = |name: &str| name.split('.').next().unwrap_or_default().to_lowercase();
        // Windows has the computer's name, or a domain's, before the user's.
        let own = |name: &str| name.rsplit('\\').next().unwrap_or_default().to_owned();
        !machine.is_empty() && own(who) == own(user) && short(machine) == short(host)
    }
}

/// What is behind `Error: `.
fn error(line: &str) -> Option<&str> {
    line.trim().strip_prefix("Error: ")
}

/// A line without the side of the box that a terminal shows it in.
fn unboxed(line: &str) -> &str {
    line.trim_start().strip_prefix(['│', '╷', '╵']).unwrap_or(line)
}

/// `2026-11-08 11:42:46.353924 +0000 UTC` as Go writes a time, or as JSON does.
fn time(text: &str) -> Option<Timestamp> {
    let mut parts = text.split(' ');
    match (parts.next()?, parts.next(), parts.next()) {
        (date, Some(time), Some(zone)) => format!("{date}T{time}{zone}").parse().ok(),
        (whole, None, None) => whole.parse().ok(),
        _ => None,
    }
}
