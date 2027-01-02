//! The shipped app's histories, each kept open and written to as it is while it runs.
//!
//! Who closes a file lets go of every lock that its process has on it, so a writer in
//! the same process isn't kept from anything by what these read: the shipped app is
//! another process.

use overterm_browser::history_store::HistoryStore;
use overterm_clipboard::store::ClipboardStore;
use overterm_clipboard::{ClipKind, ClipboardOptions};
use overterm_database_sqlite::file::Connection;

use super::*;

fn now() -> f64 {
    SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs_f64()
}

fn wishes() -> Wishes {
    Wishes { pages: Some(90), clips: ClipboardOptions { enabled: true, ..Default::default() } }
}

fn beside(path: &Path, name: &str) -> PathBuf {
    PathBuf::from(format!("{}{name}", path.display()))
}

impl Stage {
    fn their_folder(&self) -> PathBuf {
        self.theirs(What::Pages).parent().unwrap().to_owned()
    }

    fn their_pages(&self) -> HistoryStore {
        let store = HistoryStore::open(self.theirs(What::Pages));
        store.record("https://one.test/", "One", "default", true, now() - 100.0);
        store.record("https://two.test/", "Two", "work", false, now() - 50.0);
        store
    }

    fn their_clips(&self) -> ClipboardStore {
        let store = ClipboardStore::open(self.theirs(What::Clips));
        let at = now() as i64;
        assert!(store.insert_text("plain", ClipKind::Text, "app", "App", false, at - 20));
        assert!(store.insert_text("hidden", ClipKind::Text, "app", "App", true, at - 10));
        store
    }

    /// The statements that another connection makes to their file.
    fn their(&self, what: What) -> Connection {
        Connection::open_existing(&fs::canonicalize(self.theirs(what)).unwrap()).unwrap()
    }

    fn takes(&self, wishes: &Wishes) -> Taken {
        let taken = Import::new(&self.platform).unwrap().histories(wishes);
        assert!(!self.platform.folders().path(Folder::Support).join("Taking").exists());
        taken
    }

    fn our(&self, what: What) -> PathBuf {
        Import::new(&self.platform).unwrap().own_history(what)
    }

    fn our_pages(&self) -> Vec<String> {
        let all = HistoryStore::open(self.our(What::Pages)).recent(None, "", 1000);
        all.into_iter().map(|it| it.title).collect()
    }

    fn our_clips(&self) -> Vec<String> {
        let all = ClipboardStore::open(self.our(What::Clips)).recent(1000, "");
        all.into_iter().map(|it| it.text).collect()
    }
}

/// Both open there, the browser's with all of it in its `-wal` still.
#[test]
fn they_are_taken_from_an_app_that_runs_and_nothing_changes_there() {
    let stage = Stage::new();
    let (pages, clips) = (stage.their_pages(), stage.their_clips());
    for name in ["-wal", "-shm"] {
        assert!(beside(&stage.theirs(What::Pages), name).exists());
    }
    let before = all(&stage.their_folder());
    let taken = stage.takes(&wishes());
    assert_eq!(all(&stage.their_folder()), before);
    assert_eq!(taken.problems, Vec::<String>::new());
    assert_eq!(
        taken.says().unwrap(),
        "Took your 2 pages of browser history and 1 clipboard item from Overterm."
    );
    // What is marked secret comes only where such copies are kept.
    assert_eq!(
        (stage.our_pages(), stage.our_clips()),
        (strings(&["Two", "One"]), strings(&["plain"]))
    );

    // Once: a later start takes nothing, whatever came there or went here.
    pages.record("https://three.test/", "Three", "default", false, now());
    HistoryStore::open(stage.our(What::Pages)).clear(None, None, now());
    assert_eq!(stage.takes(&wishes()).files, []);
    assert_eq!(stage.our_pages(), strings(&[]));
    // Asked for, all of it comes, and what is here stays.
    HistoryStore::open(stage.our(What::Pages)).record(
        "https://o.test/",
        "Ours",
        "default",
        false,
        now() + 1.0,
    );
    let import = Import::new(&stage.platform).unwrap();
    assert_eq!(import.standing(&wishes()).own, What::HISTORIES);
    let before = all(&stage.their_folder());
    assert_eq!(import.take_history(What::Pages, &wishes()), Ok(3));
    let mut keeps = wishes();
    keeps.clips.record_secrets = true;
    assert_eq!(import.take_history(What::Clips, &keeps), Ok(1));
    assert_eq!(all(&stage.their_folder()), before);
    assert_eq!(stage.our_pages(), strings(&["Ours", "Three", "Two", "One"]));
    assert_eq!(stage.our_clips(), strings(&["hidden", "plain"]));
    assert_eq!(ClipboardStore::open(stage.our(What::Clips)).count(true), 1);
    drop(clips);
}

