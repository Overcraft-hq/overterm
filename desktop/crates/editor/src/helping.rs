//! A program beside the language server that has a file's text formatted its way, or
//! says what is wrong with it once it is saved: `terraform`. Which one that is, for
//! which files, and when it runs, the app knows; here is what a pane has for it.

use std::fmt;
use std::path::Path;
use std::rc::Rc;
use std::sync::Arc;

use futures::channel::oneshot;
use gpui::{App, Context, PromptLevel, SharedString, Task, Window};
use overterm_lsp::{Diagnostic, Severity};
use overterm_text::{Cancel, Change, Fingerprint, Rope, position};

use crate::pane::{EditorEvent, EditorPane};

/// Who wants a text formatted.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wants {
    Person,
    /// It is about to be saved, and waits no longer than a moment.
    Save,
}

/// The program's part, the same for all the panes of an app.
pub trait Helps: 'static {
    /// Whether it has to do with this file.
    fn knows(&self, file: &Path, cx: &App) -> bool;

    /// The file's text as the program has it, or why it can't, in words. None: it
    /// has none for this file, or not for a save.
    fn format(
        &self,
        file: &Path,
        text: &Rope,
        wants: Wants,
        cx: &mut App,
    ) -> Option<Task<Result<String, String>>>;
}

#[derive(Clone)]
pub struct Helper(pub Rc<dyn Helps>);

impl fmt::Debug for Helper {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Helper")
    }
}

/// Something the program has against the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Found {
    /// In bytes.
    pub place: std::ops::Range<usize>,
    pub is_error: bool,
    pub words: String,
    pub program: &'static str,
}

/// How it stands with the program: at the foot, where a press on it is the app's to
/// answer ([`EditorEvent::HelperPressed`]).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stands {
    pub short: SharedString,
    pub whole: SharedString,
}

#[derive(Default)]
pub(crate) struct Helping {
    pub stands: Option<Stands>,
    /// As long as the text is the one it was found in.
    found: Arc<[Diagnostic]>,
}

impl EditorPane {
    /// The text it has: another number once it is another text.
    pub fn version(&self) -> u64 {
        self.document.buffer().version()
    }

    /// What is wrong with the text by the server and by the program: the line, from 1,
    /// and what it is.
    pub fn problems(&self) -> impl Iterator<Item = (usize, &str)> {
        let line = |at| position::line(self.text(), at) + 1;
        self.service.problems.iter().map(move |it| (line(it.range.start), &*it.message))
    }

    pub(crate) fn is_helped(&self, cx: &App) -> bool {
        let helper = self.options.helper.as_ref().zip(self.file());
        self.is_here() && helper.is_some_and(|(helper, file)| helper.0.knows(file, cx))
    }

    /// What the program found in the text as it is now, in place of what it had
    /// found before. It goes with the next edit: the program reads files.
    pub fn set_found(&mut self, found: Vec<Found>, cx: &mut Context<Self>) {
        let all = found.into_iter().map(|it| Diagnostic {
            range: it.place,
            severity: if it.is_error { Severity::Error } else { Severity::Warning },
            message: it.words,
            source: Some(it.program.to_owned()),
            code: None,
        });
        let found: Arc<[Diagnostic]> = all.collect();
        if found != self.helping.found {
            self.helping.found = found;
            self.gather_problems();
            self.hover_follows_problems(cx);
            Self::tell_lists(cx);
            cx.notify();
        }
    }

    pub fn set_stands(&mut self, stands: Option<Stands>, cx: &mut Context<Self>) {
        if stands != self.helping.stands {
            self.helping.stands = stands;
            cx.notify();
        }
    }

    /// The text is another than what was found belongs to.
    pub(crate) fn found_goes(&mut self) {
        self.helping.found = Arc::default();
    }

    /// The server's problems and the program's, as they stand in the text.
    pub(crate) fn gather_problems(&mut self) {
        let served = self.service.server.as_ref().map(|it| it.diagnostics()).unwrap_or_default();
        if self.helping.found.is_empty() {
            self.service.problems = served;
            return;
        }
        let mut all = [&served[..], &self.helping.found[..]].concat();
        all.sort_by_key(|it| (it.range.start, it.range.end));
        self.service.problems = all.into();
    }

    /// What the program makes of the text.
    pub(crate) fn helped_format(
        &self,
        wants: Wants,
        cx: &mut Context<Self>,
    ) -> Option<Task<Result<Vec<Change>, String>>> {
        if !self.can_edit() {
            return None;
        }
        let (helper, file) = self.options.helper.clone().zip(self.file())?;
        let text = self.text().clone();
        let formatted = helper.0.format(file, &text, wants, cx)?;
        Some(cx.background_executor().spawn(async move {
            let formatted = formatted.await?;
            Ok(changes(&text, &Rope::from(formatted)))
        }))
    }

