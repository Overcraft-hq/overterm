//! Vim's keys over a text, with no interface: what each one does, for whoever
//! holds the text to do. It is the core of Vim and no more: motions, operators
//! with text objects, registers, visual mode, `.`, undo, search, `:s` and the
//! `:` commands an editor has.
//!
//! # The boundary
//!
//! A [`Vim`] is a pane's. It holds no text and touches no view: each key comes
//! with the [`Pane`] as it is, and goes back as a list of what [to do](Do), in
//! order. Most keys ask for one thing: an edit with the cursor it leaves, or a
//! selection.
//!
//! In insert mode the pane types, with all it has (pairs, indentation,
//! completion, an input method composing): the engine takes only Esc. It hears
//! what was typed from the text's own changes ([`Vim::followed`]), so `.`
//! types again whatever came of it.
//!
//! # How a pane is joined to it
//!
//! In the editor's words (`EditorPane`, in `desktop/crates/editor`):
//!
//! - A key binding's action or a key event is a [`Key`] and goes to
//!   [`Vim::key`] before anything else looks at it. Not [taken](Answer::taken),
//!   it goes on as if there were no engine: an Esc that has nothing to end, a
//!   `^S`, and all keys of insert mode but Esc.
//! - On Linux and Windows some of Vim's keys are the pane's own shortcuts: `^F`
//!   finds, `^C` copies, `^D` adds a caret, `^[` takes indentation off. Given to
//!   the engine first they are Vim's; the ones that are to stay the pane's
//!   aren't given.
//! - What an input method commits (`type_text`) goes to [`Vim::key`] letter by
//!   letter ([`Key::typed`]) unless the mode is [`Mode::Insert`], and only then
//!   may it compose: elsewhere `compose` does nothing.
//! - Each [`Do`] is done in order, whatever changes the text through
//!   `EditorPane::edit` or `follow`.
//! - `followed` tells [`Vim::followed`], and `looked_at` [`Vim::selected`],
//!   which may have more to do: a drag is a visual selection. In normal mode
//!   both are told of what another changed, for the caret may be left at a
//!   line's end.
//!
//! ```
//! use overterm_text::{Buffer, IndentStyle, Kind, Selection};
//! use overterm_vim::{Do, Key, Memory, Mode, Pane, Vim};
//!
//! struct Editor {
//!     buffer: Buffer,
//!     selection: Selection,
//!     vim: Vim,
//!     clipboard: Option<String>,
//! }
//!
//! impl Editor {
//!     fn key(&mut self, key: &Key) {
//!         let clipboard = || self.clipboard.clone();
//!         let pane = Pane {
//!             buffer: &self.buffer,
//!             selection: self.selection.clone(),
//!             reversed: false,
//!             screen: 0..40,
//!             indent: IndentStyle::Spaces(4),
//!             tab_width: 4,
//!             language: None,
//!             read_only: false,
//!             clipboard: &clipboard,
//!         };
//!         let answer = self.vim.key(key, &pane);
//!         for ask in answer.todo {
//!             match ask {
//!                 Do::Edit { edit, before } => {
//!                     let edited = self.buffer.edit(edit, Kind::Command, &[before]);
//!                     let applied = edited.expect("of this text");
//!                     self.selection = applied.selections[0].clone();
//!                     self.vim.followed(&self.buffer, &applied.splices);
//!                 }
//!                 Do::Select { selection, .. } => self.selection = selection,
//!                 Do::Join(since) => {
//!                     self.buffer.join(since);
//!                 }
//!                 Do::Undo(times) => {
//!                     for _ in 0..times {
//!                         let Some(applied) = self.buffer.undo() else { break };
//!                         self.vim.followed(&self.buffer, &applied.splices);
//!                         self.selection = self.vim.undone(&self.buffer, &applied, false);
//!                     }
//!                 }
//!                 Do::Copy(text) => self.clipboard = Some(text),
//!                 _ => {}
//!             }
//!         }
//!     }
//! }
//!
//! let mut editor = Editor {
//!     buffer: Buffer::new("one two"),
//!     selection: 0..0,
//!     vim: Vim::new(Memory::default()),
//!     clipboard: None,
//! };
//! for key in Key::typed("dwu") {
//!     editor.key(&key);
//! }
//! assert_eq!(editor.buffer.text(), "one two");
//! assert_eq!(editor.clipboard.as_deref(), Some("one "));
//! assert_eq!(editor.vim.mode(), Mode::Normal);
//! ```
//!
//! # What it keeps to
//!
//! - **Several carets.** A command works at the active one, and leaves only
//!   that. In insert mode the pane types at all of them; `.` and a count type
//!   again what the active one had.
//! - **Undo.** One command is one step, `.` too. An insert is one with the
//!   command that began it: [`Do::Join`] at Esc makes it so. The history is the
//!   buffer's, so ⌘Z and `u` are the same.
//! - **Counts.** Any is answered at once: a motion stops where it can go no
//!   further, and what would be put in is refused when the text would be longer
//!   than [`overterm_text::MAX_BYTES`].
//! - **Long texts.** A key reads what it needs. Those that must read far are the
//!   ones that look for something: a search, `%`, a block that isn't closed.

