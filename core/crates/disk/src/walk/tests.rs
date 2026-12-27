use super::*;
use crate::made::{Disk, MB, paths};
use crate::system::Computer;
use crate::text::slashed;

fn on(_: Seen) -> ControlFlow<()> {
    ControlFlow::Continue(())
}

fn walked(disk: &Disk, root: &str) -> Scan {
    scan(disk, Os::Mac, Path::new(root), &[], Limits::default(), &mut on).unwrap()
}

/// Every kept folder and file with its size.
fn rows(scan: &Scan) -> Vec<(String, u64)> {
    let mut rows = Vec::new();
    scan.each(|path, folder| {
        rows.push((slashed(&path.to_string_lossy()), folder.size));
        for file in &folder.files {
            rows.push((slashed(&path.join(&file.name).to_string_lossy()), file.size));
        }
    });
    rows
}

fn row(path: &str, size: u64) -> (String, u64) {
    (path.to_owned(), size)
}

#[test]
fn folders_add_up_and_the_small_ones_are_one_figure() {
    let disk = Disk::default();
    disk.file("/w/big/one", 30 * MB)
        .file("/w/big/deep/two", 50 * MB)
        .file("/w/small/three", MB / 2);
    disk.file("/w/four", 7 * MB).link("/w/link").folder("/w/empty");
    let scan = walked(&disk, "/w");
    let expected = [
        row("/w", 87 * MB + MB / 2),
        row("/w/four", 7 * MB),
        row("/w/big", 80 * MB),
        row("/w/big/one", 30 * MB),
        row("/w/big/deep", 50 * MB),
        row("/w/big/deep/two", 50 * MB),
    ];
    assert_eq!(rows(&scan), expected);
    assert_eq!(scan.root.file_count, 4);
    assert_eq!(scan.root.smaller, Smaller { count: 2, size: MB / 2 });
    assert_eq!(scan.root.newest, Some(1_000));
    let mut top = scan.top.clone();
    top.sort();
    let all = [("big", 80 * MB), ("empty", 0), ("four", 7 * MB), ("small", MB / 2)];
    assert_eq!(top, all.map(|(name, size)| (name.into(), size)));
    assert!(scan.is_whole() && !scan.root.is_at_least());
}

#[test]
fn only_a_folders_largest_files_have_a_row() {
    let disk = Disk::default();
    for number in 0..1_000 {
        disk.file(&format!("/w/{number}"), 2 * MB + number);
    }
    let scan = walked(&disk, "/w");
    assert_eq!(scan.root.files.len(), FILES_OF_A_FOLDER);
    assert_eq!(scan.root.files[0].name, "999");
    assert_eq!(scan.root.smaller.count, 970);
    let named: u64 = scan.root.files.iter().map(|file| file.size).sum();
    assert_eq!(named + scan.root.smaller.size, scan.root.size);
}

#[test]
fn what_isnt_looked_into() {
    let disk = Disk::default();
    disk.file("/h/Documents/one", 5 * MB).file("/h/Library/CloudStorage/two", 5 * MB);
    disk.file("/h/mounted/three", 5 * MB).with("/h/mounted", |node| node.is_mount = true);
    disk.file("/h/other/four", 5 * MB);
    disk.with("/h/other", |node| node.look.identity = Identity::new(9, 1));
    disk.file("/h/cloud/five", 5 * MB).with("/h/cloud", |node| node.look.is_in_the_cloud = true);
    disk.file("/h/late/six", 5 * MB).with("/h/late", |node| node.trouble = Some(Trouble::Gone));
    disk.file("/h/no/seven", 5 * MB).with("/h/no", |node| node.trouble = Some(Trouble::Refused));
    disk.file("/h/six", 0).with("/h/six", |node| node.look.is_in_the_cloud = true);
    let home = Path::new("/h");
    let apart = protected(Os::Mac, home);
    let scan = scan(&disk, Os::Mac, home, &apart, Limits::default(), &mut on).unwrap();
    assert_eq!(scan.root.size, 0);
    assert_eq!(scan.passed_over, paths(&["/h/Documents", "/h/Library/CloudStorage"]));
    assert_eq!(spoken(&scan.passed_over, home), ["Documents", "cloud folders"]);
    assert_eq!((scan.unreadable, scan.in_the_cloud), (1, 2));
    assert_eq!(scan.root.unreadable_below, 1);
    let mut names: Vec<_> = scan.root.folders.iter().map(|folder| &folder.name).collect();
    names.sort();
    assert_eq!(names, ["mounted", "no", "other"], "rows without a size");
    // What it starts in was chosen by the person.
    let inside = Path::new("/h/Documents");
    let scan = super::scan(&disk, Os::Mac, inside, &apart, Limits::default(), &mut on).unwrap();
    assert_eq!((scan.root.size, scan.passed_over.len()), (5 * MB, 0));
    assert!(protected(Os::Linux, home).is_empty() && protected(Os::Windows, home).is_empty());
}

