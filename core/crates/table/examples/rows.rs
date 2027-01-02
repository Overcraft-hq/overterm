//! How long a file of rows takes:
//! `cargo run --release -p overterm-table --example rows -- <files>`.

use std::time::{Duration, Instant};

use overterm_table::{Limits, Source, Table, Written};

fn ms(time: Duration) -> f64 {
    time.as_secs_f64() * 1e3
}

fn main() {
    for file in std::env::args_os().skip(1).map(std::path::PathBuf::from) {
        let extension = file.extension().unwrap_or_default().to_string_lossy().to_lowercase();
        let written = Written::of_extension(&extension).unwrap_or(Written::Separated(b','));
        let begun = Instant::now();
        let (table, scan) = match Table::open(Source::File(file.clone()), written) {
            Ok(opened) => opened,
            Err(error) => {
                println!("{}: {error}", file.display());
                continue;
            }
        };
        let first = begun.elapsed();
        scan.run();
        let state = table.state();
        println!(
            "{}: {} rows, {} columns; the first after {:.1} ms, all after {:.0} ms",
            file.display(),
            state.rows,
            state.columns,
            ms(first),
            ms(begun.elapsed())
        );
        // Here and there, 32 at once, as they are drawn.
        let mut times: Vec<_> = (0..500)
            .map(|at| {
                let from = state.rows / 500 * at;
                let begun = Instant::now();
                let rows = table.rows(from..from + 32, Limits::SHOWN).expect("rows");
                assert!(!rows.is_empty() || state.rows == 0);
                begun.elapsed()
            })
            .collect();
        times.sort();
        println!("  32 rows: {:.2} ms, {:.2} at most", ms(times[250]), ms(times[499]));
        let begun = Instant::now();
        match table.sorted(0, true, || true) {
            Ok(_) => println!("  sorted after {:.0} ms", ms(begun.elapsed())),
            Err(error) => println!("  {error}"),
        }
    }
}
