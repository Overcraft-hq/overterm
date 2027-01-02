//! libghostty-vt, linked, and its C interface as `make rust-bindings` read it
//! from the pinned headers. Nothing here is safe to call as it is: the
//! interface to use is the `ghostty-vt` crate's.
#![allow(unsafe_code)] // C functions.

#[allow(
    clippy::all,
    clippy::undocumented_unsafe_blocks,
    non_camel_case_types,
    non_snake_case,
    non_upper_case_globals
)]
mod bindings;

pub use bindings::*;
use std::ffi::{CStr, c_int};

/// The Ghostty release `ghostty/build.zig.zon` pins; the library, built from
/// an archive, doesn't know it.
pub const GHOSTTY: &str = "1.4.0";

/// How Zig compiled the library (`GhosttyOptimizeMode`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum OptimizeMode {
    Debug,
    ReleaseSafe,
    ReleaseSmall,
    ReleaseFast,
}

/// The mode the linked library was built in, or `None` when it can't say.
pub fn optimize_mode() -> Option<OptimizeMode> {
    let mut mode: c_int = -1;
    // SAFETY: for OPTIMIZE the library writes one GhosttyOptimizeMode, a C int.
    let result = unsafe {
        ghostty_build_info(GHOSTTY_BUILD_INFO_OPTIMIZE, std::ptr::from_mut(&mut mode).cast())
    };
    if result != GHOSTTY_SUCCESS {
        return None;
    }
    match mode {
        GHOSTTY_OPTIMIZE_DEBUG => Some(OptimizeMode::Debug),
        GHOSTTY_OPTIMIZE_RELEASE_SAFE => Some(OptimizeMode::ReleaseSafe),
        GHOSTTY_OPTIMIZE_RELEASE_SMALL => Some(OptimizeMode::ReleaseSmall),
        GHOSTTY_OPTIMIZE_RELEASE_FAST => Some(OptimizeMode::ReleaseFast),
        _ => None,
    }
}

/// What the linked library says of its own types: sizes, offsets, values and
/// the bits of its packed cells, as JSON.
pub fn type_json() -> &'static str {
    // SAFETY: a static NUL-terminated string, never freed.
    let text = unsafe { CStr::from_ptr(ghostty_type_json()) };
    text.to_str().unwrap_or_default()
}

/// Where a `GhosttyCell`'s bits are. The headers offer a call per question
/// instead; a frame asks too many. The library says these itself
/// ([`type_json`]), and a test compares.
pub mod cell {
    /// The first bit and the number of bits.
    pub type Bits = (u32, u32);

    pub const CONTENT_TAG: Bits = (0, 2);
    /// The code point, or with the background tags a palette index (the low 8
    /// bits) or red, green and blue (8 bits each, red lowest).
    pub const CONTENT: Bits = (2, 24);
    pub const CODEPOINT: Bits = (2, 21);
    pub const STYLE_ID: Bits = (26, 16);
    pub const WIDE: Bits = (42, 2);
    pub const HYPERLINK: Bits = (45, 1);
    pub const SEMANTIC_CONTENT: Bits = (46, 2);

