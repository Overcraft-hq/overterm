//! What a text's language makes of it, for the editor: which language a file
//! is in ([`Language`]), its syntax tree kept up with the edits ([`Syntax`]),
//! the highlights of the lines asked for ([`Tree::highlights`]), and what is
//! defined in it ([`Tree::symbols`]).
//!
//! No thread is started here. [`Syntax`] stays with the interface; what takes
//! time is a value of its own that goes to another thread — a [`Parse`], and
//! asking a [`Tree`], which is cheap to copy.
//!
//! The grammars and the queries are one set, pinned together (`grammars/`):
//! the queries are Helix's, for the revisions of the grammars it pins. Of two
//! patterns that match the same node, the later wins.

mod grammar;
mod highlight;
mod language;
mod symbols;
mod syntax;

pub use highlight::{Span, paint};
pub use language::Language;
pub use symbols::Symbol;
pub use syntax::{MAX_BYTES, Parse, Parsed, Syntax, Tree};
