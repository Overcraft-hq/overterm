//! What somebody else knows of what is in the tree, that a file was changed or that git
//! isn't told of it. This panel reads no repository and doesn't ask what a mark means:
//! it draws what it was given last, by [`Files::set_marks`](crate::Files::set_marks).

use std::collections::HashMap;
use std::path::PathBuf;

use gpui::{Hsla, SharedString};
use overterm_window::ChromeTheme;

/// Of one file or folder.
#[derive(Clone, Debug, Default)]
pub struct Mark {
    /// A file's name is in it; beside a folder's is a dot.
    pub color: Option<fn(&ChromeTheme) -> Hsla>,
    /// Drawn faintly, unless it is selected.
    pub is_faint: bool,
    /// Said after its name to who can't see it.
    pub says: SharedString,
}

/// By their whole paths, as the tree has them.
pub type Marks = HashMap<PathBuf, Mark>;