fn strings(all: &[&str]) -> Vec<String> {
    all.iter().map(|it| (*it).to_owned()).collect()
}

/// As an app leaves it that was stopped: a `-wal` and no `-shm`. None is made there.
#[test]
fn a_wal_without_its_index_is_read() {
    let (running, stage) = (Stage::new(), Stage::new());
    let _pages = running.their_pages();
    fs::create_dir_all(stage.their_folder()).unwrap();
    let from = fs::canonicalize(running.theirs(What::Pages)).unwrap();
    for name in ["", "-wal"] {
        fs::copy(beside(&from, name), beside(&stage.theirs(What::Pages), name)).unwrap();
    }
    let before = all(&stage.their_folder());
    assert_eq!(stage.takes(&wishes()).files, [(What::Pages, 2)]);
    assert_eq!(all(&stage.their_folder()), before);
    assert_eq!(stage.our_pages(), strings(&["Two", "One"]));
}

/// A change that is half written there, in either way that SQLite keeps one, and a file
/// that nobody else may read: only what was done before is taken.
#[test]
fn a_change_in_the_middle_isnt_taken() {
    let stage = Stage::new();
    drop((stage.their_pages(), stage.their_clips()));
    let many = "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i+1 FROM n WHERE i<3000)";
    let (pages, clips) = (stage.their(What::Pages), stage.their(What::Clips));
    let (into, text) = ("INSERT INTO clips(kind, text, created_at)", "hex(randomblob(600))");
    clips.exec(&format!("{many} {into} SELECT 'text', {text}, 9e9 FROM n LIMIT 400;")).unwrap();
    // So little room that it writes before it is done.
    let begin = "PRAGMA cache_size=5; PRAGMA cache_spill=5; BEGIN EXCLUSIVE;";
    pages.exec(begin).unwrap();
    let into = "INSERT INTO pages(profile, url, bare, host, title, last_visit)";
    let text = "hex(randomblob(200))";
    pages.exec(&format!("{many} {into} SELECT 'p', i, i, 'h', {text}, 9e9 FROM n;")).unwrap();
    clips.exec(begin).unwrap();
    clips.exec("UPDATE clips SET text='half' || text;").unwrap();
    // It is in their file already, and what was there is in the journal.
    assert!(beside(&stage.theirs(What::Clips), "-journal").exists());
    let written = fs::read(stage.theirs(What::Clips)).unwrap();
    assert!(written.windows(4).any(|it| it == b"half"));
    assert!(fs::metadata(beside(&stage.theirs(What::Pages), "-wal")).unwrap().len() > 500_000);

    let before = all(&stage.their_folder());
    let taken = stage.takes(&wishes());
    assert_eq!(all(&stage.their_folder()), before);
    assert_eq!((taken.files, taken.problems), (vec![(What::Pages, 2), (What::Clips, 401)], vec![]));
    assert_eq!(stage.our_pages(), strings(&["Two", "One"]));
    assert!(!stage.our_clips().iter().any(|it| it.starts_with("half")));
    // And it goes on there.
    pages.exec("COMMIT;").unwrap();
    clips.exec("ROLLBACK;").unwrap();
}

#[test]
fn one_that_is_written_all_the_time_is_left_and_said() {
    let stage = Stage::new();
    drop(stage.their_pages());
    let file = fs::File::options().append(true).open(stage.theirs(What::Pages)).unwrap();
    let (ends, ended) = std::sync::mpsc::channel::<()>();
    let writer = std::thread::spawn(move || {
        let wait = std::time::Duration::from_millis(1);
        file.set_modified(SystemTime::now()).unwrap();
        while ended.recv_timeout(wait) == Err(std::sync::mpsc::RecvTimeoutError::Timeout) {
            file.set_modified(SystemTime::now()).unwrap();
        }
    });
    // Until it writes.
    std::thread::sleep(std::time::Duration::from_millis(20));
    let taken = stage.takes(&wishes());
    drop(ends);
    writer.join().unwrap();
    assert_eq!(taken.files, []);
    assert_eq!(taken.problems, ["Overterm's browser history wasn't taken: it is being written."]);
    assert!(!stage.our(What::Pages).exists());
    // It wasn't forgotten.
    assert_eq!(stage.takes(&wishes()).files, [(What::Pages, 2)]);
}