    /// Asks the person something about the file, in the window it is in; comes back
    /// with which answer it was. None: there is no such window.
    pub fn ask_person(
        &self,
        question: &str,
        detail: &str,
        answers: &[&str],
        cx: &mut App,
    ) -> Option<oneshot::Receiver<usize>> {
        let asks = |window: &mut Window, cx: &mut App| {
            window.prompt(PromptLevel::Warning, question, Some(detail), answers, cx)
        };
        self.window.update(cx, |_, window, cx| asks(window, cx)).ok()
    }

    /// Has the program look at the file ([`EditorEvent::Validate`]). It reads what is
    /// on the disk, so what is unsaved is saved first.
    pub fn validate(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.is_unsaved() {
            return cx.emit(EditorEvent::Validate);
        }
        let saved = self.save(window, cx);
        cx.spawn(async move |pane, cx| {
            if saved.await {
                let _ = pane.update(cx, |_, cx| cx.emit(EditorEvent::Validate));
            }
        })
        .detach();
    }
}

/// What to do to `text` for it to be `now`: the lines that are others, and of those
/// what isn't the same at either end.
fn changes(text: &Rope, now: &Rope) -> Vec<Change> {
    let both = Fingerprint::of(text).changed_in(&Fingerprint::of(now), &Cancel::default());
    let start = |of: &Rope, line: usize| match line < position::lines(of) {
        true => position::line_start(of, line),
        false => of.len(),
    };
    let mut changes: Vec<Change> = Vec::new();
    for lines in both.unwrap_or_default() {
        let from = start(text, lines.before.start)..start(text, lines.before.end);
        let to = start(now, lines.now.start)..start(now, lines.now.end);
        let (old, new) = (text.slice(from.clone()).to_string(), now.slice(to).to_string());
        let ends = |one: &str, other: &str| {
            let same = one.chars().zip(other.chars()).take_while(|(one, other)| one == other);
            same.map(|(one, _)| one.len_utf8()).sum::<usize>()
        };
        let head = ends(&old, &new);
        let back = |of: &str| of[head..].chars().rev().collect::<String>();
        let tail = ends(&back(&old), &back(&new));
        let range = from.start + head..from.end - tail;
        changes.push(Change { range, text: new[head..new.len() - tail].to_owned() });
    }
    // What a line ends with, and an empty last one, are no line's.
    let made = |changes: &[Change]| {
        let mut made = text.to_string();
        changes.iter().rev().for_each(|it| made.replace_range(it.range.clone(), &it.text));
        made
    };
    if *now != made(&changes) {
        return vec![Change { range: 0..text.len(), text: now.to_string() }];
    }
    changes
}

#[cfg(test)]
mod tests {
    use super::*;

    #[track_caller]
    fn made(text: &str, now: &str, count: usize) {
        let changes = changes(&Rope::from(text), &Rope::from(now));
        assert_eq!(changes.len(), count, "{changes:?}");
        let mut made = text.to_owned();
        changes.iter().rev().for_each(|it| made.replace_range(it.range.clone(), &it.text));
        assert_eq!(made, now);
    }

    #[test]
    fn only_what_is_other_is_changed() {
        made("a = 1\nbb = 2\n", "a  = 1\nbb = 2\n", 1);
        let one = &changes(&Rope::from("a = 1\nbb = 2\n"), &Rope::from("a  = 1\nbb = 2\n"))[0];
        assert_eq!((one.range.clone(), &*one.text), (2..2, " "));
        made("x {\ny=1\nz = 2\nw=3\n}\n", "x {\n  y = 1\n  z = 2\n  w = 3\n}\n", 1);
        made("a=1\n\nb = 2\n\nc=3\n", "a = 1\n\nb = 2\n\nc = 3\n", 2);
        made("ş=1\n", "ş = \"ğ\"\n", 1);
        made("a\n", "a\n", 0);
        made("", "a\n", 1);
        made("a\n", "", 1);
    }

    /// Those that a line's own words don't tell: as `fmt` has them.
    #[test]
    fn the_ends_of_lines_and_of_the_text() {
        made("a = 1\r\nb = 2\r\n", "a = 1\nb = 2\n", 1);
        made("a = 1", "a = 1\n", 1);
        made("a = 1\n\n\n", "a = 1\n", 1);
    }
}
