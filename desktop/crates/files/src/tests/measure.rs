//! What a folder of a hundred thousand files costs the interface's thread.
//! `cargo test --release -p overterm-files -- --ignored --nocapture measure`

use std::path::Path;
use std::time::Instant;

use crate::disk::list;
use crate::tree::Tree;

#[test]
#[ignore = "run by hand"]
fn measure_a_large_folder() {
    let folder = tempfile::tempdir().unwrap();
    let many = folder.path().join("many");
    std::fs::create_dir(&many).unwrap();
    for number in 0..100_000 {
        std::fs::write(many.join(format!("file-{number}.txt")), "").unwrap();
    }
    let took = |what: &str, begun: Instant| {
        println!("{what}: {:.1} ms", begun.elapsed().as_secs_f64() * 1000.0);
    };
    let read = |folder: &Path| {
        let begun = Instant::now();
        let listing = list(folder);
        took("read and put in order, on another thread", begun);
        listing
    };
    let mut tree = Tree::default();
    tree.set_root(Some(folder.path().to_owned()));
    tree.listed(list(folder.path()));
    tree.toggle(&many);
    let listing = read(&many);
    let begun = Instant::now();
    tree.listed(listing);
    took("the first time it is shown", begun);
    assert_eq!(tree.rows().len(), 100_001);
    let listing = read(&many);
    let begun = Instant::now();
    assert!(!tree.listed(listing));
    took("the same again", begun);
    std::fs::write(many.join("another"), "").unwrap();
    let listing = read(&many);
    let begun = Instant::now();
    assert!(tree.listed(listing));
    took("one more", begun);
    let begun = Instant::now();
    tree.reveal(&many.join("file-99999.txt"));
    took("one of them shown", begun);
    let begun = Instant::now();
    tree.step(-1);
    took("a step with the keys", begun);
    let begun = Instant::now();
    tree.toggle(&many);
    took("closed", begun);
    let begun = Instant::now();
    tree.toggle(&many);
    took("opened again", begun);
}
