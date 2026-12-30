//! The Snippets panel (issue-tracker#189; Swift's `SnippetListView`, `SnippetStore`,
//! `RepoSnippets`, `SnippetSheets`): your own saved commands (`snippets.json` in the support
//! folder, `overterm_snippets::Store`) and the repository's (`.overterm/snippets.json`, read
//! without following a link), each typed into the terminal in front and run — a value asked
//! first for each `{{placeholder}}`. ⌘K lists them too.
//!
//! - **Read only while shown**: the repository's file is read when the panel is on screen
//!   and the tab in front is in another checkout, beside the interface.
//! - **Your own are one list for the app** ([`Kept`]): every window's panel shows the same,
//!   and a change reads the file again first, so an edit by hand is never written over.
//! - **A repository's file is written only after asking**: Save to This Repository… adds
//!   one snippet at its end, the rest of the file kept as it is (`repo::add`).

mod form;
mod list;

#[cfg(test)]
mod tests;

use std::path::{Path, PathBuf};
use std::rc::Rc;

use ghostty_vt::{Key, Modifiers};
use gpui::{
    AnyView, App, AppContext as _, Context, Entity, FocusHandle, Global, Task, WeakEntity, Window,
};
use overterm_e2e::Node;
use overterm_snippets::repo::{self, RepoSnippet};
use overterm_snippets::{Snippet, Store, matching};
use overterm_window::{
    About, ChromeTheme, Confirmation, Front, Icon, Panel, Row, RowKind, Stands, Workspace,
};

pub use form::Form;
pub use list::List;

pub static SNIPPETS: About = About {
    id: "snippets",
    name: "Snippets",
    icon: Icon::BOOKMARK,
    key: None,
    stands: Stands::Beside,
    commands: &[],
};

/// Your own snippets, one list for the app.
pub struct Kept {
    store: Store,
}

impl Kept {
    pub fn snippets(&self) -> &[Snippet] {
        self.store.snippets()
    }

    pub fn file(&self) -> &Path {
        self.store.file()
    }

    /// The file again, as another program may have changed it.
    pub fn reload(&mut self, cx: &mut Context<Self>) {
        self.store.reload();
        cx.notify();
    }

    /// `id` put where `target` stands: the panel's drag, the saved order the list's.
    pub fn move_onto(&mut self, id: &str, target: &str, cx: &mut Context<Self>) {
        self.store.move_onto(id, target);
        cx.notify();
    }

    fn upsert(&mut self, snippet: Snippet, cx: &mut Context<Self>) -> bool {
        let saved = self.store.upsert(snippet);
        cx.notify();
        saved
    }

    fn delete(&mut self, id: &str, cx: &mut Context<Self>) -> bool {
        let gone = self.store.delete(id);
        cx.notify();
        gone
    }
}

struct Shared(Entity<Kept>);

impl Global for Shared {}

/// The app's one list, over `file` the first time it is asked for.
pub fn kept(file: PathBuf, cx: &mut App) -> Entity<Kept> {
    if let Some(shared) = cx.try_global::<Shared>() {
        return shared.0.clone();
    }
    let kept = cx.new(|_| Kept { store: Store::open(file) });
    cx.set_global(Shared(kept.clone()));
    kept
}

/// The panel as a window has it.
pub struct Snippets(Entity<List>);

impl Snippets {
    /// Over the app's list kept in `file`.
    pub fn new(file: PathBuf, window: &mut Window, cx: &mut Context<Workspace>) -> Self {
        let kept = kept(file, cx);
        let workspace = cx.weak_entity();
        Self(cx.new(|cx| List::new(workspace, kept, window, cx)))
    }

    pub fn list(&self) -> &Entity<List> {
        &self.0
    }
}

