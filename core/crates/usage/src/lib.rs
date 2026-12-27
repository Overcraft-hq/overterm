//! What the agents have used and what is left, with no interface: read from the
//! files that Claude Code and Codex write themselves. Nothing here asks a
//! network, and nothing writes.

pub mod claude;
pub mod codex;
mod json;
mod lines;
mod moment;
pub mod places;
pub mod quota;
mod scan;
pub mod spending;
mod tokens;

pub use scan::Work;
pub use tokens::Tokens;