    pub const fn get(cell: super::GhosttyCell, (first, count): Bits) -> u32 {
        ((cell >> first) & ((1 << count) - 1)) as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::Value;
    use std::collections::BTreeMap;

    fn library() -> Value {
        serde_json::from_str(type_json()).expect("the library's own JSON")
    }

    /// bindings.rs, a statement a line whatever rustfmt made of it.
    fn bindings() -> Vec<String> {
        let text = include_str!("bindings.rs").split_whitespace().collect::<Vec<_>>().join(" ");
        text.split(';').map(|statement| statement.trim().to_owned()).collect()
    }

    /// The compiler checks the sizes and offsets written in bindings.rs
    /// against Rust's types; this checks them against the linked library's.
    #[test]
    fn the_release_is_the_pinned_one() {
        let pin = include_str!("../ghostty/build.zig.zon");
        assert!(pin.contains(&format!("\"ghostty-{GHOSTTY}-")), "bump GHOSTTY with the pin");
    }

    #[test]
    fn layouts_are_the_librarys() {
        let types = library()["types"].clone();
        let (mut sizes, mut offsets) = (0, 0);
        for statement in bindings() {
            let number = |statement: &str| {
                let tail = statement.rsplit(" - ").next()?;
                tail.trim_end_matches("usize]").parse::<u64>().ok()
            };
            for (label, key) in [("Size of ", "size"), ("Alignment of ", "align")] {
                let Some((_, rest)) = statement.split_once(&format!("[\"{label}")) else {
                    continue;
                };
                let name = rest.split('"').next().unwrap_or_default();
                let Some(known) = types.get(name) else { continue };
                assert_eq!(known[key].as_u64(), number(&statement), "{label}{name}");
                sizes += 1;
            }
            if let Some((_, rest)) = statement.split_once("[\"Offset of field: ") {
                let field = rest.split('"').next().unwrap_or_default();
                let (name, field) = field.split_once("::").expect("a field of a type");
                let Some(known) = types.get(name) else { continue };
                // `ref` is a Rust word.
                let known = &known["fields"][field.trim_end_matches('_')]["offset"];
                assert_eq!(known.as_u64(), number(&statement), "{name}.{field}");
                offsets += 1;
            }
        }
        assert!(sizes > 100 && offsets > 250, "{sizes} sizes, {offsets} offsets compared");
    }

    #[test]
    fn values_are_the_librarys() {
        let mut ours = BTreeMap::new();
        for statement in bindings() {
            let Some((_, constant)) = statement.split_once("pub const GHOSTTY_") else { continue };
            let Some((name, rest)) = constant.split_once(": ") else { continue };
            let Some((_, value)) = rest.split_once(" = ") else { continue };
            ours.insert(format!("GHOSTTY_{name}"), value.parse::<i64>().expect("a number"));
        }
        let library = library();
        let mut compared = 0;
        for (name, known) in library["types"].as_object().expect("types") {
            if known["kind"] != "enum" {
                continue;
            }
            assert_eq!(known["size"], 4, "{name}");
            let prefix = known["prefix"].as_str().unwrap_or_default();
            for (value, number) in known["values"].as_object().expect("values") {
                let Some(ours) = ours.get(&format!("{prefix}{value}")) else { continue };
                assert_eq!(Some(*ours), number.as_i64(), "{prefix}{value}");
                compared += 1;
            }
        }
        assert!(compared > 800, "{compared} values compared");
    }

    #[test]
    fn cells_are_read_where_the_library_puts_them() {
        let cell = &library()["types"]["GhosttyCell"]["bits"];
        let bits = |value: &Value| {
            let number = |key: &str| value[key].as_u64().expect("a bit") as u32;
            (number("lsb"), number("width"))
        };
        assert_eq!(bits(&cell["content_tag"]), cell::CONTENT_TAG);
        assert_eq!(bits(&cell["content"]), cell::CONTENT);
        assert_eq!(bits(&cell["style_id"]), cell::STYLE_ID);
        assert_eq!(bits(&cell["wide"]), cell::WIDE);
        assert_eq!(bits(&cell["hyperlink"]), cell::HYPERLINK);
        assert_eq!(bits(&cell["semantic_content"]), cell::SEMANTIC_CONTENT);
        let arms = &cell["content"]["arms"];
        assert_eq!(bits(&arms["CODEPOINT"]["bits"]["codepoint"]), (0, cell::CODEPOINT.1));
        assert_eq!(bits(&arms["CODEPOINT_GRAPHEME"]["bits"]["codepoint"]), (0, cell::CODEPOINT.1));
        assert_eq!(bits(&arms["BG_COLOR_PALETTE"]["bits"]["index"]), (0, 8));
        for (channel, first) in [("r", 0), ("g", 8), ("b", 16)] {
            assert_eq!(bits(&arms["BG_COLOR_RGB"]["bits"][channel]), (first, 8));
        }
    }

    /// In a debug build of ours too: Cargo's profile once made it Zig's Debug.
    #[test]
    fn is_always_optimised() {
        assert_eq!(optimize_mode(), Some(OptimizeMode::ReleaseFast));
    }
}
