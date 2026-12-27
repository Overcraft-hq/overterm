//! What the person wants to be told, and how loud.

use overterm_layout::Mark;
use overterm_settings::schema::{self, Kind};
use overterm_settings::value::Value;

/// What a notice sounds like.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Sound {
    /// The one that the system plays for any program.
    Standard,
    Silent,
    /// One of macOS's own, by its name: `Glass`. Elsewhere it is the standard one.
    Named(&'static str),
}

/// The section Notifications, as it holds now.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    /// Off, the system shows nothing of ours.
    pub is_on: bool,
    pub waiting: bool,
    pub finished: bool,
    pub failed: bool,
    /// An agent is answered from its notice.
    pub answers: bool,
    /// The window says it itself where it is in front.
    pub in_window: bool,
    /// The app's picture says how many tabs need the person.
    pub badge: bool,
    /// Off, a notice says that something needs the person and not what: it can be
    /// read on a locked screen.
    pub says_what: bool,
    /// Off, no notice is heard.
    pub has_sound: bool,
    pub waiting_sound: Sound,
    pub finished_sound: Sound,
    pub failed_sound: Sound,
}

/// The setting that leaves the words out.
pub const SAYS_WHAT: &str = "notifications.showWords";

impl Settings {
    /// From what the settings hold, by a key: the file's, or else the default.
    pub fn read(value: impl Fn(&str) -> Option<Value>) -> Self {
        let is = |key: &str| {
            let is = value(key).and_then(|it| it.as_bool());
            // One that the schema doesn't have yet counts as on.
            is.or_else(|| schema::spec(key)?.default_value()?.as_bool()).unwrap_or(true)
        };
        let has_sound = is("notifications.sound");
        let sound = |key: &str| match has_sound {
            true => sound(key, value(key).as_ref().and_then(Value::as_str)),
            false => Sound::Silent,
        };
        Self {
            is_on: is("notifications.enabled"),
            waiting: is("notifications.waiting"),
            finished: is("notifications.finished"),
            failed: is("notifications.failed"),
            answers: is("notifications.answers"),
            in_window: is("notifications.inApp"),
            badge: is("notifications.dockBadge"),
            says_what: is(SAYS_WHAT),
            has_sound,
            waiting_sound: sound("notifications.soundWaiting"),
            finished_sound: sound("notifications.soundFinished"),
            failed_sound: sound("notifications.soundFailed"),
        }
    }

    /// Whether the system tells of a tab with this mark.
    pub(crate) fn tells(&self, mark: Mark) -> bool {
        self.is_on
            && match mark {
                Mark::Waiting => self.waiting,
                Mark::Failed => self.failed,
                Mark::Done => self.finished,
                Mark::None => false,
            }
    }

    pub(crate) fn sound(&self, mark: Mark) -> &Sound {
        match mark {
            Mark::Waiting => &self.waiting_sound,
            Mark::Failed => &self.failed_sound,
            Mark::Done | Mark::None => &self.finished_sound,
        }
    }
}

/// The sound that `key` says. One that nobody knows is the standard one: silence is
/// only what somebody asked for.
fn sound(key: &str, name: Option<&str>) -> Sound {
    match name {
        Some("none") => Sound::Silent,
        Some(name) => {
            let Some(Kind::Choice(known)) = schema::spec(key).map(|spec| spec.kind) else {
                return Sound::Standard;
            };
            let known = known.iter().find(|it| it.value == name && name != "default");
            known.map_or(Sound::Standard, |it| Sound::Named(it.value))
        }
        None => Sound::Standard,
    }
}
