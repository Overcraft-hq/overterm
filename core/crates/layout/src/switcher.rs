//! What is found among the islands and their tabs by a few letters of a name.

use crate::ids::{GroupId, TabId};
use crate::tabs::Tabs;

/// How well the letters of `query` are found in `text`, in their order and
/// with others between them: "ncl" finds "New Claude Tab". More is better;
/// None when they aren't there.
pub fn found(query: &str, text: &str) -> Option<i32> {
    let text: Vec<char> = text.to_lowercase().chars().collect();
    let query = query.to_lowercase();
    let mut wanted = query.chars().filter(|it| !it.is_whitespace()).peekable();
    if wanted.peek().is_none() {
        return Some(0);
    }
    let mut score = 0;
    let mut from = 0;
    for letter in wanted {
        let at = from + text[from..].iter().position(|it| *it == letter)?;
        // Letters in a row, and one that begins a word, count most.
        if from > 0 && at == from {
            score += 5;
        }
        if at == 0 || !text[at - 1].is_alphabetic() {
            score += 8;
        }
        score += 1;
        from = at + 1;
    }
    // The shorter of two that match alike.
    Some(score * 100 - i32::try_from(text.len()).unwrap_or(i32::MAX / 2))
}

impl Tabs {
    /// The islands whose name, or one of whose tabs', has what was typed: in
    /// the strip's order, and the stashed ones last.
    pub fn found_groups(&self, query: &str) -> Vec<GroupId> {
        let mut all: Vec<GroupId> = Vec::new();
        for group in self.iter().filter_map(|it| it.group()) {
            if !all.contains(&group) {
                all.push(group);
            }
        }
        all.sort_by_key(|it| self.group(*it).is_some_and(|it| it.is_stashed()));
        all.retain(|it| !self.found_in(*it, query).is_empty());
        all
    }

    /// Of an island, the tabs that have it; all of them when its name does.
    pub fn found_in(&self, group: GroupId, query: &str) -> Vec<TabId> {
        let whole = self.group(group).is_some_and(|it| found(query, &it.name).is_some());
        let tabs = self.in_group(group);
        tabs.filter(|it| whole || found(query, it.title()).is_some()).map(|it| it.id).collect()
    }
}
