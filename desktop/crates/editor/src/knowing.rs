//! Somebody who knows the words of a text that no language server has: a cluster, of the
//! fields of its manifests. What it offers and says stands where a server's would, and a
//! file that has a server has only that.

use std::fmt;
use std::rc::Rc;

use gpui::{App, Task};
use overterm_lsp::{Completion, Hover};
use overterm_text::Rope;

/// It is asked while the pane is at work: it may read whatever it likes, but not the pane.
pub trait Knows: 'static {
    /// What the word that ends at `caret` may become, in bytes of the text.
    fn offers(&self, text: &Rope, caret: usize, cx: &mut App) -> Task<Vec<Completion>>;

    /// What there is to say of the letter at `at`. `is_asked`: a person asked with a key,
    /// and the pointer doesn't just rest there.
    fn says(&self, text: &Rope, at: usize, is_asked: bool, cx: &mut App) -> Task<Option<Hover>>;
}

#[derive(Clone)]
pub struct Knower(pub Rc<dyn Knows>);

impl fmt::Debug for Knower {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Knower")
    }
}
