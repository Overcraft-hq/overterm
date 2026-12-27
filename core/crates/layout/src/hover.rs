//! What a tab says of its panes while the pointer rests on it.

use std::time::{Duration, Instant};

use crate::activity::{Activity, Mark};

/// "<1 min", "4 min", "2 h 5 min", "3 d".
pub fn lasting(time: Duration) -> String {
    let minutes = time.as_secs() / 60;
    match (minutes, minutes / 60) {
        (0, _) => "<1 min".into(),
        (_, 0) => format!("{minutes} min"),
        (_, hours) if hours < 24 => format!("{hours} h {} min", minutes % 60),
        (_, hours) => format!("{} d", hours / 24),
    }
}

/// How one of its panes is, and for how long. `activity` is the tab's, for the
/// pane it is about; of the others it is known only since when a command runs.
pub fn pane_state(activity: Option<&Activity>, runs: Option<Instant>, now: Instant) -> String {
    let with = |words: &str, since: Option<Instant>| match since {
        Some(since) => format!("{words} · {}", lasting(now.saturating_duration_since(since))),
        None => words.to_owned(),
    };
    if let Some(activity) = activity {
        match activity.mark() {
            Mark::Waiting => return with(activity.words(), activity.waiting_since()),
            Mark::None if activity.is_working() => {
                return with(&activity.state(None), activity.working_since());
            }
            Mark::None => {}
            Mark::Failed | Mark::Done => return activity.words().to_owned(),
        }
    }
    if runs.is_some() { with("Running", runs) } else { "Idle".into() }
}
