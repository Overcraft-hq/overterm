//! The files are those Ghostty pins, to the byte: the Open Font License asks
//! that a changed one has another name.

use overterm_fonts::{SYMBOL, TEXT_ITALIC, TEXT_UPRIGHT};
use sha2::{Digest as _, Sha256};

#[test]
fn the_files_are_as_their_authors_made_them() {
    let hash = |bytes| Sha256::digest(bytes).iter().map(|b| format!("{b:02x}")).collect::<String>();
    // JetBrains Mono 2.304, Nerd Fonts 3.4.0.
    assert_eq!(
        [TEXT_UPRIGHT, TEXT_ITALIC, SYMBOL].map(hash),
        [
            "662a196d58f1183bf2d77428b6d5283fe3f45161ab021bea4036bc98e5cac016",
            "f115aaa12113718c02ce72864fe6823b87241bc23d3e44cf1220155f861063f2",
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