impl Panel for Snippets {
    fn about(&self) -> &'static About {
        &SNIPPETS
    }

    fn view(&self) -> AnyView {
        self.0.clone().into()
    }

    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.0.read(cx).focus.clone()
    }

    fn set_shown(&self, shown: bool, _: &mut Window, cx: &mut App) {
        self.0.update(cx, |it, cx| it.set_shown(shown, cx));
    }

    fn look_at(&self, front: &Front, _: &mut Window, cx: &mut App) {
        self.0.update(cx, |it, cx| it.look_at(front, cx));
    }

    fn apply(&self, theme: &ChromeTheme, cx: &mut App) {
        self.0.update(cx, |it, cx| it.apply(theme, cx));
    }

    /// Each snippet, yours and the repository's in front, to run from ⌘K.
    fn rows(&self, front: &Front, cx: &mut App) -> Option<Task<Vec<Row>>> {
        let list = self.0.read(cx);
        let workspace = list.workspace.clone();
        let mine: Vec<Snippet> = list.kept.read(cx).snippets().to_vec();
        let root = front.directory.as_deref().and_then(checkout_of);
        let reading = cx.background_spawn(async move {
            match root.as_deref().map(repo::read) {
                Some(repo::Read::Contents(contents)) => contents.snippets,
                _ => Vec::new(),
            }
        });
        Some(cx.spawn(async move |_| {
            let theirs = reading.await;
            let row = |id: String, name: &str, command: &str| {
                let (workspace, command) = (workspace.clone(), command.to_owned());
                let detail = command.clone();
                Row::new(RowKind::Snippet, id, name.to_owned(), move |window, cx| {
                    run(&workspace, &command, window, cx);
                })
                .detail(detail)
            };
            let theirs = theirs
                .iter()
                .map(|it| row(format!("snippet.repo.{}", it.name), &it.name, &it.command));
            let mine =
                mine.iter().map(|it| row(format!("snippet.{}", it.id), &it.name, &it.command));
            theirs.chain(mine).collect()
        }))
    }

    fn nodes(&self, cx: &App) -> Vec<Node> {
        self.0.read(cx).nodes(cx)
    }
}

/// The checkout a folder is in: the nearest folder above it, itself first, with a `.git`.
/// Bounded, and stopped at the top.
pub(crate) fn checkout_of(folder: &Path) -> Option<PathBuf> {
    let mut at = folder.to_path_buf();
    for _ in 0..64 {
        if at.join(".git").exists() {
            return Some(at);
        }
        if at.components().count() <= 1 || !at.pop() {
            return None;
        }
    }
    None
}

/// Types `command` into the terminal in front and runs it, a value asked first for each
/// placeholder.
pub fn run(workspace: &WeakEntity<Workspace>, command: &str, window: &mut Window, cx: &mut App) {
    let snippet = Snippet::new("", "", command);
    let names = snippet.placeholders();
    let Some(workspace_now) = workspace.upgrade() else { return };
    if names.is_empty() {
        return workspace_now.update(cx, |it, cx| type_and_run(it, command, window, cx));
    }
    let lines = names.iter().map(|it| (it.clone(), String::new())).collect();
    let done: form::Done = Rc::new({
        let workspace = workspace.clone();
        move |values, window, cx| {
            let pairs: Vec<(String, String)> = names.iter().cloned().zip(values).collect();
            let filled = snippet.filled(&pairs);
            let _ = workspace.update(cx, |it, cx| type_and_run(it, &filled, window, cx));
        }
    });
    workspace_now.update(cx, |it, cx| {
        form::show(it, format!("Run “{command}”"), "Run", lines, done, window, cx);
    });
}

/// What [`fill_then`] does with the line once it is filled.
pub type Filled = Rc<dyn Fn(String, &mut Window, &mut App)>;

/// Run… on a file: `command`'s placeholders that `values` doesn't fill asked first, then
/// `done` with the line filled — typed by whoever asked, never run.
pub fn fill_then(
    workspace: &mut Workspace,
    command: &str,
    values: std::collections::BTreeMap<String, String>,
    done: Filled,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    use overterm_snippets::on_file;
    let names = on_file::unfilled(command, &values);
    if names.is_empty() {
        let line = on_file::fill(command, &values);
        return window.defer(cx, move |window, cx| done(line, window, cx));
    }
    let lines = names.iter().map(|it| (it.clone(), String::new())).collect();
    let command = command.to_owned();
    let asked: form::Done = Rc::new(move |typed, window, cx| {
        let mut values = values.clone();
        values.extend(names.iter().cloned().zip(typed));
        done(on_file::fill(&command, &values), window, cx);
    });
    form::show(workspace, "Run… on the file", "Type It", lines, asked, window, cx);
}