#[test]
fn a_folder_that_isnt_there_or_isnt_one_is_not_read() {
    let disk = Disk::default();
    disk.file("/w/file", MB);
    for root in ["/w/gone", "/w/file"] {
        let scan = walked(&disk, root);
        assert!(scan.root.is_unreadable && scan.root.is_at_least(), "{root}");
        assert_eq!((scan.unreadable, scan.root.size), (1, 0));
    }
}

#[test]
fn a_bound_ends_it_and_says_so() {
    let disk = Disk::default();
    for number in 0..20 {
        disk.file(&format!("/w/{}/{number}", number % 4), 2 * MB);
    }
    let limits = Limits { entries: 12, ..Limits::default() };
    let scan = super::scan(&disk, Os::Mac, Path::new("/w"), &[], limits, &mut on).unwrap();
    assert!(scan.is_partial && scan.root.is_cut && !scan.is_whole());
    assert_eq!(scan.root.size, 16 * MB, "4 folders and 8 files were seen");
    let limits = Limits { time: Duration::ZERO, ..Limits::default() };
    let scan = super::scan(&disk, Os::Mac, Path::new("/w"), &[], limits, &mut on).unwrap();
    assert!(scan.is_partial && scan.root.size == 0);

    // Too deep is left out, and what lies beside it isn't.
    disk.file("/d/1/2/3/deep", 9 * MB).file("/d/1/beside", 2 * MB).file("/d/z/last", 3 * MB);
    let limits = Limits { depth: 2, ..Limits::default() };
    let scan = super::scan(&disk, Os::Mac, Path::new("/d"), &[], limits, &mut on).unwrap();
    assert_eq!(scan.root.size, 5 * MB);
    assert!(scan.is_partial && scan.folder(Path::new("/d/1")).unwrap().is_cut);
    assert!(!scan.folder(Path::new("/d/z")).unwrap().is_cut);
}

#[test]
fn nobody_wants_it_any_more() {
    let disk = Disk::default();
    disk.file("/w/a/b/one", MB);
    let asked = std::cell::Cell::new(0);
    let mut stop = |_: Seen| {
        asked.set(asked.get() + 1);
        ControlFlow::Break(())
    };
    let limits = Limits::default();
    let answer = scan(&disk, Os::Mac, Path::new("/w"), &[], limits, &mut stop);
    assert_eq!(answer, Err(Stopped));
    assert_eq!(asked.get(), 1);
    assert_eq!(total(&disk, &paths(&["/w"]), limits, &mut stop), Err(Stopped));
}

