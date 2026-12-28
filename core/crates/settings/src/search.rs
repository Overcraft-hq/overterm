//! Settings' search worked out once a query (Swift's `SettingsSearchIndex`):
//! what the page shows for it — the sections, their rows by group, each
//! section's count, Keyboard Shortcuts' commands, the mouse's gestures and
//! pages' keys. Every field is lowercased once, when the index is made.
//!
//! The pages' own key lists are their features' (Swift's `KeySheet.pageKeys`,
//! installed by each feature): the caller hands them in as [`PageKeys`].

use crate::keybindings::{self, COMMANDS, Command};
use crate::schema::{SPECS, Section, Spec};

/// A gesture Keyboard Shortcuts lists but can't change (Swift's `Shortcut`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shortcut {
    pub title: String,
    pub keys: String,
}

impl Shortcut {
    pub fn new(title: &str, keys: &str) -> Shortcut {
        Shortcut { title: title.into(), keys: keys.into() }
    }

    /// What the search reads, lowercased: the title and the keys.
    pub fn search_fields(&self) -> Vec<String> {
        vec![self.title.to_lowercase(), self.keys.to_lowercase()]
    }
}

/// The mouse's gestures, in the page's order (Swift's `Shortcuts.mouse`).
pub const MOUSE: &[(&str, &str)] = &[
    ("Open a printed path:line in the editor", "⌘-click"),
    ("Drop files as plain quoted paths, even where Claude Code runs", "⌥ while dropping"),
    ("Rename a tab", "Double-click the tab"),
    ("Reorder tabs", "Drag a tab"),
    ("Tab menu: colour, pin, Show Info", "Right-click a tab"),
    ("Resize panes and panels", "Drag a divider"),
    ("Peek at every tab, then the full grid, then close", "Swipe down with three fingers"),
];

/// [`MOUSE`] as shortcuts.
pub fn mouse() -> Vec<Shortcut> {
    MOUSE.iter().map(|(title, keys)| Shortcut::new(title, keys)).collect()
}

/// One page's keys (Swift's `KeySheet.PageKeys`): "Docker", and its groups.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageKeys {
    pub page: String,
    pub groups: Vec<KeyGroup>,
}

/// A group of a page's keys: its title, each row's key and title.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyGroup {
    pub title: String,
    pub rows: Vec<Shortcut>,
}

/// A page's group of keys a search shows, headed "Docker page · Logs".
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PageKeyGroup {
    pub heading: String,
    pub rows: Vec<Shortcut>,
}

impl Spec {
    /// What a search reads, lowercased: the title, the help (`%@` its
    /// command's name, never a key that may be rebound), the key, its group
    /// and section.
    pub fn search_fields(&self) -> Vec<String> {
        let help = self.help.unwrap_or("");
        let words = match self.help_command {
            Some((title, _)) => help.replace("%@", title),
            None => help.to_string(),
        };
        [self.title, &words, self.key, self.group, self.section.title()]
            .iter()
            .map(|it| it.to_lowercase())
            .collect()
    }
}

impl Command {
    /// What the search reads, lowercased: the title, the group, the id.
    pub fn search_fields(&self) -> Vec<String> {
        [self.title, self.group, self.id].iter().map(|it| it.to_lowercase()).collect()
    }
}

/// Swift's `.whitespaces`: tabs and the space separators, never a newline.
fn is_space(c: char) -> bool {
    matches!(
        c,
        '\t' | ' ' | '\u{a0}' | '\u{1680}' | '\u{2000}'
            ..='\u{200a}' | '\u{202f}' | '\u{205f}' | '\u{3000}'
    )
}

/// A query trimmed as every rule of the page trims it.
pub fn trimmed(query: &str) -> &str {
    query.trim_matches(is_space)
}

/// About's own words — its version, updates and changelog — found by a search.
pub fn about_words_match(query: &str) -> bool {
    let query = trimmed(query).to_lowercase();
    !query.is_empty()
        && ["version", "update", "changelog", "release"].iter().any(|it| it.contains(&query))
}

