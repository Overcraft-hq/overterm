//! Somebody who knows the words of a text that no language server has: a cluster, of the
//! fields of its manifests; a database, of its tables and columns; an API, of its GraphQL
//! schema. What it offers and says stands where a server's would, ranked as a server's is
//! beside the text's own words, and a file that has a server has only that. An embedder
//! sets one with `Options::knower`, or later with `EditorPane::set_knower`.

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
    /// and the pointer doesn't just rest there. One that only offers says nothing.
    fn says(&self, text: &Rope, at: usize, is_asked: bool, cx: &mut App) -> Task<Option<Hover>> {
        let _ = (text, at, is_asked, cx);
        Task::ready(None)
    }

    /// Whether `typed`, not a letter of a word, opens the list: the `.` of `orders.`, whose
    /// columns come with nothing typed yet.
    fn opens(&self, typed: char) -> bool {
        let _ = typed;
        false
    }

    /// Whether what it offers is of the word as typed so far, and it is asked again at each
    /// letter; else it is asked once a word and the list narrows as the word grows.
    fn is_incomplete(&self) -> bool {
        false
    }
}

#[derive(Clone)]
pub struct Knower(pub Rc<dyn Knows>);

impl fmt::Debug for Knower {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Knower")
    }
}
