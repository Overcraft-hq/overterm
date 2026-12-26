//! How long a vault of 10,000 notes takes, one made up in a temporary folder:
//! `cargo run --release -p overterm-notes --example measure_notes`
#![allow(unsafe_code, reason = "memory is counted by the allocator, whose interface is unsafe")]

use std::alloc::{GlobalAlloc, Layout, System};
use std::fs;
use std::hint::black_box;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Instant;

use jiff::ZonedDateTime;
use jiff::tz::TimeZone;
use overterm_notes::base::Run;
use overterm_notes::completion::Completion;
use overterm_notes::graph::{Graph, Shown};
use overterm_notes::index::{Index, Known, Update};
use overterm_notes::obsidian::LinkFormat;
use overterm_notes::rename::Rename;
use overterm_notes::search::Search;
use overterm_notes::vault::Vault;
use overterm_notes::{parser, query};
use overterm_text::{Cancel, Rope};

struct Counted;

static HELD: AtomicUsize = AtomicUsize::new(0);

// SAFETY: all is the system's own; only sizes are added up beside it.
unsafe impl GlobalAlloc for Counted {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        HELD.fetch_add(layout.size(), Ordering::Relaxed);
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

const NOTES: usize = 10_000;

/// Some 2 KB: properties, six links, tags, tasks, prose. One in five links to
/// the same note.
fn note(number: usize) -> String {
    let other = |step: usize| (number * 7 + step * step * 131) % NOTES;
    let status = ["draft", "open", "done"][number % 3];
    let mut text = format!(
        "---\nstatus: {status}\npriority: {}\ntags: [area/{}, note]\ncreated: 2026-{:02}-{:02}\n---\n\
         # Note {number}\n\nAbout [[Note {}]] and [[Folder {}/Note {}|another]].\n\n",
        number % 10,
        number % 40,
        number % 12 + 1,
        number % 28 + 1,
        other(1),
        other(2) % 200,
        other(2),
    );
    if number.is_multiple_of(5) {
        text += "Part of [[Hub]].\n\n";
    }
    for part in 0..3 {
        text += &format!("## Part {part}\n\n");
        text += &"The quick brown fox jumps over the lazy dog, çok güzel bir gün. ".repeat(6);
        text += &format!("\n\n- [ ] A task of [[Note {}]] #todo\n- [x] Done\n\n", other(part + 3));
    }
    if number.is_multiple_of(500) {
        text += "Here is the quokka.\n";
    }
    text
}

fn timed<T>(name: &str, work: impl FnOnce() -> T) -> T {
    let start = Instant::now();
    let done = black_box(work());
    println!("{name:<52} {:9.2} ms", start.elapsed().as_secs_f64() * 1000.0);
    done
}

fn main() {
    let dir = tempfile::tempdir().expect("a folder");
    let mut size = 0;
    for number in 0..NOTES {
        let folder = dir.path().join(format!("Folder {}", number % 200));
        fs::create_dir_all(&folder).expect("made");
        let text = note(number);
        size += text.len();
        fs::write(folder.join(format!("Note {number}.md")), text).expect("written");
    }
    fs::write(dir.path().join("Hub.md"), "# Hub\n").expect("written");
    println!("{NOTES} notes, {:.1} MB\n", size as f64 / 1e6);

    let vault = Vault::new(dir.path());
    let mut index = Index::default();
    // The first is made on another thread whole.
    let before = HELD.load(Ordering::Relaxed);
    let update = timed("First index: read", || Update::all(&vault, &Known::default()));
    timed("  taken", || index.take(update));
    let held = HELD.load(Ordering::Relaxed) - before;
    println!("  it holds {:.1} MB", held as f64 / 1e6);
    let known = index.known();
    let update = timed("All of it again, nothing changed: read", || Update::all(&vault, &known));
    timed("  taken", || index.take(update));

    let changed = "Folder 7/Note 7.md";
    let text = vault.read(changed).expect("read") + "\nMore: [[Note 8]], [[Not Yet]]\n";
    fs::write(dir.path().join(changed), &text).expect("written");
    let known = index.known();
    let update = timed("One changed note: read", || Update::of(&vault, &[changed], &known));
    timed("  taken", || index.take(update));

    println!();
    for words in ["quokka", "fox tembel", "çok GUZEL gun"] {
        let search = timed(&format!("Search “{words}”: asked"), || Search::new(&index, words));
        let found = timed("  every note read, on another thread", || {
            search.run(&vault, 200, &Cancel::default())
        });
        println!("  {} lines", found.lines.len());
    }
    timed("A note by its name", || index.find("note 99", 40).len());
    let typed = Rope::from_str("See [[note 99");
    timed("What `[[note 99` offers", || {
        let found = Completion::at(&typed, typed.len()).expect("a link");
        found.candidates(&index, changed, vault.settings(), &ZonedDateTime::now()).len()
    });
    timed("Who links to a note 2,000 do", || index.backlinks("Hub.md").len());
    timed("All tags", || index.tags().len());
    let table = "TABLE status, priority FROM #note WHERE priority > 5 SORT priority DESC";
    timed("A notes table over all", || query::table(table, &index, &TimeZone::UTC).map(drop))
        .expect("a table");
    let base = "filters: status == \"open\"\nviews:\n  - type: table\n    name: Open\n    \
                order: [file.name, priority]\n    groupBy: priority\n";
    timed("A base over all", || {
        let run = Run { index: &index, this: None, now: ZonedDateTime::now(), shows: &|_| true };
        run.all(base, None).map(drop)
    })
    .expect("a base");

    println!();
    let mut graph = timed("The graph", || Graph::new(&index, &Shown::default()));
    timed("  laid out, on another thread", || graph.lay_out(&Cancel::default()));

    println!();
    let rename = timed("A rename of that note: what it asks for", || {
        Rename::new(&index, "Hub.md", "Folder 1/Middle.md", LinkFormat::Shortest)
    });
    let renamed = timed("  files moved and written, on another thread", || {
        rename.run(&vault, &[]).expect("renamed")
    });
    println!("  {} notes written, {} not", renamed.written.len(), renamed.failed.len());
    let mut places: Vec<&str> = renamed.written.iter().map(|it| &*it.path).collect();
    places.extend(["Hub.md", "Folder 1/Middle.md"]);
    let known = index.known();
    let update = timed("  those read again", || Update::of(&vault, &places, &known));
    timed("  taken", || index.take(update));

    println!();
    let long = note(1).repeat((10 << 20) / note(1).len());
    timed("A note of 10 MB read", || parser::parse(&long).links.len());
}
