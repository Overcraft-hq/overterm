//! ⌘F's rows (Swift's `SpotlightModel`, its pure parts): which rows each scope
//! shows, a count as its chip says it, the line under the chips, what a
//! row's ⌥↩ types, and a selection taken as the query.

use unicode_segmentation::UnicodeSegmentation;

use crate::checkout::ContentMatch;
use crate::panes::PaneMatch;

/// Which results show: a few of each, or one kind in full.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Scope {
    All,
    Files,
    Notes,
    Terminal,
    Tabs,
}

impl Scope {
    pub const ALL: [Scope; 5] =
        [Scope::All, Scope::Files, Scope::Notes, Scope::Terminal, Scope::Tabs];

    pub fn name(self) -> &'static str {
        match self {
            Scope::All => "all",
            Scope::Files => "files",
            Scope::Notes => "notes",
            Scope::Terminal => "terminal",
            Scope::Tabs => "tabs",
        }
    }

    pub fn from_name(name: &str) -> Option<Scope> {
        Self::ALL.into_iter().find(|it| it.name() == name)
    }

    pub fn title(self) -> &'static str {
        match self {
            Scope::All => "All",
            Scope::Files => "Files",
            Scope::Notes => "Notes",
            Scope::Terminal => "Terminal",
            Scope::Tabs => "Tabs",
        }
    }

    /// A tab that reads its kind further than All.
    pub fn reads_wide(self) -> bool {
        matches!(self, Scope::Files | Scope::Notes)
    }
}

/// One row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Row {
    /// Find in the terminal: its match count, none while unknown.
    Terminal {
        total: Option<i64>,
    },
    File(String),
    Content(ContentMatch),
    /// A note: line 0 for its name matching.
    Note(ContentMatch),
    /// Another pane that printed the query.
    Pane(PaneMatch),
    /// All: the rest of a group, behind its tab.
    More {
        scope: Scope,
        count: usize,
        cut: bool,
    },
    /// A scope's list cut short.
    Refine(Scope),
}

impl Row {
    pub fn id(&self) -> String {
        match self {
            Row::Terminal { .. } => "terminal".into(),
            Row::File(path) => format!("f:{path}"),
            Row::Content(found) => format!("c:{}:{}", found.path, found.line),
            Row::Note(found) => format!("n:{}:{}", found.path, found.line),
            Row::Pane(found) => format!("p:{}:{}", found.tab_id, found.pane_index),
            Row::More { scope, .. } => format!("more:{}", scope.name()),
            Row::Refine(scope) => format!("refine:{}", scope.name()),
        }
    }

    /// What ⌥↩ and ⌘↩ act on: a file's or a line's path, and its line.
    pub fn file_target(&self) -> Option<(String, Option<i64>)> {
        match self {
            Row::File(path) => Some((path.clone(), None)),
            Row::Content(found) => Some((found.path.clone(), Some(found.line))),
            _ => None,
        }
    }
}

/// How many of each kind All shows before its "more" row.
pub const ALL_LIMIT: usize = 5;
/// The longest selection taken as a query.
pub const NEEDLE_LIMIT: usize = 200;
pub const FILE_KEYS_HINT: &str = "⌥↩ Insert Path · ⌘↩ Open in App";
pub const OPEN_RESULTS_TITLE: &str = "Open Results in a Tab";
pub const REFINE_TITLE: &str = "More matches — refine the search";

/// What ⌥↩ types: the path, `:line` for a line, quoted as the file tree's
/// Insert Path quotes, and a space.
pub fn insertion(relative_path: &str, line: Option<i64>) -> String {
    let target = match line {
        Some(line) => format!("{relative_path}:{line}"),
        None => relative_path.to_string(),
    };
    format!("{} ", overterm_command_line::quote::quoted_path(&target))
}

/// A selection as a query: trimmed, one line, not too long — else none.
pub fn needle(selection: &str) -> Option<&str> {
    let trimmed = selection.trim();
    let newline = |c: char| matches!(c, '\n'..='\r' | '\u{85}' | '\u{2028}' | '\u{2029}');
    if trimmed.is_empty()
        || trimmed.contains(newline)
        || trimmed.graphemes(true).count() > NEEDLE_LIMIT
    {
        return None;
    }
    Some(trimmed)
}

