//! The editor's language servers: programs that know a language, spoken to in
//! the Language Server Protocol, 3.17, over their stdin and stdout.
//!
//! [`Servers`] is the app's; [`Servers::open`] opens a text with its language's
//! server and gives an [`OpenText`], which is told of every change and asked
//! for all the rest. Nobody starts or ends a server: one runs for each language
//! and project, from the first text opened until [`Limits::idle`] after the
//! last was closed. One that dies is started again when it is next needed; the
//! second time, unless it ran well for a while, it is left alone.
//!
//! Places are bytes of the text, as everywhere in the editor; what the server
//! counts in ([`Encoding`]) is settled with it, UTF-8 where it can. Nothing in
//! an [`OpenText`] waits: changes go in line and are written by a thread of the
//! server's, and an [`Answer`] is a future, which any executor can wait for and
//! which takes its question back when it is dropped.
//!
//! # What a server may do
//!
//! **None is downloaded or installed, and none is offered.** They are looked for
//! where the person's own programs are: their login shell's `PATH`, the usual
//! places of the language's tools, Xcode, Zed's folder of servers. **A checkout
//! never names one**, nor its options: only the person's settings do
//! ([`Servers::set_program`]). `node_modules/.bin` is not looked in.
//!
//! But a server reads the checkout as its language's tools do, and some of them
//! run what is in it. As in the Swift app, opening a file is enough: nobody is
//! asked whether they trust a checkout first. What each may do by itself:
//!
//! | Server | Of the checkout, it may run |
//! |---|---|
//! | rust-analyzer | build scripts and procedural macros, by `cargo` |
//! | sourcekit-lsp | `Package.swift`, its plugins and macros |
//! | typescript-language-server, vtsls | the TypeScript in its `node_modules`, and the plugins `tsconfig.json` names |
//! | phpactor | Composer's autoloader; intelephense only reads |
//! | terraform-ls | `terraform`, which starts the providers in `.terraform` |
//! | gopls | `go`, which may download modules and, where `go.mod` asks, another Go |
//! | basedpyright, pyright | the Python it finds, to ask it for its folders |
//! | clangd | nothing: it reads `compile_commands.json` |
//! | bash-language-server | nothing of it: `shellcheck` and `shfmt`, if they are here |
//! | JSON's and YAML's | nothing, but a file's `$schema` may be downloaded |
//!
//! They have the person's environment, as programs in a terminal do, except
//! terraform-ls: it and the providers it starts get no credential, and a home
//! folder of their own that has none (`environment.rs` has the list).
//!
//! What a server sends is not trusted either: its size and its number are
//! bounded, its places are checked against the text, and what it wants changed
//! comes as a [`WorkspaceEdit`], which has only text files inside the checkout
//! and is written by the editor, if at all. A server's own wish to change files
//! (`workspace/applyEdit`) is refused.
//!
//! # In the editor
//!
//! `overterm-editor` holds an [`OpenText`] for each pane with a file:
//!
//! - It opens it on `cx.background_executor()`, for that looks at the folders
//!   above the file, then calls [`changed`](OpenText::changed) without splices,
//!   as the text may have changed meanwhile.
//! - Every edit, undo and reload already ends in `EditorPane::followed` with the
//!   `Applied`'s splices, where the colours and the matches follow it:
//!   `changed(&splices, &text)` goes beside them. [`saved`](OpenText::saved)
//!   goes where `disk.rs` learns that a save went well.
//! - `wake` sends into a channel a task of the pane reads, as `disk.rs` does with
//!   its watcher; the task takes [`diagnostics`](OpenText::diagnostics) and
//!   notifies. They already are where the text has them now.
//! - An answer is awaited in a `cx.spawn` task that the pane keeps: another
//!   question in its place, or the pane closed, takes the first back. Its places
//!   are those of the text that was asked about; if it changed since,
//!   `bridge::moved` carries them, or the answer is let go.
//! - [`formatting`](OpenText::formatting)'s changes are one `Edit`, so one undo.
//!   A [`WorkspaceEdit`]'s are one for each open text ([`FileEdit::changes`]
//!   says if it was edited since); the others are read, changed and saved as
//!   `Document`s, which refuse a file that changed under them.
//! - The app makes one [`Servers`] beside its `Platform` and `Processes`, and
//!   calls [`shutdown`](Servers::shutdown) as it quits.

mod abilities;
mod answer;
mod answers;
mod documents;
mod edits;
mod environment;
mod find;
mod glob;
mod hear;
mod host;
mod line;
mod list;
mod place;
mod run;
mod server;
mod servers;
mod sync;
mod uri;
mod watched;
mod wire;

use std::sync::{Mutex, MutexGuard, PoisonError};

pub use answer::{Answer, Fault};
pub use answers::{
    Completion, Completions, Diagnostic, Fold, Hover, Location, Parameter, Severity, Signature,
    SignatureHelp, Symbol,
};
pub use edits::{BadWorkspaceEdit, FileEdit, WorkspaceEdit};
pub use host::Limits;
pub use place::{Encoding, Position, Range};
pub use server::Status;
pub use servers::{OpenText, Servers};

/// A thread that panicked held it: what it guards is still whole, as no change
/// here is made in halves.
/// Each server this editor knows, by its id, and where its program is — looked for
/// without running anything (no version manager, no xcrun) and without the shell's
/// `PATH`: the Setup page's row. `environment` the app's, for the folders it names
/// (Windows' `APPDATA`, Zed's `XDG_DATA_HOME`).
pub fn installed(
    environment: &overterm_platform::process::Environment,
    home: &std::path::Path,
) -> Vec<(&'static str, Option<std::path::PathBuf>)> {
    let places = find::Places::look_only(environment, home);
    list::SPECS.iter().map(|spec| (spec.id, places.find(spec).map(|it| it.program))).collect()
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}