struct Entry<T> {
    item: T,
    fields: Vec<String>,
}

impl<T> Entry<T> {
    fn matches(&self, query: &str) -> bool {
        query.is_empty() || self.fields.iter().any(|it| it.contains(query))
    }
}

struct PageGroup {
    heading: String,
    lowered: String,
    rows: Vec<Entry<Shortcut>>,
}

/// Every searchable text, read once.
pub struct SearchIndex<'a> {
    /// In [`Section::ALL`]'s order.
    specs: Vec<Vec<Entry<&'a Spec>>>,
    commands: Vec<Entry<&'a Command>>,
    command_groups: Vec<String>,
    mouse: Vec<Entry<Shortcut>>,
    pages: Vec<PageGroup>,
}

/// A section's settings under one of its groups, in the schema's order.
#[derive(Clone, Debug, PartialEq)]
pub struct SpecGroup<'a> {
    pub title: &'a str,
    pub specs: Vec<&'a Spec>,
}

/// Keyboard Shortcuts' commands of one group, in [`keybindings::GROUPS`]' order.
#[derive(Clone, Debug, PartialEq)]
pub struct CommandGroup<'a> {
    pub title: String,
    pub commands: Vec<&'a Command>,
}

/// What one section shows for a query.
#[derive(Clone, Debug, PartialEq)]
pub struct SectionResult<'a> {
    pub section: Section,
    /// Whether it is listed: something in it matches, or there is no query.
    pub listed: bool,
    /// Its settings shown: every one with no query, or when its title matches.
    pub rows: Vec<&'a Spec>,
    pub groups: Vec<SpecGroup<'a>>,
    /// How many rows it shows; 0 with no query.
    pub count: usize,
}

/// One query's answer: what the page draws.
#[derive(Clone, Debug, PartialEq)]
pub struct SearchResults<'a> {
    /// The query, trimmed.
    pub query: String,
    /// Every section, in [`Section::ALL`]'s order.
    pub section_results: Vec<SectionResult<'a>>,
    /// About found by its words alone: the list's one line for its page.
    pub about_page_only: bool,
    pub commands: Vec<&'a Command>,
    pub command_groups: Vec<CommandGroup<'a>>,
    pub mouse: Vec<Shortcut>,
    pub page_keys: Vec<PageKeyGroup>,
}

impl<'a> SearchResults<'a> {
    pub fn searching(&self) -> bool {
        !self.query.is_empty()
    }

    /// The sections with something for it; every one with no query.
    pub fn sections(&self) -> Vec<Section> {
        self.section_results.iter().filter(|it| it.listed).map(|it| it.section).collect()
    }

    pub fn section(&self, section: Section) -> &SectionResult<'a> {
        let at = Section::ALL.iter().position(|it| *it == section).unwrap_or(0);
        &self.section_results[at]
    }
}

fn grouped<'a>(specs: &[&'a Spec]) -> Vec<SpecGroup<'a>> {
    let mut out: Vec<SpecGroup<'a>> = Vec::new();
    for spec in specs {
        match out.iter_mut().find(|it| it.title == spec.group) {
            Some(group) => group.specs.push(spec),
            None => out.push(SpecGroup { title: spec.group, specs: vec![spec] }),
        }
    }
    out
}

impl SearchIndex<'static> {
    /// Over every setting, every command and the mouse's gestures, with the
    /// pages' keys the features give.
    pub fn standard(pages: Vec<PageKeys>) -> SearchIndex<'static> {
        SearchIndex::new(SPECS, COMMANDS, keybindings::GROUPS, mouse(), pages)
    }
}

