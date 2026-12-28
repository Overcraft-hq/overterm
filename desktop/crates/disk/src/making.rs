//! What was read, made into the rows of one list. Not on the interface's
//! thread: a checkout that holds others is counted again without them.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use jiff::Timestamp;
use overterm_disk::caches;
use overterm_disk::census::Census;
use overterm_disk::checkout::{Checkout, Figures};
use overterm_disk::checkouts::{self, Group, Grouping, Id, Shown};
use overterm_disk::cleaner::Cleaner;
use overterm_disk::filter::{Filter, Subject};
use overterm_disk::place::Known;
use overterm_disk::rows::{self, Of};
use overterm_disk::system::Computer;
use overterm_disk::{kept, text};

use crate::folders::{Folder, FolderColumn, Open, Opened};
use crate::rows::{CheckoutColumn, Col, Section, ToolColumn};

/// What a row is called, wherever it stands.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub(crate) enum At {
    Checkout(Id),
    Tool(String),
    Folder(Of, PathBuf),
}

#[derive(Clone, Debug)]
pub(crate) enum Row {
    Checkout(Box<checkouts::Row>),
    Tool(Box<caches::Row>),
    Folder(Box<Folder>),
}

impl Row {
    pub fn at(&self) -> At {
        match self {
            Self::Checkout(row) => At::Checkout(row.id.clone()),
            Self::Tool(row) => At::Tool(row.cache.id.clone()),
            Self::Folder(it) => At::Folder(it.row.of, it.row.path.clone()),
        }
    }
}

/// Of one checkout, and of which reading.
#[derive(Clone, Debug)]
pub(crate) struct Counted {
    /// When it was read, whether it changed since.
    of: (Timestamp, bool),
    pub figures: Figures,
}

impl Counted {
    pub fn at(&self) -> Timestamp {
        self.of.0
    }
}

pub(crate) type Counts = HashMap<PathBuf, Counted>;

pub(crate) struct Made {
    pub section: Section,
    pub rows: Vec<Row>,
    pub places: HashMap<At, usize>,
    /// Of all known checkouts that were read, shown or not.
    pub counts: Arc<Counts>,
    /// Checkouts in scope, whatever the filter leaves of them.
    pub count: usize,
    /// In Folders, once its checkout was read.
    pub opened: Option<Opened>,
}

pub(crate) struct Job {
    pub section: Section,
    pub census: Census,
    pub known: Arc<[Checkout]>,
    /// Those in scope.
    pub shown: Vec<Checkout>,
    /// Those that a reading is wanted of.
    pub wanted: HashSet<PathBuf>,
    pub counts: Arc<Counts>,
    /// An earlier run's, until this one has read.
    pub kept: Arc<Vec<kept::Reading>>,
    pub grouping: Grouping,
    pub folded: HashSet<Group>,
    pub filter: String,
    pub sort: Option<(Col, bool)>,
    pub tools: caches::List,
    pub open: Option<Open>,
    pub cleaner: Arc<Cleaner>,
    pub home: PathBuf,
    pub now: Timestamp,
}

impl Job {
    pub fn make(self) -> Made {
        let filter = Filter::new(&self.filter);
        let mut opened = None;
        let (counts, rows) = match self.section {
            Section::Checkouts => {
                let (counts, reading) = self.count();
                let rows = self.checkouts(&counts, &reading, &filter);
                (Arc::new(counts), rows)
            }
            Section::Tools => (self.counts.clone(), self.tools(&filter)),
            Section::Folders => {
                opened = self.opened();
                let rows = opened.as_ref().map(|it| self.folders(it, &filter));
                (self.counts.clone(), rows.unwrap_or_default())
            }
        };
        let places = rows.iter().enumerate().map(|(at, it)| (it.at(), at)).collect();
        Made { section: self.section, rows, places, counts, count: self.shown.len(), opened }
    }

    /// The figures of every checkout, and which are being read.
    fn count(&self) -> (Counts, HashSet<PathBuf>) {
        let paths: Vec<PathBuf> = self.known.iter().map(|it| it.path.clone()).collect();
        let (mut counts, mut reading) = (Counts::new(), HashSet::new());
        for path in &paths {
            let latest = self.census.latest(path);
            let is_wanted = self.wanted.contains(path);
            let is_read = latest.as_ref().is_some_and(|it| !it.is_stale);
            let is_going = self.census.progress(path).is_some();
            if is_going || (is_wanted && !is_read && !self.census.has_failed(path)) {
                reading.insert(path.clone());
            }
            let counted = match latest {
                Some(latest) => {
                    let of = (latest.reading.scan.at, latest.is_stale);
                    let before = self.counts.get(path).filter(|it| it.of == of);
                    // Another checkout may have come into it since.
                    let has = |it: &Figures| {
                        let inside = paths.iter().filter(|it| *it != path && it.starts_with(path));
                        let others = it.whole.as_ref().map(|it| it.others.len());
                        inside.count() == others.unwrap_or(0)
                    };
                    before.filter(|it| has(&it.figures)).cloned().unwrap_or_else(|| {
                        let figures = latest.reading.figures(&paths, latest.is_stale);
                        Counted { of, figures }
                    })
                }
                None => {
                    let Some(kept) = self.kept.iter().find(|it| it.path == *path) else { continue };
                    Counted { of: (kept.at, false), figures: kept.figures.clone() }
                }
            };
            counts.insert(path.clone(), counted);
        }
        (counts, reading)
    }

