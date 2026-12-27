use std::io;
use std::sync::atomic::AtomicUsize;

use super::*;
use crate::made::{Disk, MB};
use crate::space::Volume;
use crate::system::{Entry, Look, Reader, Sharing, Trouble};

/// A made-up disk whose folders are listed only while the gate is open.
#[derive(Default)]
struct Slow {
    disk: Disk,
    is_shut: Mutex<bool>,
    opened: Condvar,
    /// Somebody stands before the gate.
    waits: AtomicBool,
}

impl Slow {
    fn shut(&self, is_shut: bool) {
        *self.is_shut.lock().unwrap() = is_shut;
        self.opened.notify_all();
    }

    fn walks(&self) -> usize {
        let listed = self.disk.listed.lock().unwrap();
        listed.iter().filter(|path| path.ends_with("a") || path.ends_with("b")).count()
    }
}

impl Files for Slow {
    fn look(&self, path: &Path) -> io::Result<Look> {
        self.disk.look(path)
    }

    fn look_through(&self, path: &Path) -> io::Result<Look> {
        self.disk.look_through(path)
    }

    fn real(&self, path: &Path) -> io::Result<PathBuf> {
        self.disk.real(path)
    }

    fn is_mount(&self, path: &Path) -> bool {
        self.disk.is_mount(path)
    }

    fn is_package(&self, folder: &Path) -> bool {
        self.disk.is_package(folder)
    }

    fn reader(&self) -> Box<dyn Reader + '_> {
        Box::new(Gate(self))
    }

    fn volume(&self, path: &Path) -> io::Result<Volume> {
        self.disk.volume(path)
    }
}

struct Gate<'a>(&'a Slow);

impl Reader for Gate<'_> {
    fn list(
        &self,
        folder: &Path,
        is_top: bool,
        each: &mut dyn FnMut(&[Entry]) -> ControlFlow<()>,
    ) -> Result<u64, Trouble> {
        let shut = self.0.is_shut.lock().unwrap();
        self.0.waits.store(*shut, Ordering::Relaxed);
        drop(self.0.opened.wait_while(shut, |is_shut| *is_shut).unwrap());
        (&self.0.disk).list(folder, is_top, each)
    }

    fn sharing(&self, file: &Path, look: &Look) -> Option<Sharing> {
        (&self.0.disk).sharing(file, look)
    }

    fn names(&self, file: &Path) -> Option<u64> {
        Reader::names(&&self.0.disk, file)
    }

    fn tells_sharing(&self, folder: &Path) -> bool {
        (&self.0.disk).tells_sharing(folder)
    }
}

const LONG: Duration = Duration::from_secs(20);

fn eventually(what: &str, is_so: impl Fn() -> bool) {
    let start = Instant::now();
    while !is_so() {
        assert!(start.elapsed() < LONG, "{what}");
        thread::sleep(Duration::from_millis(2));
    }
}

fn desk() -> (Arc<Slow>, Census, Arc<AtomicUsize>) {
    let slow = Arc::new(Slow::default());
    slow.disk.file("/w/a/deep/x", 5 * MB).file("/w/b/y", 7 * MB);
    let woken = Arc::new(AtomicUsize::new(0));
    let count = woken.clone();
    let wake = move || {
        count.fetch_add(1, Ordering::Relaxed);
    };
    (slow.clone(), Census::over(slow, None, Vec::new(), wake), woken)
}

fn a() -> &'static Path {
    Path::new("/w/a")
}

fn b() -> &'static Path {
    Path::new("/w/b")
}

#[test]
fn nothing_is_read_unless_somebody_looks_and_then_once_for_all() {
    let (slow, census, woken) = desk();
    assert!(!census.is_running() && slow.walks() == 0);
    slow.shut(true);
    let wants = [census.want(a(), How::folder()), census.want(a(), How::folder())];
    let other = census.want(b(), How::folder());
    assert_eq!(census.progress(b()), Some(Seen::default()), "it is waited for");
    slow.shut(false);
    let reading = wants[1].wait(LONG).unwrap();
    assert_eq!(reading.scan.root.size, 5 * MB);
    assert!(Arc::ptr_eq(&reading, &wants[0].wait(LONG).unwrap()));
    assert_eq!(other.wait(LONG).unwrap().scan.root.size, 7 * MB);
    eventually("the thread ends", || !census.is_running());
    assert_eq!(slow.walks(), 2);
    assert!(woken.load(Ordering::Relaxed) >= 2);
    // It is young: the next who wants it has it at once.
    let next = census.want(a(), How::folder());
    assert!(next.wait(Duration::ZERO).is_some() && slow.walks() == 2);
    assert_eq!(census.progress(a()), None);
}

