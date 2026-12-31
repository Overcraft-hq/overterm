//! The marks beside the lines: which were added, changed or taken away since
//! the last commit, and the way from one change to the next. Git is asked
//! when the file is on the screen, again when something happened in its own
//! folder (a commit, another branch), and the lines are compared beside the
//! interface when nobody typed for a moment. Until then the marks go along
//! with the edits.

use std::ops::Range;
use std::path::{Path, PathBuf};
use std::time::Duration;

use futures::StreamExt as _;
use futures::channel::mpsc;
use gpui::{Context, Hsla, Task, Window};
use gpui_base::input::{GutterDecoration, GutterDecorationCollection};
use overterm_platform::watch::{Change, Following, Watchers};
use overterm_platform::watched_from;
use overterm_text::{Cancel, ChangedLines, Fingerprint, Rope, Selection, Splice, position};

use crate::bridge::moved;
use crate::change::Opened;
use crate::files::Committed;
use crate::keys;
use crate::look::Look;
use crate::pane::EditorPane;

/// Nobody typed for so long: the lines are compared.
const SETTLE: Duration = Duration::from_millis(300);
/// A commit writes several files one after another.
const TOGETHER: Duration = Duration::from_millis(100);
/// The most marks drawn at once.
const MARKED: usize = 2_000;

#[derive(Default)]
pub(crate) struct Marks {
    /// The last commit's file; None while it isn't known, or there is none.
    pub committed: Option<Committed>,
    /// Git is to be asked, when the text is next seen.
    asks: bool,
    asking: Option<Task<()>>,
    /// Git's folder is followed for as long as this is there.
    following: Option<Task<()>>,
    /// The lines are to be compared, when the text is next seen.
    is_due: Option<Due>,
    comparing: Option<Comparing>,
    /// In the text's order.
    pub changes: Vec<Mark>,
    /// The one whose old lines are shown.
    pub opened: Option<Opened>,
    /// One is being put back.
    pub reverting: Option<Task<()>>,
    /// Where they are drawn; None in a pane that has none. As wide with nothing
    /// in it: the text doesn't move when marks come.
    strip: Option<GutterDecorationCollection>,
    /// Which of `changes` are in it; None when they are others by now.
    drawn: Option<Range<usize>>,
    /// How often git was asked.
    #[cfg(test)]
    pub asked: usize,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Due {
    Now,
    /// Someone types.
    Soon,
}

struct Comparing {
    cancel: Cancel,
    _task: Task<()>,
}

impl Drop for Comparing {
    fn drop(&mut self) {
        self.cancel.cancel();
    }
}

/// A change since the last commit.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Mark {
    /// Its lines, whole. Empty where lines are gone: before the one it is at.
    pub place: Selection,
    /// The lines there were, of the last commit's text.
    pub before: Range<usize>,
    /// How many there are now.
    pub is: usize,
}

impl Mark {
    pub fn new(changed: &ChangedLines, text: &Rope) -> Self {
        let (from, to) = (changed.now.start, changed.now.end);
        Self {
            place: position::line_start(text, from)..position::line_start(text, to),
            before: changed.before.clone(),
            is: changed.now.len(),
        }
    }

    fn color(&self, look: &Look) -> Hsla {
        match (self.before.len(), self.is) {
            (0, _) => look.added,
            (_, 0) => look.removed,
            _ => look.changed,
        }
    }

    /// "3 lines added", "1 line changed to 2".
    fn words(&self) -> String {
        let lines = |count: usize| match count {
            1 => "1 line".to_owned(),
            count => format!("{count} lines"),
        };
        match (self.before.len(), self.is) {
            (0, is) => format!("{} added", lines(is)),
            (was, 0) => format!("{} removed here", lines(was)),
            (was, is) if was == is => format!("{} changed", lines(is)),
            (was, is) => format!("{} changed to {is}", lines(was)),
        }
    }
}

