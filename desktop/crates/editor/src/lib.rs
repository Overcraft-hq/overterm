//! The editor (docs/rust.md, The editor). The text, its undo and its file are
//! `overterm-text`'s and its colours `overterm-syntax`'s; gpui-base's editor
//! draws it, moves in it and speaks to input methods and screen readers. What
//! is here is between them: the text goes from the buffer to the view, never
//! the other way.
//!
//! [`EditorPane`] is the whole of it, for a file or for a text that is
//! somebody else's:
//!
//! ```ignore
//! overterm_editor::init(cx); // once, as the app starts
//! let console = cx.new(|cx| {
//!     let options = Options { language: Language::named("sql"), ..Options::default() };
//!     EditorPane::with_text("select 1", options, look, window, cx)
//! });
//! cx.subscribe(&console, |owner, console, event, cx| match event {
//!     EditorEvent::Changed => owner.keep(console.read(cx).text().clone()),
//!     _ => {}
//! });
//! ```

mod aiming;
mod blame;
mod blamed;
mod breadcrumb;
mod bridge;
mod change;
mod colors;
mod commit_card;
mod completion;
mod disk;
mod editing;
mod elsewhere;
mod files;
mod filling;
mod fixing;
mod folding;
mod folds;
mod foot;
mod formatting;
mod helping;
mod history;
mod hover;
mod input;
mod keys;
mod knowing;
mod live;
mod look;
mod marks;
mod matching;
mod menu;
mod merging;
mod missing;
mod moving;
mod note;
mod pane;
mod picker;
mod places;
mod popup;
mod preferring;
mod primary;
mod problems;
mod prose;
mod renaming;
mod replacing;
mod returning;
mod room;
mod search;
mod servers;
mod signature;
mod signs;
#[cfg(test)]
mod tests;
mod vim;

pub use elsewhere::{Opener, Others};
pub use files::Files;
pub use fixing::FixBrief;
pub use helping::{Found, Helper, Helps, Stands, Wants};
pub use history::History;
pub use keys::{
    AcceptBoth, AcceptOurs, AcceptTheirs, Command, Complete, CopyLinesDown, CopyLinesUp,
    CopyNoteLink, DeleteLines, Find, FindNext, FindPrevious, FindReferences, FormatDocument,
    GoBack, GoForward, GoToDefinition, GoToFile, GoToLine, GoToSymbol, InsertLineAbove,
    InsertLineBelow, JoinLines, ListProblems, MarkResolved, MoveLinesDown, MoveLinesUp,
    NextProblem, NotesMentioning, Place, PreviousProblem, RenameSymbol, RestartServer, Save,
    SaveAs, SelectAllMatches, SelectNextMatch, ShowHover, ShowSignature, ToggleComment, ToggleWrap,
    bind_keys,
};
pub use knowing::{Knower, Knows};
pub use look::{Look, SyntaxColors};
pub use note::{NoteHelp, Offer};
pub use overterm_lsp::{Completion, Hover, Location, Servers};
pub use overterm_notes::live::To as NoteLink;
pub use overterm_text::Rope;
pub use overterm_vim::{Memory as VimMemory, Mode as VimMode};
pub use pane::{EditorEvent, EditorPane, Options, Shape, Wraps};
pub use places::Target;
pub use returning::Whereabouts;
pub use servers::{Permission, Serving};

/// Once, before the first editor: what the view keeps for all of them, and
/// every command's keys.
pub fn init(cx: &mut gpui::App) {
    gpui_base::init(cx);
    bind_keys(cx);
}
