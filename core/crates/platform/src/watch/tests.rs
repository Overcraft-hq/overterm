use std::fs;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

use super::*;

struct Desk {
    _folder: tempfile::TempDir,
    root: PathBuf,
}

impl Desk {
    fn new() -> Self {
        let folder = tempfile::tempdir().unwrap();
        let root = folder.path().canonicalize().unwrap();
        Self { _folder: folder, root }
    }

    fn folder(&self, name: &str) -> PathBuf {
        let path = self.root.join(name);
        fs::create_dir_all(&path).unwrap();
        path
    }
}

struct Seen {
    news: Receiver<Vec<Change>>,
    all: Vec<Change>,
    _watcher: Watcher,
}

fn watch(watch: Watch) -> Seen {
    let (sender, news) = channel();
    let watcher = Watcher::start(watch.latency(Duration::from_millis(30)), move |changes| {
        let _ = sender.send(changes);
    })
    .unwrap();
    Seen { news, all: Vec::new(), _watcher: watcher }
}

impl Seen {
    #[track_caller]
    fn until(&mut self, what: &str, is_it: impl Fn(&[Change]) -> bool) {
        let deadline = Instant::now() + Duration::from_secs(10);
        while !is_it(&self.all) {
            match self.news.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
                Ok(changes) => self.all.extend(changes),
                Err(_) => panic!("{what}: {:#?}", self.all),
            }
        }
    }

    #[track_caller]
    fn until_item(&mut self, path: &Path, what: &str, is_it: impl Fn(&Item) -> bool) {
        self.until(what, |all| {
            all.iter().any(
                |change| matches!(change, Change::Item(item) if item.path == path && is_it(item)),
            )
        });
    }
}

#[test]
fn the_changed_folder_is_told_by_its_real_path() {
    let desk = Desk::new();
    let sub = desk.folder("sub");
    let mut seen = watch(Watch::new(&desk.root, Detail::Folders));
    fs::write(sub.join("new.txt"), "").unwrap();
    seen.until("sub", |all| all.contains(&Change::In(sub.clone())));
}

#[test]
fn a_root_given_by_a_link_is_told_by_its_real_path() {
    let desk = Desk::new();
    let sub = desk.folder("sub");
    let link = desk.root.join("link");
    #[cfg(unix)]
    std::os::unix::fs::symlink(&sub, &link).unwrap();
    // A link of theirs needs rights that not everybody has; this is another.
    #[cfg(windows)]
    ask_cmd(&["mklink", "/J", &plain(&link), &plain(&sub)]);
    let mut seen = watch(Watch::new(&link, Detail::Files));
    fs::write(link.join("a"), "").unwrap();
    seen.until_item(&sub.join("a"), "created", |item| item.created);
}

/// What `cmd` says to a command of its own.
#[cfg(windows)]
fn ask_cmd(arguments: &[&str]) -> String {
    let said = std::process::Command::new("cmd").arg("/c").args(arguments).output().unwrap();
    assert!(said.status.success(), "{arguments:?}: {said:?}");
    String::from_utf8_lossy(&said.stdout).trim().to_owned()
}