#![allow(clippy::single_range_in_vec_init, reason = "one selection is a list of one range")]

mod command;
mod insert;
mod key;
mod line;
mod memory;
mod motion;
mod object;
mod operate;
mod scan;
mod search;

use std::collections::HashMap;
use std::ops::Range;

use overterm_text::position::{self, Point};
use overterm_text::{
    Applied, Buffer, Change as Replacement, Edit, IndentStyle, Query, Rope, Selection, Splice,
    State, compose,
};

use command::{Act, Command, Motion, Parsed, Place, Target};
use insert::{Insert, Typed};
use line::Line;
use motion::Goal;
use scan::Text;

pub use key::Key;
pub use memory::Memory;

/// What the engine asks for. All of one key's are to be done, in order.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Do {
    /// Change the text, as a step of its own ([`overterm_text::Kind::Command`]).
    /// Its one selection is where the cursor goes, to be brought on the screen;
    /// `before` is what undo puts back. At most one for a key, and before
    /// anything else that needs the text.
    Edit {
        edit: Edit,
        before: Selection,
    },
    /// Select this and nothing else, its caret at the start when `reversed`,
    /// and bring the caret on the screen.
    Select {
        selection: Selection,
        reversed: bool,
    },
    /// [`Buffer::join`]: what was done since is one step.
    Join(State),
    /// So many steps back, each told by [`Vim::followed`] and [`Vim::undone`].
    Undo(usize),
    Redo(usize),
    /// Put this on the clipboard.
    Copy(String),
    Scroll(Scroll),
    Fold(Fold),
    /// Mark the matches of this in the text, or none.
    Highlight(Option<Query>),
    Save,
    SaveAll,
    /// Close the file. `discard`: typed with a `!`; whether unsaved edits are
    /// asked about all the same is the app's to say.
    Close {
        discard: bool,
    },
    SaveAndClose,
    CloseAll {
        discard: bool,
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Scroll {
    /// The cursor's line to there.
    Center,
    Top,
    Bottom,
    /// Down so many lines, up when negative.
    Lines(isize),
}

/// The fold at the cursor, or all.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Fold {
    Toggle,
    Open,
    Close,
    OpenAll,
    CloseAll,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    #[default]
    Normal,
    Insert,
    Replace,
    Visual,
    VisualLine,
    /// `:`, `/` or `?` is being typed.
    CommandLine,
}

/// What became of a key.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Answer {
    /// The key was the engine's, even with nothing to do. If not, it is the
    /// pane's.
    pub taken: bool,
    pub todo: Vec<Do>,
}

/// The pane a key was pressed in, as it is.
pub struct Pane<'a> {
    pub buffer: &'a Buffer,
    /// The active selection.
    pub selection: Selection,
    /// Its caret is at its start.
    pub reversed: bool,
    /// The lines on the screen.
    pub screen: Range<usize>,
    pub indent: IndentStyle,
    pub tab_width: usize,
    pub language: Option<&'a str>,
    /// Nothing may change the text.
    pub read_only: bool,
    /// Read only for a command that puts.
    pub clipboard: &'a dyn Fn() -> Option<String>,
}

