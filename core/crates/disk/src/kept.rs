//! The checkouts' last whole readings, kept so that the next run of Overterm
//! shows them, each with its age, until it has read them again.
//!
//! Kept is what a checkpoint keeps, sizes by checkout and class: no folder's
//! name below a class, no count of files, no time of a change. A figure of an
//! earlier run is never compared with, and no agent is told it.

use std::collections::HashMap;
use std::io;
use std::path::{Path, PathBuf};

use jiff::{SignedDuration, Timestamp};
use serde_json::{Map, Value};

use crate::checkout::{Figures, Whole};
use crate::files;
use crate::rules::Class;
use crate::text;

/// In the folder that Disk keeps its files in.
pub const FILE: &str = "readings.json";
/// An older one isn't shown, and goes.
const KEPT_FOR: SignedDuration = SignedDuration::from_hours(30 * 24);
/// So many checkouts are kept, those that were read last.
const MOST: usize = 200;

#[derive(Debug, Clone, PartialEq)]
pub struct Reading {
    pub path: PathBuf,
    pub at: Timestamp,
    /// With [`Figures::kept`] set: it is of an earlier run.
    pub figures: Figures,
}

/// The classes a size is kept of, by the names they are written with.
const CLASSES: [(&str, Class); 5] = [
    ("build", Class::Build),
    ("dependencies", Class::Dependencies),
    ("cache", Class::Cache),
    ("source", Class::Source),
    ("other", Class::NotRecognised),
];

impl Reading {
    /// Of a reading that this run made. `None`: not all of it was seen, it
    /// changed since, or it is a kept one itself.
    pub fn of(path: &Path, figures: &Figures, at: Timestamp) -> Option<Self> {
        if figures.is_partial || figures.is_stale || figures.kept.is_some() {
            return None;
        }
        let figures = Figures { files: 0, changed: None, kept: Some(at), ..figures.clone() };
        Some(Self { path: path.to_owned(), at, figures })
    }

    /// `None`: a path that isn't text can't be written down.
    fn json(&self) -> Option<Value> {
        let mut all = Map::new();
        all.insert("path".into(), self.path.to_str()?.into());
        all.insert("date".into(), files::time(self.at));
        all.insert("size".into(), self.figures.size.into());
        if let Some(frees) = self.figures.frees {
            all.insert("frees".into(), frees.into());
        }
        for (name, class) in CLASSES {
            all.insert(name.into(), self.figures.of_class(class).into());
        }
        let whole = self.figures.whole.as_ref();
        let others = whole.into_iter().flat_map(|whole| &whole.others);
        let others: Option<Vec<Value>> = others.map(|path| Some(path.to_str()?.into())).collect();
        all.insert("covers".into(), others?.into());
        if let Some(whole) = whole {
            all.insert("wholeSize".into(), whole.size.into());
            if let Some(frees) = whole.frees {
                all.insert("wholeFrees".into(), frees.into());
            }
        }
        Some(all.into())
    }

    fn read(json: &Value) -> Option<Self> {
        let number = |key: &str| json.get(key).and_then(Value::as_u64);
        let at = files::time_of(json.get("date")?)?;
        let sizes = CLASSES.into_iter().filter_map(|(name, class)| Some((class, number(name)?)));
        let others = json.get("covers").and_then(Value::as_array).map(Vec::as_slice);
        let others = others.unwrap_or_default().iter().filter_map(Value::as_str);
        let figures = Figures {
            size: number("size")?,
            frees: number("frees"),
            by_class: sizes.filter(|(_, size)| *size > 0).collect(),
            whole: number("wholeSize").map(|size| Whole {
                size,
                frees: number("wholeFrees"),
                others: others.map(PathBuf::from).collect(),
            }),
            kept: Some(at),
            ..Figures::default()
        };
        Some(Self { path: json.get("path")?.as_str()?.into(), at, figures })
    }
}

/// Those that are still shown, by path.
fn pruned(mut all: Vec<Reading>, now: Timestamp) -> Vec<Reading> {
    // One of the future is of a clock that was wrong.
    let ahead = SignedDuration::from_secs(60);
    all.retain(|one| {
        let age = now.duration_since(one.at);
        age <= KEPT_FOR && age >= -ahead
    });
    all.sort_by_key(|one| std::cmp::Reverse(one.at));
    all.truncate(MOST);
    all.sort_by(|a, b| a.path.cmp(&b.path));
    all
}

/// What is kept in `folder`.
pub fn load(folder: &Path, now: Timestamp) -> Vec<Reading> {
    pruned(files::list(&folder.join(FILE), Reading::read), now)
}

/// Lays this run's readings over those that are kept, and gives all of them. An
/// older one never takes a newer one's place.
pub fn keep(folder: &Path, newer: Vec<Reading>, now: Timestamp) -> io::Result<Vec<Reading>> {
    let list = load(folder, now);
    let mut all: HashMap<PathBuf, Reading> =
        list.iter().map(|one| (one.path.clone(), one.clone())).collect();
    for one in newer {
        if all.get(&one.path).is_none_or(|before| before.at < one.at) {
            all.insert(one.path.clone(), one);
        }
    }
    let all = pruned(all.into_values().collect(), now);
    if all != list {
        files::write(&folder.join(FILE), all.iter().filter_map(Reading::json).collect())?;
    }
    Ok(all)
}

/// The person doesn't want them kept: the file goes.
pub fn forget(folder: &Path) -> io::Result<()> {
    files::remove(&folder.join(FILE))
}

