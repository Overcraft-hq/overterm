//! Writes `src/bindings.rs` from the headers the pinned Ghostty installed:
//!
//! ```sh
//! make rust-bindings
//! ```
//!
//! Run after moving the pin. The build refuses bindings made from other
//! headers, and the tests compare them with what the linked library says.

use std::path::Path;

fn main() {
    let include = Path::new(env!("GHOSTTY_VT_INCLUDE"));
    let bindings = bindgen::Builder::default()
        .header(include.join("ghostty/vt.h").to_str().expect("a UTF-8 path"))
        .clang_arg(format!("-I{}", include.display()))
        .clang_arg("-DGHOSTTY_STATIC")
        .allowlist_function("ghostty_.*")
        .allowlist_type("Ghostty.*")
        .allowlist_var("GHOSTTY_(MODS|KITTY_KEY)_.*")
        // Every enum as a C int and constants: what the library writes there
        // may be a value of a later version, which a Rust enum can't hold.
        .default_enum_style(bindgen::EnumVariation::Consts)
        .prepend_enum_name(false)
        .size_t_is_usize(true)
        .derive_default(true)
        .layout_tests(true)
        .generate_comments(false)
        .rust_target(bindgen::RustTarget::stable(85, 0).expect("a stable release"))
        .rust_edition(bindgen::RustEdition::Edition2024)
        .generate()
        .expect("the headers parse");

    let file = Path::new(env!("CARGO_MANIFEST_DIR")).join("src/bindings.rs");
    let text = format!(
        "// Made by `make rust-bindings` from the pinned Ghostty's headers. Not edited by hand.\n\
         // headers: {}\n\n{bindings}",
        env!("GHOSTTY_VT_HEADERS"),
    );
    std::fs::write(&file, text).expect("written");
    println!("{} written; run `make rust-lint FIX=1`", file.display());
}
