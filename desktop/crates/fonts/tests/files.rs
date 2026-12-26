//! The files are those Ghostty pins, to the byte: the Open Font License asks
//! that a changed one has another name.

use sha2::{Digest as _, Sha256};

fn hash(name: &str) -> String {
    let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("files");
    let bytes = std::fs::read(folder.join(name)).unwrap();
    Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect()
}

/// Ours, by `Scripts/make-emoji-asks.py`.
#[test]
fn our_own_is_as_its_script_makes_it() {
    let made = "f9d59c8823fcbdb68afcff3c5d4f7a104ab08afc4ce94b4b4c707c20e2da7b7f";
    assert_eq!(hash("OvertermEmoji.ttf"), made);
}

#[test]
fn the_files_are_as_their_authors_made_them() {
    // JetBrains Mono 2.304, Nerd Fonts 3.4.0.
    assert_eq!(
        [
            "JetBrainsMono[wght].ttf",
            "JetBrainsMono-Italic[wght].ttf",
            "JetBrainsMono-Bold.ttf",
            "JetBrainsMono-BoldItalic.ttf",
            "SymbolsNerdFont-Regular.ttf",
        ]
        .map(hash),
        [
            "662a196d58f1183bf2d77428b6d5283fe3f45161ab021bea4036bc98e5cac016",
            "f115aaa12113718c02ce72864fe6823b87241bc23d3e44cf1220155f861063f2",
            "5590990c82e097397517f275f430af4546e1c45cff408bde4255dad142479dcb",
            "4039d5ce0ed225bf9c8b2c8c6436290ae2f356b7e90d70fa666227238324aa3b",
            "71db104aa66567d0efe0b98758f9dfc1895573a453fe85fb53d1c38544a55106",
        ]
    );
}

#[test]
fn they_are_the_ones_of_the_ghostty_that_is_pinned() {
    let ghostty = include_str!("../../../../core/crates/ghostty-vt-sys/ghostty/build.zig.zon");
    assert!(
        ghostty.contains("ghostty-1.4.0-"),
        "Ghostty's pin has moved: compare ghostty/build.zig.zon with its own, and then this"
    );
}
