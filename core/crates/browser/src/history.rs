//! The browser's history, pure (Swift's `BrowserHistory`): what is recorded,
//! how a page ranks (frecency, as Firefox and Chrome rank), what a typed
//! text matches, the address field's inline completion and Clear History's
//! ranges. [`crate::history_store`] keeps it.
//!
//! Times are seconds since 1970.

use crate::url::Url;

/// The profile everything is kept in until profiles come.
pub const DEFAULT_PROFILE: &str = "default";

/// The same page loading again within this many seconds (a title arriving,
/// a redirect) is one visit.
pub const REVISIT_WINDOW: f64 = 30.0;

const DAY: f64 = 86_400.0;

/// One page as history keeps it: per profile, its latest title, how often
/// and when it was visited.
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub id: i64,
    pub profile: String,
    pub url: String,
    pub title: String,
    pub visit_count: i64,
    pub typed_count: i64,
    pub last_visit: f64,
    pub frecency: f64,
}

impl Entry {
    /// What the address field and the rows show of it.
    pub fn bare(&self) -> String {
        bare(&self.url)
    }

    pub fn host(&self) -> String {
        Url::parse(&self.url)
            .and_then(|it| it.host())
            .map(|it| it.to_lowercase())
            .unwrap_or_default()
    }
}

/// The address as a visit keeps it (`BrowserAddressBook.visitable`): the
/// web's only, without a user or password; none for anything else.
pub fn visitable(url: Option<&Url>) -> Option<String> {
    let url = url?;
    let scheme = url.scheme_lowercased()?;
    matches!(scheme.as_str(), "http" | "https").then(|| url.without_credentials())
}

/// Whether a visit is recorded: the web's pages only, never a private
/// page's, never one an agent drove, and only when history is on.
pub fn records(url: Option<&Url>, private: bool, agent_driven: bool, enabled: bool) -> bool {
    enabled && !private && !agent_driven && visitable(url).is_some()
}

/// A visit's weight by its age in seconds, Firefox's buckets.
pub fn weight(age: f64) -> f64 {
    match age / DAY {
        days if days < 4.0 => 100.0,
        days if days < 14.0 => 70.0,
        days if days < 31.0 => 50.0,
        days if days < 90.0 => 30.0,
        _ => 10.0,
    }
}

/// A page's frecency from its latest visits (newest first, at most ten
/// sampled), its visit count and how many of them were typed: the sampled
/// weights' mean times the count, a typed visit worth double.
pub fn frecency(visits: &[f64], visit_count: i64, typed_count: i64, now: f64) -> f64 {
    let sample = &visits[..visits.len().min(10)];
    if sample.is_empty() {
        return 0.0;
    }
    let mean = sample.iter().map(|it| weight(now - it)).sum::<f64>() / sample.len() as f64;
    let bonus = 1.0 + typed_count.min(visit_count) as f64 / visit_count.max(1) as f64;
    mean * visit_count.max(sample.len() as i64) as f64 * bonus
}

/// The rank a result is sorted by now: its frecency, decayed by the time
/// since its last visit — a page left for months sinks under one used today.
pub fn rank(entry: &Entry, now: f64) -> f64 {
    entry.frecency * weight(now - entry.last_visit) / 100.0
}

/// An address without its scheme and `www.`, lowercased.
pub fn bare(url: &str) -> String {
    let text = url.to_lowercase();
    let mut text = ["https://", "http://", "file://"]
        .iter()
        .find_map(|scheme| text.strip_prefix(scheme))
        .unwrap_or(&text);
    if let Some(rest) = text.strip_prefix("www.") {
        text = rest;
    }
    text.to_owned()
}

/// What was typed, as words: lowercased, split at spaces.
pub fn words(typed: &str) -> Vec<String> {
    typed.to_lowercase().split_whitespace().map(str::to_owned).collect()
}

/// A text's words for matching: letters and digits, lowercased.
pub fn tokens(text: &str) -> Vec<String> {
    text.to_lowercase()
        .split(|it: char| !it.is_alphanumeric())
        .map(str::to_owned)
        .filter(|it| !it.is_empty())
        .collect()
}

/// Whether `entry` matches every word typed — each the start of a word in
/// its title or address, or anywhere in its address.
pub fn matches(entry: &Entry, words: &[String]) -> bool {
    if words.is_empty() {
        return false;
    }
    let address = entry.bare();
    let starts: Vec<String> = tokens(&entry.title).into_iter().chain(tokens(&entry.url)).collect();
    words.iter().all(|word| {
        address.contains(word.as_str()) || starts.iter().any(|it| it.starts_with(word.as_str()))
    })
}