impl Marks {
    /// Those to be drawn for what is seen, and the one that is right after it.
    fn within(&self, seen: &Range<usize>) -> Range<usize> {
        let first = self.changes.partition_point(|one| one.place.end < seen.start);
        let last = self.changes.partition_point(|one| one.place.start <= seen.end);
        first..last.clamp(first, first + MARKED)
    }

    /// Not when nobody has typed for a moment.
    pub fn compare_now(&mut self) {
        self.is_due = Some(Due::Now);
    }

    /// They are of the text as it is, and of the commit that git told of last.
    pub fn is_compared(&self) -> bool {
        self.comparing.is_none() && self.is_due.is_none()
    }

    /// Git has answered, and the marks are of the text as it is.
    pub fn is_settled(&self) -> bool {
        self.asking.is_none() && !self.asks && self.is_compared()
    }
}

impl EditorPane {
    /// As if the last commit had this.
    #[cfg(all(test, any(target_os = "macos", target_os = "linux")))]
    pub(crate) fn compare_with(&mut self, lines: Fingerprint, cx: &mut Context<Self>) {
        let strip = self
            .view
            .update(cx, |view, cx| view.create_gutter_decorations_collection(Vec::new(), cx));
        let lines = std::sync::Arc::new(lines);
        let committed = Committed { commit: String::new(), id: String::new(), lines };
        self.marks = Marks {
            strip: Some(strip),
            committed: Some(committed),
            is_due: Some(Due::Now),
            ..Marks::default()
        };
        cx.notify();
    }

    /// The file is read: from now on it has its marks.
    pub(crate) fn has_marks(&mut self, cx: &mut Context<Self>) {
        let has = self.options.git_marks && self.options.files.is_some() && !self.is_line();
        if !has || self.document.file().is_none() || self.marks.strip.is_some() {
            return;
        }
        let strip = self
            .view
            .update(cx, |view, cx| view.create_gutter_decorations_collection(Vec::new(), cx));
        self.marks = Marks { strip: Some(strip), asks: true, ..Marks::default() };
        cx.notify();
    }

    /// The file is another: nothing is known of what git has of it.
    pub(crate) fn forget_marks(&mut self, cx: &mut Context<Self>) {
        self.close_change(cx);
        let strip = self.marks.strip.take();
        self.marks = Marks { asks: strip.is_some(), strip, ..Marks::default() };
        cx.notify();
    }

    /// Another view: they are drawn in that.
    pub(crate) fn marks_enter(&mut self, cx: &mut Context<Self>) {
        if self.marks.strip.is_some() {
            let strip = self
                .view
                .update(cx, |view, cx| view.create_gutter_decorations_collection(vec![], cx));
            (self.marks.strip, self.marks.drawn) = (Some(strip), None);
        }
    }

    /// What git has may be another by now.
    pub(crate) fn asks_for_marks(&mut self, cx: &mut Context<Self>) {
        if self.marks.strip.is_some() {
            self.marks.asks = true;
            cx.notify();
        }
    }

    pub(crate) fn marks_follow(&mut self, splices: &[Splice], cx: &mut Context<Self>) {
        let marks = &mut self.marks;
        for mark in &mut marks.changes {
            let start = moved(splices, mark.place.start, false);
            let end = if mark.is == 0 { start } else { moved(splices, mark.place.end, false) };
            mark.place = start..end.max(start);
        }
        marks.drawn = None;
        if marks.committed.is_some() {
            marks.comparing = None;
            marks.is_due = marks.is_due.or(Some(Due::Soon));
            // Someone types: that can wait.
            self.blamed.ask_later();
        }
        if marks.opened.is_some() {
            self.set_spacers(cx);
        }
    }

    pub(crate) fn lacks_strip(&self, seen: &Range<usize>) -> bool {
        let marks = &self.marks;
        let has_work = marks.asks && marks.asking.is_none() || marks.is_due.is_some();
        marks.strip.is_some() && (has_work || marks.drawn != Some(marks.within(seen)))
    }

