//! Who last changed the line the caret is in, at the pane's foot, for a file
//! that the last commit has. Git is asked about that commit's text, not about
//! the file: which line of it this one was the marks know, so that it is right
//! in a text that isn't saved too, and a line that was changed since is in no
//! commit without asking.
//!
//! One read at a time, when the caret has rested and nobody types, and only
//! while the text is on the screen. It is about so many lines at once that the
//! next one is mostly known already. A press on it shows the commit (`commit_card`).

use std::collections::HashMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gpui::{
    App, Context, Div, MouseButton, Role, SharedString, Stateful, Task, Window, div, prelude::*, px,
};
use overterm_text::position;

use crate::blame::{Commit, Line};
use crate::look::Look;
use crate::pane::EditorPane;

const RESTS: Duration = Duration::from_millis(250);
/// Git takes as long for so many as for one.
const TOGETHER: usize = 64;

#[derive(Default)]
pub(crate) struct Blamed {
    /// The commit all of this is about, by its name.
    commit: String,
    /// By how many `TOGETHER` are before them. None of them where git had no
    /// answer: it would have none again.
    known: HashMap<usize, Vec<Line>>,
    asking: Option<(usize, Task<()>)>,
    /// The press that is under way took the commit's card away: a click on the line,
    /// which comes after it, isn't for another.
    pub card_went: bool,
    opens: bool,
    /// How often git was asked.
    #[cfg(test)]
    pub asked: usize,
}

impl Blamed {
    pub fn ask_later(&mut self) {
        self.asking = None;
    }

    /// Git has said which commit is the last one.
    pub fn is_of(&mut self, commit: &str) {
        if self.commit != commit {
            commit.clone_into(&mut self.commit);
            (self.known, self.asking) = (HashMap::new(), None);
        }
    }

    #[cfg(test)]
    pub fn is_idle(&self) -> bool {
        self.asking.is_none()
    }
}

/// What a line is to the last commit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Since {
    Changed,
    /// It is this one of the commit's text, from 0.
    Same(usize),
}

impl EditorPane {
    /// None while the lines are still to be compared, and of a line with
    /// nothing in it at the end, which git doesn't count.
    fn since_commit(&self, cx: &App) -> Option<Since> {
        let marks = &self.marks;
        if marks.committed.is_none() || !marks.is_compared() {
            return None;
        }
        let text = self.text();
        let line = position::line(text, self.view.read(cx).cursor());
        let start = position::line_start(text, line);
        if start == text.len() {
            return None;
        }
        let before = marks.changes.partition_point(|one| one.place.start <= start);
        Some(match before.checked_sub(1).map(|last| &marks.changes[last]) {
            Some(mark) if mark.place.end > start => Since::Changed,
            Some(mark) => {
                Since::Same(mark.before.end + line - position::line(text, mark.place.end))
            }
            None => Since::Same(line),
        })
    }

    /// What git is to be asked about now, unless it is being asked.
    fn unknown(&self, cx: &App) -> Option<usize> {
        self.options.files.as_ref()?;
        let Some(Since::Same(line)) = self.since_commit(cx) else { return None };
        let (part, blamed) = (line / TOGETHER, &self.blamed);
        let is_asked = blamed.asking.as_ref().is_some_and(|(asked, _)| *asked == part);
        (!is_asked && !blamed.known.contains_key(&part)).then_some(part)
    }

    pub(crate) fn lacks_blame(&self, cx: &App) -> bool {
        self.unknown(cx).is_some()
    }

    /// The text is on the screen. Whatever was asked before is let go.
    pub(crate) fn ask_who(&mut self, cx: &mut Context<Self>) {
        let Some(part) = self.unknown(cx) else { return };
        let (Some(files), Some(file)) = (self.options.files.clone(), self.file()) else { return };
        let (file, commit) = (file.to_owned(), self.blamed.commit.clone());
        let executor = cx.background_executor().clone();
        let asked = cx.background_executor().spawn(async move {
            executor.timer(RESTS).await;
            let first = part * TOGETHER;
            files.blame(&file, &commit, first..first + TOGETHER).await
        });
        let task = cx.spawn(async move |pane, cx| {
            let answer = asked.await;
            let _ = pane.update(cx, |pane, cx| {
                #[cfg(test)]
                {
                    pane.blamed.asked += 1;
                }
                pane.blamed.asking = None;
                pane.blamed.known.insert(part, answer.unwrap_or_default());
                cx.notify();
            });
        });
        self.blamed.asking = Some((part, task));
    }

    /// The foot has a place for it, whether something is in it or not: it
    /// doesn't come and go with the caret.
    pub(crate) fn tells_who(&self) -> bool {
        self.marks.committed.is_some()
    }

    /// What is said of the caret's line at `now`, in seconds since 1970, and what
    /// more there is to it.
    pub(crate) fn who(&self, now: i64, cx: &App) -> Option<(SharedString, SharedString)> {
        let line = match self.since_commit(cx)? {
            Since::Changed => {
                let more = "This line was changed since the last commit";
                return Some(("Not committed yet".into(), more.into()));
            }
            Since::Same(line) => line,
        };
        let lines = self.blamed.known.get(&(line / TOGETHER))?;
        let commit = &lines[lines.binary_search_by_key(&line, |one| one.line).ok()?].commit;
        let said = commit.said(now);
        let more = format!("{}\n{} · {}", commit.summary, commit.author, commit.short());
        Some((said.into(), more.into()))
    }

    /// The commit that last changed the caret's line, if one did and git told of it.
    pub(crate) fn commit_here(&self, cx: &App) -> Option<&Arc<Commit>> {
        let Since::Same(line) = self.since_commit(cx)? else { return None };
        let lines = self.blamed.known.get(&(line / TOGETHER))?;
        let commit = &lines[lines.binary_search_by_key(&line, |one| one.line).ok()?].commit;
        commit.is_made().then_some(commit)
    }

    pub(crate) fn who_line(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
        let (said, more) = self.who(now.as_secs().cast_signed(), cx)?;
        let (look, over) = (self.look.clone(), self.look.text);
        let has_commit = self.has_commit(cx);
        Some(
            div()
                .id("blame")
                .debug_selector(|| "blame".into())
                // Not said each time the caret is in another line.
                .role(if has_commit { Role::Button } else { Role::Label })
                .when(has_commit, |it| {
                    it.hover(move |style| style.text_color(over))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|pane, _, window, _| {
                                window.prevent_default();
                                pane.blamed.opens = !pane.blamed.card_went;
                            }),
                        )
                        .on_click(cx.listener(|pane, _, window, cx| {
                            if pane.blamed.opens {
                                pane.show_commit(window, cx);
                            }
                        }))
                })
                .aria_label(said.clone())
                .flex_1()
                .min_w_0()
                .truncate()
                .text_color(self.look.dim)
                .tooltip(move |_, cx| {
                    let (more, look) = (more.clone(), look.clone());
                    cx.new(|_| Tip { more, look }).into()
                })
                .child(said),
        )
    }
}

struct Tip {
    more: SharedString,
    look: Look,
}

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let look = &self.look;
        div()
            .max_w(px(480.))
            .px(px(8.))
            .py(px(4.))
            .rounded(px(4.))
            .border_1()
            .border_color(look.border)
            .bg(look.raised)
            .text_color(look.text)
            .text_size(px(12.))
            .child(self.more.clone())
    }
}