impl Pane<'_> {
    /// What Tab types at a column.
    fn tab(&self, column: usize) -> String {
        match self.indent {
            IndentStyle::Tabs => "\t".to_owned(),
            IndentStyle::Spaces(width) => " ".repeat(width.max(1) - column % width.max(1)),
        }
    }
}

/// A change `.` makes again.
#[derive(Debug, Clone)]
pub(crate) struct Again {
    command: Command,
    /// The size of the visual selection it was made on.
    extent: Option<Extent>,
    typed: Option<Typed>,
}

impl Again {
    /// Typing with no command before it: `i`.
    fn typing() -> Self {
        let act = Act::Insert(Place::Before);
        Self { command: Command { register: None, count: None, act }, extent: None, typed: None }
    }
}

#[derive(Debug, Clone, Copy)]
struct Extent {
    lines: bool,
    /// How many more lines than one.
    down: usize,
    /// Letters on the one line, or the column on the last.
    across: usize,
    to_end: bool,
}

/// A visual selection by its two ends, each the start of a letter it has.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Visual {
    anchor: usize,
    cursor: usize,
    lines: bool,
}

impl Visual {
    fn ends(&self) -> (usize, usize) {
        (self.anchor.min(self.cursor), self.anchor.max(self.cursor))
    }

    /// Where undo puts the cursor after a command on it, on whole `lines` or
    /// not.
    fn origin(&self, lines: bool, text: &Text) -> usize {
        let (start, last) = self.ends();
        let line = text.line(start);
        if !lines || (start == self.cursor && line.end <= last) { start } else { line.start }
    }

    fn range(&self, text: &Text) -> Range<usize> {
        let (start, last) = self.ends();
        if self.lines {
            text.line(start).start..text.line(last).end
        } else {
            start..text.next(last)
        }
    }
}

/// What a command works with: the text as it has it so far, and the cursor.
pub(crate) struct Work<'a> {
    pane: &'a Pane<'a>,
    rope: Rope,
    changes: Vec<Replacement>,
    at: usize,
    /// Where undo puts the cursor, in the text before.
    origin: Option<usize>,
}

impl<'a> Work<'a> {
    fn new(pane: &'a Pane<'a>, at: usize) -> Self {
        Self { pane, rope: pane.buffer.text().clone(), changes: Vec::new(), at, origin: None }
    }

    /// The first command's say counts: `.` may make several changes.
    fn origin(&mut self, at: usize) {
        self.origin.get_or_insert(at);
    }

    fn change(&mut self, changes: Vec<Replacement>) {
        for change in changes.iter().rev() {
            self.rope.remove(change.range.clone());
            self.rope.insert(change.range.start, &change.text);
        }
        self.changes =
            if self.changes.is_empty() { changes } else { compose(&self.changes, &changes) };
    }

    fn replace(&mut self, range: Range<usize>, text: &str) {
        self.change(vec![Replacement::new(range, text)]);
    }
}

/// The engine, for one pane. A clone of it, with one of the [`Buffer`], can be
/// given a key that takes long on another thread, and take this one's place
/// when it is done.
#[derive(Debug, Clone, Default)]
pub struct Vim {
    memory: Memory,
    /// Keys of a command that isn't whole yet.
    pending: Vec<Key>,
    line: Option<Line>,
    message: Option<String>,
    visual: Option<Visual>,
    inserting: Option<Insert>,
    goal: Option<Goal>,
    marks: HashMap<char, Point>,
    /// Marks that went with their lines, and the text they were in: undone
    /// back to it, they are there again.
    lost: Vec<(State, char, Point)>,
    jump: Option<Point>,
    last_visual: Option<LastVisual>,
    /// The selection as the engine left it; any other is the person's.
    placed: Option<Selection>,
    /// The buffer's version once the edit just asked for is made.
    expected: Option<u64>,
    state: Option<State>,
    todo: Vec<Do>,
}

#[derive(Debug, Clone, Copy)]
struct LastVisual {
    anchor: Point,
    cursor: Point,
    lines: bool,
}

/// How many marks that went are kept.
const MAX_LOST: usize = 100;

