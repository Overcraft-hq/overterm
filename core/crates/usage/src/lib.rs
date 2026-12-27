//! What the agents have used and what is left, with no interface: read from the
//! files that Claude Code and Codex write themselves. Nothing here asks a
//! network, and nothing writes.

pub mod claude;
pub mod codex;
pub mod doing;
mod json;
mod lines;
mod moment;
pub mod notices;
mod place;
pub mod places;
mod plain;
pub mod prices;
pub mod quota;
mod scan;
pub mod spending;
pub mod tokens;
pub mod totals;

pub use scan::Work;
pub use spending::Agent;
pub use tokens::Tokens;
