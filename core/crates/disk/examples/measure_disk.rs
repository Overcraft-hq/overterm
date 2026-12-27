//! What reading folders costs, on trees made for it and on one that is named.
//! It only reads what it didn't make.
//!
//! ```text
//! cargo run --release -p overterm-disk --example measure_disk
//! … measure_disk <folder>            that folder, walked
//! … measure_disk checkout <folder>   as the page shows a checkout
//! … measure_disk idle                the space guard, and nobody looking
//! ```
#![allow(unsafe_code, reason = "memory is counted by the allocator, whose interface is unsafe")]

use std::alloc::{GlobalAlloc, Layout, System};
use std::collections::HashSet;
use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use overterm_disk::census::{Census, How, Reading};
use overterm_disk::git::Program;
use overterm_disk::guard::Guard;
use overterm_disk::rows::{Sort, rows};
use overterm_disk::space::Line;
use overterm_disk::system::{Computer, Files as _, Os};
use overterm_disk::tree::Scan;
use overterm_disk::treemap::{Rect, layout};
use overterm_disk::walk::{self, Limits};
use overterm_platform::process::{Processes, warden};
use overterm_platform::{App, Folder, Platform};

struct Counted;

static HELD: AtomicUsize = AtomicUsize::new(0);
static MOST: AtomicUsize = AtomicUsize::new(0);

// SAFETY: all is the system's own; only sizes are added up beside it.
unsafe impl GlobalAlloc for Counted {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let held = HELD.fetch_add(layout.size(), Ordering::Relaxed) + layout.size();
        MOST.fetch_max(held, Ordering::Relaxed);
        // SAFETY: the caller's promise, passed on.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, place: *mut u8, layout: Layout) {
        HELD.fetch_sub(layout.size(), Ordering::Relaxed);
        // SAFETY: the caller's promise, passed on.
        unsafe { System.dealloc(place, layout) }
    }
}

#[global_allocator]
static COUNTED: Counted = Counted;

const LIMITS: Limits = Limits { time: Duration::from_secs(600), entries: 20_000_000, depth: 4_096 };
const APP: App = App { id: "overterm.measure.disk", name: "Measure", folder: "measure-disk" };

fn main() {
    let words: Vec<_> = std::env::args_os().skip(1).collect();
    let folder = |at: usize| {
        let folder = PathBuf::from(words.get(at).expect("a folder's name"));
        Computer.real(&folder).expect("a folder that is there")
    };
    match words.first().and_then(|word| word.to_str()) {
        None => {
            made_up(100_000);
            made_up(1_000_000);
        }
        Some("checkout") => checkout(&folder(1)),
        Some("idle") => idle(),
        Some(_) => {
            walked(&folder(0));
        }
    }
}

/// With what it holds, and the most it held on the way, in megabytes.
fn held<T>(make: impl FnOnce() -> T) -> (T, f64, f64) {
    let before = HELD.load(Ordering::Relaxed);
    MOST.store(before, Ordering::Relaxed);
    let made = make();
    let of = |bytes: usize| bytes.saturating_sub(before) as f64 / f64::from(1 << 20);
    (made, of(HELD.load(Ordering::Relaxed)), of(MOST.load(Ordering::Relaxed)))
}

/// The middle and the slowest of a few, in milliseconds.
fn timed<T>(name: &str, mut work: impl FnMut() -> T) {
    const TIMES: usize = 11;
    let mut took: Vec<f64> = (0..TIMES)
        .map(|_| {
            let begun = Instant::now();
            std::hint::black_box(work());
            begun.elapsed().as_secs_f64() * 1e3
        })
        .collect();
    took.sort_by(f64::total_cmp);
    println!("  {name:<44} {:>8.2} ms, at most {:.2} ms", took[TIMES / 2], took[TIMES - 1]);
}

fn made_up(count: usize) {
    let folder = tempfile::tempdir().expect("a folder of its own");
    let begun = Instant::now();
    made(folder.path(), count);
    println!("{count} files made in {:.1} s", begun.elapsed().as_secs_f64());
    walked(&Computer.real(folder.path()).expect("it was just made"));
}

/// So many empty files, fifty in a folder, as a store of packages has them.
fn made(root: &Path, count: usize) {
    for folder in 0..count / 50 {
        let path = root.join(format!("{}/{}/{folder}", folder % 7, folder % 131));
        std::fs::create_dir_all(&path).expect("room for a folder");
        for file in 0..50 {
            std::fs::write(path.join(format!("{file}.js")), "").expect("room for a file");
        }
    }
}

