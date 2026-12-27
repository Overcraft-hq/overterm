//! The tabs of files that go to another name, or to the trash. Whoever does
//! that to them asks first which are open ([`Workspace::open_files`]), as
//! names can't be looked up any more once it is done.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gpui::{App, Context, Global, Window, WindowId};
use overterm_layout::PaneId;

use crate::pane::Content;
use crate::workspace::Workspace;

/// A file in a tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenFile {
    pub pane: PaneId,
    pub file: PathBuf,
    pub is_unsaved: bool,
}

/// Writes what is unsaved in every window.
pub fn save_all(cx: &mut App) {
    for window in crate::windows(cx) {
        let _ = window.update(cx, |this, window, cx| {
            let all = this.items().map(|it| Rc::clone(it.1));
            let unsaved: Vec<_> = all.filter(|it| it.is_unsaved(cx)).collect();
            for item in unsaved {
                item.save(window, cx);
            }
        });
    }
}

/// The windows with something unsaved, by their own word: what one shows about
/// all of them it has from here, for it may read no other while it is drawn.
#[derive(Default)]
pub(crate) struct Unsaved(HashSet<WindowId>);

impl Global for Unsaved {}

pub(crate) fn note_unsaved(window: WindowId, is_unsaved: bool, cx: &mut App) {
    let is_noted = cx.try_global::<Unsaved>().is_some_and(|it| it.0.contains(&window));
    if is_noted == is_unsaved {
        return;
    }
    let all = &mut cx.default_global::<Unsaved>().0;
    if is_unsaved {
        all.insert(window)
    } else {
        all.remove(&window)
    };
}

impl Workspace {
    fn is_unsaved(&self, cx: &App) -> bool {
        self.items().any(|it| it.1.is_unsaved(cx))
    }

    /// Here or in another window.
    pub(crate) fn is_any_unsaved(&self, cx: &App) -> bool {
        let others = cx.try_global::<Unsaved>();
        self.is_unsaved(cx) || others.is_some_and(|it| it.0.iter().any(|it| *it != self.id))
    }

    /// Says whether something here is unsaved: to the system, for a Mac marks
    /// such a window, and to the other windows.
    pub(crate) fn tell_unsaved(&self, window: &mut Window, cx: &mut App) {
        let is_unsaved = self.is_unsaved(cx);
        window.set_window_edited(is_unsaved);
        note_unsaved(self.id, is_unsaved, cx);
    }

    /// Those at a path or below it, by whatever name each was opened.
    pub fn open_files(&self, at: &Path, cx: &App) -> Vec<OpenFile> {
        let real = |path: &Path| path.canonicalize().unwrap_or_else(|_| path.to_owned());
        let top = real(at);
        let below = |file: &Path| {
            let below = real(file).strip_prefix(&top).map(Path::to_owned).ok()?;
            Some(if below.as_os_str().is_empty() { at.to_owned() } else { at.join(below) })
        };
        let open = self.items().filter_map(|(pane, item)| {
            let is_unsaved = item.is_unsaved(cx);
            Some(OpenFile { pane, file: below(&item.file(cx))?, is_unsaved })
        });
        open.collect()
    }

    /// What was at `from` is at `to` now: its tabs show it there, each in its
    /// place.
    pub fn moved(
        &mut self,
        files: &[OpenFile],
        [from, to]: [&Path; 2],
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        for open in files {
            let Ok(below) = open.file.strip_prefix(from) else { continue };
            let file = if below.as_os_str().is_empty() { to.to_owned() } else { to.join(below) };
            if !self.panes.contains_key(&open.pane) {
                continue;
            }
            let item = self.host.clone().file(&file, window, cx);
            let folder = file.parent().map(Path::to_owned);
            if let Some(pane) = self.panes.get_mut(&open.pane) {
                (pane.content, pane.directory) = (Content::Item(item), folder);
            }
            self.retitle(open.pane, window, cx);
        }
        self.settle(window, cx);
    }

    /// They are gone, and were asked about: their panes close, and with a last
    /// one its tab. The window stays, with a terminal when there was nothing
    /// else in it.
    pub fn gone(&mut self, files: &[OpenFile], window: &mut Window, cx: &mut Context<Self>) {
        let mut tabs = Vec::new();
        for file in files {
            match self.tabs.of_pane(file.pane).map(|it| (it.id, it.is_split())) {
                Some((_, true)) => self.pane_ended(file.pane, window, cx),
                Some((tab, false)) => tabs.push(tab),
                None => {}
            }
        }
        if self.tabs.iter().all(|it| tabs.contains(&it.id)) {
            self.new_tab(window, cx);
        }
        self.end(&tabs, &[], window, cx);
    }
}
