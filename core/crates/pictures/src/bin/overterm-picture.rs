//! Reads one picture for the app's preview: the file in, its pixels out
//! (`overterm_pictures::process`). Beside the app, and started by it alone.

#[global_allocator]
static MEMORY: overterm_reader::Counted = overterm_reader::Counted;

fn main() {
    overterm_pictures::process::run()
}