/// Typed as a paste, then Return: the person asked for it to run.
fn type_and_run(
    workspace: &mut Workspace,
    command: &str,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let Some(terminal) = workspace.front_terminal().cloned() else { return };
    terminal.update(cx, |it, cx| {
        it.paste_text(command, cx);
        it.press(Key::Enter, Modifiers::NONE, cx);
    });
    workspace.focus_front(window, cx);
}

/// A new snippet's id, as Swift's `UUID().uuidString` writes one.
fn new_id() -> String {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).expect("the system's random numbers");
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|it| format!("{it:02X}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])
}

/// New Snippet…, or Edit… of one of yours.
pub fn edit(
    kept: &Entity<Kept>,
    snippet: Option<Snippet>,
    workspace: &mut Workspace,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let title = if snippet.is_some() { "Edit Snippet" } else { "New Snippet" };
    let (name, command) =
        snippet.as_ref().map_or_else(Default::default, |it| (it.name.clone(), it.command.clone()));
    let id = snippet.map_or_else(new_id, |it| it.id);
    let kept = kept.clone();
    let done: form::Done = Rc::new(move |values, _, cx| {
        let [name, command] = [values[0].trim(), values[1].trim()];
        if name.is_empty() || command.is_empty() {
            return;
        }
        let snippet = Snippet::new(id.clone(), name, command);
        kept.update(cx, |it, cx| it.upsert(snippet, cx));
    });
    let lines = vec![("Name".to_owned(), name), ("Command".to_owned(), command)];
    form::show(workspace, title, "Save", lines, done, window, cx);
}

/// Delete…: asked, there is no undo.
pub fn delete(
    kept: &Entity<Kept>,
    snippet: &Snippet,
    workspace: &mut Workspace,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let asks = snippet.delete_question();
    let confirmation = Confirmation {
        title: asks.title.into(),
        lines: asks.detail.lines().map(|it| it.to_owned().into()).collect(),
        button: asks.button.into(),
        is_destructive: asks.destroys,
        ..Confirmation::default()
    };
    let (kept, id) = (kept.clone(), snippet.id.clone());
    workspace.confirm(
        confirmation,
        move |yes, _, cx| {
            if yes {
                kept.update(cx, |it, cx| it.delete(&id, cx));
            }
        },
        window,
        cx,
    );
}

/// Save to This Repository…: asked, then added at the end of its file. What went wrong is
/// said in the window's corner.
pub fn save_to_repository(
    snippet: &Snippet,
    root: PathBuf,
    workspace: &mut Workspace,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let theirs = RepoSnippet::new(snippet.name.clone(), snippet.command.clone(), None, None);
    let name = root.file_name().map_or_else(String::new, |it| it.to_string_lossy().into_owned());
    let exists = !matches!(repo::read(&root), repo::Read::Missing);
    let asks = repo::question(&theirs, &name, exists, false);
    let confirmation = Confirmation {
        title: asks.title.into(),
        lines: asks.detail.lines().map(|it| it.to_owned().into()).collect(),
        button: asks.button.into(),
        ..Confirmation::default()
    };
    let workspace_handle = cx.weak_entity();
    workspace.confirm(
        confirmation,
        move |yes, window, cx| {
            if !yes {
                return;
            }
            let said = match repo::add(&theirs, &root) {
                Ok(()) => return,
                Err(error) => error.sentence(),
            };
            let corner = overterm_window::Corner {
                title: "Snippets".into(),
                words: said.into(),
                open: None,
            };
            let _ = workspace_handle.update(cx, |it, cx| {
                let _ = it.show_corner(corner, |_, _, _| {}, window, cx);
            });
        },
        window,
        cx,
    );
}

/// Yours that the filter keeps, in their order.
pub(crate) fn mine_shown(kept: &Kept, filter: &str) -> Vec<Snippet> {
    matching(kept.snippets(), filter)
}
