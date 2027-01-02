//! What this machine has run, kept for ⌘K (Swift's `CommandHistory` and the
//! window's `historyItems`): every command a followed pane ended, kept in
//! `history.json` in the support folder, the same command again one entry
//! moved to the front; never one typed with a space first, nor one that
//! carries a secret. Seeded once from the shell's own history file, never in
//! an isolated run.
//!
//! - **Ranked as it is typed**: this folder first, then recency, then how
//!   often (`overterm_palette::history::rank`); Return types it into the
//!   terminal in front and runs it, ⌥Return only types it.
//! - **Read and written beside the interface**: opened once, a write
//!   coalesced two seconds after the last change.
//! - Clear Command History… forgets all of it, asked first; the shell's own
//!   history is left alone.

use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use ghostty_vt::{Key, Modifiers};
use gpui::{App, AppContext as _, Context, Entity, Global, PromptLevel, Task, Window};
use overterm_palette::history::{self, HistoryEntry};
use overterm_palette::history_file;
use overterm_palette::rank::Group;
use overterm_window::Workspace;

use crate::{Entry, Run};

/// How long after the last change it is written: a busy pane ends a command a second.
const COALESCE: Duration = Duration::from_secs(2);
/// The most a query shows: Swift's `ranked`.
const SHOWN: usize = 12;

/// The app's one history.
pub struct History {
    file: PathBuf,
    entries: Vec<HistoryEntry>,
    /// Read yet: until then a command that ends waits beside what is read.
    is_open: bool,
    /// Ended while it was being read.
    early: Vec<HistoryEntry>,
    /// The file couldn't be read: nothing is written over it.
    is_locked: bool,
    saving: Option<Task<()>>,
}

struct Kept(Entity<History>);

impl Global for Kept {}

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |it| it.as_secs_f64())
}

impl History {
    /// Opens `file` beside the interface — with none, seeded from `shell` — as
    /// the app's history.
    pub fn open(file: PathBuf, shell: Option<PathBuf>, cx: &mut App) -> Entity<Self> {
        let history = cx.new(|_| Self {
            file: file.clone(),
            entries: Vec::new(),
            is_open: false,
            early: Vec::new(),
            is_locked: false,
            saving: None,
        });
        let opening =
            cx.background_spawn(async move { history_file::open(&file, shell.as_deref(), now()) });
        let opened = history.downgrade();
        cx.spawn(async move |cx| {
            let found = opening.await;
            let _ = opened.update(cx, |it, cx| it.opened(found, cx));
        })
        .detach();
        cx.set_global(Kept(history.clone()));
        history
    }

    fn opened(&mut self, found: history_file::Opened, cx: &mut Context<Self>) {
        (self.entries, self.is_locked, self.is_open) = (found.entries, found.locked, true);
        let mut write = found.write;
        for early in std::mem::take(&mut self.early) {
            let (exit, seconds) = (early.exit, early.seconds);
            let folder = early.folder.as_deref();
            if let Some(next) = history::record(
                &self.entries,
                &early.command,
                folder,
                exit,
                seconds,
                early.last_run,
            ) {
                self.entries = next;
                write = true;
            }
        }
        if write {
            self.save(cx);
        }
        cx.notify();
    }

    /// The app's, where it has one.
    pub fn global(cx: &App) -> Option<Entity<Self>> {
        cx.try_global::<Kept>().map(|it| it.0.clone())
    }

    pub fn entries(&self) -> &[HistoryEntry] {
        &self.entries
    }

    /// A command that ended in a pane.
    pub fn record(
        &mut self,
        command: &str,
        folder: Option<&Path>,
        exit: Option<i64>,
        seconds: Option<f64>,
        cx: &mut Context<Self>,
    ) {
        let folder = folder.map(|it| it.to_string_lossy().into_owned());
        if !self.is_open {
            // Kept as it came, and recorded once the file is read.
            if history::record(&[], command, folder.as_deref(), exit, seconds, 0.0).is_some() {
                let (command, last_run, runs) = (command.to_owned(), now(), 1);
                self.early.push(HistoryEntry { command, folder, exit, seconds, last_run, runs });
            }
            return;
        }
        let made = history::record(&self.entries, command, folder.as_deref(), exit, seconds, now());
        if let Some(next) = made {
            self.entries = next;
            self.save(cx);
            cx.notify();
        }
    }

    /// Out of the history, kept so.
    pub fn forget(&mut self, command: &str, cx: &mut Context<Self>) {
        let before = self.entries.len();
        self.entries.retain(|it| it.command != command);
        if self.entries.len() != before {
            self.save(cx);
            cx.notify();
        }
    }

