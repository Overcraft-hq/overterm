//! What a pane has run (Swift's `Sources/OvertermCore/Blocks`): the ledger of its
//! commands, assembled from the shell's titles, its exits and the scrollbar
//! ([`CommandLedger`]); those commands as a list, each one's output out of
//! the scrollback, and what is said of one ([`list`]); its whole output as it
//! goes to the editor or a file ([`export`]). Pure: no terminal, no clock but
//! the one given.

pub mod export;
mod ledger;
pub mod list;
mod text;

pub use ledger::{CommandBlock, CommandLedger};
