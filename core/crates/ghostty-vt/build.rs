//! Tells the tests where the library's headers are, to check `keys.rs` by.

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    let include = std::env::var("DEP_GHOSTTY_VT_INCLUDE").expect("ghostty-vt-sys says it");
    println!("cargo::rustc-env=GHOSTTY_VT_INCLUDE={include}");
}
