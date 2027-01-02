//! Which command a text in a pane came from, by the shell's word: where each began and how
//! it ended.

use std::collections::VecDeque;

use ghostty_vt::{
    CommandMark, CommandStep, Mark, Point, PromptKind, Scroll, ScrollPosition, Selection, Terminal,
    TextFormat,
};
use gpui::Context;

use super::TerminalPane;

/// The most that are kept: each costs a little as lines scroll away.
const MOST: usize = 200;

/// A command that ran in a pane, or runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ran {
    pub line: String,
    /// None while it runs, and where the shell didn't say.
    pub exit: Option<i32>,
}

/// A command that is still among the lines its pane holds.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Placed {
    /// The pane's first command is 1, and no other ever has its number. A line of blanks
    /// has none.
    pub number: i64,
    pub ran: Ran,
    /// The line its prompt begins on, as [`TerminalPane::show_row`] takes it. It changes as
    /// the oldest lines go and as the pane's width does: ask just before.
    pub row: u64,
}

struct Command {
    number: i64,
    /// Where its prompt begins, or its output, if there was none.
    at: Mark,
    ran: Ran,
    is_over: bool,
}

#[derive(Default)]
pub(super) struct Commands {
    /// Where the last prompt begins.
    prompt: Option<Mark>,
    /// How many there were.
    count: i64,
    /// The oldest first.
    all: VecDeque<Command>,
    /// Where the output of the one that runs begins.
    begun: Option<Mark>,
    /// The last that ended: where its output begins, and where it ended.
    ended: Option<(Ran, Mark, Mark)>,
}

impl Commands {
    pub fn step(&mut self, CommandMark { step, at }: &CommandMark, terminal: &mut Terminal) {
        // The step's own mark is for whoever is told of it next.
        let place = |terminal: &mut Terminal| {
            let at = terminal.position(at.as_ref()?)?;
            terminal.mark(at)
        };
        match step {
            CommandStep::Prompt(PromptKind::Primary) => {
                self.prompt = place(terminal);
                // A prompt comes below what was before it. Where it doesn't, the screen was
                // cleared, and other text is there now.
                let row = self.prompt.as_ref().and_then(|it| terminal.position(it));
                let Some(row) = row.map(|it| it.row) else { return };
                let is_gone = |it: &Command, terminal: &mut Terminal| {
                    terminal.position(&it.at).is_none_or(|it| it.row >= row)
                };
                while self.all.back().is_some_and(|it| is_gone(it, terminal)) {
                    self.all.pop_back();
                }
                let begins = |it: &(Ran, Mark, Mark), terminal: &mut Terminal| {
                    terminal.position(&it.1).is_some_and(|it| it.row <= row)
                };
                self.ended = self.ended.take().filter(|it| begins(it, terminal));
            }
            CommandStep::Output { command } => {
                self.begun = place(terminal);
                self.count += i64::from(command.as_ref().is_some_and(|it| !it.trim().is_empty()));
                let at = self.prompt.take().or_else(|| place(terminal));
                let (Some(at), Some(line)) = (at, command) else { return };
                let ran = Ran { line: line.clone(), exit: None };
                self.all.push_back(Command { number: self.count, at, ran, is_over: false });
                self.all.drain(..self.all.len().saturating_sub(MOST));
            }
            CommandStep::End { exit_code, .. } => {
                // Return on an empty line ends too, with the last one's code.
                if let Some(last) = self.all.back_mut().filter(|it| !it.is_over) {
                    (last.ran.exit, last.is_over) = (*exit_code, true);
                    let places = self.begun.take().zip(place(terminal));
                    self.ended = places.map(|(from, to)| (last.ran.clone(), from, to));
                }
            }
            CommandStep::Prompt(_) | CommandStep::Input => {}
        }
    }

    /// The last that began at `row` or above it.
    fn at(&self, row: u32, terminal: &mut Terminal) -> Option<&Command> {
        let mut all = self.all.iter().rev();
        all.find(|it| terminal.position(&it.at).is_some_and(|it| it.row <= row))
    }

    fn placed(&self, terminal: &mut Terminal) -> Vec<Placed> {
        let all = self.all.iter().filter(|it| !it.ran.line.trim().is_empty());
        let placed = all.filter_map(|it| {
            let row = terminal.position(&it.at)?.row.into();
            Some(Placed { number: it.number, ran: it.ran.clone(), row })
        });
        placed.collect()
    }

    /// The last that ended, and what it printed, as far as that is still held.
    fn last(&self, terminal: &mut Terminal) -> Option<(Ran, String)> {
        let (ran, from, to) = self.ended.as_ref()?;
        let (from, to) = (terminal.position(from)?, terminal.position(to)?);
        // The cell before the end's own, which the next prompt has.
        let last = match to.col {
            0 => Point::new(terminal.size().cols.saturating_sub(1), to.row.checked_sub(1)?),
            col => Point::new(col - 1, to.row),
        };
        let text = match from <= last {
            true => terminal.text(&Selection::new(from, last), TextFormat::Plain),
            false => String::new(),
        };
        Some((ran.clone(), text))
    }
}

impl TerminalPane {
    /// The command that what is selected came from. None where the shell doesn't say, and
    /// for what was there before the first.
    pub fn selected_of(&self) -> Option<Ran> {
        self.terminal.with(|terminal| {
            let selection = terminal.selection()?;
            let row = selection.start.row.min(selection.end.row);
            Some(self.commands.at(row, terminal)?.ran.clone())
        })
    }

    /// The commands whose lines are still held, the oldest first. None of them while a
    /// program has the other screen, which is scrolled by nobody.
    pub fn placed_commands(&self) -> Vec<Placed> {
        self.terminal.with(|terminal| match terminal.modes().alternate_screen {
            true => Vec::new(),
            false => self.commands.placed(terminal),
        })
    }

    /// How many lines are held, and which of them show.
    pub fn scroll_position(&self) -> ScrollPosition {
        self.terminal.with(|terminal| terminal.scroll_position())
    }

    /// Scrolls until the line `row` is the first that shows, or as near to it as the last
    /// lines let it be. Nothing happens on the other screen.
    pub fn show_row(&mut self, row: u64, cx: &mut Context<Self>) {
        if !self.terminal.with(|terminal| terminal.modes().alternate_screen) {
            self.go(Scroll::To(row), cx);
        }
    }

    /// The last command that ended, and what it printed. None where the shell says nothing
    /// of its commands, and once it isn't held any more.
    pub fn last_output(&self) -> Option<(Ran, String)> {
        self.terminal.with(|terminal| self.commands.last(terminal))
    }
}
