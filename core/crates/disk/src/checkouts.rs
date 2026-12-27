//! The rows of Checkouts: grouped, filtered, in order.

use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use jiff::Timestamp;

use crate::checkout::{Checkout, Figures};
use crate::filter::Filter;
use crate::rules::Class;
use crate::text;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Grouping {
    #[default]
    Repository,
    Class,
    TabGroup,
    Flat,
}

impl Grouping {
    pub const ALL: [Self; 4] = [Self::Repository, Self::Class, Self::TabGroup, Self::Flat];

    pub fn title(self) -> &'static str {
        match self {
            Self::Repository => "By repository",
            Self::Class => "By class",
            Self::TabGroup => "By tab group",
            Self::Flat => "Flat",
        }
    }

    #[must_use]
    pub fn next(self) -> Self {
        let at = Self::ALL.iter().position(|one| *one == self).unwrap_or(0);
        Self::ALL[(at + 1) % Self::ALL.len()]
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Column {
    Name,
    #[default]
    Frees,
    Size,
    Build,
    Dependencies,
    Files,
    /// When something in it last changed.
    Changed,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Sort {
    pub by: Column,
    /// Otherwise the largest, newest first.
    pub is_ascending: bool,
}

/// What a group is of.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Group {
    Repository(PathBuf),
    Class(Class),
    /// `None`: those in no tab group.
    TabGroup(Option<String>),
}

/// The same for as long as the list shows it: a selection holds on to it.
#[derive(Debug, Clone, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Id {
    Group(Group),
    /// A checkout is in several groups where they are classes or tab groups.
    Checkout {
        path: PathBuf,
        group: Option<Group>,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub id: Id,
    pub name: String,
    /// `None` for a group.
    pub checkout: Option<Checkout>,
    /// `None`: not read yet.
    pub figures: Option<Figures>,
    pub is_reading: bool,
    /// How many are in the group.
    pub count: usize,
    pub is_folded: bool,
    /// Of a class: `Build output — 61 GB in 9 checkouts`.
    pub summary: Option<String>,
}

/// What the rows are made of.
#[derive(Debug, Clone, Copy)]
pub struct Shown<'a> {
    pub known: &'a [Checkout],
    pub figures: &'a HashMap<PathBuf, Figures>,
    /// Those that are being read.
    pub reading: &'a HashSet<PathBuf>,
    pub grouping: Grouping,
    pub folded: &'a HashSet<Group>,
    pub filter: &'a Filter,
    pub sort: Sort,
    pub now: Timestamp,
}

/// A number to sort by; what isn't known comes last either way.
fn value(figures: &Figures, by: Column) -> Option<i128> {
    Some(match by {
        Column::Name => return None,
        Column::Frees => figures.frees.unwrap_or(figures.size).into(),
        Column::Size => figures.size.into(),
        Column::Build => figures.of_class(Class::Build).into(),
        Column::Dependencies => figures.of_class(Class::Dependencies).into(),
        Column::Files => figures.files.into(),
        Column::Changed => figures.changed?.as_nanosecond(),
    })
}

impl Sort {
    fn order(self, one: (Option<i128>, &str), two: (Option<i128>, &str)) -> Ordering {
        let turned = |order: Ordering| if self.is_ascending { order } else { order.reverse() };
        if self.by == Column::Name {
            return turned(one.1.to_lowercase().cmp(&two.1.to_lowercase()));
        }
        match (one.0, two.0) {
            (Some(a), Some(b)) => turned(a.cmp(&b)),
            (a, b) => b.is_some().cmp(&a.is_some()),
        }
        .then_with(|| one.1.cmp(two.1))
    }

    fn rows(self, rows: &mut [Row]) {
        let value = |row: &Row| row.figures.as_ref().and_then(|figures| value(figures, self.by));
        rows.sort_by(|a, b| self.order((value(a), &a.name), (value(b), &b.name)));
    }
}