#[test]
fn one_that_is_damaged_is_left_and_said() {
    let stage = Stage::new();
    drop((stage.their_pages(), stage.their_clips()));
    let (pages, clips) = (stage.theirs(What::Pages), stage.theirs(What::Clips));
    let mut bytes = fs::read(&pages).unwrap();
    // All but its first page, which says what is in it.
    bytes[4096..].fill(0x5a);
    fs::write(&pages, bytes).unwrap();
    fs::write(&clips, "no history").unwrap();
    let before = all(&stage.their_folder());
    let taken = stage.takes(&wishes());
    assert_eq!(all(&stage.their_folder()), before);
    let why = "history wasn't taken: it is damaged, or isn't what it should be.";
    assert_eq!(taken.files, []);
    assert_eq!(
        taken.problems,
        [format!("Overterm's browser {why}"), format!("Overterm's clipboard {why}")]
    );
    assert!(!stage.our(What::Pages).exists() && !stage.our(What::Clips).exists());
    // Another kind of file, or none any more.
    fs::remove_file(&pages).unwrap();
    fs::create_dir(&pages).unwrap();
    fs::remove_file(&clips).unwrap();
    assert_eq!(stage.takes(&wishes()), Taken { is_first: true, ..Taken::default() });
}

/// Nothing of the clipboard's is even looked at where its history is off.
#[test]
fn what_the_person_doesnt_keep_isnt_taken() {
    let stage = Stage::new();
    drop((stage.their_pages(), stage.their_clips()));
    let off = Wishes::default();
    assert_eq!(stage.takes(&off).files, []);
    let import = Import::new(&stage.platform).unwrap();
    assert_eq!(import.standing(&off), Standing::default());
    assert!(import.take_history(What::Clips, &off).unwrap_err().contains("it is off"));
    assert!(!stage.our(What::Clips).exists());
    // Its days and its number hold for what comes, and what is pinned stays.
    let their = ClipboardStore::open(stage.theirs(What::Clips));
    assert!(their.insert_text("old", ClipKind::Text, "", "", false, 10));
    assert!(their.insert_text("older", ClipKind::Text, "", "", false, 5));
    their.set_pinned(3, true);
    let mut keeps = wishes();
    (keeps.clips.retention_days, keeps.pages) = (1, None);
    stage.takes(&keeps);
    assert_eq!(stage.our_clips(), strings(&["old", "plain"]));
    assert!(!stage.our(What::Pages).exists());
}

#[test]
fn a_history_that_is_here_already_stays() {
    let stage = Stage::new();
    drop(stage.their_pages());
    HistoryStore::open(stage.our(What::Pages)).record(
        "https://o.test/",
        "Ours",
        "default",
        false,
        now(),
    );
    assert_eq!(stage.takes(&wishes()).files, []);
    HistoryStore::open(stage.our(What::Pages)).clear(None, None, now());
    assert_eq!(stage.takes(&wishes()).files, []);
    assert_eq!(stage.our_pages(), strings(&[]));
}

/// The copies on the way too; one that an app left which ended in the middle is gone.
#[test]
fn nobody_else_can_read_the_histories() {
    use std::os::unix::fs::PermissionsExt as _;
    let mode = |it: &Path| fs::metadata(it).unwrap().permissions().mode() & 0o777;
    let stage = Stage::new();
    drop((stage.their_pages(), stage.their_clips()));
    let left = stage.platform.folders().make(Folder::Support).unwrap().join("Taking");
    fs::create_dir(&left).unwrap();
    fs::write(left.join("copy.sqlite"), "left").unwrap();
    stage.takes(&wishes());
    assert_eq!((mode(&stage.our(What::Pages)), mode(&stage.our(What::Clips))), (0o600, 0o600));

    fs::set_permissions(stage.theirs(What::Clips), fs::Permissions::from_mode(0o644)).unwrap();
    let source = Source::new(stage.platform.folders_of(App::OVERTERM).unwrap());
    let copy = source.copy(What::Clips, left.parent().unwrap()).unwrap().unwrap();
    assert_eq!(mode(&copy), 0o600);
    // A link there is followed by neither app.
    fs::remove_file(stage.theirs(What::Clips)).unwrap();
    std::os::unix::fs::symlink(&copy, stage.theirs(What::Clips)).unwrap();
    assert!(!source.has(What::Clips));
}
