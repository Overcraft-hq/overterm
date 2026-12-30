//! A merge's conflicts in three panes (Swift's GIT-N5): ours on the left of
//! the file being resolved, theirs on its right — each the file as that side
//! would leave it, read only, each conflict's lines shaded, the one at the
//! caret stronger and scrolled to — and Accept on each, which takes that
//! side for the conflict at the caret in the file, as the editor's own bar
//! does (one step to undo).
//!
//! The editor reads the marks and takes a side ([`EditorPane`]'s merge bar);
//! this is its owner's part: the sides beside it, and git told of a file
//! marked resolved — offered only for a file git holds unmerged
//! (`ls-files -u`), asked once the editor says a conflict is in it, and
//! staged with `git add` when the editor says it is resolved. A file with no
//! conflict costs nothing: git is never asked about it, and nothing is read.
//!
//! | Module | What |
//! |---|---|
//! | `sides` | the two sides' texts and lines, made off the interface's thread |
//! | `view` | the panes drawn |

mod sides;
#[cfg(test)]
mod tests;
mod view;

use std::path::PathBuf;

use gpui::{
    App, Context, Entity, EventEmitter, Focusable, SharedString, Subscription, Task,
    UniformListScrollHandle, Window,
};
use overterm_editor::{
    AcceptBoth, AcceptOurs, AcceptTheirs, EditorEvent, EditorPane, MarkResolved,
};
use overterm_git::conflict::Side;
use overterm_git::program::{Git, answer};
use overterm_platform::process::{Processes, Runner};

pub use sides::{SideText, Sides};

/// So many git runs at once: one asks, one stages.
const RUNS: usize = 2;

/// What [`ConflictPanes`] tells its owner: the editor's events, as they come.
impl EventEmitter<EditorEvent> for ConflictPanes {}

/// An editor, and beside it the sides of its file's conflicts while the
/// person asks for them.
pub struct ConflictPanes {
    editor: Entity<EditorPane>,
    git: Option<(Git, Runner)>,
    /// How many the editor said are left.
    left: usize,
    /// The person asked for the sides.
    shows_sides: bool,
    sides: Option<Sides>,
    /// The conflict at the caret, of `sides`.
    current: Option<usize>,
    /// What git said of the file: unmerged or not. None until asked.
    unmerged: Option<bool>,
    /// Why the last thing git was asked to do wasn't done.
    said: Option<SharedString>,
    making: Option<Task<()>>,
    asking: Option<Task<()>>,
    scrolls: [UniformListScrollHandle; 2],
    _editor: Subscription,
}

impl ConflictPanes {
    /// Around `editor`; `processes` run git for the file, where there is a git.
    pub fn new(
        editor: Entity<EditorPane>,
        processes: &Processes,
        environment: &overterm_platform::process::Environment,
        cx: &mut Context<Self>,
    ) -> Self {
        let git = Git::new(processes, environment).map(|git| (git, Runner::new(processes, RUNS)));
        let subscription = cx.subscribe(&editor, |panes, _, event, cx| {
            panes.heard(event, cx);
            cx.emit(event.clone());
        });
        Self {
            editor,
            git,
            left: 0,
            shows_sides: false,
            sides: None,
            current: None,
            unmerged: None,
            said: None,
            making: None,
            asking: None,
            scrolls: [UniformListScrollHandle::new(), UniformListScrollHandle::new()],
            _editor: subscription,
        }
    }

    pub fn editor(&self) -> &Entity<EditorPane> {
        &self.editor
    }

    /// How many conflicts the editor says are left.
    pub fn left(&self) -> usize {
        self.left
    }

    /// Whether the sides are on screen: asked for, with conflicts left, and made.
    pub fn shows_sides(&self) -> bool {
        self.shows_sides && self.left > 0 && self.sides.is_some()
    }

    pub fn sides(&self) -> Option<&Sides> {
        self.sides.as_ref()
    }

    /// The conflict at the caret, as the sides have it.
    pub fn current(&self) -> Option<usize> {
        self.current
    }

    /// What git said of the file: unmerged, not, or not asked yet.
    pub fn is_unmerged(&self) -> Option<bool> {
        self.unmerged
    }

    /// Why git didn't stage the file, when it didn't.
    pub fn said(&self) -> Option<&SharedString> {
        self.said.as_ref()
    }

    /// The sides beside the file, or the file alone again.
    pub fn toggle_sides(&mut self, cx: &mut Context<Self>) {
        self.shows_sides = !self.shows_sides;
        if self.shows_sides {
            self.make_sides(cx);
        } else {
            (self.sides, self.making, self.current) = (None, None, None);
        }
        cx.notify();
    }

    /// `side`'s lines for the conflict at the caret, through the editor's own
    /// command: one step to undo, then on to the next.
    pub fn accept(&mut self, side: Option<Side>, window: &mut Window, cx: &mut Context<Self>) {
        let focus = self.editor.focus_handle(cx);
        window.focus(&focus, cx);
        match side {
            Some(Side::Ours) => focus.dispatch_action(&AcceptOurs, window, cx),
            Some(Side::Theirs) => focus.dispatch_action(&AcceptTheirs, window, cx),
            None => focus.dispatch_action(&AcceptBoth, window, cx),
        }
    }

