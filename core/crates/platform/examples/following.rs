//! What it costs to follow one file of a checkout, from the checkout's top and
//! from the file's own folder:
//!
//! `cargo run --release -p overterm-platform --example following -- \
//!  <folders> <files>`
//!
//! `folders` are there before; `files` are written meanwhile by another
//! program, as a build does, first in a folder of their own, then beside the
//! file. The time is this program's own on the processor.

#![allow(unsafe_code, reason = "no safe wrapper says how long this program computed")]

use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::{Duration, Instant};

use overterm_platform::watch::{Concern, Reach, Watchers};

fn main() {
    let mut words = std::env::args().skip(1);
    let first = words.next().expect("how many folders, or `write`");
    let mut number = || words.next().expect("a number").parse::<usize>().expect("a number");
    if first == "write" {
        let count = number();
        return write(Path::new(&words.next().expect("a folder")), count);
    }
    let (folders, files) = (first.parse().expect("a number"), number());
    let place = tempfile::tempdir().expect("a folder");
    let top = place.path().canonicalize().expect("its real path");
    let source = top.join("src");
    std::fs::create_dir(&source).expect("a folder");
    let file = source.join("a.rs");
    std::fs::write(&file, "").expect("a file");
    for number in 0..folders {
        let folder = top.join(format!("many/{}/{number}", number / 200));
        std::fs::create_dir_all(folder).expect("a folder");
    }
    println!("{folders} folders, {files} files written");
    for (name, root, reach) in
        [("from the top", &top, Reach::All), ("its own folder", &source, Reach::Itself)]
    {
        let (told, ours) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let (telling, hearing, followed) = (told.clone(), ours.clone(), file.clone());
        let (begun, computed, memory) = (Instant::now(), computed(), kernel());
        let following = Watchers::default().follow(root, reach, move |changes| {
            telling.fetch_add(changes.len(), Ordering::Relaxed);
            let is_ours = changes.iter().any(|one| one.concerns(&followed) != Concern::None);
            hearing.fetch_add(usize::from(is_ours), Ordering::Relaxed);
        });
        let following = match following {
            Ok(following) => following,
            Err(error) => {
                println!("{name:<16} {error}");
                continue;
            }
        };
        println!(
            "{name:<16} begun in {:>8.1} ms, computing {:>7.1} ms{}",
            ms(begun.elapsed()),
            ms(self::computed().saturating_sub(computed)),
            kernel().zip(memory).map_or(String::new(), |(now, then)| {
                format!(", {:.1} MB more in the kernel", now.saturating_sub(then) as f64 / 1e3)
            })
        );
        for (written, into) in [("elsewhere", top.join("target")), ("beside it", source.clone())] {
            settle();
            told.store(0, Ordering::Relaxed);
            ours.store(0, Ordering::Relaxed);
            let (begun, computed) = (Instant::now(), self::computed());
            let program = std::env::current_exe().expect("this program");
            let done = std::process::Command::new(program)
                .args(["write", &files.to_string()])
                .arg(&into)
                .status();
            assert!(done.expect("the writer").success());
            let took = begun.elapsed();
            settle();
            println!(
                "  written {written}: {:>7.1} ms of {:>6.0} ms, told of {:>6}, {} that may be ours",
                ms(self::computed().saturating_sub(computed)),
                ms(took),
                told.load(Ordering::Relaxed),
                ours.load(Ordering::Relaxed),
            );
        }
        drop(following);
        settle();
    }
}

fn write(folder: &Path, count: usize) {
    std::fs::create_dir_all(folder).expect("a folder");
    // New ones each time: writing over a file is another matter.
    let writer = std::process::id();
    for number in 0..count {
        std::fs::write(folder.join(format!("{writer}-{number}.o")), "object").expect("a file");
    }
}

/// Longer than changes are gathered.
fn settle() {
    std::thread::sleep(Duration::from_secs(1));
}

fn ms(time: Duration) -> f64 {
    time.as_secs_f64() * 1e3
}

/// Linux: what its kernel holds and can't give back, in KB.
fn kernel() -> Option<u64> {
    let said = std::fs::read_to_string("/proc/meminfo").ok()?;
    let line = said.lines().find(|line| line.starts_with("SUnreclaim:"))?;
    line.split_whitespace().nth(1)?.parse().ok()
}

#[cfg(unix)]
fn computed() -> Duration {
    let mut usage = std::mem::MaybeUninit::uninit();
    // SAFETY: a place to write to, which is full once it says 0.
    let usage = unsafe {
        assert_eq!(libc::getrusage(libc::RUSAGE_SELF, usage.as_mut_ptr()), 0);
        usage.assume_init()
    };
    let part = |time: libc::timeval| time.tv_sec as f64 + time.tv_usec as f64 / 1e6;
    Duration::from_secs_f64(part(usage.ru_utime) + part(usage.ru_stime))
}

#[cfg(windows)]
fn computed() -> Duration {
    use windows::Win32::Foundation::FILETIME;
    use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
    let mut times = [FILETIME::default(); 4];
    let [made, ended, kernel, own] = &mut times;
    // SAFETY: this process, and four places to write to.
    unsafe { GetProcessTimes(GetCurrentProcess(), made, ended, kernel, own) }.expect("the times");
    let part = |time: FILETIME| {
        Duration::from_nanos(
            100 * (u64::from(time.dwHighDateTime) << 32 | u64::from(time.dwLowDateTime)),
        )
    };
    part(times[2]) + part(times[3])
}