impl Vim {
    pub fn new(memory: Memory) -> Self {
        Self { memory, ..Self::default() }
    }

    pub fn mode(&self) -> Mode {
        match (&self.line, &self.inserting, &self.visual) {
            (Some(_), ..) => Mode::CommandLine,
            (_, Some(insert), _) if insert.over.is_some() => Mode::Replace,
            (_, Some(_), _) => Mode::Insert,
            (.., Some(visual)) if visual.lines => Mode::VisualLine,
            (.., Some(_)) => Mode::Visual,
            _ => Mode::Normal,
        }
    }

    /// Where the block cursor is drawn in visual mode: on the last letter
    /// selected, which the selection's end is after. Elsewhere it is the caret.
    pub fn visual_cursor(&self) -> Option<usize> {
        self.visual.map(|visual| visual.cursor)
    }

    /// What is typed after `:`, `/` or `?`, with it.
    pub fn command_line(&self) -> Option<&str> {
        self.line.as_ref().map(|line| line.text.as_str())
    }

    /// Why the last key did nothing, until the next one.
    pub fn message(&self) -> Option<&str> {
        self.message.as_deref()
    }

    /// The keys of a command that isn't whole yet: `2d`.
    pub fn pending(&self) -> String {
        self.pending.iter().map(Key::to_string).collect()
    }

    /// Vim's last line: all of the above.
    pub fn status(&self) -> String {
        if let Some(said) = self.command_line().or(self.message()) {
            return said.to_owned();
        }
        let mode = match self.mode() {
            Mode::Insert => "-- INSERT --",
            Mode::Replace => "-- REPLACE --",
            Mode::Visual => "-- VISUAL --",
            Mode::VisualLine => "-- VISUAL LINE --",
            Mode::Normal | Mode::CommandLine => "",
        };
        let pending = self.pending();
        let space = if mode.is_empty() || pending.is_empty() { "" } else { " " };
        format!("{mode}{space}{pending}")
    }

    /// Another text, or the engine turned on: normal mode, with nothing of
    /// the old text. What [`Memory`] has stays.
    pub fn reset(&mut self) {
        *self = Self::new(self.memory.clone());
    }

    /// A key, before anyone else sees it.
    pub fn key(&mut self, key: &Key, pane: &Pane) -> Answer {
        self.state = Some(pane.buffer.state());
        if let Some(visual) = &mut self.visual {
            // Another's change may have joined letters.
            let text = Text::new(pane.buffer.text());
            visual.anchor = text.letter(visual.anchor);
            visual.cursor = text.letter(visual.cursor);
        }
        let taken = match self.mode() {
            Mode::Insert | Mode::Replace => self.key_in_insert(key, pane),
            Mode::CommandLine => self.key_in_line(key, pane),
            _ => self.key_in_normal(key, pane),
        };
        let mut todo = self.asked();
        let is_placed = |ask: &Do| matches!(ask, Do::Edit { .. } | Do::Select { .. });
        if taken && self.inserting.is_none() && !todo.iter().any(is_placed) {
            // Wherever it was, a key leaves the cursor on a letter.
            let (selection, reversed) =
                self.placed_at(pane.selection.start, &Text::new(pane.buffer.text()));
            if pane.selection != selection {
                self.placed = Some(selection.clone());
                todo.insert(0, Do::Select { selection, reversed });
            }
        }
        Answer { taken, todo }
    }

    fn asked(&mut self) -> Vec<Do> {
        std::mem::take(&mut self.todo)
    }

    fn say(&mut self, message: impl Into<String>) {
        self.message = Some(message.into());
    }

    fn key_in_normal(&mut self, key: &Key, pane: &Pane) -> bool {
        self.message = None;
        let is_first = self.pending.is_empty();
        if key.is_escape() && !is_first {
            self.pending.clear();
            return true;
        }
        self.pending.push(key.clone());
        match command::parse(&self.pending, self.visual.is_some()) {
            Parsed::More => true,
            Parsed::Not => {
                self.pending.clear();
                // The app has shortcuts of its own.
                !is_first || !matches!(key, Key::Control(_))
            }
            Parsed::Is(command) => {
                self.pending.clear();
                if command.act == Act::Cancel && self.visual.is_none() {
                    return false;
                }
                self.run(&command, pane);
                true
            }
        }
    }