    /// The text is on the screen: what is wanted of it is got now.
    pub(crate) fn draw_strip(&mut self, seen: &Range<usize>, cx: &mut Context<Self>) {
        if self.marks.asks && self.marks.asking.is_none() {
            self.ask_git(cx);
        }
        if let Some(due) = self.marks.is_due.take() {
            self.compare(due, cx);
        }
        let marks = &mut self.marks;
        let wanted = marks.within(seen);
        let Some(strip) = marks.strip.as_ref().filter(|_| marks.drawn != Some(wanted.clone()))
        else {
            return;
        };
        let look = &self.look;
        let one =
            |mark: &Mark| GutterDecoration::new(mark.place.clone()).with_color(mark.color(look));
        strip.set(marks.changes[wanted.clone()].iter().map(one).collect(), cx);
        marks.drawn = Some(wanted);
    }

    fn ask_git(&mut self, cx: &mut Context<Self>) {
        let (Some(files), Some(file)) = (self.options.files.clone(), self.file()) else { return };
        let (file, known) = (file.to_owned(), self.marks.committed.clone());
        self.marks.asks = false;
        #[cfg(test)]
        {
            self.marks.asked += 1;
        }
        let asked =
            cx.background_executor().spawn(async move { files.committed(&file, known).await });
        self.marks.asking = Some(cx.spawn(async move |pane, cx| {
            let answer = asked.await;
            let _ = pane.update(cx, |pane, cx| {
                pane.marks.asking = None;
                if let Some(folder) = answer.folder
                    && pane.marks.following.is_none()
                {
                    pane.follow_git(folder, cx);
                }
                let is_same = pane.marks.committed.as_ref().map(|one| &one.id)
                    == answer.file.as_ref().map(|one| &one.id);
                if !is_same {
                    // What it shows is another text's.
                    pane.close_change(cx);
                }
                let commit = answer.file.as_ref().map(|one| &*one.commit);
                pane.blamed.is_of(commit.unwrap_or_default());
                let marks = &mut pane.marks;
                marks.committed = answer.file;
                if marks.committed.is_none() {
                    (marks.comparing, marks.is_due) = (None, None);
                    marks.changes.clear();
                    marks.drawn = None;
                } else if !is_same {
                    marks.is_due = Some(Due::Now);
                }
                cx.notify();
            });
        }));
    }

    /// Whatever git does, it writes in its folder.
    fn follow_git(&mut self, folder: PathBuf, cx: &mut Context<Self>) {
        let Some(watchers) = self.watchers.clone() else { return };
        let (told, mut changes) = mpsc::unbounded();
        let started =
            cx.background_executor().spawn(async move { follow(&folder, &watchers, told) });
        self.marks.following = Some(cx.spawn(async move |pane, cx| {
            let _following = started.await;
            // Once when it has begun, for what came before.
            while pane.update(cx, |pane, cx| pane.asks_for_marks(cx)).is_ok()
                && changes.next().await.is_some()
            {
                cx.background_executor().timer(TOGETHER).await;
                while changes.try_recv().is_ok() {}
            }
        }));
    }

    fn compare(&mut self, due: Due, cx: &mut Context<Self>) {
        let Some(Committed { lines, .. }) = self.marks.committed.clone() else { return };
        let buffer = self.document.buffer();
        let (text, version) = (buffer.text().clone(), buffer.version());
        let (cancel, executor) = (Cancel::default(), cx.background_executor().clone());
        let cancelled = cancel.clone();
        let compared = cx.background_executor().spawn(async move {
            if due == Due::Soon {
                executor.timer(SETTLE).await;
            }
            let changed = lines.changed_in(&Fingerprint::of(&text), &cancelled)?;
            Some(changed.iter().map(|one| Mark::new(one, &text)).collect::<Vec<_>>())
        });
        let task = cx.spawn(async move |pane, cx| {
            let Some(changes) = compared.await else { return };
            let _ = pane.update(cx, |pane, cx| {
                let marks = &mut pane.marks;
                marks.comparing = None;
                if pane.document.buffer().version() == version && marks.changes != changes {
                    let opened = marks.opened.as_ref();
                    let opened = opened.and_then(|one| marks.changes.get(one.index)).cloned();
                    marks.changes = changes;
                    marks.drawn = None;
                    if let Some(mark) = opened {
                        pane.change_follows(&mark.place, &mark.before, cx);
                    }
                }
                // Even with the same marks: what waits for the lines to be
                // compared — who last changed the caret's line — is asked
                // for when the pane is drawn, and nothing else would draw it.
                cx.notify();
            });
        });
        self.marks.comparing = Some(Comparing { cancel, _task: task });
    }