impl Shown<'_> {
    fn row(&self, checkout: &Checkout, group: Option<Group>) -> Row {
        Row {
            id: Id::Checkout { path: checkout.path.clone(), group },
            name: checkout.name(),
            checkout: Some(checkout.clone()),
            figures: self.figures.get(&checkout.path).cloned(),
            is_reading: self.reading.contains(&checkout.path),
            count: 0,
            is_folded: false,
            summary: None,
        }
    }

    /// Which groups a checkout is in.
    fn groups_of(&self, checkout: &Checkout) -> Vec<Group> {
        match self.grouping {
            Grouping::Flat => Vec::new(),
            Grouping::Repository => vec![Group::Repository(checkout.repository.clone())],
            Grouping::Class => {
                let figures = self.figures.get(&checkout.path);
                let classes = figures.into_iter().flat_map(|figures| figures.by_class.keys());
                classes.map(|class| Group::Class(*class)).collect()
            }
            Grouping::TabGroup if checkout.tab_groups.is_empty() => vec![Group::TabGroup(None)],
            Grouping::TabGroup => {
                let names: BTreeSet<&String> = checkout.tab_groups.iter().collect();
                names.into_iter().map(|name| Group::TabGroup(Some(name.clone()))).collect()
            }
        }
    }

    /// A group's own row, and what it is sorted by.
    fn header(&self, group: &Group, members: &[Row]) -> (Row, Option<i128>) {
        let paths: Vec<&Path> = members
            .iter()
            .filter_map(|row| row.checkout.as_ref())
            .map(|checkout| checkout.path.as_path())
            .collect();
        let mut figures = together(&paths, self.figures);
        let sorted_by = figures.as_ref().and_then(|figures| value(figures, self.sort.by));
        let mut summary = None;
        let name = match group {
            Group::Repository(path) => text::name(path),
            Group::TabGroup(name) => {
                name.as_deref().map_or_else(|| "In no tab group".to_owned(), text::shown)
            }
            Group::Class(class) => {
                let sizes = members.iter().filter_map(|row| row.figures.as_ref());
                let size: u64 = sizes.map(|figures| figures.of_class(*class)).sum();
                let title = match class {
                    Class::Source => "Source and git",
                    Class::NotRecognised => "Other",
                    class => class.title(),
                };
                let count = text::count(members.len() as u64, "checkout", "checkouts");
                summary = Some(format!("{title} — {} in {count}", text::size(size)));
                // Its checkouts' whole sizes would say something else.
                figures = None;
                title.to_owned()
            }
        };
        let row = Row {
            id: Id::Group(group.clone()),
            name,
            checkout: None,
            figures,
            is_reading: members.iter().any(|row| row.is_reading),
            count: members.len(),
            is_folded: self.folded.contains(group),
            summary,
        };
        (row, sorted_by)
    }

    /// Each group's own row and then its members, unless it is folded.
    pub fn rows(&self) -> Vec<Row> {
        let shown = self.known.iter().filter(|checkout| {
            let figures = self.figures.get(&checkout.path);
            self.filter.matches(&checkout.subject(figures, self.now))
        });
        if self.grouping == Grouping::Flat {
            let mut rows: Vec<Row> = shown.map(|checkout| self.row(checkout, None)).collect();
            self.sort.rows(&mut rows);
            return rows;
        }
        let mut groups: BTreeMap<Group, Vec<Row>> = BTreeMap::new();
        for checkout in shown {
            for group in self.groups_of(checkout) {
                // By repository a checkout is there once, and stays the same row
                // when it is shown flat.
                let is_once = matches!(group, Group::Repository(_));
                let row = self.row(checkout, (!is_once).then(|| group.clone()));
                groups.entry(group).or_default().push(row);
            }
        }
        let mut groups: Vec<_> = groups
            .into_iter()
            .map(|(group, mut members)| {
                self.sort.rows(&mut members);
                let (header, value) = self.header(&group, &members);
                (header, value, members)
            })
            .collect();
        // Classes have an order of their own.
        if self.grouping != Grouping::Class {
            groups.sort_by(|a, b| self.sort.order((a.1, &a.0.name), (b.1, &b.0.name)));
        }
        let mut rows = Vec::new();
        for (header, _, members) in groups {
            let is_folded = header.is_folded;
            rows.push(header);
            if !is_folded {
                rows.extend(members);
            }
        }
        rows
    }
}

/// Several checkouts' figures. Their own sizes are added. What removing all of
/// them frees is known only where one reading holds them all, as a main
/// checkout holds its worktrees: what one frees alone says nothing of what they
/// share with one another.
pub fn together(paths: &[&Path], figures: &HashMap<PathBuf, Figures>) -> Option<Figures> {
    let read: Vec<&Figures> = paths.iter().filter_map(|path| figures.get(*path)).collect();
    let mut all = Figures { is_partial: read.len() < paths.len(), ..Figures::default() };
    for one in &read {
        all.size += one.size;
        all.files += one.files;
        all.is_partial |= one.is_partial;
        all.is_stale |= one.is_stale;
        all.changed = all.changed.max(one.changed);
        all.kept = match (all.kept, one.kept) {
            (Some(all), Some(one)) => Some(all.min(one)),
            (all, one) => all.or(one),
        };
        for (class, size) in &one.by_class {
            *all.by_class.entry(*class).or_default() += size;
        }
    }
    if let ([one], [_]) = (&read[..], paths) {
        all.frees = one.frees;
    }
    for path in paths {
        let Some(whole) = figures.get(*path).and_then(|one| one.whole.as_ref()) else { continue };
        if paths.iter().all(|other| other == path || whole.others.contains(*other)) {
            all.size = whole.size;
            all.frees = whole.frees.filter(|_| !all.is_partial);
        }
    }
    (!read.is_empty()).then_some(all)
}

#[cfg(test)]
mod tests;
