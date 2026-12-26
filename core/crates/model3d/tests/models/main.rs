//! What each format's file comes to, and what a damaged or a hostile one is
//! told: a sentence, never a panic, never a read outside its folder.

mod fixtures;
mod formats;
mod hostile;
mod process;
mod wire;

use std::path::Path;

use overterm_model3d::{Cancel, Error, Folder, Job, Limits, Model, NoSiblings, Siblings, read};

fn read_with(
    name: &str,
    bytes: &[u8],
    siblings: &dyn Siblings,
    limits: &Limits,
) -> Result<Model, Error> {
    let read = read(name, bytes, &Job { limits, siblings, cancel: &Cancel::new() });
    if let Err(error) = &read {
        // For a person: a whole sentence, of a line or two.
        let sentence = &error.sentence;
        assert!(sentence.ends_with('.') && sentence.len() < 400, "{name}: {sentence}");
    }
    read
}

/// A file with nothing beside it.
fn alone(name: &str, bytes: impl AsRef<[u8]>) -> Result<Model, Error> {
    read_with(name, bytes.as_ref(), &NoSiblings, &Limits::default())
}

/// A file on disk, with its folder.
fn on_disk(file: &Path) -> Result<Model, Error> {
    let bytes = std::fs::read(file).unwrap();
    let folder = Folder::of(file).unwrap();
    read_with(file.to_str().unwrap(), &bytes, &folder, &Limits::default())
}

/// The sentence for a file that must not be read.
#[track_caller]
fn sentence(name: &str, bytes: impl AsRef<[u8]>) -> String {
    match alone(name, bytes) {
        Ok(model) => panic!("{name} read as {} triangles", model.triangles()),
        Err(error) => error.sentence,
    }
}