    /// The text and where the cursor is in it.
    fn work<'a>(&self, pane: &'a Pane<'a>) -> Work<'a> {
        let text = Text::new(pane.buffer.text());
        let at = self.visual.map(|visual| visual.cursor);
        Work::new(pane, at.unwrap_or_else(|| text.cursor(pane.selection.start)))
    }

    fn may_change(&mut self, pane: &Pane) -> bool {
        if pane.read_only {
            self.say("The text can't be changed");
        }
        !pane.read_only
    }

    fn run(&mut self, command: &Command, pane: &Pane) {
        let mut work = self.work(pane);
        let changes = command.is_change() || matches!(command.act, Act::Again);
        let steps = matches!(command.act, Act::Undo | Act::Redo);
        if (changes || steps) && !self.may_change(pane) {
            return;
        }
        let was = self.visual;
        if command.act == Act::Again {
            if !self.again(command.count, &mut work) {
                return;
            }
        } else {
            let extent = was.map(|visual| self.extent(visual, &work));
            if !self.perform(command, &mut work) {
                // Vim leaves visual mode for a command that fails, too.
                if self.visual != was {
                    self.finish(work);
                }
                return;
            }
            if command.is_change() {
                let again = Again { command: command.clone(), extent, typed: None };
                match &mut self.inserting {
                    Some(insert) => insert.again = again,
                    None => self.memory.kept().change = Some(again),
                }
            }
        }
        self.finish(work);
    }

    /// What is selected with the cursor at `at`, and whether backwards.
    fn placed_at(&self, at: usize, text: &Text) -> (Selection, bool) {
        if let Some(visual) = self.visual {
            return (visual.range(text), visual.cursor < visual.anchor);
        }
        let at = if self.inserting.is_some() { at } else { text.cursor(at) };
        (at..at, false)
    }

    /// Asks for what the command did.
    fn finish(&mut self, mut work: Work) {
        // What puts back what it took is no change, and no step to undo.
        let before = work.pane.buffer.text();
        work.changes.retain(|change| before.slice(change.range.clone()) != change.text.as_str());
        let text = Text::new(&work.rope);
        let (selection, reversed) = self.placed_at(work.at, &text);
        self.placed = Some(selection.clone());
        let ask = if work.changes.is_empty() {
            Do::Select { selection, reversed }
        } else {
            self.expected = Some(work.pane.buffer.version() + 1);
            let before = work.origin.unwrap_or(work.at);
            let edit = Edit { changes: work.changes, selections: vec![selection] };
            Do::Edit { edit, before: before..before }
        };
        // Before a scroll that goes by the cursor.
        self.todo.insert(0, ask);
    }