fn walked(root: &Path) {
    let mut best: Option<(Duration, Scan)> = None;
    for _ in 0..3 {
        let mut going = |_| ControlFlow::Continue(());
        let begun = Instant::now();
        let (scan, stays, most) =
            held(|| walk::scan(&Computer, Os::HERE, root, &[], LIMITS, &mut going));
        let took = begun.elapsed();
        println!(
            "  {:.0} ms, {most:.1} MB on the way, {stays:.2} MB held after",
            took.as_secs_f64() * 1e3
        );
        if best.as_ref().is_none_or(|(before, _)| took < *before) {
            best = Some((took, scan.expect("nobody stops it")));
        }
    }
    let Some((took, scan)) = best else { return };
    let mut folders = 0;
    scan.each(|_, _| folders += 1);
    let files = scan.root.file_count;
    println!(
        "{files} files, {} KiB, {} KiB of it free if it goes{}; {folders} folders kept, \
         {} not read, {:.0} ms, {:.0} files a millisecond",
        scan.root.size >> 10,
        scan.root.frees() >> 10,
        if scan.is_whole() { "" } else { " at least" },
        scan.unreadable,
        took.as_secs_f64() * 1e3,
        files as f64 / (took.as_secs_f64() * 1e3),
    );
}

/// Through the app's one reader, with Git, and the lists made of it.
fn checkout(top: &Path) {
    let platform = Platform::isolated(APP).expect("folders of its own");
    let processes = Processes::new(warden::Guard::Nobody).expect("programs can be run");
    let git = Program::new(&processes, &platform.environment()).expect("git is installed");
    let home = platform.folders().path(Folder::Home).to_owned();
    let census = Census::new(&home, Some(Arc::new(git)), || {});
    let (reading, stays, most) = held(|| {
        let want = census.want(top, How::checkout(top));
        want.wait(Duration::from_secs(120)).expect("it is read")
    });
    let ms = |time: Duration| time.as_secs_f64() * 1e3;
    let Reading { scan, took: (walk, git), .. } = &*reading;
    println!("{}", reading.said());
    println!("  the walk {:.0} ms, Git and the rules {:.0} ms", ms(*walk), ms(*git));
    println!("  {most:.1} MB on the way, {stays:.2} MB held after");
    for row in reading.report(&HashSet::new()).rows {
        println!("  {:<16} {:>10} KiB  {}", row.title(), row.size >> 10, row.folders.join(", "));
    }
    let others = HashSet::new();
    timed("its size by class", || reading.report(&others));
    timed("the rows of its top, in order", || {
        let mut rows = rows(&reading, top, None, &home);
        rows.sort_by(|one, other| Sort::default().order(one, other));
        rows
    });
    let sizes: Vec<u64> = scan.root.folders.iter().map(|folder| folder.size).collect();
    let rect = Rect { x: 0.0, y: 0.0, width: 1_200.0, height: 700.0 };
    timed("the same as tiles", || layout(&sizes, rect));
    std::thread::sleep(Duration::from_millis(200));
    assert!(!census.is_running(), "its thread is gone");
}

fn idle() {
    let platform = Platform::isolated(APP).expect("folders of its own");
    let guard = Guard::new(&platform, || {});
    guard.set(Some(Line { gigabytes: 10.0 }), Vec::new());
    let time = Duration::from_secs(130);
    let over = |name: &str| {
        let before = used();
        std::thread::sleep(time);
        let share = (used() - before).as_secs_f64() / time.as_secs_f64() * 100.0;
        println!("{name:<44} {share:.4} % of a core, over {} s", time.as_secs());
    };
    over("before anybody looked");
    let look = guard.look();
    over("the space guard, a window in sight");
    drop(look);
    std::thread::sleep(Duration::from_secs(1));
    assert!(!guard.is_running(), "its thread is gone");
    over("after everybody has gone");
}

/// The processor's time that this process had.
#[cfg(unix)]
fn used() -> Duration {
    let mut usage = std::mem::MaybeUninit::<libc::rusage>::uninit();
    // SAFETY: it is written by the call, which has nothing to fail with here.
    let usage = unsafe {
        assert_eq!(libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()), 0);
        usage.assume_init()
    };
    let of = |time: libc::timeval| {
        Duration::from_micros(time.tv_sec as u64 * 1_000_000 + time.tv_usec as u64)
    };
    of(usage.ru_utime) + of(usage.ru_stime)
}

#[cfg(windows)]
fn used() -> Duration {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let mut times = [FILETIME::default(); 4];
    let [begun, ended, system, own] = &mut times;
    // SAFETY: the process is this one, and all four are there to be written.
    unsafe { GetProcessTimes(GetCurrentProcess(), begun, ended, system, own) }
        .expect("its own times");
    let of = |time: FILETIME| {
        (u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime)) * 100
    };
    Duration::from_nanos(of(times[2]) + of(times[3]))
}