    /// All of it gone; the shell's own history is left alone and not read again.
    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.entries.clear();
        self.save(cx);
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if self.is_locked {
            return;
        }
        let (file, entries) = (self.file.clone(), self.entries.clone());
        self.saving = Some(cx.spawn(async move |_, cx| {
            cx.background_executor().timer(COALESCE).await;
            let written =
                cx.background_spawn(async move { history_file::write(&file, &entries) }).await;
            if let Err(error) = written {
                eprintln!("overterm: the command history couldn't be written: {error}");
            }
        }));
    }

    /// What is to be written, now: a test's.
    #[cfg(test)]
    pub(crate) fn save_now(&mut self) -> std::io::Result<()> {
        self.saving = None;
        history_file::write(&self.file, &self.entries)
    }
}

/// The shell's own history file to seed an empty history from: `$HISTFILE`,
/// else zsh's, else bash's, in `home`. The caller gives none in an isolated
/// run: what the person ran is theirs.
pub fn shell_history(home: &Path, histfile: Option<PathBuf>) -> Option<PathBuf> {
    let candidates =
        histfile.into_iter().chain([".zsh_history", ".bash_history"].map(|it| home.join(it)));
    candidates.into_iter().find(|it| it.is_file())
}

/// Typed into the terminal in front: run with Return, or left for the person.
fn type_into_front(command: &str, runs: bool, window: &mut Window, cx: &mut App) {
    let Some(workspace) = window.root::<Workspace>().flatten() else { return };
    workspace.update(cx, |workspace, cx| {
        let Some(terminal) = workspace.front_terminal().cloned() else { return };
        terminal.update(cx, |it, cx| {
            it.paste_text(command, cx);
            if runs {
                it.press(Key::Enter, Modifiers::NONE, cx);
            }
        });
        workspace.focus_front(window, cx);
    });
}

/// "Last run 2 h ago in app · exit 0 · 48 s · 3 times".
fn detail(entry: &HistoryEntry, now: f64) -> String {
    let mut parts = vec![format!("Last run {}", entry.ago(now))];
    if let Some(folder) = &entry.folder {
        let name = Path::new(folder).file_name().map(|it| it.to_string_lossy().into_owned());
        parts.push(format!("in {}", name.unwrap_or_else(|| folder.clone())));
    }
    let outcome = entry.outcome();
    if !outcome.is_empty() {
        parts.push(format!("· {outcome}"));
    }
    if entry.runs > 1 {
        parts.push(format!("· {} times", entry.runs));
    }
    parts.join(" ")
}

/// The rows of what is typed: the history ranked for it, `folder` first.
pub(crate) fn rows(
    history: &Entity<History>,
    query: &str,
    folder: Option<&str>,
    cx: &App,
) -> Vec<Entry> {
    let now = now();
    let ranked = history::rank(history.read(cx).entries(), query, folder, now, SHOWN);
    ranked
        .into_iter()
        .map(|entry| {
            let (runs, types) = (entry.command.clone(), entry.command.clone());
            let mut row = Entry::new(
                Group::History,
                format!("h.{}", entry.command),
                entry.command.clone(),
                move |window, cx| type_into_front(&runs, true, window, cx),
            )
            .subtitle(detail(&entry, now));
            row.verb = Some("run it");
            let typed: Run = Rc::new(move |window, cx| type_into_front(&types, false, window, cx));
            row.alternate = Some(("type it", typed));
            row.is_failed = entry.failed();
            let (history, forgotten) = (history.clone(), entry.command.clone());
            row.forget = Some(Rc::new(move |cx| {
                history.update(cx, |it, cx| it.forget(&forgotten, cx));
            }));
            row
        })
        .collect()
}

/// Clear Command History…, while there is any: asked, then all of it gone.
pub(crate) fn clear_row(history: &Entity<History>, cx: &App) -> Option<Entry> {
    let count = history.read(cx).entries().len();
    if count == 0 {
        return None;
    }
    let history = history.clone();
    let mut row = Entry::new(Group::Action, "palette.clearHistory", "Clear Command History…", {
        move |window, cx| {
            let detail = format!(
                "The {count} commands the Command Palette remembers are forgotten. Your shell's own history is left alone."
            );
            let asked = window.prompt(
                PromptLevel::Warning,
                "Clear the command history?",
                Some(&detail),
                &["Clear", "Cancel"],
                cx,
            );
            let history = history.clone();
            cx.spawn(async move |cx| {
                if asked.await == Ok(0) {
                    history.update(cx, |it, cx| it.clear(cx));
                }
            })
            .detach();
        }
    });
    row.keywords = Some("forget history commands".into());
    Some(row)
}
