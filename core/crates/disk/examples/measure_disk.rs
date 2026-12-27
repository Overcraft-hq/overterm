//! What a scan costs, on trees made for it and on a folder that is named. It
//! only reads what it didn't make.
//!
//! ```text
//! cargo run --release -p overterm-disk --example measure_disk
//! cargo run --release -p overterm-disk --example measure_disk -- <folder>
//! ```

use std::ops::ControlFlow;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use overterm_disk::system::{Computer, Os};
use overterm_disk::tree::Scan;
use overterm_disk::walk::{self, Limits};

const LIMITS: Limits = Limits { time: Duration::from_secs(600), entries: 20_000_000, depth: 4_096 };

fn main() {
    let named: Vec<PathBuf> = std::env::args_os().skip(1).map(PathBuf::from).collect();
    if !named.is_empty() {
        for folder in named {
            measured(&folder.canonicalize().expect("a folder that is there"));
        }
        return;
    }
    for count in [100_000, 1_000_000] {
        let folder = tempfile::tempdir().expect("a folder of its own");
        let begun = Instant::now();
        made(folder.path(), count);
        println!("{count} files made in {:.1} s", begun.elapsed().as_secs_f64());
        measured(&folder.path().canonicalize().expect("it was just made"));
    }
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

fn measured(root: &Path) {
    let mut best: Option<(Duration, Scan)> = None;
    for _ in 0..3 {
        let begun = Instant::now();
        let mut going = |_| ControlFlow::Continue(());
        let scan = walk::scan(&Computer, Os::HERE, root, &[], LIMITS, &mut going)
            .expect("nobody stops it");
        let took = begun.elapsed();
        println!("  {:.0} ms", took.as_secs_f64() * 1e3);
        if best.as_ref().is_none_or(|(before, _)| took < *before) {
            best = Some((took, scan));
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
