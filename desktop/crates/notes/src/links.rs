//! Where a link of a note goes, whether it was pressed in the reading view or
//! in the text: what a link means is the core's, which is what Obsidian says.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use gpui::{App, Entity, Task};
use overterm_notes::index::Index;
use overterm_notes::live::To;
use overterm_notes::names;
use overterm_notes::parser;
use overterm_notes::vault::{Kind, Vault};

use crate::book::{Book, lets_go};
use crate::render;

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Goes {
    /// To the note itself, at a heading or a block of it.
    Here(Option<String>),
    /// To another note, at a heading or a block of it.
    Note { file: PathBuf, anchor: Option<String> },
    /// To another file of the vault, opened as the window opens one.
    Open(PathBuf),
    /// Shown in its folder: a note may start no other program than the person's
    /// own.
    Reveal(PathBuf),
    /// To a place in a checkout's code, counted from 1.
    Code { file: PathBuf, line: Option<usize>, column: Option<usize> },
    /// The web, mail, Obsidian's own.
    Out(String),
    /// Nowhere, and why.
    Nowhere(String),
}

/// A link out. Another program's scheme, in a note that an agent or a shared
/// vault brought, isn't opened.
pub(crate) fn out(address: &str) -> Goes {
    let scheme = address.split(':').next().unwrap_or_default().to_ascii_lowercase();
    if ["http", "https", "mailto", "obsidian"].contains(&scheme.as_str()) {
        return Goes::Out(address.to_owned());
    }
    Goes::Nowhere(format!(
        "Overterm doesn't open “{scheme}” links from a note — only web, mail and Obsidian links."
    ))
}

/// The vault as it was last read, and what it calls a file of it.
pub(crate) fn known(
    book: &Entity<Book>,
    file: &Path,
    cx: &App,
) -> Option<(Arc<Vault>, Arc<Index>, String)> {
    let book = book.read(cx);
    Some((book.vault.clone()?, book.index.clone(), book.path_of(file)?))
}

/// The file of the vault that a link of the note `own` means.
pub(crate) fn meant(index: &Index, own: &str, target: &str, is_markdown: bool) -> Option<Arc<str>> {
    match is_markdown {
        true => render::of_markdown(target, own, index.resolver()),
        false => index.resolver().resolve(target, own).cloned(),
    }
}

/// To a file of the vault, from the note `own`.
pub(crate) fn to_path(vault: &Vault, own: &str, path: &str, anchor: Option<String>) -> Goes {
    if path == own {
        return Goes::Here(anchor);
    }
    match (vault.place(path), Kind::of(path)) {
        (Err(why), _) => Goes::Nowhere(why.to_string()),
        (Ok(file), Kind::Note) => Goes::Note { file, anchor },
        (Ok(file), Kind::Folder | Kind::Other) => Goes::Reveal(file),
        (Ok(file), _) => Goes::Open(file),
    }
}

/// Where a link of `file` goes. A note that nobody has written yet is made, where
/// the link then finds it.
pub(crate) fn goes(book: &Entity<Book>, file: &Path, to: &To, cx: &mut App) -> Task<Goes> {
    let (target, anchor, is_markdown) = match to {
        To::Address(address) => return Task::ready(out(address)),
        To::Note { target, anchor, is_markdown } => (target, anchor.clone(), *is_markdown),
        // Of no vault: the hub's to find.
        To::Code(mention) => {
            return Task::ready(Goes::Nowhere(format!("“{mention}” is a checkout’s.")));
        }
    };
    let Some((vault, index, path)) = known(book, file, cx) else {
        let why = book.read(cx).problem.clone();
        let why = why.unwrap_or_else(|| "the note isn't in it.".to_owned());
        return Task::ready(Goes::Nowhere(format!("The vault can't be read: {why}")));
    };
    if target.is_empty() {
        return Task::ready(Goes::Here(anchor));
    }
    if let Some(found) = meant(&index, &path, target, is_markdown) {
        return Task::ready(to_path(&vault, &path, &found, anchor));
    }
    let folder = names::folder(&path);
    let named = if is_markdown && !folder.is_empty() {
        names::standardized(&format!("{folder}/{target}"))
    } else {
        Some(target.to_owned())
    };
    // A picture that isn't there is no note to write.
    let is_note = matches!(Kind::of(target), Kind::Note | Kind::Other);
    let Some(named) = named.filter(|_| is_note) else {
        return Task::ready(Goes::Nowhere(format!("“{target}” isn’t in the vault.")));
    };
    let name = target.to_owned();
    let making = cx.background_executor().spawn(async move {
        let made = vault.linked_note(&named, &path);
        made.map(|made| to_path(&vault, &path, &made.path, anchor))
    });
    let book = book.downgrade();
    cx.spawn(async move |cx| match making.await {
        Ok(goes) => {
            let _ = book.update(cx, |it, cx| it.read_again(cx));
            goes
        }
        Err(why) => Goes::Nowhere(format!("“{name}” couldn't be made: {why}")),
    })
}

/// A vault that is read as long as this is there: for a link of a note that is
/// open while no panel shows its vault.
pub(crate) struct Looking(pub Entity<Book>);

impl Looking {
    pub fn new(book: Entity<Book>, cx: &mut App) -> Entity<Self> {
        use gpui::AppContext as _;
        cx.new(|cx| {
            lets_go(cx, |it: &Self| Some(it.0.clone()));
            Self(book)
        })
    }
}

/// The line, from 0, of a heading or a block (`^id`) of a note.
pub fn line_of(text: &str, anchor: &str) -> Option<usize> {
    parser::parse(text).line_of(anchor)
}
