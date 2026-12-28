//! Which command a text in a pane came from, by the shell's word: where each began and how
//! it ended.

use std::collections::VecDeque;

use ghostty_vt::{CommandMark, CommandStep, Mark, PromptKind, Terminal};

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

struct Command {
    /// Where its prompt begins, or its output, if there was none.
    at: Mark,
    ran: Ran,
    is_over: bool,
}

#[derive(Default)]
pub(super) struct Commands {
    /// Where the last prompt begins.
    prompt: Option<Mark>,
    /// The oldest first.
    all: VecDeque<Command>,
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
            }
            CommandStep::Output { command } => {
                let at = self.prompt.take().or_else(|| place(terminal));
                let (Some(at), Some(line)) = (at, command) else { return };
                let ran = Ran { line: line.clone(), exit: None };
                self.all.push_back(Command { at, ran, is_over: false });
                self.all.drain(..self.all.len().saturating_sub(MOST));
            }
            CommandStep::End { exit_code, .. } => {
                // Return on an empty line ends too, with the last one's code.
                if let Some(last) = self.all.back_mut().filter(|it| !it.is_over) {
                    (last.ran.exit, last.is_over) = (*exit_code, true);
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
}
