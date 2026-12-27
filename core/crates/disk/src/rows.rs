//! The rows of a folder that was read: its folders and files with what they
//! are, what of the whole they take and how they changed; and in one row each
//! what is too small to be named and what wasn't looked into.

use std::cmp::Ordering;
use std::path::{Path, PathBuf};

use crate::census::Reading;
use crate::history::Snapshot;
use crate::reclaim::{Item, Source};
use crate::review;
use crate::rules::Class;
use crate::text;
use crate::tree::{Folder, Identity};
use crate::walk::spoken;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Of {
    Folder,
    File,
    /// `Not read: Desktop, Documents — choose one to scan it`
    PassedOver,
    /// `1,204 smaller items`
    Smaller,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub of: Of,
    pub name: String,
    /// Of the folder that is shown, for the last two kinds.
    pub path: PathBuf,
    pub size: u64,
    /// Its size is what was seen: there is more.
    pub is_at_least: bool,
    /// Of the folder that is shown, from 0 to 1.
    pub share: f64,
    /// Since the scan it is compared with; `None`: it isn't in that one.
    pub change: Option<i64>,
    pub class: Option<Class>,
    /// A rule names this folder itself, not one that it lies in.
    pub is_ruled: bool,
    pub comes_back: Option<&'static str>,
    /// `None`: not known.
    pub frees: Option<u64>,
    /// `None`: it is a file.
    pub files: Option<u64>,
    pub is_unreadable: bool,
    /// So many folders under it couldn't be read.
    pub unreadable_below: u64,
    /// Another disk is mounted here: not looked into.
    pub is_other_volume: bool,
    pub identity: Option<Identity>,
}

impl Row {
    fn new(of: Of, name: String, path: PathBuf, size: u64, whole: u64) -> Self {
        Self {
            of,
            name,
            path,
            size,
            is_at_least: false,
            share: if whole == 0 { 0.0 } else { size as f64 / whole as f64 },
            change: None,
            class: None,
            is_ruled: false,
            comes_back: None,
            frees: None,
            files: None,
            is_unreadable: false,
            unreadable_below: 0,
            is_other_volume: false,
            identity: None,
        }
    }

    /// What the person would be asked about. `None`: it is nothing that can be
    /// moved — several things in one row, or another disk.
    pub fn item(&self, reading: &Reading) -> Option<Item> {
        let is_one = matches!(self.of, Of::Folder | Of::File) && !self.is_other_volume;
        let identity = self.identity.filter(|_| is_one)?;
        Some(Item {
            is_unread: self.is_at_least,
            class: self.class,
            is_ruled: self.is_ruled,
            comes_back: self.comes_back,
            size: Some(self.size),
            ..Item::new(self.path.clone(), identity, reading.scan.at)
        })
    }

    /// The same for a question about several.
    pub fn review(&self, reading: &Reading) -> Option<review::Row> {
        Some(review::Row {
            item: self.item(reading)?,
            checkout: reading.how.checkout.clone(),
            scan: reading.scan.path.clone(),
            files: self.files,
            frees: self.frees,
        })
    }
}

impl Reading {
    /// Where its rows are from, for the rules of what may go.
    pub fn source(&self) -> Source {
        Source::Folders {
            root: self.scan.path.clone(),
            volume: self.scan.root.identity.map(|identity| identity.volume),
            is_partial: self.scan.is_partial,
        }
    }

    /// A folder of it, as the person is asked about it. `None`: it isn't in
    /// the reading, or another disk begins there.
    pub fn folder(&self, path: &Path) -> Option<review::Row> {
        let folder = self.scan.folder(path).filter(|folder| !folder.is_other_volume)?;
        let (class, is_ruled) = self.class(path);
        let item = Item {
            is_unread: folder.is_at_least(),
            class,
            is_ruled,
            comes_back: self.classes.comes_back.get(path).copied(),
            size: Some(folder.size),
            ..Item::new(path.to_owned(), folder.identity?, self.scan.at)
        };
        Some(review::Row {
            item,
            checkout: self.how.checkout.clone(),
            scan: self.scan.path.clone(),
            files: Some(folder.file_count),
            frees: self.scan.is_whole().then(|| folder.frees()),
        })
    }

