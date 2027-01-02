//! Notes: a vault, which is Obsidian's folder, in the window's sidebar. What a
//! note says, what links to it and how a file is written is the core's
//! (`overterm-notes`); here it is shown, and asked about.
//!
//! | Module | What |
//! |---|---|
//! | `hub` | the app's: the settings, the vault they name, the checkouts' docs opened beside it |
//! | `book` | one vault: read off the interface's thread and followed, while a panel shows it |
//! | `rows` | its tree as lines (pure) |
//! | `sides` | the lines under the tree: links, outline, tags, tasks (pure) |
//! | `panel` | the panel as a window has it |
//! | `view` | it drawn, and its keys |
//! | `lower` | the part under the tree drawn |
//! | `reader` | the reading view: a note as Obsidian shows it, in the system's web view |
//! | `drawn` | a drawing on Excalidraw's canvas there, and what is drawn on it |
//! | `drawer` | a drawing made of skeletons, laid out by that page out of sight |
//! | `diagrams` | what another page holds, drawn into the vault |
//! | `links` | where a link of a note goes, from there and from its text |
//! | `helping` | what its text offers while it is written: links, tags, properties |
//! | `offers` | its notes for ⌘K, by what is typed |
//! | `finding` | words looked for in it |
//! | `inside` | what the notes say, for the window's search |
//! | `render` | what its page is handed for a note (pure but for the notes it reads) |
//! | `serve` | what the page may load: the app's own files and the vault's |
//! | `remote` | a remote image, fetched when asked for |
//! | `agents` | what agents may ask of the vault, for the bridge |
//! | `verbs` | what is done to a note: made, renamed, moved, put in the trash, ticked |
//! | `sheet` | a name asked for over the window |
//! | `quick` | the field a quick line is typed in |
//! | `quick_look` | a Mac's own preview of the selected line |
//! | `keeping` | what is put into a note from elsewhere in the window; a tab's branch note |
//! | `session` | what an agent's session came to, as a note |
//! | `reviewed` | a pull request's review note, and it sent there as a comment |
//! | `graph` | the graph at the right: what of the vault is in it, what is looked for |
//! | `graph_view` | it drawn, and the pointer in it |
//! | `about` | an agent asked about the note in front, git for its history, and the system to print it |
//! | `checkout` | which branch a folder is on |
//!
//! **The vault is Obsidian's.** `.obsidian/` is read and never written, nothing
//! of Overterm's is kept in the vault, and every write is the core's
//! (`Vault`). With no vault chosen nothing is looked for: the panel says so
//! and asks.

mod about;
mod agents;
mod book;
mod checkout;
mod diagrams;
mod drawer;
mod drawn;
mod finding;
mod graph;
mod graph_view;
mod helping;
mod hub;
mod inside;
mod keeping;
mod links;
mod lower;
mod offers;
mod panel;
mod plane;
mod quick;
#[cfg(target_os = "macos")]
mod quick_look;
mod reader;
mod remote;
mod render;
mod reviewed;
mod rows;
mod serve;
mod session;
mod sheet;
mod sides;
#[cfg(test)]
mod tests;
mod verbs;
mod view;

pub use agents::{AgentWishes, ForAgents, Place, agent_feature};
pub use diagrams::{Diagrams, Draws};
pub use drawer::{Drawer, OpensInFront};
pub use drawn::Picture;
pub use finding::bind_keys;
pub use graph::{GRAPH, GraphPanel};
pub use hub::{Ground, Notes, Wishes};
pub use inside::{Inside, Line, Listed};
pub use links::{Goes, line_of};
pub use offers::{Offered, Offers, Row};
pub use overterm_notes::drawing::{Arrow, Box, Diagram};
pub use overterm_notes::session::{Cost, Session};
pub use panel::{
    ChangesOpen, NOTES, NotesPanel, OpenFiles, OpensAt, Pictures, Prints, ReadsFront, TurnsLive,
    Written,
};
pub use reader::{Reader, ReaderEvent};
pub use render::Look as ReaderLook;
pub use reviewed::{Asks, Pull, Pulls};
pub use session::Told;

/// Whether a drawing can be laid in the window on this system.
pub const fn can_draw() -> bool {
    overterm_webview::WebView::is_supported()
}

/// What running the shell's block that `line` is in, from 0, types into a terminal.
pub fn command_around(text: &str, line: usize) -> Option<String> {
    overterm_notes::code::command_around(text, line)
}

/// How a note names these lines of a file, from 1, for it to be copied; none for a file out
/// of the checkout at `root`.
pub fn code_link(
    file: &std::path::Path,
    root: &std::path::Path,
    lines: std::ops::RangeInclusive<usize>,
) -> Option<String> {
    overterm_notes::mention::Mention::link(file, root, Some(lines))
}

/// What ticks a note's task on `line`, or unticks it: the one nearest to it that
/// says these words. In bytes of the text.
pub fn tick(text: &str, line: usize, words: &str) -> Option<(std::ops::Range<usize>, String)> {
    let change = overterm_notes::writing::tick(text, line, Some(words))?;
    Some((change.range, change.text))
}
