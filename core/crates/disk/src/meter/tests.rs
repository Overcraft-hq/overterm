use std::sync::atomic::AtomicUsize;
use std::time::Instant;

use super::*;
use crate::caches::State as Is;
use crate::made::{Disk, MB};
use crate::sources::{Does, SourceRow};

/// A feature with one row, that waits until it may answer.
struct Slow {
    read: Arc<AtomicUsize>,
    waits: Arc<AtomicBool>,
}

impl Source for Slow {
    fn id(&self) -> &str {
        "own"
    }

    fn roots(&self) -> Vec<PathBuf> {
        vec!["/h/own".into()]
    }

    fn read(&self) -> Vec<SourceRow> {
        self.read.fetch_add(1, Ordering::Relaxed);
        while self.waits.load(Ordering::Relaxed) {
            thread::sleep(Duration::from_millis(1));
        }
        vec![SourceRow {
            id: "a".to_owned(),
            name: "Own".to_owned(),
            size: Some(3 * MB),
            is_partial: false,
            note: String::new(),
            path: None,
            does: Does::Nothing("no".to_owned()),
            last_used: None,
            is_strong: false,
        }]
    }

    fn busy(&self) -> Option<String> {
        Some("in use".to_owned())
    }
}

struct Bench {
    disk: Arc<Disk>,
    meter: Meter,
    waits: Arc<AtomicBool>,
    read: Arc<AtomicUsize>,
}

fn bench() -> Bench {
    let disk = Arc::new(Disk::default());
    disk.file("/h/a/x", 5 * MB).file("/h/b/y", 7 * MB);
    let catalog = |files: &dyn Files, _: &About| {
        let row = |name: &str| {
            let path = Path::new("/h").join(name);
            let clean = Clean::Trash(vec![path.clone()]);
            files.look(&path).is_ok().then(|| Cache::new(name, name, vec![path], clean, ""))
        };
        ["a", "b", "c"].into_iter().filter_map(row).collect()
    };
    let (waits, read): (Arc<AtomicBool>, Arc<AtomicUsize>) = Default::default();
    let source = Slow { read: read.clone(), waits: waits.clone() };
    let meter = Meter::over(disk.clone(), Box::new(catalog), vec![Box::new(source)], || {});
    Bench { disk, meter, waits, read }
}

impl Bench {
    fn until(&self, what: &str, is_so: impl Fn() -> bool) {
        let start = Instant::now();
        while !is_so() {
            assert!(start.elapsed() < Duration::from_secs(20), "{what}: {:?}", self.meter.list());
            thread::sleep(Duration::from_millis(1));
        }
    }

    fn done(&self) {
        self.until("it ends", || !self.meter.is_measuring() && !self.meter.is_running());
    }

    /// How often a folder was walked. It is listed once before each walk, to
    /// see that it can be.
    fn walks(&self, folder: &str) -> usize {
        let listed = self.disk.listed.lock().unwrap();
        listed.iter().filter(|path| *path == Path::new(folder)).count() / 2
    }

    fn sizes(&self) -> Vec<(String, Option<u64>)> {
        let list = self.meter.list();
        list.rows().iter().map(|row| (row.cache.id.clone(), row.size)).collect()
    }
}

#[test]
fn nothing_is_measured_unless_somebody_looks_and_young_ones_not_again() {
    let bench = bench();
    assert!(bench.meter.list().rows().is_empty() && !bench.meter.is_running());
    let looks = [bench.meter.look(), bench.meter.look()];
    bench.done();
    let row = |id: &str, size: u64| (id.to_owned(), Some(size * MB));
    assert_eq!(bench.sizes(), [row("a", 5), row("b", 7), row("source:own:a", 3)]);
    assert!(bench.meter.measured().is_some());
    drop(looks);
    let _look = bench.meter.look();
    assert!(!bench.meter.is_measuring());
    assert_eq!((bench.walks("/h/a"), bench.read.load(Ordering::Relaxed)), (1, 1));
    bench.meter.again();
    bench.done();
    assert_eq!((bench.walks("/h/a"), bench.read.load(Ordering::Relaxed)), (2, 2));
}

#[test]
fn one_is_measured_again_and_the_others_stay() {
    let bench = bench();
    let look = bench.meter.look();
    bench.done();
    let before = bench.meter.measured();
    bench.disk.remove(Path::new("/h/a/x"));
    bench.disk.file("/h/c/z", 2 * MB);
    bench.meter.again_one("a");
    bench.done();
    assert_eq!(bench.sizes()[0], ("a".to_owned(), Some(0)));
    assert_eq!(bench.sizes()[2], ("c".to_owned(), Some(2 * MB)), "the list is made again too");
    let walks = ["/h/a", "/h/b", "/h/c"].map(|folder| bench.walks(folder));
    assert_eq!((walks, bench.read.load(Ordering::Relaxed)), ([2, 1, 1], 1));
    assert_eq!(bench.meter.measured(), before, "not all of it is new");
    bench.meter.again_one("source:own:a");
    bench.done();
    assert_eq!((bench.walks("/h/a"), bench.read.load(Ordering::Relaxed)), (2, 2));
    // With nobody there it waits for the next who looks.
    drop(look);
    bench.meter.typed("b", false);
    bench.meter.again_one("b");
    assert!(!bench.meter.is_running());
    assert_eq!(bench.meter.list().row("b").unwrap().state, Is::RanInTab);
    let _look = bench.meter.look();
    bench.done();
    assert_eq!((bench.walks("/h/a"), bench.walks("/h/b")), (2, 2));
}

#[test]
fn it_ends_with_the_last_who_looks_and_goes_on_with_the_next() {
    let bench = bench();
    bench.waits.store(true, Ordering::Relaxed);
    let look = bench.meter.look();
    bench.until("the caches are there", || {
        let list = bench.meter.list();
        list.rows().len() == 2 && list.rows().iter().all(|row| row.state == Is::Measured)
    });
    assert!(bench.meter.is_measuring() && bench.meter.measured().is_none());
    drop(look);
    assert!(!bench.meter.is_measuring());
    bench.waits.store(false, Ordering::Relaxed);
    bench.until("the threads end", || !bench.meter.is_running());
    assert_eq!(bench.meter.list().rows().len(), 2, "what comes after the end isn't taken");
    let _look = bench.meter.look();
    bench.done();
    assert_eq!((bench.walks("/h/a"), bench.read.load(Ordering::Relaxed)), (1, 2));
    assert_eq!(bench.meter.list().rows().len(), 3);
}

#[test]
fn a_feature_says_that_it_is_busy() {
    let bench = bench();
    assert_eq!(bench.meter.busy("source:own:a").as_deref(), Some("in use"));
    assert_eq!(bench.meter.busy("a"), None);
    assert_eq!(feature("source:own:a:b"), Some("source:own"));
}
