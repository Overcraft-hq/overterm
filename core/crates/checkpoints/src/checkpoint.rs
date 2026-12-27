//! One checkpoint, and which of them are kept.

use std::time::Duration;

use jiff::{SignedDuration, Timestamp, tz::TimeZone};

/// A checkout as it was. It is a commit in the checkout's store: never in the person's
/// repository, and without a parent, since that would keep all before it for good.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Checkpoint {
    pub id: String,
    /// The files.
    pub tree: String,
    /// Its place among those of its checkout: the last one has the highest.
    pub number: u32,
    pub at: Timestamp,
    pub reason: Reason,
    /// How many turns had ended there by then, this one too.
    pub turn: u32,
    /// Whose turn it was, or who was about to be asked.
    pub agent: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Reason {
    /// An agent stopped working, or waits.
    TurnEnded,
    /// Overterm is about to type to an agent.
    BeforePrompt,
    /// Another one is about to be put back: this undoes it.
    BeforeRestore,
}

impl Reason {
    const ALL: [Self; 3] = [Self::TurnEnded, Self::BeforePrompt, Self::BeforeRestore];

    fn name(self) -> &'static str {
        match self {
            Self::TurnEnded => "turn",
            Self::BeforePrompt => "prompt",
            Self::BeforeRestore => "restore",
        }
    }
}

/// The first line of what each says of itself.
const SUBJECT: &str = "Overterm checkpoint";
pub(crate) const REFS: &str = "refs/checkpoints/";

/// `for-each-ref`'s format for [`Checkpoint::read`].
pub const FORMAT: &str =
    "%(refname)%1f%(objectname)%1f%(tree)%1f%(creatordate:unix)%1f%(contents)%1e";

impl Checkpoint {
    /// `After turn 4`
    pub fn title(&self) -> String {
        match self.reason {
            Reason::TurnEnded => format!("After turn {}", self.turn),
            Reason::BeforePrompt => "Before a prompt".to_owned(),
            Reason::BeforeRestore => "Before Restore".to_owned(),
        }
    }

    /// `After turn 4 · Claude Code · 14:32`; one of another day has its day, too.
    pub fn label(&self, now: Timestamp, zone: &TimeZone) -> String {
        let (at, now) =
            (self.at.to_zoned_datetime(zone.clone()), now.to_zoned_datetime(zone.clone()));
        let time = if at.date() == now.date() { "%H:%M" } else { "%-d %b %H:%M" };
        let mut parts = vec![self.title()];
        parts.extend(self.agent.clone());
        parts.push(at.strftime(time).to_string());
        parts.join(" · ")
    }

    /// What it says of itself.
    pub fn message(reason: Reason, turn: u32, agent: Option<&str>) -> String {
        let mut said = format!("{SUBJECT}\n\nReason: {}\nTurn: {turn}\n", reason.name());
        if let Some(agent) = agent {
            said += &format!("Agent: {}\n", agent.replace(['\n', '\r'], " "));
        }
        said
    }

    /// Where one is kept: so that they are in order by name.
    pub fn place(number: u32) -> String {
        format!("{REFS}{number:08}")
    }

    /// Those that [`FORMAT`] printed, the last one first. What isn't one of ours is left
    /// out.
    pub fn read(printed: &str) -> Vec<Self> {
        let mut found: Vec<Self> = printed.split('\u{1e}').filter_map(Self::one).collect();
        found.sort_by_key(|it| std::cmp::Reverse(it.number));
        found
    }