/// `cmd` doesn't know the longer way of writing one.
#[cfg(windows)]
fn plain(path: &Path) -> String {
    path.to_str().unwrap().trim_start_matches(r"\\?\").to_owned()
}

#[test]
fn each_file_with_what_happened_to_it() {
    let desk = Desk::new();
    each_file(&desk, Watch::new(&desk.root, Detail::Files));
}

fn each_file(desk: &Desk, watched: Watch) {
    let folder = desk.folder("envs/prod");
    let (file, second) = (folder.join("main.tf"), folder.join("other.tf"));
    let mut seen = watch(watched);
    fs::write(&file, "terraform {}\n").unwrap();
    seen.until_item(&file, "created", |item| item.created && !item.is_folder);
    std::io::Write::write_all(
        &mut fs::File::options().append(true).open(&file).unwrap(),
        b"# more\n",
    )
    .unwrap();
    seen.until_item(&file, "modified", |item| item.modified);
    fs::rename(&file, &second).unwrap();
    seen.until_item(&file, "renamed from", |item| item.renamed);
    seen.until_item(&second, "renamed to", |item| item.renamed);
    fs::remove_file(&second).unwrap();
    seen.until_item(&second, "removed", |item| item.removed);
}

#[test]
fn a_folder_that_comes_is_watched_too() {
    let desk = Desk::new();
    let mut seen = watch(Watch::new(&desk.root, Detail::Files));
    // At once, in one go: the watch on `a` comes after some of it.
    let deep = desk.folder("a/b/c");
    fs::write(deep.join("first"), "").unwrap();
    seen.until_item(&deep.join("first"), "first", |item| item.created);
    fs::write(deep.join("second"), "").unwrap();
    seen.until_item(&deep.join("second"), "second", |item| item.created);
}

#[test]
fn a_folder_that_moves_is_watched_where_it_is() {
    let desk = Desk::new();
    let (old, new) = (desk.folder("old/deep"), desk.root.join("new"));
    let mut seen = watch(Watch::new(&desk.root, Detail::Files));
    fs::rename(old.parent().unwrap(), &new).unwrap();
    seen.until_item(&new, "moved", |item| item.renamed && item.is_folder);
    fs::write(new.join("deep/file"), "").unwrap();
    seen.until_item(&new.join("deep/file"), "in its new place", |item| item.created);
    // And one that moves into a folder that has just come.
    let last = desk.folder("late");
    fs::rename(&new, last.join("in")).unwrap();
    let file = last.join("in/deep/another");
    fs::write(&file, "").unwrap();
    seen.until_item(&file, "after two moves", |item| item.created);
}

#[test]
fn what_is_skipped_is_not_told() {
    let desk = Desk::new();
    let modules = desk.folder("node_modules/x");
    let skip = |path: &Path| path.file_name().is_some_and(|name| name == "node_modules");
    let mut seen = watch(Watch::new(&desk.root, Detail::Files).skipping(skip));
    fs::write(modules.join("skipped"), "").unwrap();
    let late = desk.folder("later/node_modules");
    fs::write(late.join("skipped"), "").unwrap();
    fs::write(desk.root.join("told"), "").unwrap();
    seen.until_item(&desk.root.join("told"), "told", |item| item.created);
    std::thread::sleep(Duration::from_millis(200));
    seen.all.extend(seen.news.try_iter().flatten());
    let skipped =
        |change: &Change| matches!(change, Change::Item(item) if item.path.ends_with("skipped"));
    assert!(!seen.all.iter().any(skipped), "{:#?}", seen.all);
}

#[test]
fn several_roots_and_one_inside_another() {
    let desk = Desk::new();
    let (one, two) = (desk.folder("one"), desk.folder("two"));
    let inner = desk.folder("one/inner");
    assert_eq!(
        roots(&[inner.clone(), two.clone(), one.clone()]).unwrap(),
        [one.clone(), two.clone()]
    );
    let mut seen = watch(Watch::new(&one, Detail::Folders).and(&two).and(&inner));
    fs::write(two.join("x"), "").unwrap();
    fs::write(inner.join("x"), "").unwrap();
    seen.until("both", |all| {
        all.contains(&Change::In(two.clone())) && all.contains(&Change::In(inner.clone()))
    });
}

#[test]
fn a_root_that_goes_is_said() {
    let desk = Desk::new();
    for how in ["deleted", "renamed"] {
        let root = desk.folder("root");
        let mut seen = watch(Watch::new(&root, Detail::Folders));
        if how == "deleted" {
            fs::remove_dir(&root).unwrap();
        } else {
            fs::rename(&root, desk.root.join("elsewhere")).unwrap();
        }
        seen.until(how, |all| all.contains(&Change::RootGone(root.clone())));
    }
}

#[test]
fn a_root_that_is_not_there_is_an_error() {
    let desk = Desk::new();
    let missing = Watcher::start(Watch::new(desk.root.join("no"), Detail::Files), |_| {});
    assert!(matches!(missing, Err(WatchError::Root { .. })));
    fs::write(desk.root.join("file"), "").unwrap();
    let file = Watcher::start(Watch::new(desk.root.join("file"), Detail::Files), |_| {});
    assert!(matches!(file, Err(WatchError::Root { .. })));
}

/// Dropping one once called into freed memory in the Swift app.
#[test]
fn it_can_be_dropped_at_any_time_and_inside_its_own_call() {
    use std::sync::{Arc, Mutex};
    let desk = Desk::new();
    let itself: Arc<Mutex<Option<Watcher>>> = Arc::default();
    let (sender, called) = channel();
    let inside = itself.clone();
    let started = Watcher::start(Watch::new(&desk.root, Detail::Files), move |_| {
        drop(inside.lock().unwrap().take());
        let _ = sender.send(());
    });
    *itself.lock().unwrap() = Some(started.unwrap());
    fs::write(desk.root.join("a"), "").unwrap();
    called.recv_timeout(Duration::from_secs(10)).unwrap();
    assert!(itself.lock().unwrap().is_none());

    for round in 0..50 {
        let seen = watch(Watch::new(&desk.root, Detail::Files));
        fs::write(desk.root.join(format!("{round}")), "").unwrap();
        drop(seen);
    }
}

#[test]
fn too_many_changes_are_one_rescan() {
    let (root, mut pending) = (PathBuf::from("/r"), Pending::default());
    for number in 0..=MOST {
        let item = Item { created: true, ..Item::new(root.join(number.to_string()), false) };
        pending.add(Detail::Files, item, std::slice::from_ref(&root));
    }
    assert_eq!(pending.take(), [Change::Rescan(root)]);
    assert!(pending.is_empty());
}

#[test]
fn several_changes_to_one_file_are_one() {
    let (root, mut pending) = (PathBuf::from("/r"), Pending::default());
    let item = Item::new(root.join("f"), false);
    for item in [Item { created: true, ..item.clone() }, Item { modified: true, ..item.clone() }] {
        pending.add(Detail::Files, item, std::slice::from_ref(&root));
    }
    assert_eq!(pending.take(), [Change::Item(Item { created: true, modified: true, ..item })]);
}

/// Its size can't be made small (on Linux not without rights), so it is
/// filled: the listener is kept busy while more happens than it holds.
#[cfg(not(target_os = "macos"))]
#[test]
fn an_overflowing_queue_is_a_rescan_and_the_watching_goes_on() {
    #[cfg(target_os = "linux")]
    let limit = fs::read_to_string("/proc/sys/fs/inotify/max_queued_events").unwrap();
    #[cfg(target_os = "linux")]
    let limit: usize = limit.trim().parse().unwrap();
    // 64 KB, and each is told in more than sixteen.
    #[cfg(windows)]
    let limit = 4096;
    if limit > 100_000 {
        eprintln!("not tested: the queue holds {limit}");
        return;
    }
    let desk = Desk::new();
    let (go, wait) = channel::<()>();
    let (sender, news) = channel();
    let mut is_first = true;
    let watcher = Watcher::start(Watch::new(&desk.root, Detail::Files), move |changes| {
        let _ = sender.send(changes);
        if std::mem::take(&mut is_first) {
            let _ = wait.recv();
        }
    });
    let mut seen = Seen { news, all: Vec::new(), _watcher: watcher.unwrap() };
    fs::write(desk.root.join("first"), "").unwrap();
    seen.until("first", |all| !all.is_empty());
    // Two each: the same one twice in a row is kept once by the system.
    for _ in 0..=limit / 2 {
        fs::write(desk.root.join("x"), "").unwrap();
        fs::remove_file(desk.root.join("x")).unwrap();
    }
    let lost = desk.folder("lost");
    go.send(()).unwrap();
    seen.until("rescan", |all| all.contains(&Change::Rescan(desk.root.clone())));
    // A folder whose coming was lost is watched all the same.
    fs::write(lost.join("in"), "").unwrap();
    seen.until_item(&lost.join("in"), "in the lost folder", |item| item.created);
}

/// Never silently: an error at the start, a change later.
#[cfg(target_os = "linux")]
#[test]
fn more_folders_than_the_system_watches_are_said() {
    let desk = Desk::new();
    desk.folder("a/b/c");
    let watching = |most_folders| Watch { most_folders, ..Watch::new(&desk.root, Detail::Files) };
    match Watcher::start(watching(3), |_| {}) {
        Err(error @ WatchError::TooManyFolders { .. }) => {
            let said = error.to_string();
            assert!(said.contains("max_user_watches") && said.contains(&limit_now()), "{said}");
        }
        other => panic!("{other:?}"),
    }
    let mut seen = watch(watching(4));
    let late = desk.folder("late");
    seen.until("said", |all| {
        all.iter().any(|change| {
            matches!(change, Change::Unwatched { folder, why } if *folder == late && why.contains("max_user_watches"))
        })
    });
    // What is watched goes on.
    let told = desk.root.join("a/b/c/told");
    fs::write(&told, "").unwrap();
    seen.until_item(&told, "told", |item| item.created);
}

#[cfg(target_os = "linux")]
fn limit_now() -> String {
    fs::read_to_string("/proc/sys/fs/inotify/max_user_watches").unwrap().trim().to_owned()
}

/// A disk that can't say what is a folder, as an old one or another computer's.
#[cfg(windows)]
#[test]
fn a_disk_that_tells_less_is_watched_as_well() {
    let desk = Desk::new();
    let mut watched = Watch::new(&desk.root, Detail::Files);
    watched.is_told_less = true;
    each_file(&desk, watched);
    let mut watched = Watch::new(&desk.root, Detail::Files);
    watched.is_told_less = true;
    let mut seen = watch(watched);
    let folder = desk.folder("later");
    seen.until_item(&folder, "a folder", |item| item.created && item.is_folder);
}

/// What was changed by its short name (`LONGNA~1.TXT`) is told by its own. A
/// disk may have none.
#[cfg(windows)]
#[test]
fn a_short_name_is_told_in_full() {
    let desk = Desk::new();
    let file = desk.root.join("longer than eight.text");
    fs::write(&file, "").unwrap();
    let line = format!("for %I in (\"{}\") do @echo %~snxI", plain(&file));
    let said = std::os::windows::process::CommandExt::raw_arg(
        std::process::Command::new("cmd").arg("/c"),
        line,
    )
    .output()
    .unwrap();
    let short = String::from_utf8_lossy(&said.stdout).trim().to_owned();
    if !short.contains('~') {
        eprintln!("not tested: this disk has no short names ({short})");
        return;
    }
    let mut seen = watch(Watch::new(&desk.root, Detail::Files));
    fs::write(desk.root.join(short), "more").unwrap();
    seen.until_item(&file, "by its whole name", |item| item.modified);
}

#[cfg(unix)]
#[test]
fn a_folder_that_cannot_be_read_is_said_on_linux() {
    use std::os::unix::fs::PermissionsExt;
    let desk = Desk::new();
    let closed = desk.folder("closed");
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o000)).unwrap();
    // The administrator reads everything.
    let is_readable = fs::read_dir(&closed).is_ok();
    let mut seen = watch(Watch::new(&desk.root, Detail::Files));
    if cfg!(target_os = "linux") && !is_readable {
        seen.until("said", |all| {
            all.iter().any(
                |change| matches!(change, Change::Unwatched { folder, .. } if *folder == closed),
            )
        });
    }
    fs::write(desk.root.join("told"), "").unwrap();
    seen.until_item(&desk.root.join("told"), "told", |item| item.created);
    fs::set_permissions(&closed, fs::Permissions::from_mode(0o700)).unwrap();
}
