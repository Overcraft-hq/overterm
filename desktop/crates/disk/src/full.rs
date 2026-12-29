//! A command that failed because the disk is full: said on its tab and in its pane's bar,
//! until there is room again. Its screen is read for the words of it only then, and nothing
//! is cleaned because of it.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use ghostty_vt::{CommandStep, Event};
use gpui::{App, Entity, EntityId};
use overterm_agents::attention::{self, Source};
use overterm_disk::space::{Line, Mark, failed_for_room, full};
use overterm_layout::{PaneId, TabId};
use overterm_terminal::{PaneEvent, TerminalPane};
use overterm_window::{Word, WordIs, Workspace, windows};

use crate::links::{Link, show};
use crate::reads::Reads;

#[derive(Clone, Debug)]
struct Marked {
    terminal: EntityId,
    pane: PaneId,
    mark: Mark,
}

/// The panes that are marked, by the names that their programs carry. An agent's question
/// about its tab comes on another thread.
#[derive(Clone, Default)]
pub struct Full(Arc<Mutex<HashMap<Arc<str>, Marked>>>);

impl Full {
    fn all(&self) -> MutexGuard<'_, HashMap<Arc<str>, Marked>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// What a tab with these panes says of it.
    pub fn said_of<'a>(&self, panes: impl IntoIterator<Item = &'a str>) -> Option<String> {
        let all = self.all();
        panes.into_iter().find_map(|it| Some(full(all.get(it)?.mark.available, true)))
    }
}

/// Of a terminal in some window. No window may be at work meanwhile.
fn place(
    terminal: EntityId,
    cx: &App,
) -> Option<(gpui::WindowHandle<Workspace>, TabId, PaneId, Option<PathBuf>)> {
    windows(cx).into_iter().find_map(|window| {
        let it = window.read(cx).ok()?;
        let (tab, terminal) = it.terminals().find(|(_, it)| it.entity_id() == terminal)?;
        let folder = it.folder_of(terminal).map(PathBuf::from);
        Some((window, tab, it.pane_of(terminal)?, folder))
    })
}

impl Reads {
    pub fn full(&self) -> Full {
        self.full.clone()
    }

    /// Hears of every command that fails in a new terminal, whose programs carry `tag`.
    /// `told` hears of a tab that says it, where that is news under another mark.
    pub fn minds_failures(
        &self,
        terminal: &Entity<TerminalPane>,
        tag: Arc<str>,
        told: impl Fn(TabId, &mut App) + Clone + 'static,
        cx: &mut App,
    ) {
        let (reads, own) = (self.clone(), tag.clone());
        let hears = move |terminal: Entity<TerminalPane>, event: &PaneEvent, cx: &mut App| {
            let PaneEvent::Said(Event::Command(mark)) = event else { return };
            let CommandStep::End { exit_code: Some(exit), .. } = mark.step else { return };
            if exit == 0 || reads.line(cx).is_none() {
                return;
            }
            let (reads, tag, told) = (reads.clone(), own.clone(), told.clone());
            cx.spawn(async move |cx| {
                let id = terminal.entity_id();
                let folder = cx.update(|cx| place(id, cx)).and_then(|it| it.3);
                let folder = folder.unwrap_or_else(|| reads.home.clone());
                let guard = reads.guard.clone();
                let volume = cx.background_executor().spawn(async move { guard.ask(&folder) });
                let volume = volume.await;
                cx.update(|cx| {
                    let available = volume.as_ref().map(|it| it.space.available);
                    let screen = || Some(terminal.read(cx).text());
                    if !failed_for_room(Some(exit), available, screen) {
                        return;
                    }
                    let mark = Mark { volume: volume.map_or(0, |it| it.id), available };
                    reads.mark(tag, id, mark, &told, cx);
                });
            })
            .detach();
        };
        cx.subscribe(terminal, hears).detach();
        let full = self.full.clone();
        let forgets = move |_: &mut TerminalPane, _: &mut App| {
            full.all().remove(&tag);
        };
        cx.observe_release(terminal, forgets).detach();
    }

    fn line(&self, cx: &App) -> Option<Line> {
        let line = self.room.read(cx).low?.line?;
        Some(Line { gigabytes: line })
    }

    fn mark(
        &self,
        tag: Arc<str>,
        terminal: EntityId,
        mark: Mark,
        told: &impl Fn(TabId, &mut App),
        cx: &mut App,
    ) {
        // Closed meanwhile, or put into the bar of another.
        let Some((window, tab, pane, _)) = place(terminal, cx) else { return };
        let words = full(mark.available, true);
        self.full.all().insert(tag, Marked { terminal, pane, mark });
        // Its figures are a minute old, and say when there is room again.
        self.guard.again();
        let is_beneath = window.update(cx, |it, window, cx| {
            cx.notify();
            let of = |it: &Workspace| it.attention(tab).map(|it| it.mark()).unwrap_or_default();
            let before = of(it);
            let failed = attention::Mark::Failed;
            it.tell(pane, Source::Disk, failed, &words, window, cx) && of(it) == before
        });
        if is_beneath.unwrap_or(false) {
            told(tab, cx);
        }
    }

    /// Takes the marks away whose disk has room again; all of them where Disk is off.
    pub(crate) fn unmark(&self, cx: &mut App) {
        if self.full.all().is_empty() {
            return;
        }
        let (line, volumes) = (self.line(cx), self.guard.volumes());
        let is_over = |it: &Marked| line.is_none_or(|line| it.mark.is_over(&volumes, line));
        let over: Vec<Marked> =
            self.full.all().extract_if(|_, it| is_over(it)).map(|it| it.1).collect();
        for Marked { pane, .. } in over {
            let full = self.full.clone();
            cx.defer(move |cx| {
                let Some(window) = overterm_window::window_of(pane, cx) else { return };
                let _ = window.update(cx, |it, _, cx| {
                    cx.notify();
                    // Another pane of the tab may say it still.
                    let tab = it.tabs().of_pane(pane).map(|it| it.id);
                    let of = |other: PaneId| it.tabs().of_pane(other).map(|it| it.id);
                    if !full.all().values().any(|it| of(it.pane) == tab) {
                        it.tell_no_more(pane, Source::Disk, cx);
                    }
                });
            });
        }
    }

    /// The word in the bar of a pane whose command failed so. A press on it leads to what
    /// could go.
    pub fn full_word(&self, terminal: EntityId) -> Option<Word> {
        let all = self.full.all();
        let marked = all.values().find(|it| it.terminal == terminal)?;
        const SAYS: &str = "A command here failed because the disk is full. The Disk page shows \
                            what could go; nothing is cleaned on its own";
        let word = full(marked.mark.available, false).into();
        Some(Word { word, says: SAYS.into(), is: WordIs::Pressed })
    }

    /// Opens Tools in the window of that terminal.
    pub fn show_what_could_go(&self, terminal: &Entity<TerminalPane>, cx: &mut App) {
        let id = terminal.entity_id();
        cx.defer(move |cx| {
            let Some((window, ..)) = place(id, cx) else { return };
            let _ = window.update(cx, |_, window, cx| show(Link::Tools, window, cx));
        });
    }
}
