//! Rows that a feature adds to the list of caches: the simulators, a cache of
//! the app's own. Each is checked before anybody sees it: a path outside the
//! feature's own folders is dropped, and a command is one of those that
//! [`Typed`] can be made of.

use std::path::{Path, PathBuf};

use jiff::tz::TimeZone;
use jiff::{Timestamp, ToSpan as _};

use crate::caches::{Cache, Clean, Row, SOURCE, State};
use crate::classify::is_plain;

/// A command that a feature may have typed into a tab.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Typed(String);

impl Typed {
    /// Deletes the simulators whose system isn't installed any more.
    pub fn unavailable_simulators() -> Self {
        Self("xcrun simctl delete unavailable".to_owned())
    }

    /// Deletes a simulator's system. `None`: `id` is not what `simctl` calls
    /// one, a UUID.
    pub fn simulator_system(id: &str) -> Option<Self> {
        let is_right = |(at, one): (usize, char)| match at {
            8 | 13 | 18 | 23 => one == '-',
            _ => one.is_ascii_hexdigit(),
        };
        let is_id = id.len() == 36 && id.chars().enumerate().all(is_right);
        is_id.then(|| Self(format!("xcrun simctl runtime delete {id}")))
    }

    pub fn line(&self) -> &str {
        &self.0
    }
}

