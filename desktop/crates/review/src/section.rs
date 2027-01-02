//! What another feature shows of a review, over its files: a view of its own, which this
//! crate knows nothing of. The app hands it in ([`Review::with_section`]).
//!
//! [`Review::with_section`]: crate::Review::with_section

use std::path::PathBuf;

use gpui::{AnyView, App};
use overterm_git::review::Source;
use overterm_window::ChromeTheme;

pub trait Section {
    /// Nothing is drawn for one that draws nothing.
    fn view(&self) -> AnyView;

    fn apply(&self, theme: &ChromeTheme, cx: &mut App);

    /// The review that is on screen, each time that its files are read. `None` once it
    /// isn't, or another is read in its place: a section reads nothing then.
    fn look(&self, reviewed: Option<Reviewed>, cx: &mut App);
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reviewed {
    /// The checkout that it is looked at from.
    pub root: PathBuf,
    pub source: Source,
    /// The files that it changes, a renamed one's old path too.
    pub changed: Vec<String>,
}