    /// Whether Mark Resolved is there: git holds the file unmerged, and no conflict is left.
    pub fn offers_resolved(&self) -> bool {
        self.unmerged == Some(true) && self.left == 0
    }

    /// Mark Resolved, through the editor's own command: saved, then staged.
    pub fn mark_resolved(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focus = self.editor.focus_handle(cx);
        window.focus(&focus, cx);
        focus.dispatch_action(&MarkResolved, window, cx);
    }

    fn heard(&mut self, event: &EditorEvent, cx: &mut Context<Self>) {
        match event {
            EditorEvent::Conflicts(left) => {
                self.left = *left;
                if *left > 0 && self.unmerged.is_none() {
                    self.ask_git(cx);
                }
                if self.shows_sides {
                    self.make_sides(cx);
                }
                cx.notify();
            }
            EditorEvent::Changed if self.shows_sides && self.left > 0 => self.make_sides(cx),
            EditorEvent::Selected if self.shows_sides => self.follow_caret(cx),
            EditorEvent::Resolved => self.stage(cx),
            // Another file: what git said was of the one it was.
            EditorEvent::SavedAs(_) => {
                self.unmerged = None;
                self.editor.update(cx, |editor, cx| editor.offer_mark_resolved(false, cx));
            }
            _ => {}
        }
    }

    /// The file's folder and its name in it: git runs there.
    fn place(&self, cx: &App) -> Option<(PathBuf, String)> {
        let file = self.editor.read(cx).file()?;
        let folder = file.parent().filter(|it| !it.as_os_str().is_empty())?;
        let name = file.file_name()?.to_str()?;
        Some((folder.to_owned(), name.to_owned()))
    }

    /// Whether git holds the file unmerged: Mark Resolved is offered then.
    fn ask_git(&mut self, cx: &mut Context<Self>) {
        let (Some((git, runner)), Some((folder, name))) = (self.git.clone(), self.place(cx)) else {
            return;
        };
        let task = cx.spawn(async move |panes, cx| {
            let arguments = ["--literal-pathspecs", "ls-files", "-u", "--", &name];
            let ended = runner.run(git.read(&folder, &arguments)).await;
            let unmerged = answer(&arguments, ended).is_ok_and(|said| !said.text.trim().is_empty());
            let _ = panes.update(cx, |panes, cx| {
                panes.asking = None;
                panes.unmerged = Some(unmerged);
                panes.editor.update(cx, |editor, cx| editor.offer_mark_resolved(unmerged, cx));
                cx.notify();
            });
        });
        self.asking = Some(task);
    }

    /// `git add`: what git says of a resolved conflict. The editor saved it first.
    fn stage(&mut self, cx: &mut Context<Self>) {
        let (Some((git, runner)), Some((folder, name))) = (self.git.clone(), self.place(cx)) else {
            return;
        };
        let task = cx.spawn(async move |panes, cx| {
            let arguments = ["--literal-pathspecs", "add", "--", &name];
            let ended = runner.run(git.read(&folder, &arguments).timeout(None)).await;
            let staged = answer(&arguments, ended);
            let _ = panes.update(cx, |panes, cx| {
                panes.asking = None;
                match staged {
                    Ok(_) => {
                        (panes.unmerged, panes.said) = (Some(false), None);
                        panes.editor.update(cx, |editor, cx| editor.offer_mark_resolved(false, cx));
                    }
                    Err(error) => panes.said = Some(stage_failed(&error.to_string()).into()),
                }
                cx.notify();
            });
        });
        self.asking = Some(task);
    }

    /// The sides of the text as it is, off the interface's thread.
    fn make_sides(&mut self, cx: &mut Context<Self>) {
        let text = self.editor.read(cx).text().clone();
        let made = cx.background_executor().spawn(async move { Sides::of(&text) });
        self.making = Some(cx.spawn(async move |panes, cx| {
            let sides = made.await;
            let _ = panes.update(cx, |panes, cx| {
                panes.making = None;
                if panes.shows_sides {
                    panes.sides = sides;
                    panes.current = None;
                    panes.follow_caret(cx);
                    cx.notify();
                }
            });
        }));
    }

    /// The conflict at the caret, shaded stronger and scrolled to in both.
    fn follow_caret(&mut self, cx: &mut Context<Self>) {
        let Some(sides) = &self.sides else { return };
        let caret = self.editor.read(cx).selections(cx).first().map_or(0, |it| it.start);
        let current = sides.current(caret);
        if current == self.current {
            return;
        }
        self.current = current;
        if let Some(index) = current {
            for (scroll, side) in self.scrolls.iter().zip([&sides.ours, &sides.theirs]) {
                if let Some(lines) = side.conflicts.get(index) {
                    scroll.scroll_to_item(lines.start, gpui::ScrollStrategy::Center);
                }
            }
        }
        cx.notify();
    }
}

/// What a failed `git add` says, its first line.
fn stage_failed(error: &str) -> String {
    let first = error.lines().map(str::trim).find(|it| !it.is_empty()).unwrap_or("git failed");
    format!("Not marked resolved: {first}")
}