/// A count as its chip says it: "50+" when cut.
pub fn count_label(count: Option<usize>, cut: bool) -> Option<String> {
    count.map(|it| if cut { format!("{it}+") } else { it.to_string() })
}

/// The notes iCloud hasn't put on the computer, said; none for none.
pub fn not_downloaded_line(count: usize) -> Option<String> {
    match count {
        0 => None,
        1 => Some("1 note in iCloud isn't downloaded on this Mac, so it wasn't searched".into()),
        _ => Some(format!(
            "{count} notes in iCloud aren't downloaded on this Mac, so they weren't searched"
        )),
    }
}

/// The line under the chips, if any.
#[allow(clippy::too_many_arguments)]
pub fn status(
    scope: Scope,
    query: &str,
    rows: &[Row],
    searching: bool,
    unavailable: bool,
    failure: Option<&str>,
    refused: Option<&str>,
    not_downloaded: usize,
) -> Option<String> {
    if let Some(refused) = refused
        && !query.is_empty()
        && matches!(scope, Scope::All | Scope::Files)
    {
        return Some(refused.into());
    }
    if scope == Scope::Notes
        && !query.is_empty()
        && !searching
        && !unavailable
        && let Some(skipped) = not_downloaded_line(not_downloaded)
    {
        return Some(if rows.is_empty() {
            format!("No notes or lines match — {skipped}")
        } else {
            skipped
        });
    }
    if query.is_empty() || !rows.is_empty() {
        return None;
    }
    match scope {
        Scope::Files if unavailable => Some("Not a git checkout".into()),
        Scope::Files if searching => Some("Searching…".into()),
        Scope::Files => Some(failure.unwrap_or("No files or lines match").into()),
        Scope::Notes if unavailable => Some("No notes to search".into()),
        Scope::Notes if searching => Some("Searching…".into()),
        Scope::Notes => Some("No notes or lines match".into()),
        Scope::All | Scope::Terminal | Scope::Tabs => None,
    }
}

/// What ⌘F found, for [`rows`].
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Results {
    pub terminal_total: Option<i64>,
    pub names: Vec<String>,
    pub contents: Vec<ContentMatch>,
    pub notes: Vec<ContentMatch>,
    pub panes: Vec<PaneMatch>,
    /// The kinds with more matches than they hold.
    pub cut: Vec<Scope>,
}

/// The rows a tab shows.
pub fn rows(scope: Scope, query: &str, results: &Results) -> Vec<Row> {
    let terminal: Vec<Row> = if query.is_empty() {
        Vec::new()
    } else {
        vec![Row::Terminal { total: results.terminal_total }]
    };
    let files: Vec<Row> = results
        .names
        .iter()
        .cloned()
        .map(Row::File)
        .chain(results.contents.iter().cloned().map(Row::Content))
        .collect();
    let notes: Vec<Row> = results.notes.iter().cloned().map(Row::Note).collect();
    let panes: Vec<Row> = results.panes.iter().cloned().map(Row::Pane).collect();
    let cut = |kind: Scope| results.cut.contains(&kind);
    let refined = |group: Vec<Row>, kind: Scope| {
        let refine = cut(kind) && !group.is_empty();
        group.into_iter().chain(refine.then_some(Row::Refine(kind))).collect::<Vec<_>>()
    };
    match scope {
        Scope::Terminal => terminal,
        Scope::Files => refined(files, Scope::Files),
        Scope::Notes => refined(notes, Scope::Notes),
        Scope::Tabs => refined(panes, Scope::Tabs),
        Scope::All => {
            let mut rows = terminal;
            for (kind, group) in
                [(Scope::Tabs, panes), (Scope::Files, files), (Scope::Notes, notes)]
            {
                let count = group.len();
                let is_cut = cut(kind);
                rows.extend(group.into_iter().take(ALL_LIMIT));
                if count > ALL_LIMIT || (is_cut && count > 0) {
                    rows.push(Row::More { scope: kind, count, cut: is_cut });
                }
            }
            rows
        }
    }
}