/// The FTS5 query for `words`: each a prefix, all of them.
pub fn fts_query(words: &[String]) -> Option<String> {
    let parts: Vec<String> = words
        .iter()
        .flat_map(|it| tokens(it))
        .map(|it| format!("\"{}\"*", it.replace('"', "")))
        .collect();
    (!parts.is_empty()).then(|| parts.join(" AND "))
}

/// Ranked: typed prefix of the address first, then by [`rank`].
pub fn ranked(entries: &[Entry], typed: &str, now: f64, limit: usize) -> Vec<Entry> {
    let words = words(typed);
    let prefix = typed.to_lowercase();
    let prefix = prefix.trim_matches(' ');
    let mut found: Vec<&Entry> = entries.iter().filter(|it| matches(it, &words)).collect();
    found.sort_by(|a, b| {
        let starts = |it: &Entry| !prefix.is_empty() && it.bare().starts_with(prefix);
        starts(b).cmp(&starts(a)).then_with(|| rank(b, now).total_cmp(&rank(a, now)))
    });
    found.into_iter().take(limit).cloned().collect()
}

/// What the address field completes `typed` to, Safari's way: the rest of
/// the best-ranked address that starts with what was typed — up to its
/// host's end first, the whole address only when the typing already reaches
/// past the host. None when none does, the typed text holds a space, or it
/// is empty. `entries` are ranked, best first.
pub fn inline_completion(typed: &str, entries: &[Entry]) -> Option<String> {
    let text = typed.to_lowercase();
    if text.is_empty() || text.contains(' ') {
        return None;
    }
    let bare_typed = bare(&text);
    let typed_count = bare_typed.chars().count();
    for entry in entries {
        let address = entry.bare();
        let count = address.chars().count();
        if !address.starts_with(&bare_typed) || count <= typed_count {
            continue;
        }
        let host: String = address.chars().take_while(|it| *it != '/').collect();
        let whole = if host.chars().count() <= typed_count { address } else { host };
        if whole.chars().count() <= typed_count {
            continue;
        }
        // What was typed, as typed, then the rest.
        return Some(format!("{typed}{}", whole.chars().skip(typed_count).collect::<String>()));
    }
    None
}

/// Clear History's ranges.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Range {
    LastHour,
    Today,
    All,
}

impl Range {
    pub const ALL: [Range; 3] = [Range::LastHour, Range::Today, Range::All];

    pub fn title(self) -> &'static str {
        match self {
            Range::LastHour => "The Last Hour",
            Range::Today => "Today",
            Range::All => "All History",
        }
    }

    /// Visits at or after this go; none for all. `today` is when today began.
    pub fn start(self, now: f64, today: f64) -> Option<f64> {
        match self {
            Range::LastHour => Some(now - 3600.0),
            Range::Today => Some(today),
            Range::All => None,
        }
    }
}

/// Visits older than this go (`browser.historyDays`).
pub fn retention_cutoff(days: i64, now: f64) -> f64 {
    now - days.max(1) as f64 * DAY
}

/// The History view's groups: entries by the day of their last visit (as
/// `day_of` says when it began), newest first, each newest first.
pub fn days(entries: &[Entry], day_of: impl Fn(f64) -> i64) -> Vec<(i64, Vec<Entry>)> {
    let mut all: Vec<(i64, Vec<Entry>)> = Vec::new();
    let mut sorted: Vec<&Entry> = entries.iter().collect();
    sorted.sort_by(|a, b| b.last_visit.total_cmp(&a.last_visit));
    for entry in sorted {
        let day = day_of(entry.last_visit);
        match all.iter_mut().find(|(it, _)| *it == day) {
            Some((_, list)) => list.push(entry.clone()),
            None => all.push((day, vec![entry.clone()])),
        }
    }
    all.sort_by_key(|it| std::cmp::Reverse(it.0));
    all
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(url: &str, last: f64) -> Entry {
        Entry {
            id: 0,
            profile: DEFAULT_PROFILE.into(),
            url: url.into(),
            title: String::new(),
            visit_count: 1,
            typed_count: 0,
            last_visit: last,
            frecency: 0.0,
        }
    }

    #[test]
    fn days_are_newest_first() {
        let all =
            [entry("https://a", 10.0), entry("https://b", 90_000.0), entry("https://c", 20.0)];
        let days = days(&all, |it| (it / DAY).floor() as i64);
        assert_eq!(days.len(), 2);
        assert_eq!(days[0].0, 1);
        let first: Vec<_> = days[1].1.iter().map(|it| it.url.as_str()).collect();
        assert_eq!(first, ["https://c", "https://a"]);
    }

    #[test]
    fn ranges() {
        assert_eq!(Range::LastHour.start(10_000.0, 0.0), Some(6400.0));
        assert_eq!(Range::Today.start(10_000.0, 5.0), Some(5.0));
        assert_eq!(Range::All.start(1.0, 0.0), None);
        assert_eq!(retention_cutoff(0, DAY * 2.0), DAY);
    }
}