    /// `Scanned 4.2 GB in 48,120 files · 2 folders not readable.`
    pub fn said(&self) -> String {
        let Folder { size, file_count, .. } = self.scan.root;
        let files = text::count(file_count, "file", "files");
        let mut said = format!("Scanned {} in {files}", text::size(size));
        if self.scan.is_partial {
            said.push_str(" — stopped at its bound: at least this much, and not compared");
        }
        if self.scan.unreadable > 0 {
            let folders = text::count(self.scan.unreadable, "folder", "folders");
            said.push_str(&format!(" · {folders} not readable"));
        }
        if self.scan.in_the_cloud > 0 {
            let files = text::count(self.scan.in_the_cloud, "item", "items");
            said.push_str(&format!(" · {files} only in the cloud, not fetched"));
        }
        said + "."
    }

    /// A folder's class: its own rule's, else that of the nearest folder above
    /// it that has one, else what Git says of it. `None`: Git wasn't read. And
    /// whether a rule names this folder itself.
    pub fn class(&self, path: &Path) -> (Option<Class>, bool) {
        let classes = &self.classes;
        if let Some(class) = classes.of(path) {
            return (Some(class), true);
        }
        let Some(top) = self.how.checkout.as_deref() else { return (None, false) };
        let above = path.ancestors().skip(1).take_while(|folder| *folder != top);
        // What lies beside a tool's state is not all state.
        let of_above =
            above.filter_map(|folder| classes.of(folder)).find(|one| *one != Class::State);
        let by_git = || match classes.tracks(path) {
            true => Class::Source,
            false => Class::NotRecognised,
        };
        (of_above.or_else(|| classes.is_read.then(by_git)), false)
    }
}

/// The rows of `shown`, a folder of the reading. `since`: the scan that it is
/// compared with.
pub fn rows(reading: &Reading, shown: &Path, since: Option<&Snapshot>, home: &Path) -> Vec<Row> {
    let scan = &reading.scan;
    let Some(folder) = scan.folder(shown) else { return Vec::new() };
    let knows_frees = scan.is_whole();
    let of_folder = |child: &Folder| {
        let path = shown.join(&child.name);
        let (class, is_ruled) = reading.class(&path);
        let name = text::shown(&child.name.to_string_lossy());
        let before = since.filter(|_| !child.is_other_volume);
        let inside = path.strip_prefix(&scan.path).ok();
        let change = inside.zip(before).and_then(|(path, before)| before.change(path, child.size));
        Row {
            is_at_least: child.is_at_least(),
            change,
            class,
            is_ruled,
            comes_back: reading.classes.comes_back.get(&path).copied(),
            frees: knows_frees.then(|| child.frees()),
            files: Some(child.file_count),
            is_unreadable: child.is_unreadable,
            unreadable_below: child.unreadable_below,
            is_other_volume: child.is_other_volume,
            identity: child.identity,
            ..Row::new(Of::Folder, name, path, child.size, folder.size)
        }
    };
    let mut rows: Vec<Row> = folder.folders.iter().map(of_folder).collect();
    rows.extend(folder.files.iter().map(|file| {
        let name = text::shown(&file.name.to_string_lossy());
        let path = shown.join(&file.name);
        let identity = Some(file.identity);
        Row { identity, ..Row::new(Of::File, name, path, file.size, folder.size) }
    }));
    if shown == scan.path && !scan.passed_over.is_empty() {
        let names = spoken(&scan.passed_over, home).join(", ");
        let name = format!("Not read: {names} — choose one to scan it");
        rows.push(Row::new(Of::PassedOver, name, shown.to_owned(), 0, folder.size));
    }
    let smaller = folder.smaller;
    if smaller.count > 0 {
        let things = if smaller.count == 1 { "item" } else { "items" };
        let name = format!("{} smaller {things}", text::grouped(smaller.count));
        rows.push(Row::new(Of::Smaller, name, shown.to_owned(), smaller.size, folder.size));
    }
    rows
}

