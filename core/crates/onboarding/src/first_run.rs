//! Whether this launch is the first ever, the first of a new version, or one
//! more of the same (Swift's `FirstRun`): what the rest of onboarding decides
//! by. Read before anything writes — the session's autosave or the update
//! check would make a fresh install look like an update — and kept in the
//! app's own defaults, never settings.json.

/// What kind of launch this is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Launch {
    /// Nothing of Overterm's was here.
    Fresh,
    /// Another version ran last, or none is remembered but something else of
    /// Overterm's is (`from` none).
    Upgraded { from: Option<String> },
    /// This version ran last.
    Same,
}

/// The version that ran last, written at every launch once the window shows.
pub const LAST_RUN_VERSION_KEY: &str = "onboarding.lastRunVersion";
/// Where 1.6.8 kept the version last run: read only where the new key isn't.
pub const FORMER_LAST_RUN_VERSION_KEY: &str = "app.lastVersionRun";
/// The update check's own key: an install that ever checked isn't fresh.
pub const LAST_UPDATE_CHECK_KEY: &str = "updates.lastCheck";

/// The decision, from the facts alone. `last_run_version` is the new key's
/// value, else the former key's.
pub fn decide(
    last_run_version: Option<&str>,
    has_session: bool,
    has_settings_file: bool,
    has_update_check: bool,
    current: &str,
) -> Launch {
    match last_run_version.filter(|it| !it.is_empty()) {
        None if has_session || has_settings_file || has_update_check => {
            Launch::Upgraded { from: None }
        }
        None => Launch::Fresh,
        Some(last) if last == current => Launch::Same,
        Some(last) => Launch::Upgraded { from: Some(last.to_string()) },
    }
}

/// The version remembered, as the two keys hold it: the new one unless it is
/// empty, then the former one.
pub fn remembered<'a>(
    last_run_version: Option<&'a str>,
    former: Option<&'a str>,
) -> Option<&'a str> {
    last_run_version.filter(|it| !it.is_empty()).or(former)
}