    /// Whether it did what it is for; if not, nothing is to be done.
    fn perform(&mut self, command: &Command, work: &mut Work) -> bool {
        let rope = work.rope.clone();
        let text = &Text::new(&rope);
        let times = command.times();
        match &command.act {
            Act::Move(motion) => return self.go(motion, command.count, work),
            Act::Operate(_, Target::Search { forward }) => {
                self.open_line(if *forward { '/' } else { '?' }, command, text);
            }
            Act::Line(first) => {
                self.open_line(*first, command, text);
                if self.visual.is_none() {
                    work.at = text.cursor(work.at);
                }
            }
            Act::Operate(operator, target) => {
                self.goal = None;
                return self.operate(*operator, target, command, work);
            }
            Act::Select(wanted) => {
                let Some(visual) = self.visual else { return false };
                let Some(wider) = object::widen(*wanted, visual, times, text) else {
                    return false;
                };
                self.goal = None;
                self.visual = Some(wider);
            }
            Act::Insert(place) => return self.insert(*place, times, work),
            Act::Replace => return self.type_over(times, work),
            Act::Put { before } => {
                self.goal = None;
                return self.put(*before, command, work);
            }
            Act::Join { spaces } => {
                self.goal = None;
                return self.join(*spaces, command, work);
            }
            Act::ToggleLetters => {
                self.goal = None;
                return self.toggle_letters(times, work);
            }
            Act::ReplaceLetters(with) => {
                self.goal = None;
                return self.replace_letters(with, times, work);
            }
            Act::Undo | Act::Redo => {
                self.leave_visual(text);
                self.goal = None;
                let is_undo = command.act == Act::Undo;
                self.todo.push(if is_undo { Do::Undo(times) } else { Do::Redo(times) });
            }
            Act::Again => {}
            Act::Visual { lines } => match &mut self.visual {
                Some(visual) if visual.lines == *lines => {
                    self.leave_visual(text);
                }
                Some(visual) => visual.lines = *lines,
                None => {
                    let at = work.at;
                    self.visual = Some(Visual { anchor: at, cursor: at, lines: *lines });
                }
            },
            Act::Reselect => {
                let Some(last) = self.last_visual else { return false };
                let place = |point| text.letter(position::from_point(text.rope, point));
                let (anchor, cursor) = (place(last.anchor), place(last.cursor));
                self.visual = Some(Visual { anchor, cursor, lines: last.lines });
            }
            Act::SwapEnds => {
                let Some(visual) = &mut self.visual else { return false };
                std::mem::swap(&mut visual.anchor, &mut visual.cursor);
                self.goal = None;
            }
            Act::Scroll { to, first_non_blank } => {
                if *first_non_blank {
                    self.place(text.first_non_blank(text.line(work.at)), work);
                }
                self.todo.push(Do::Scroll(*to));
            }
            Act::ScrollLines { down } => self.scroll_lines(*down, times, text, work),
            Act::Fold(fold) => self.todo.push(Do::Fold(*fold)),
            Act::SetMark(name) => {
                self.marks.insert(*name, position::point(text.rope, work.at));
            }
            Act::Cancel => {
                self.leave_visual(text);
            }
        }
        true
    }

    fn place(&mut self, at: usize, work: &mut Work) {
        work.at = at;
        if let Some(visual) = &mut self.visual {
            visual.cursor = at;
        }
    }

    fn go(&mut self, motion: &Motion, count: Option<usize>, work: &mut Work) -> bool {
        let rope = work.rope.clone();
        let text = Text::new(&rope);
        let from = work.at;
        let goal = match motion {
            Motion::Down | Motion::Up => Some(self.column(from, &text, work.pane)),
            Motion::LineEnd => Some(Goal::End),
            Motion::Column => Some(Goal::Column(count.unwrap_or(1).max(1) - 1)),
            _ => None,
        };
        let Some(landing) = self.land(motion, from, count, None, &text, work.pane) else {
            return false;
        };
        if landing.is_jump && landing.at != from {
            self.jump_from(from, &text);
        }
        // Visual mode may have the line's end too: `v$`, `vj` over a line
        // that isn't as long.
        let past = self.visual.is_some() && goal.is_some();
        self.goal = goal;
        let at = if past { landing.at } else { text.cursor(landing.at) };
        self.place(at, work);
        if let Motion::HalfPage { down } | Motion::Page { down } = motion {
            let lines = signed(*down, motion::page(motion, count, work.pane));
            self.todo.push(Do::Scroll(Scroll::Lines(lines)));
        }
        true
    }

    /// `^E` and `^Y`: the cursor stays on its line while that is on the screen.
    fn scroll_lines(&mut self, down: bool, times: usize, text: &Text, work: &mut Work) {
        self.todo.push(Do::Scroll(Scroll::Lines(signed(down, times))));
        let last = text.lines() - 1;
        let screen = &work.pane.screen;
        let shift = |line: usize| {
            let line = if down { line.saturating_add(times) } else { line.saturating_sub(times) };
            line.min(last)
        };
        let (top, bottom) = (shift(screen.start), shift(screen.end.saturating_sub(1)));
        let here = text.number(work.at);
        let line = here.clamp(top, bottom.max(top));
        if line != here {
            let goal = self.column(work.at, text, work.pane);
            let at = text.cursor(self.at_goal(line, goal, text, work.pane));
            self.goal = Some(goal);
            self.place(at, work);
        }
    }