/// The folders from the reading's own down to `shown`, for the way back up.
pub fn crumbs(reading: &Reading, shown: &Path, home: &Path) -> Vec<(String, PathBuf)> {
    let root = &reading.scan.path;
    let mut crumbs = vec![(text::path(root, home), root.clone())];
    let Ok(inside) = shown.strip_prefix(root) else { return crumbs };
    let mut path = root.clone();
    for name in inside {
        path.push(name);
        crumbs.push((text::shown(&name.to_string_lossy()), path.clone()));
    }
    crumbs
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Column {
    Name,
    #[default]
    Size,
    Frees,
    Class,
    Change,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Sort {
    pub by: Column,
    /// Otherwise the largest first.
    pub is_ascending: bool,
}

impl Sort {
    /// What isn't known comes last either way, and so does what is no single
    /// thing.
    pub fn order(self, one: &Row, other: &Row) -> Ordering {
        let turned = |order: Ordering| if self.is_ascending { order } else { order.reverse() };
        let is_rest = |row: &Row| matches!(row.of, Of::PassedOver | Of::Smaller);
        let known = |one: Option<i128>, other: Option<i128>| match (one, other) {
            (Some(one), Some(other)) => turned(one.cmp(&other)),
            (one, other) => other.is_some().cmp(&one.is_some()),
        };
        let name = |row: &Row| row.name.to_lowercase();
        let class = |row: &Row| row.class.map_or("", Class::title);
        let order = match self.by {
            Column::Name => turned(name(one).cmp(&name(other))),
            Column::Size => turned(one.size.cmp(&other.size)),
            Column::Class => turned(class(one).cmp(class(other))),
            Column::Frees => known(one.frees.map(i128::from), other.frees.map(i128::from)),
            Column::Change => known(one.change.map(i128::from), other.change.map(i128::from)),
        };
        let rest = is_rest(one).cmp(&is_rest(other));
        rest.then(order).then_with(|| name(one).cmp(&name(other)))
    }
}

#[cfg(test)]
mod tests {
    use std::ops::ControlFlow;
    use std::time::Duration;

    use super::*;
    use crate::census::How;
    use crate::classify::Classes;
    use crate::made::{Disk, MB};
    use crate::system::Os;
    use crate::walk::scan;

    fn reading(disk: &Disk, classes: Classes) -> Reading {
        let mut going = |_| ControlFlow::Continue(());
        let how = How::checkout("/w/shop");
        let apart = [PathBuf::from("/w/shop/Desktop")];
        let scan = scan(disk, Os::HERE, Path::new("/w/shop"), &apart, how.limits, &mut going);
        Reading::new(scan.unwrap(), classes, how, (Duration::ZERO, Duration::ZERO))
    }

    fn shop() -> Disk {
        let disk = Disk::default();
        disk.file("/w/shop/target/debug/app", 60 * MB);
        disk.file("/w/shop/src/video.bin", 20 * MB);
        disk.file("/w/shop/notes/x", 5 * MB);
        disk.file("/w/shop/data.db", 10 * MB);
        disk.file("/w/shop/small", 2_000).file("/w/shop/Desktop/x", MB);
        disk.file("/w/shop/other/x", MB).with("/w/shop/other", |node| {
            node.look.identity = Identity::new(9, 9);
        });
        disk
    }

    fn classes() -> Classes {
        Classes {
            by_path: [("/w/shop/target".into(), Class::Build)].into(),
            comes_back: [("/w/shop/target".into(), "cargo build")].into(),
            tracked: ["/w/shop/src".into()].into(),
            is_read: true,
        }
    }

    const HOME: &str = "/w/shop";

    #[test]
    fn a_folders_rows_say_what_each_is() {
        let reading = reading(&shop(), classes());
        let top = Path::new("/w/shop");
        let all = rows(&reading, top, None, Path::new(HOME));
        let said: Vec<_> = all.iter().map(|row| (row.of, &*row.name, row.class)).collect();
        assert_eq!(
            said,
            [
                (Of::Folder, "target", Some(Class::Build)),
                (Of::Folder, "src", Some(Class::Source)),
                (Of::Folder, "notes", Some(Class::NotRecognised)),
                (Of::Folder, "other", Some(Class::NotRecognised)),
                (Of::File, "data.db", None),
                (Of::PassedOver, "Not read: Desktop — choose one to scan it", None),
                (Of::Smaller, "1 smaller item", None),
            ]
        );
        assert!((all[0].share - 60.0 / 95.0).abs() < 1e-3, "{}", all[0].share);
        assert_eq!((all[0].comes_back, all[0].is_ruled), (Some("cargo build"), true));
        assert_eq!((all[0].frees, all[0].files), (Some(60 * MB), Some(1)));
        // In a folder that a rule names, everything is of its class, and no
        // rule's own.
        let inside = rows(&reading, Path::new("/w/shop/target"), None, Path::new(HOME));
        assert_eq!((inside[0].class, inside[0].is_ruled), (Some(Class::Build), false));
        assert!(rows(&reading, Path::new("/w/shop/none"), None, Path::new(HOME)).is_empty());
        let crumbs = crumbs(&reading, Path::new("/w/shop/target/debug"), Path::new("/w"));
        let names: Vec<&str> = crumbs.iter().map(|(name, _)| &**name).collect();
        assert_eq!((names[1], names[2], crumbs.len()), ("target", "debug", 3));
    }

    #[test]
    fn only_one_thing_can_be_asked_about() {
        let reading = reading(&shop(), classes());
        let all = rows(&reading, Path::new("/w/shop"), None, Path::new(HOME));
        let can: Vec<bool> = all.iter().map(|row| row.item(&reading).is_some()).collect();
        assert_eq!(can, [true, true, true, false, true, false, false]);
        let review = all[0].review(&reading).unwrap();
        assert_eq!((review.item.class, review.item.is_ruled), (Some(Class::Build), true));
        assert_eq!(review.checkout.as_deref(), Some(Path::new("/w/shop")));
    }

    #[test]
    fn they_are_compared_with_the_scan_before() {
        let disk = shop();
        let before = Snapshot::of(&reading(&disk, classes()).scan);
        disk.file("/w/shop/target/debug/more", 8 * MB).file("/w/shop/fresh/x", 3 * MB);
        let reading = reading(&disk, Classes::default());
        let mut all = rows(&reading, Path::new("/w/shop"), Some(&before), Path::new(HOME));
        all.sort_by(|a, b| Sort { by: Column::Change, is_ascending: false }.order(a, b));
        let said: Vec<_> = all.iter().map(|row| (&*row.name, row.change)).collect();
        assert_eq!(
            said[..3],
            [("target", Some(8 * MB as i64)), ("notes", Some(0)), ("src", Some(0))]
        );
        assert_eq!(all[3].change, None, "it wasn't there, or it is a file");
        assert!(all.iter().all(|row| row.class.is_none()), "Git wasn't read");
        all.sort_by(|a, b| Sort { by: Column::Size, is_ascending: true }.order(a, b));
        let names: Vec<&str> = all.iter().map(|row| &*row.name).collect();
        assert_eq!((names[0], names[1], names[5]), ("other", "fresh", "target"));
        assert!(names[7].contains("smaller") || names[7].contains("Not read"), "last either way");
    }

    #[test]
    fn a_reading_says_how_much_it_saw() {
        let mut one = reading(&shop(), classes());
        assert_eq!(one.said(), "Scanned 95 MB in 5 files.");
        one.scan.is_partial = true;
        one.scan.unreadable = 1;
        one.scan.in_the_cloud = 3;
        assert_eq!(
            one.said(),
            "Scanned 95 MB in 5 files — stopped at its bound: at least this much, and not compared \
             · 1 folder not readable · 3 items only in the cloud, not fetched."
        );
    }
}