#[test]
fn a_file_with_several_names_counts_once_and_goes_with_the_last() {
    for hides_names in [false, true] {
        let disk = Disk::hiding_names(hides_names);
        disk.names(&["/w/a/x", "/w/b/x", "/w/b/deep/x"], 10 * MB, 0);
        disk.names(&["/w/b/deep/y", "/w/b/y"], 20 * MB, 1);
        disk.file("/w/a/z", 5 * MB);
        let scan = walked(&disk, "/w");
        assert_eq!(scan.root.size, 35 * MB, "{hides_names}");
        assert_eq!(scan.root.held, 20 * MB, "one of y's names is elsewhere");
        let frees = |path: &str| scan.folder(Path::new(path)).unwrap().frees();
        assert_eq!(frees("/w/a"), 5 * MB);
        assert_eq!(frees("/w/b"), 0);
        let both = paths(&["/w/a", "/w/b"]);
        assert_eq!(scan.shared.frees(&both, 35 * MB), 15 * MB);

        let sum = |of: &[&str]| total(&disk, &paths(of), Limits::CACHE, &mut on).unwrap().unwrap();
        let all = sum(&["/w/a", "/w/b"]);
        assert_eq!((all.size, all.frees, all.files), (35 * MB, 15 * MB, 6));
        let one = sum(&["/w/a"]);
        assert_eq!((one.size, one.frees), (15 * MB, 5 * MB), "{hides_names}");
    }
}

#[test]
fn clones_count_in_full_and_free_only_together() {
    let disk = Disk::default();
    disk.clones(&["/w/a/x", "/w/b/x"], 10 * MB, 0).file("/w/a/y", 3 * MB);
    let scan = walked(&disk, "/w");
    assert_eq!((scan.root.size, scan.root.frees()), (23 * MB, 13 * MB));
    assert_eq!(scan.folder(Path::new("/w/a")).unwrap().frees(), 3 * MB);
    let silent = Disk::sharing_silently();
    silent.file("/w/x", MB);
    assert!(!walked(&silent, "/w").is_whole(), "the disk doesn't say what is shared");
}

#[test]
fn a_total_of_what_isnt_there_is_none_and_not_zero() {
    let disk = Disk::default();
    disk.file("/c/one", 3 * MB).folder("/c/empty").file("/c/no/x", MB);
    disk.with("/c/no", |node| node.trouble = Some(Trouble::Refused));
    let sum = |of: &[&str], limits| total(&disk, &paths(of), limits, &mut on).unwrap();
    assert_eq!(sum(&["/gone"], Limits::CACHE), None);
    let empty = sum(&["/c/empty", "/gone"], Limits::CACHE).unwrap();
    assert_eq!((empty, empty.is_at_least()), (Total::default(), false));
    let one = sum(&["/c/one"], Limits::CACHE).unwrap();
    assert_eq!((one.size, one.files, one.frees), (3 * MB, 1, 3 * MB));
    assert!(sum(&["/c/no"], Limits::CACHE).unwrap().is_at_least());
    let few = Limits { entries: 1, ..Limits::CACHE };
    assert!(sum(&["/c"], few).unwrap().is_partial);
}