    fn checkouts(&self, counts: &Counts, reading: &HashSet<PathBuf>, filter: &Filter) -> Vec<Row> {
        let figures = counts.iter().map(|(path, it)| (path.clone(), it.figures.clone()));
        let figures: HashMap<PathBuf, Figures> = figures.collect();
        let (by, is_ascending) = match self.sort {
            Some((Col::Checkout(column), is_descending)) => {
                (column.sorts().unwrap_or(checkouts::Column::Frees), !is_descending)
            }
            _ => (checkouts::Column::Frees, false),
        };
        let shown = Shown {
            known: &self.shown,
            figures: &figures,
            reading,
            grouping: self.grouping,
            folded: &self.folded,
            filter,
            sort: checkouts::Sort { by, is_ascending },
            now: self.now,
        };
        shown.rows().into_iter().map(|it| Row::Checkout(Box::new(it))).collect()
    }

    /// The folder that is looked at, or the nearest above it that is still there.
    fn opened(&self) -> Option<Opened> {
        let open = self.open.as_ref()?;
        let latest = self.census.latest(&open.root)?;
        let is_there = |it: &&Path| latest.reading.scan.folder(it).is_some();
        let shown = open.shown.ancestors().take_while(|it| it.starts_with(&open.root));
        let mut shown = shown;
        let shown = shown.find(is_there)?.to_owned();
        Some(Opened { reading: latest.reading, is_stale: latest.is_stale, shown })
    }

    fn folders(&self, opened: &Opened, filter: &Filter) -> Vec<Row> {
        let known = self.known.iter().map(|it| it.path.clone());
        let known = Known::new(&Computer, &self.home, known);
        let (reading, source) = (&opened.reading, opened.reading.source());
        let matches = |row: &rows::Row| {
            let is_one = matches!(row.of, Of::Folder | Of::File);
            let subject = || Subject {
                name: row.name.clone(),
                path: text::path(&row.path, &self.home),
                classes: row.class.into_iter().collect(),
                size: Some(row.size),
                ..Subject::default()
            };
            // What is no single thing is only in the whole list.
            if is_one { filter.matches(&subject()) } else { self.filter.trim().is_empty() }
        };
        let sort = match self.sort {
            Some((Col::Folder(column), is_descending)) => {
                rows::Sort { by: column.sorts(), is_ascending: !is_descending }
            }
            _ => rows::Sort::default(),
        };
        let mut rows = rows::rows(reading, &opened.shown, None, &self.home);
        rows.retain(matches);
        rows.sort_by(|one, other| sort.order(one, other));
        let of = |row: rows::Row| {
            let refusal = match row.item(reading) {
                Some(item) => self.cleaner.refusal(&item, &source, &known, false),
                None if row.is_other_volume => {
                    Some(format!("“{}” is another volume: not read, never moved.", row.name))
                }
                None => Some("Not for this row: it is no folder of its own".to_owned()),
            };
            Row::Folder(Box::new(Folder { row, refusal }))
        };
        rows.into_iter().map(of).collect()
    }

    fn tools(&self, filter: &Filter) -> Vec<Row> {
        let matches = |row: &&caches::Row| {
            let paths = row.cache.paths.iter().map(|it| it.to_string_lossy());
            filter.matches(&Subject {
                name: row.cache.name.clone(),
                path: paths.collect::<Vec<_>>().join(" "),
                size: row.size,
                ..Subject::default()
            })
        };
        let mut rows: Vec<&caches::Row> = self.tools.rows().iter().filter(matches).collect();
        rows.sort_by_key(|it| it.cache.name.to_lowercase());
        match self.sort {
            Some((Col::Tool(ToolColumn::Name), true)) => rows.reverse(),
            Some((Col::Tool(ToolColumn::Name), false)) => {}
            // What isn't known comes last either way.
            Some((Col::Tool(_), false)) => rows.sort_by_key(|it| it.size.unwrap_or(u64::MAX)),
            _ => rows.sort_by_key(|it| std::cmp::Reverse(it.size)),
        }
        rows.into_iter().map(|it| Row::Tool(Box::new(it.clone()))).collect()
    }
}

impl CheckoutColumn {
    /// What the core sorts by for it; `None`: it isn't sorted by.
    pub fn sorts(self) -> Option<checkouts::Column> {
        Some(match self {
            Self::Name => checkouts::Column::Name,
            Self::Size => checkouts::Column::Size,
            Self::Frees => checkouts::Column::Frees,
            Self::Build => checkouts::Column::Build,
            Self::Dependencies => checkouts::Column::Dependencies,
            Self::Used => checkouts::Column::Changed,
            Self::Files => checkouts::Column::Files,
            Self::Place | Self::Shared | Self::Cache | Self::Other | Self::Path => return None,
        })
    }
}

impl FolderColumn {
    fn sorts(self) -> rows::Column {
        match self {
            Self::Name => rows::Column::Name,
            Self::Frees => rows::Column::Frees,
            Self::Class => rows::Column::Class,
            // The share is the size's, and the files' number isn't sorted by.
            Self::Size | Self::Share | Self::Files => rows::Column::Size,
        }
    }
}