impl<'a> SearchIndex<'a> {
    pub fn new(
        specs: &'a [Spec],
        commands: &'a [Command],
        command_groups: &[&str],
        mouse: Vec<Shortcut>,
        pages: Vec<PageKeys>,
    ) -> SearchIndex<'a> {
        let specs = Section::ALL
            .iter()
            .map(|section| {
                specs
                    .iter()
                    .filter(|spec| spec.section == *section)
                    .map(|spec| Entry { item: spec, fields: spec.search_fields() })
                    .collect()
            })
            .collect();
        let pages = pages
            .into_iter()
            .flat_map(|page| {
                let name = page.page;
                page.groups.into_iter().map(move |group| {
                    let heading = format!("{name} page · {}", group.title);
                    PageGroup {
                        lowered: heading.to_lowercase(),
                        heading,
                        rows: group
                            .rows
                            .into_iter()
                            .map(|row| Entry { fields: row.search_fields(), item: row })
                            .collect(),
                    }
                })
            })
            .collect();
        SearchIndex {
            specs,
            commands: commands
                .iter()
                .map(|command| Entry { item: command, fields: command.search_fields() })
                .collect(),
            command_groups: command_groups.iter().map(|it| it.to_string()).collect(),
            mouse: mouse
                .into_iter()
                .map(|it| Entry { fields: it.search_fields(), item: it })
                .collect(),
            pages,
        }
    }

    /// What the page shows for `query`, trimmed as every rule trims it.
    pub fn results(&self, query: &str) -> SearchResults<'a> {
        let trimmed = trimmed(query);
        let lowered = trimmed.to_lowercase();
        let searching = !lowered.is_empty();
        let titled =
            |section: Section| searching && section.title().to_lowercase().contains(&lowered);

        // Keyboard Shortcuts' rows: every one when its title matches.
        let shortcuts_titled = titled(Section::Shortcuts);
        let commands: Vec<&'a Command> = self
            .commands
            .iter()
            .filter(|it| shortcuts_titled || it.matches(&lowered))
            .map(|it| it.item)
            .collect();
        let mouse: Vec<Shortcut> = self
            .mouse
            .iter()
            .filter(|it| shortcuts_titled || it.matches(&lowered))
            .map(|it| it.item.clone())
            .collect();
        let page_keys: Vec<PageKeyGroup> = self
            .pages
            .iter()
            .filter_map(|group| {
                let all = shortcuts_titled || !searching || group.lowered.contains(&lowered);
                let rows: Vec<Shortcut> = group
                    .rows
                    .iter()
                    .filter(|it| all || it.matches(&lowered))
                    .map(|it| it.item.clone())
                    .collect();
                (!rows.is_empty()).then(|| PageKeyGroup { heading: group.heading.clone(), rows })
            })
            .collect();
        let command_groups = self
            .command_groups
            .iter()
            .filter_map(|title| {
                let members: Vec<&'a Command> =
                    commands.iter().copied().filter(|it| it.group == title).collect();
                (!members.is_empty())
                    .then(|| CommandGroup { title: title.clone(), commands: members })
            })
            .collect();

        let mut about_page_only = false;
        let mut section_results = Vec::new();
        for (at, section) in Section::ALL.iter().copied().enumerate() {
            let is_titled = titled(section);
            let rows: Vec<&'a Spec> = self.specs[at]
                .iter()
                .filter(|it| is_titled || it.matches(&lowered))
                .map(|it| it.item)
                .collect();
            let listed = if !searching || is_titled {
                true
            } else if section == Section::Shortcuts {
                !commands.is_empty() || !mouse.is_empty() || !page_keys.is_empty()
            } else if section == Section::About && about_words_match(trimmed) {
                true
            } else {
                !rows.is_empty()
            };
            let mut count = 0;
            if searching && listed {
                if section == Section::Shortcuts {
                    count = commands.len()
                        + mouse.len()
                        + page_keys.iter().map(|it| it.rows.len()).sum::<usize>();
                } else {
                    // About found by its words alone: its page, one row.
                    let page_only = section == Section::About && !is_titled && rows.is_empty();
                    if page_only {
                        about_page_only = true;
                    }
                    count = rows.len() + usize::from(page_only);
                }
            }
            section_results.push(SectionResult {
                section,
                listed,
                groups: grouped(&rows),
                rows,
                count,
            });
        }
        SearchResults {
            query: trimmed.to_string(),
            section_results,
            about_page_only,
            commands,
            command_groups,
            mouse,
            page_keys,
        }
    }
}