    /// Ends visual mode, and what it had is what `gv` and `'<` have.
    fn leave_visual(&mut self, text: &Text) -> Option<Visual> {
        let visual = self.visual.take()?;
        let point = |at| position::point(text.rope, at);
        self.last_visual = Some(LastVisual {
            anchor: point(visual.anchor),
            cursor: point(visual.cursor),
            lines: visual.lines,
        });
        Some(visual)
    }

    fn jump_from(&mut self, at: usize, text: &Text) {
        self.jump = Some(position::point(text.rope, at));
    }

    fn mark(&self, name: char) -> Option<Point> {
        let ends = |last: LastVisual| {
            let (first, second) = (last.anchor.min(last.cursor), last.anchor.max(last.cursor));
            if !last.lines {
                return (first, second);
            }
            (Point { column: 0, ..first }, Point { column: usize::MAX, ..second })
        };
        match name {
            '\'' | '`' => Some(self.jump.unwrap_or_default()),
            '<' => self.last_visual.map(|last| ends(last).0),
            '>' => self.last_visual.map(|last| ends(last).1),
            name => self.marks.get(&name).copied(),
        }
    }

    // `.`

    fn extent(&self, visual: Visual, work: &Work) -> Extent {
        let text = Text::new(&work.rope);
        let (start, last) = visual.ends();
        let down = text.number(last) - text.number(start);
        let across = match down {
            _ if visual.lines => 0,
            0 => text.letters(start..last),
            _ => text.column(last, work.pane.tab_width),
        };
        let to_end = !visual.lines && self.goal == Some(Goal::End);
        Extent { lines: visual.lines, down, across, to_end }
    }

    /// The same size of selection, from the cursor.
    fn select_extent(&mut self, extent: Extent, work: &mut Work) {
        let rope = work.rope.clone();
        let text = Text::new(&rope);
        let line = text.number(work.at).saturating_add(extent.down).min(text.lines() - 1);
        let line = text.numbered(line);
        let cursor = if extent.lines {
            line.start
        } else if extent.to_end {
            line.text_end
        } else if extent.down == 0 {
            text.cursor(text.some(work.at, extent.across).0)
        } else {
            text.at_column(line, extent.across, work.pane.tab_width)
        };
        self.visual = Some(Visual { anchor: work.at, cursor, lines: extent.lines });
        work.at = cursor;
    }

    fn again(&mut self, count: Option<usize>, work: &mut Work) -> bool {
        let Some(mut again) = self.memory.kept().change.clone() else { return false };
        if count.is_some() {
            again.command.count = count;
        }
        if let Some(extent) = again.extent {
            self.select_extent(extent, work);
        }
        let done = self.perform(&again.command, work);
        self.visual = None;
        if self.inserting.is_some() {
            self.type_again(&again.typed.clone().unwrap_or_default(), work);
        }
        if done {
            self.memory.kept().change = Some(again);
        }
        done
    }

    // What others do

    /// The text changed, whoever did it: the engine's own edits, typing, undo,
    /// another program's change of the file. Told once for each, before the
    /// next key.
    pub fn followed(&mut self, buffer: &Buffer, splices: &[Splice]) {
        let is_ours = self.expected.take() == Some(buffer.version());
        let was = self.state.replace(buffer.state());
        for splice in splices {
            let lost = &mut self.lost;
            self.marks.retain(|name, mark| match followed_to(*mark, splice) {
                Some(place) => {
                    *mark = place;
                    true
                }
                None => {
                    lost.extend(was.map(|was| (was, *name, *mark)));
                    false
                }
            });
            let near = |point: Point| followed_to(point, splice).unwrap_or(splice.start_point);
            self.jump = self.jump.map(near);
            if let Some(last) = &mut self.last_visual {
                (last.anchor, last.cursor) = (near(last.anchor), near(last.cursor));
            }
        }
        for (_, name, mark) in self.lost.iter().filter(|(state, ..)| *state == buffer.state()) {
            self.marks.entry(*name).or_insert(*mark);
        }
        let old = self.lost.len().saturating_sub(MAX_LOST);
        self.lost.drain(..old);
        if is_ours {
            return;
        }
        self.placed = None;
        if let Some(insert) = &mut self.inserting {
            insert.follow(buffer.text(), splices);
        }
        if let Some(visual) = &mut self.visual {
            for splice in splices {
                visual.anchor = followed_by(visual.anchor, splice);
                visual.cursor = followed_by(visual.cursor, splice);
            }
        }
    }