/// What can be done about a row.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Does {
    Types(Typed),
    /// Its folder goes to the trash: one of the app's own caches.
    Trashes,
    /// Nothing: why.
    Nothing(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SourceRow {
    pub id: String,
    pub name: String,
    /// `None`: not known.
    pub size: Option<u64>,
    /// At least that much.
    pub is_partial: bool,
    pub note: String,
    pub path: Option<PathBuf>,
    pub does: Does,
    pub last_used: Option<Timestamp>,
    /// It costs more than time.
    pub is_strong: bool,
}

/// A feature with rows of its own.
pub trait Source: Send + Sync {
    fn id(&self) -> &str;

    /// The only folders that its rows may name.
    fn roots(&self) -> Vec<PathBuf>;

    /// Reads them now, and blocks for it. None where the feature has nothing on
    /// this computer.
    fn read(&self) -> Vec<SourceRow>;

    /// Why nothing of it goes to the trash now: a run of the tool uses it.
    /// Asked before the question and once more after it.
    fn busy(&self) -> Option<String> {
        None
    }
}

/// A feature's rows, read and checked.
pub fn rows(source: &dyn Source, now: Timestamp, zone: &TimeZone) -> Vec<Row> {
    let roots = source.roots();
    let rows = source.read().into_iter();
    rows.map(|row| checked(row, source.id(), &roots, now, zone)).collect()
}

/// `last used Dec 1`, with the year where it isn't this one.
fn last_used(at: Timestamp, now: Timestamp, zone: &TimeZone) -> String {
    let (at, now) = (at.to_zoned_datetime(zone.clone()), now.to_zoned_datetime(zone.clone()));
    let is_near = at.checked_add(1.year()).is_ok_and(|later| later > now);
    let form = if is_near { "last used %b %-d" } else { "last used %b %-d, %Y" };
    at.strftime(form).to_string()
}

fn checked(
    row: SourceRow,
    source: &str,
    roots: &[PathBuf],
    now: Timestamp,
    zone: &TimeZone,
) -> Row {
    let is_in = |path: &Path| is_plain(path) && roots.iter().any(|root| path.starts_with(root));
    let path = row.path.filter(|path| is_in(path));
    let clean = match (row.does, &path) {
        (Does::Types(typed), _) => Clean::Command { line: typed.line().to_owned(), dry_run: None },
        // Never one of its folders itself, only what is in them.
        (Does::Trashes, Some(path)) if !roots.contains(path) => Clean::Trash(vec![path.clone()]),
        (Does::Trashes, _) => Clean::Nothing("it isn’t in the folders of its feature".to_owned()),
        (Does::Nothing(why), _) => Clean::Nothing(why),
    };
    let mut note = row.note;
    if let Some(at) = row.last_used {
        if !note.is_empty() {
            note.push_str(" · ");
        }
        note.push_str(&last_used(at, now, zone));
    }
    let id = format!("{SOURCE}{source}:{}", row.id);
    let paths = path.into_iter().collect();
    let cache =
        Cache { is_strong: row.is_strong, ..Cache::new(&id, &row.name, paths, clean, &note) };
    match row.size {
        Some(size) => Row { is_partial: row.is_partial, ..Row::of_size(cache, size) },
        None => Row::new(cache, State::Unreadable("not known".to_owned())),
    }
}

/// The feature that a row came from; `None`: it is a tool's.
pub fn source_of<'a>(sources: &'a [Box<dyn Source>], row: &str) -> Option<&'a dyn Source> {
    let (id, _) = row.strip_prefix(SOURCE)?.split_once(':')?;
    sources.iter().map(|source| &**source).find(|source| source.id() == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Own(Vec<SourceRow>);

    fn root() -> PathBuf {
        PathBuf::from(if cfg!(windows) { "C:/h/own" } else { "/h/own" })
    }

    impl Source for Own {
        fn id(&self) -> &str {
            "own"
        }

        fn roots(&self) -> Vec<PathBuf> {
            vec![root()]
        }

        fn read(&self) -> Vec<SourceRow> {
            self.0.clone()
        }
    }

    fn row(path: &str, does: Does) -> SourceRow {
        SourceRow {
            id: "a".to_owned(),
            name: "A".to_owned(),
            size: Some(5),
            is_partial: true,
            note: "again".to_owned(),
            path: Some(root().join(path)),
            does,
            last_used: Some("2026-11-30T12:00:00Z".parse().unwrap()),
            is_strong: true,
        }
    }

    fn read(row: SourceRow) -> Row {
        let now = "2026-12-02T12:00:00Z".parse().unwrap();
        rows(&Own(vec![row]), now, &TimeZone::UTC).remove(0)
    }

    #[test]
    fn a_path_outside_its_folders_is_dropped() {
        let inside = read(row("cache", Does::Trashes));
        assert_eq!(inside.cache.id, "source:own:a");
        assert_eq!(inside.cache.clean, Clean::Trash(vec![root().join("cache")]));
        assert_eq!(inside.cache.note, "again · last used Nov 30");
        assert!(inside.is_partial && inside.cache.is_strong);
        for outside in ["", "../other", "cache/../../other"] {
            let row = read(row(outside, Does::Trashes));
            assert!(matches!(row.cache.clean, Clean::Nothing(_)), "{outside}: {row:?}");
        }
        assert!(read(row("../other", Does::Trashes)).cache.paths.is_empty());
    }

    #[test]
    fn only_a_few_commands_can_be_typed() {
        let id = "6F2A3E10-8C77-4E0B-9D5A-1B2C3D4E5F60";
        let typed = Typed::simulator_system(id).unwrap();
        assert_eq!(typed.line(), format!("xcrun simctl runtime delete {id}"));
        for not in [
            "all",
            "",
            "6F2A3E10-8C77-4E0B-9D5A-1B2C3D4E5F6;",
            "6F2A3E1018C7714E0B19D5A11B2C3D4E5F60",
        ] {
            assert_eq!(Typed::simulator_system(not), None, "{not}");
        }
        let row = read(SourceRow { size: None, ..row("x", Does::Types(typed)) });
        assert_eq!(row.state, State::Unreadable("not known".to_owned()));
        assert!(row.next_command().is_some_and(|(line, is_dry)| line.ends_with(id) && !is_dry));
    }

    #[test]
    fn a_row_finds_its_feature() {
        let sources: Vec<Box<dyn Source>> = vec![Box::new(Own(vec![]))];
        assert!(source_of(&sources, "source:own:a:b").is_some());
        assert!(
            source_of(&sources, "source:other:a").is_none() && source_of(&sources, "npm").is_none()
        );
    }
}
