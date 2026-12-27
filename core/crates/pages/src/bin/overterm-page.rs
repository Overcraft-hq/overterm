//! Draws the pages of one PDF for the app's preview: the file in, and then a
//! page's pixels or its words for every question (`overterm_pages::process`).
//! Beside the app, and started by it alone.

#[global_allocator]
static MEMORY: overterm_reader::Counted = overterm_reader::Counted;

fn main() {
    overterm_pages::process::run()
}