    /// The selection is another one, and no key of the engine's nor an edit
    /// made it so: a click, a drag, an arrow in insert mode.
    pub fn selected(&mut self, pane: &Pane) -> Vec<Do> {
        if self.placed.as_ref() == Some(&pane.selection) {
            return Vec::new();
        }
        self.state = Some(pane.buffer.state());
        match self.mode() {
            Mode::Insert | Mode::Replace => {
                self.insert_elsewhere(pane);
                self.placed = Some(pane.selection.clone());
                return self.asked();
            }
            _ => {}
        }
        // As Esc would: a line being typed, half a command.
        self.line = None;
        self.pending.clear();
        self.message = None;
        self.goal = None;
        self.placed = Some(pane.selection.clone());
        let text = Text::new(pane.buffer.text());
        let Range { start, end } = pane.selection;
        if start < end {
            let (start, last) = (text.letter(start), text.previous(end));
            let (anchor, cursor) = if pane.reversed { (last, start) } else { (start, last) };
            self.visual = Some(Visual { anchor, cursor, lines: false });
            return Vec::new();
        }
        self.leave_visual(&text);
        let at = text.cursor(start);
        if at != start {
            self.placed = Some(at..at);
            self.todo.push(Do::Select { selection: at..at, reversed: false });
        }
        self.asked()
    }

    /// A step was undone, or done again: where the cursor goes, instead of the
    /// selections the buffer says.
    pub fn undone(&mut self, buffer: &Buffer, applied: &Applied, redo: bool) -> Selection {
        let text = Text::new(buffer.text());
        let made_from = if redo {
            buffer.made_from()
        } else {
            applied.selections.first().map(|first| position::point(text.rope, first.start))
        };
        // They are last first.
        let first = applied.splices.last().map_or(0, |splice| {
            let Splice { start, start_point, old_end_point, new_end_point, .. } = splice;
            let has_lines = old_end_point.max(new_end_point).line > start_point.line;
            // At a line's end it is the next line that came or went.
            let is_next = has_lines && text.line(*start).text_end == *start;
            start_point.line + usize::from(is_next)
        });
        let from = made_from.filter(|from| from.line == first || from.line + 1 == first);
        let at = match from {
            Some(from) => position::from_point(text.rope, from),
            None => text.first_non_blank(text.numbered(first.min(text.lines() - 1))),
        };
        let at = text.cursor(at);
        self.goal = None;
        self.placed = Some(at..at);
        at..at
    }
}

fn signed(down: bool, lines: usize) -> isize {
    let lines = isize::try_from(lines).unwrap_or(isize::MAX);
    if down { lines } else { -lines }
}

/// Where a mark is after a change, as Vim has it: on its line, whose number
/// changes, at its column, which doesn't. None when the line went.
fn followed_to(mark: Point, splice: &Splice) -> Option<Point> {
    let (start, old, new) = (splice.start_point, splice.old_end_point, splice.new_end_point);
    if mark < start || (old.line == start.line && new.line == start.line) {
        return Some(mark);
    }
    if mark >= old {
        let column =
            if mark.line == old.line { mark.column - old.column + new.column } else { mark.column };
        return Some(Point { line: mark.line - old.line + new.line, column });
    }
    if old.line - start.line == new.line - start.line {
        // As many lines as there were: other letters, or another indentation.
        return Some(mark);
    }
    let whole_lines = start.column == 0 && old.column == 0;
    // The last lines went with the ending of the one before them.
    let last_lines = mark.line > start.line;
    if new == start && (whole_lines || last_lines) { None } else { Some(start) }
}

/// Where a place is after a change; in what was taken out, where that was.
fn followed_by(at: usize, splice: &Splice) -> usize {
    if at < splice.start {
        at
    } else if at >= splice.old_end {
        at - splice.old_end + splice.new_end
    } else {
        splice.start
    }
}