/// The system's own figures of a tree that the test made.
#[test]
fn a_real_tree_is_as_its_files_say() {
    let folder = tempfile::tempdir().unwrap();
    let root = Computer.real(folder.path()).unwrap();
    std::fs::create_dir_all(root.join("a/b/c")).unwrap();
    std::fs::create_dir(root.join("empty")).unwrap();
    for (path, length) in [("a/one", 3_000_000), ("a/b/two", 1_500_000), ("a/b/c/three", 10)] {
        std::fs::write(root.join(path), vec![7; length]).unwrap();
    }
    std::fs::hard_link(root.join("a/one"), root.join("a/b/again")).unwrap();
    let look = |path: &str| Computer.look(&root.join(path)).unwrap();
    let own = ["", "a", "a/b", "a/b/c", "empty"].map(|path| look(path).size);
    let files = ["a/one", "a/b/two", "a/b/c/three"].map(|path| look(path).size);
    let expected: u64 = own.iter().chain(&files).sum();
    assert!(files[0] >= 3_000_000, "{files:?}");

    let limits = Limits::default();
    let scan = scan(&Computer, Os::HERE, &root, &[], limits, &mut on).unwrap();
    assert_eq!((scan.root.size, scan.root.file_count), (expected, 4));
    assert_eq!((scan.unreadable, scan.in_the_cloud, scan.is_partial), (0, 0, false));
    assert_eq!(scan.root.identity, Some(look("").identity));
    let a = scan.folder(&root.join("a")).unwrap();
    assert_eq!(a.identity, Some(look("a").identity));
    assert_eq!(a.folders[0].identity, Some(look("a/b").identity));
    let large = a.files.iter().chain(&a.folders[0].files).max_by_key(|file| file.size).unwrap();
    assert_eq!(large.identity, look("a/one").identity);
    assert!(a.newest.unwrap() > 1_700_000_000);
    if scan.is_whole() {
        assert_eq!(scan.root.held, 0, "both names are here");
        assert!(a.folders[0].held + a.frees() >= files[0], "one of them is outside of b");
    }
    let all = total(&Computer, &[root.join("a")], Limits::CACHE, &mut on).unwrap().unwrap();
    assert_eq!((all.size, all.files, all.frees), (expected - own[0] - own[4], 4, all.size));
    let one = total(&Computer, &[root.join("a/b")], Limits::CACHE, &mut on).unwrap().unwrap();
    assert_eq!(one.size - one.frees, files[0]);
}

/// Neither the link itself nor what it leads to.
#[cfg(unix)]
#[test]
fn a_link_is_not_followed_but_where_it_starts() {
    let folder = tempfile::tempdir().unwrap();
    let root = Computer.real(folder.path()).unwrap();
    std::fs::create_dir_all(root.join("far")).unwrap();
    std::fs::create_dir_all(root.join("near")).unwrap();
    std::fs::write(root.join("far/file"), vec![7; 2_000_000]).unwrap();
    std::os::unix::fs::symlink(root.join("far"), root.join("near/link")).unwrap();
    std::os::unix::fs::symlink(root.join("far/file"), root.join("near/file")).unwrap();
    let walked = |path: &str| {
        scan(&Computer, Os::HERE, &root.join(path), &[], Limits::default(), &mut on).unwrap()
    };
    let near = walked("near");
    assert_eq!((near.root.file_count, near.root.size), (0, near.root.smaller.size));
    assert_eq!(near.root.smaller.count, 0);
    assert!(walked("near/link").root.size >= 2_000_000, "the person named it");
}

/// A folder that its owner may not read, which is none for root.
#[cfg(unix)]
#[test]
fn what_cant_be_read_is_said_to_be_so() {
    use std::os::unix::fs::PermissionsExt;
    if rustix::process::geteuid().is_root() {
        return;
    }
    let folder = tempfile::tempdir().unwrap();
    let shut = folder.path().join("shut");
    std::fs::create_dir(&shut).unwrap();
    std::fs::write(shut.join("file"), "x").unwrap();
    std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o0)).unwrap();
    let limits = Limits::default();
    let scan = scan(&Computer, Os::HERE, folder.path(), &[], limits, &mut on).unwrap();
    std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!((scan.unreadable, scan.root.unreadable_below), (1, 1));
    assert!(scan.root.folders[0].is_unreadable && scan.root.is_at_least());
}

#[test]
fn the_disk_says_how_much_room_there_is() {
    let folder = tempfile::tempdir().unwrap();
    let volume = Computer.volume(folder.path()).unwrap();
    let look = Computer.look(folder.path()).unwrap();
    assert_eq!(volume.id, look.identity.volume);
    let space = volume.space;
    assert!(space.available > 0 && space.available <= space.total, "{volume:?}");
    assert!(space.plain.is_none_or(|plain| plain <= space.total));
    assert!(volume.name.is_some_and(|name| !name.is_empty()));
    assert!(Computer.volume(&folder.path().join("gone")).is_err());
}