    fn one(printed: &str) -> Option<Self> {
        let fields: Vec<&str> = printed.split('\u{1f}').map(str::trim).collect();
        let [place, id, tree, at, said] = fields.as_slice() else { return None };
        let mut lines = said.lines();
        if id.is_empty() || lines.next() != Some(SUBJECT) {
            return None;
        }
        let said: Vec<(&str, &str)> = lines.filter_map(|line| line.split_once(':')).collect();
        let field = |name| said.iter().rev().find(|it| it.0 == name).map(|it| it.1.trim());
        let reason = field("Reason")?;
        Some(Self {
            id: (*id).to_owned(),
            tree: (*tree).to_owned(),
            number: place.rsplit('/').next()?.parse().ok()?,
            at: Timestamp::from_second(at.parse().ok()?).ok()?,
            reason: Reason::ALL.into_iter().find(|it| it.name() == reason)?,
            turn: field("Turn").and_then(|turn| turn.parse().ok()).unwrap_or_default(),
            agent: field("Agent").filter(|agent| !agent.is_empty()).map(str::to_owned),
        })
    }
}

/// The one that "since" begins with: the last that isn't the checkout as it is now.
/// Right after a turn its own is that, and the turn is what changed since the one before.
pub fn first_choice<'a>(all: &'a [Checkpoint], now: Option<&str>) -> Option<&'a Checkpoint> {
    all.iter().find(|it| Some(it.tree.as_str()) != now).or(all.first())
}

/// What is read, and how much is kept.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Limits {
    /// Files that are new or changed since the one before: more aren't read at an
    /// agent's every turn.
    pub files: usize,
    /// Their bytes.
    pub bytes: u64,
    /// So many of a checkout.
    pub kept: usize,
    /// And none older, but the last. Well under the two weeks after which git may let
    /// go of what nothing in the person's repository needs, and a checkpoint borrows.
    pub age: Duration,
    /// What a checkout's store takes on the disk.
    pub store: u64,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            files: 100_000,
            bytes: 1 << 30,
            kept: 50,
            age: Duration::from_secs(7 * 24 * 60 * 60),
            store: 2 << 30,
        }
    }
}

impl Limits {
    /// Why so much isn't read. `None`: it is.
    pub fn refusal(&self, files: usize, bytes: u64) -> Option<String> {
        if files > self.files {
            return Some(format!(
                "Not taken: {files} new or changed files, over the {} a checkpoint reads",
                self.files
            ));
        }
        (bytes > self.bytes).then(|| {
            let (bytes, most) = (size(bytes), size(self.bytes));
            format!(
                "Not taken: {bytes} of new or changed files, over the {most} a checkpoint reads"
            )
        })
    }

    /// Which of them go, whatever the store takes.
    pub fn expired<'a>(&self, all: &'a [Checkpoint], now: Timestamp) -> Vec<&'a Checkpoint> {
        let mut all: Vec<&Checkpoint> = all.iter().collect();
        all.sort_by_key(|it| std::cmp::Reverse(it.number));
        let age = SignedDuration::try_from(self.age).unwrap_or(SignedDuration::MAX);
        let is_old = |it: &Checkpoint| now.duration_since(it.at) > age;
        let goes = |(at, it): &(usize, &Checkpoint)| *at >= self.kept || *at > 0 && is_old(it);
        all.into_iter().enumerate().filter(goes).map(|(_, it)| it).collect()
    }

    /// Which one goes first when the store takes too much: the oldest, but neither the
    /// last one nor one by which a restore of the last day is undone.
    pub fn first_to_go(all: &[Checkpoint], now: Timestamp) -> Option<&Checkpoint> {
        let last = all.iter().map(|it| it.number).max()?;
        let day = SignedDuration::from_hours(24);
        let undoes = |it: &&Checkpoint| {
            it.reason == Reason::BeforeRestore && now.duration_since(it.at) < day
        };
        all.iter().filter(|it| it.number != last && !undoes(it)).min_by_key(|it| it.number)
    }
}

/// `1.4 GB`, `300 MB`
pub fn size(bytes: u64) -> String {
    let megabytes = bytes as f64 / 1_048_576.0;
    if megabytes < 1024.0 {
        return format!("{} MB", megabytes.round());
    }
    let gigabytes = megabytes / 1024.0;
    if gigabytes == gigabytes.round() {
        format!("{gigabytes} GB")
    } else {
        format!("{gigabytes:.1} GB")
    }
}
