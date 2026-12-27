//! The compiled grammars and their queries: the crate's only unsafe code.

#![allow(unsafe_code, reason = "the grammars are C functions")]

use tree_sitter_language::LanguageFn;

pub(crate) struct Grammar {
    pub name: &'static str,
    function: unsafe extern "C" fn() -> *const (),
    pub highlights: &'static str,
    pub injections: &'static str,
    pub tags: &'static str,
}

include!(concat!(env!("OUT_DIR"), "/grammars.rs"));

impl Grammar {
    pub fn named(name: &str) -> &'static Self {
        GRAMMARS.iter().find(|one| one.name == name).expect("a language of grammars/list.txt")
    }

    pub fn language(&self) -> tree_sitter::Language {
        // SAFETY: every function of the table is a `tree_sitter_<name>` that
        // tree-sitter generated: it takes nothing and gives its language,
        // which is constant.
        unsafe { LanguageFn::from_raw(self.function) }.into()
    }
}