    pub(crate) fn next_change(
        &mut self,
        _: &keys::NextChange,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.go_to_change(true, cx);
    }

    pub(crate) fn previous_change(
        &mut self,
        _: &keys::PreviousChange,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.go_to_change(false, cx);
    }

    pub(crate) fn change_words(&self, index: usize) -> String {
        let changes = &self.marks.changes;
        format!("Change {} of {}: {}", index + 1, changes.len(), changes[index].words())
    }

    fn go_to_change(&mut self, next: bool, cx: &mut Context<Self>) {
        let changes = &self.marks.changes;
        if changes.is_empty() {
            let words = match &self.marks {
                Marks { strip: None, .. } => "What is changed isn't marked in this text",
                marks if !marks.is_settled() => "This text is still compared with the last commit",
                Marks { committed: Some(_), .. } => "Nothing is changed since the last commit",
                _ => "The last commit has no such file to compare this one with",
            };
            return self.say(words, cx);
        }
        let text = self.text();
        // By its line: with the caret in a change, that one is behind.
        let line = position::line_start(text, position::line(text, self.standing(cx)[0].0.start));
        let at = if next {
            changes.iter().position(|one| one.place.start > line).unwrap_or(0)
        } else {
            changes.iter().rposition(|one| one.place.start < line).unwrap_or(changes.len() - 1)
        };
        let place = changes[at].place.start;
        let words = self.change_words(at);
        self.leave_place(cx);
        if self.marks.opened.is_some() {
            // Its old lines are shown as this one's were.
            self.open_change(at, cx);
        }
        self.go(vec![(place..place, false)], cx);
        // It is known at once that the caret went, which takes words away.
        self.looked_at(cx);
        self.say(words, cx);
    }
}

/// Has `told` hear when something is written right in `folder`, git's own.
fn follow(
    folder: &Path,
    (watchers, home): &(Watchers, PathBuf),
    told: mpsc::UnboundedSender<()>,
) -> Option<Following> {
    let folder = folder.canonicalize().ok()?;
    let home = home.canonicalize().ok();
    let (root, reach) = watched_from(&folder.join("HEAD"), home.as_deref(), cfg!(windows))?;
    let hears = move |changes: &[Change]| {
        let is_in = |change: &Change| match change {
            Change::Item(item) => item.path.parent() == Some(&folder),
            Change::In(at) => *at == folder,
            Change::Rescan(at) => folder.starts_with(at),
            Change::Unwatched { .. } | Change::RootGone(_) => false,
        };
        if changes.iter().any(is_in) {
            let _ = told.unbounded_send(());
        }
    };
    watchers.follow(&root, reach, hears).ok()
}

/// For the tests: `lines` as they are said to be, "+2..4 ~7..8 -9".
#[cfg(test)]
pub(crate) fn said(changes: &[Mark], text: &Rope) -> String {
    let one = |mark: &Mark| {
        let (from, to) =
            (position::line(text, mark.place.start), position::line(text, mark.place.end));
        match (mark.before.len(), mark.is) {
            (0, _) => format!("+{from}..{to}"),
            (was, 0) => format!("-{from}({was})"),
            _ => format!("~{from}..{to}"),
        }
    };
    changes.iter().map(one).collect::<Vec<_>>().join(" ")
}