#[test]
fn a_walk_that_nobody_wants_any_more_ends() {
    let (slow, census, _) = desk();
    slow.shut(true);
    let (first, second) = (census.want(a(), How::folder()), census.want(b(), How::folder()));
    eventually("it walks", || slow.waits.load(Ordering::Relaxed));
    assert!(first.wait(Duration::from_millis(5)).is_none(), "a question waits as long as it says");
    drop((first, second));
    slow.shut(false);
    eventually("the thread ends", || !census.is_running());
    assert!(census.latest(b()).is_none() && !census.has_failed(b()));
    // Wanted anew while the stopped one still goes: walked for this one.
    slow.shut(true);
    let first = census.want(b(), How::folder());
    eventually("it walks", || slow.waits.load(Ordering::Relaxed));
    drop(first);
    let again = census.want(b(), How::folder());
    slow.shut(false);
    assert!(again.wait(LONG).is_some());
}

#[test]
fn what_changed_is_old_and_read_again_only_when_wanted() {
    let (slow, census, _) = desk();
    let want = census.want(a(), How::folder());
    want.wait(LONG).unwrap();
    eventually("the thread ends", || !census.is_running());
    census.changed(Path::new("/w/a/deep/new"));
    assert!(census.latest(a()).unwrap().is_stale);
    assert!(!census.is_running() && slow.walks() == 1);
    slow.shut(true);
    want.again();
    eventually("it walks", || slow.waits.load(Ordering::Relaxed));
    census.changed(Path::new("/w"));
    slow.shut(false);
    let reading = want.wait(LONG).unwrap();
    assert_eq!(reading.scan.root.size, 5 * MB);
    assert!(census.latest(a()).unwrap().is_stale, "it changed as it was read");
}

#[test]
fn what_isnt_there_says_so() {
    let (slow, census, _) = desk();
    let gone = Path::new("/w/gone");
    let want = census.want(gone, How::folder());
    assert!(want.wait(LONG).is_none());
    assert!(census.has_failed(gone));
    slow.disk.file("/w/gone/x", MB);
    want.again();
    assert!(want.wait(LONG).is_some() && !census.has_failed(gone));
}

#[test]
fn a_checkouts_reading_serves_a_folders_and_not_the_other_way() {
    let (slow, census, _) = desk();
    let folder = census.want(a(), How::folder());
    assert!(folder.wait(LONG).unwrap().how.checkout.is_none());
    let checkout = census.want(a(), How::checkout("/w/a"));
    assert!(checkout.wait(LONG).unwrap().how.checkout.is_some());
    assert_eq!(slow.walks(), 2);
    let folder = census.want(a(), How::folder());
    assert!(folder.wait(Duration::ZERO).unwrap().how.checkout.is_some());
}

#[test]
fn a_folder_finds_the_reading_that_it_is_in() {
    let (_, census, _) = desk();
    let whole = census.want(Path::new("/w"), How::folder());
    whole.wait(LONG).unwrap();
    let deep = Path::new("/w/a/deep");
    assert_eq!(census.covering(deep).unwrap().reading.scan.path, Path::new("/w"));
    census.want(a(), How::folder()).wait(LONG).unwrap();
    assert_eq!(census.covering(deep).unwrap().reading.scan.path, a());
    assert!(census.covering(Path::new("/w/a/nowhere")).is_none());
}

#[test]
fn what_went_to_the_trash_is_off_the_readings() {
    let (_, census, _) = desk();
    let want = census.want(Path::new("/w"), How::checkout("/w"));
    let before = want.wait(LONG).unwrap();
    census.gone(&[PathBuf::from("/w/a/deep")]);
    let after = census.latest(Path::new("/w")).unwrap();
    assert!(!after.is_stale);
    assert_eq!(after.reading.scan.root.size, 7 * MB);
    assert_eq!(after.reading.report(&HashSet::new()).size, 7 * MB);
    assert_eq!(before.scan.root.size, 12 * MB, "whoever shows it has it still");
}

#[test]
fn readings_that_nobody_wants_are_kept_only_so_far() {
    let (_, census, _) = desk();
    let (first, second) = (census.want(a(), How::folder()), census.want(b(), How::folder()));
    first.wait(LONG).unwrap();
    second.wait(LONG).unwrap();
    for latest in census.0.state().readings.values_mut() {
        Arc::make_mut(&mut latest.reading).folders = Census::KEPT / 2 + 1;
    }
    drop(first);
    assert!(census.latest(a()).is_some());
    drop(second);
    assert!(census.latest(a()).is_none() && census.latest(b()).is_some(), "the newest stays");
}

#[test]
fn who_went_can_leave_a_walk_to_end_by_itself() {
    let (slow, census, _) = desk();
    slow.shut(true);
    let want = census.want(a(), How::folder());
    eventually("it walks", || slow.waits.load(Ordering::Relaxed));
    want.finish();
    slow.shut(false);
    eventually("the thread ends", || !census.is_running());
    assert!(census.latest(a()).is_some());
    assert!(census.0.state().left.is_empty());
    census.want(a(), How::folder()).finish();
    assert!(!census.is_running() && census.0.state().left.is_empty(), "it was there already");
}
