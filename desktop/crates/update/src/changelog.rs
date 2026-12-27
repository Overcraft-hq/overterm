//! The changelog's entries and the "What's new" chip (Swift's `Changelog`,
//! `UpdateChecker.whatsNew`, `pendingFrom`; SET-G2, onboarding 7.9).

use overterm_onboarding::first_run::Launch;

use crate::version::is_newer;

/// The version whose chip was opened or put away, in the app's own defaults:
/// never offered again for it.
pub const WHATS_NEW_SEEN_KEY: &str = "onboarding.whatsNewSeen";
/// The version an update came from, kept until its chip is opened or put away.
pub const WHATS_NEW_FROM_KEY: &str = "onboarding.whatsNewFrom";

/// One version's lines.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub version: String,
    pub lines: Vec<String>,
}

/// A heading's version: "## 1.14.0 — 2026-09-26" says 1.14.0.
fn heading(line: &str) -> Option<Option<&str>> {
    line.strip_prefix("## ").map(|rest| rest.split(' ').find(|it| !it.is_empty()))
}

/// A version's lines: its heading up to the next one, each "- " line.
pub fn entry(version: &str, text: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let mut inside = false;
    for line in text.split('\n') {
        if let Some(named) = heading(line) {
            if inside {
                break;
            }
            inside = named == Some(version);
            continue;
        }
        if inside && let Some(item) = line.strip_prefix("- ") {
            lines.push(item.to_owned());
        }
    }
    lines
}

/// Every version's lines after `last` through `current`, newest first as the
/// file has them — the versions an update skipped too. Versions compare as
/// numbers, so a `last` the file doesn't name still counts; a version with no
/// lines is left out. Only `current`'s when `last` is none; nothing where
/// `current` is the older one.
pub fn entries(last: Option<&str>, current: &str, text: &str) -> Vec<Entry> {
    let Some(last) = last else {
        let lines = entry(current, text);
        return if lines.is_empty() {
            Vec::new()
        } else {
            vec![Entry { version: current.to_owned(), lines }]
        };
    };
    let mut found = Vec::new();
    let mut version: Option<String> = None;
    let mut lines: Vec<String> = Vec::new();
    let close = |version: &Option<String>, lines: &mut Vec<String>, found: &mut Vec<Entry>| {
        if let Some(version) = version
            && !lines.is_empty()
            && is_newer(version, last)
            && !is_newer(version, current)
        {
            found.push(Entry { version: version.clone(), lines: std::mem::take(lines) });
        }
    };
    for line in text.split('\n') {
        if let Some(named) = heading(line) {
            close(&version, &mut lines, &mut found);
            // A heading with nothing after it names no version, and its lines
            // count for none (Swift keeps `nil` then).
            version = named.map(str::to_owned);
            lines.clear();
            continue;
        }
        if version.is_some()
            && let Some(item) = line.strip_prefix("- ")
        {
            lines.push(item.to_owned());
        }
    }
    close(&version, &mut lines, &mut found);
    found
}

/// `current` when the chip is due: an update (`from`; "" for one from before
/// the keys), the setting on, `current` not seen yet, and the changelog has
/// lines for a version after `from` through `current`.
pub fn whats_new(
    from: Option<&str>,
    seen: Option<&str>,
    changelog: Option<&str>,
    current: &str,
    enabled: bool,
) -> Option<String> {
    if !enabled || seen == Some(current) {
        return None;
    }
    let (from, changelog) = (from?, changelog?);
    let last = (!from.is_empty()).then_some(from);
    (!entries(last, current, changelog).is_empty()).then(|| current.to_owned())
}

/// The version this launch's update came from, as it is kept
/// ([`WHATS_NEW_FROM_KEY`]): an update's own ("" when none is known); the one
/// `remembered` on a later launch of the same version; nothing on a fresh
/// install. An update over one whose chip was never opened nor put away keeps
/// the older version, so the versions skipped since are listed too — only
/// going forward.
pub fn pending_from(
    launch: &Launch,
    remembered: Option<&str>,
    seen: Option<&str>,
    current: Option<&str>,
) -> Option<String> {
    match launch {
        Launch::Fresh => None,
        Launch::Same => remembered.map(str::to_owned),
        Launch::Upgraded { from } => {
            let Some(from) = from else { return Some(String::new()) };
            let forward = current.is_none_or(|current| is_newer(current, from));
            if forward
                && let Some(remembered) = remembered
                && !remembered.is_empty()
                && seen != Some(from.as_str())
                && is_newer(from, remembered)
            {
                return Some(remembered.to_owned());
            }
            Some(from.clone())
        }
    }
}