/// `3 min ago`, `5 h ago`, `2 d ago`.
pub fn age(at: Timestamp, now: Timestamp) -> String {
    let seconds = now.duration_since(at).as_secs().max(0);
    match seconds {
        ..3_600 => format!("{} min ago", (seconds / 60).max(1)),
        3_600..86_400 => format!("{} h ago", seconds / 3_600),
        _ => format!("{} d ago", seconds / 86_400),
    }
}

/// Under the list while it shows some; `day` says the oldest one's day.
pub fn note<'a>(
    shown: impl IntoIterator<Item = &'a Figures>,
    day: impl Fn(Timestamp) -> String,
) -> Option<String> {
    let kept: Vec<Timestamp> = shown.into_iter().filter_map(|figures| figures.kept).collect();
    let oldest = *kept.iter().min()?;
    Some(format!(
        "{} shown as read {} or later — the last run’s readings, until each is read again",
        text::count(kept.len() as u64, "checkout", "checkouts"),
        day(oldest)
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(text: &str) -> Timestamp {
        text.parse().unwrap()
    }

    const NOW: &str = "2026-12-01T12:00:00Z";

    fn figures(build: u64) -> Figures {
        Figures {
            size: build + 10,
            frees: Some(build),
            by_class: [(Class::Build, build), (Class::NotRecognised, 10)].into(),
            files: 7,
            changed: Some(at(NOW)),
            whole: Some(Whole {
                size: build + 50,
                frees: None,
                others: ["/w/app/.worktrees/a".into()].into(),
            }),
            ..Figures::default()
        }
    }

    fn reading(path: &str, build: u64, read: &str) -> Reading {
        Reading::of(Path::new(path), &figures(build), at(read)).unwrap()
    }

    #[test]
    fn a_reading_is_there_in_the_next_run_with_sizes_and_nothing_else() {
        let folder = tempfile::tempdir().unwrap();
        let one = reading("/w/app", 100, "2026-12-01T10:00:00Z");
        let kept = keep(folder.path(), vec![one.clone()], at(NOW)).unwrap();
        assert_eq!(kept, std::slice::from_ref(&one));
        assert_eq!(load(folder.path(), at(NOW)), kept);
        assert_eq!((one.figures.files, one.figures.changed), (0, None));
        assert_eq!(one.figures.kept, Some(one.at));
        let text = std::fs::read_to_string(folder.path().join(FILE)).unwrap();
        assert!(text.contains(r#""date":"2026-12-01T10:00:00Z""#), "{text}");
        forget(folder.path()).unwrap();
        assert!(load(folder.path(), at(NOW)).is_empty());
    }

    #[test]
    fn only_a_whole_reading_of_this_run_is_kept() {
        let of = |change: fn(&mut Figures)| {
            let mut figures = figures(1);
            change(&mut figures);
            Reading::of(Path::new("/w"), &figures, at(NOW))
        };
        assert!(of(|_| {}).is_some());
        assert!(of(|figures| figures.is_partial = true).is_none());
        assert!(of(|figures| figures.is_stale = true).is_none());
        assert!(of(|figures| figures.kept = Some(Timestamp::UNIX_EPOCH)).is_none());
    }

    #[test]
    fn an_older_one_never_takes_a_newer_ones_place() {
        let folder = tempfile::tempdir().unwrap();
        let put = |build, read| {
            let all = keep(folder.path(), vec![reading("/w/app", build, read)], at(NOW)).unwrap();
            all[0].figures.of_class(Class::Build)
        };
        assert_eq!(put(1, "2026-12-01T10:00:00Z"), 1);
        assert_eq!(put(2, "2026-12-01T09:00:00Z"), 1);
        assert_eq!(put(3, "2026-12-01T11:00:00Z"), 3);
    }

    #[test]
    fn it_is_kept_for_a_month_and_so_many() {
        let old = vec![
            reading("/old", 1, "2026-10-31T12:00:00Z"),
            reading("/ahead", 1, "2026-12-01T12:05:00Z"),
            reading("/w", 1, "2026-11-02T12:00:00Z"),
        ];
        let left = pruned(old, at(NOW));
        assert_eq!(left.iter().map(|one| one.path.to_str().unwrap()).collect::<Vec<_>>(), ["/w"]);
        let many = (0..MOST as i64 + 5).map(|number| Reading {
            path: format!("/{number:04}").into(),
            at: at(NOW) - SignedDuration::from_secs(number),
            figures: figures(1),
        });
        let left = pruned(many.collect(), at(NOW));
        assert_eq!((left.len(), &*left[MOST - 1].path), (MOST, Path::new("/0199")));
    }

    #[test]
    fn its_age_in_words() {
        let ago = |seconds| age(at(NOW) - SignedDuration::from_secs(seconds), at(NOW));
        let said = [0, 200, 3_600, 86_399, 180_000].map(ago);
        assert_eq!(said, ["1 min ago", "3 min ago", "1 h ago", "23 h ago", "2 d ago"]);
        assert_eq!(age(at(NOW) + SignedDuration::from_secs(9), at(NOW)), "1 min ago");
        let shown = [reading("/a", 1, NOW).figures, Figures::default()];
        let said = note(&shown, |_| "Dec 1".to_owned()).unwrap();
        assert!(said.starts_with("1 checkout shown as read Dec 1 or later — "), "{said}");
        assert_eq!(note(&shown[1..], |_| String::new()), None);
    }
}
