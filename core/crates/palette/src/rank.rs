//! Rows ranked for what is typed (Swift's `PaletteModel.rank`).

use overterm_search::fuzzy_score;

/// What a row is, which is also its tab.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Group {
    History,
    Snippet,
    Action,
    Tab,
    Worktree,
    Container,
    Kubernetes,
    Terraform,
    Activity,
    Api,
    Note,
    Setting,
    Theme,
    Selection,
    WebHistory,
}

impl Group {
    pub const ALL: [Group; 15] = [
        Group::History,
        Group::Snippet,
        Group::Action,
        Group::Tab,
        Group::Worktree,
        Group::Container,
        Group::Kubernetes,
        Group::Terraform,
        Group::Activity,
        Group::Api,
        Group::Note,
        Group::Setting,
        Group::Theme,
        Group::Selection,
        Group::WebHistory,
    ];

    /// The tabs the field offers, in the designs' order (each shown only
    /// while its feature is on).
    pub const SCOPES: [Group; 8] = [
        Group::History,
        Group::Snippet,
        Group::Action,
        Group::Setting,
        Group::Container,
        Group::Kubernetes,
        Group::Terraform,
        Group::Activity,
    ];

    /// Its tab's name.
    pub fn title(self) -> &'static str {
        match self {
            Group::History => "History",
            Group::Snippet => "Snippet",
            Group::Action => "Action",
            Group::Tab => "Tab",
            Group::Worktree => "Worktree",
            Group::Container => "Docker",
            Group::Kubernetes => "Kubernetes",
            Group::Terraform => "Terraform",
            Group::Activity => "Activity",
            Group::Api => "API",
            Group::Note => "Note",
            Group::Setting => "Setting",
            Group::Theme => "Theme",
            Group::Selection => "Selected",
            Group::WebHistory => "Web History",
        }
    }

    /// What it gives way by. A history row is a guess at what was meant; an
    /// action or a tab named for what was typed is not. A setting comes after
    /// an action of the same title, a theme after a setting, a selected row's
    /// verb gives way to one matched as well.
    fn penalty(self) -> i64 {
        match self {
            Group::History => 500_000,
            Group::WebHistory => 450_000,
            Group::Theme => 400_000,
            Group::Setting => 300_000,
            Group::Selection => 1_000,
            _ => 0,
        }
    }
}

/// What ranking reads of a row.
pub trait Ranked {
    fn group(&self) -> Group;
    fn title(&self) -> &str;
    fn subtitle(&self) -> Option<&str>;
    /// More it is found by, never shown: a setting's key, its Ghostty name.
    fn keywords(&self) -> Option<&str>;
}

/// The rows of `scope` (none: all) for `query`, best first, as indices into
/// `rows`; with nothing typed, all of them in their order. A row made of the
/// query itself (an address typed) is the caller's, put first.
pub fn rank<R: Ranked>(rows: &[R], query: &str, scope: Option<Group>) -> Vec<usize> {
    let shown = (0..rows.len()).filter(|it| scope.is_none_or(|scope| rows[*it].group() == scope));
    if query.is_empty() {
        return shown.collect();
    }
    let typed = crate::trim_spaces(query).to_lowercase();
    let mut scored: Vec<(usize, i64)> = shown
        .filter_map(|at| {
            let row = &rows[at];
            // A title holding what was typed as typed beats one whose words
            // merely start with its letters: "vim" is Vim mode before
            // "Previous Column". Not a history row's.
            let whole = row.group() != Group::History
                && !typed.is_empty()
                && row.title().to_lowercase().contains(&typed);
            let title = fuzzy_score(query, row.title())
                .map(|it| it + 1_000_000 + if whole { 400_000 } else { 0 });
            let subtitle = row.subtitle().and_then(|it| fuzzy_score(query, it));
            let keywords = row.keywords().and_then(|it| fuzzy_score(query, it));
            let best = [title, subtitle, keywords].into_iter().flatten().max()?;
            Some((at, best - row.group().penalty()))
        })
        .collect();
    scored.sort_by_key(|it| std::cmp::Reverse(it.1));
    scored.into_iter().map(|(at, _)| at).collect()
}

/// How many rows of `group` (none: all) the query finds, for its tab.
pub fn count<R: Ranked>(rows: &[R], query: &str, group: Option<Group>) -> usize {
    rows.iter()
        .filter(|row| group.is_none_or(|group| row.group() == group))
        .filter(|row| {
            query.is_empty()
                || fuzzy_score(query, row.title()).is_some()
                || row.subtitle().is_some_and(|it| fuzzy_score(query, it).is_some())
                || row.keywords().is_some_and(|it| fuzzy_score(query, it).is_some())
        })
        .count()
}
