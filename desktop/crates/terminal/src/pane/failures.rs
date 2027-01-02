//! Where commands failed in a pane, by the shell's word, to go to from one to
//! the next.

use std::collections::VecDeque;

use ghostty_vt::{CommandMark, CommandStep, Mark, PromptKind, Scroll, Terminal};
use gpui::Context;

use super::TerminalPane;

/// The most that are kept: each costs a little as lines scroll away.
const MOST: usize = 200;

#[derive(Default)]
pub(super) struct Failures {
    /// Where the last prompt begins.
    prompt: Option<Mark>,
    /// Something runs, and began at that prompt.
    running: Option<Option<Mark>>,
    /// The oldest first.
    pub failed: VecDeque<Mark>,
}

impl Failures {
    pub fn step(&mut self, CommandMark { step, at }: &CommandMark, terminal: &mut Terminal) {
        // The step's own mark is for whoever is told of it next.
        let place = |terminal: &mut Terminal| {
            let at = terminal.position(at.as_ref()?)?;
            terminal.mark(at)
        };
        match step {
            CommandStep::Prompt(PromptKind::Primary) => {
                self.running = None;
                self.prompt = place(terminal);
                // A prompt comes below what was before it. Where it doesn't,
                // the screen was cleared, and other text is there now.
                let row = self.prompt.as_ref().and_then(|it| terminal.position(it));
                let Some(row) = row.map(|it| it.row) else { return };
                let is_there = |it: &Mark, terminal: &mut Terminal| {
                    terminal.position(it).is_some_and(|it| it.row < row)
                };
                while self.failed.back().is_some_and(|it| !is_there(it, terminal)) {
                    self.failed.pop_back();
                }
            }
            CommandStep::Output { .. } => {
                self.running = Some(self.prompt.take().or_else(|| place(terminal)));
            }
            &CommandStep::End { exit_code, .. } => {
                // Return on an empty line ends too, with the last one's code.
                let Some(Some(began)) = self.running.take() else { return };
                if exit_code.is_some_and(|it| it != 0) {
                    self.failed.push_back(began);
                    self.failed.drain(..self.failed.len().saturating_sub(MOST));
                }
            }
            CommandStep::Prompt(_) | CommandStep::Input => {}
        }
    }

    /// While something runs the screen is its own.
    fn is_any(&self) -> bool {
        self.running.is_none() && !self.failed.is_empty()
    }
}

/// Which of the rows to go to from a view that begins at `first`: the next
/// below, unless that is seen already; `around`, from there to the first above.
fn next(rows: &[u64], first: u64, is_last: bool, around: bool) -> Option<u64> {
    let below = rows.iter().find(|it| **it > first && !is_last);
    let above = || rows.first().filter(|it| around && **it < first);
    below.or_else(above).copied()
}

impl TerminalPane {
    /// Whether a command failed here that can be gone to.
    pub fn has_failures(&self) -> bool {
        self.failures.is_any()
    }

    /// Shows the next command below that failed, its prompt at the top;
    /// `around`, past the last the first one again. False when there is none.
    pub fn go_to_failure(&mut self, around: bool, cx: &mut Context<Self>) -> bool {
        if !self.has_failures() {
            return false;
        }
        let failed = &mut self.failures.failed;
        let to = self.terminal.with(|terminal| {
            let mut rows = Vec::with_capacity(failed.len());
            // Those whose lines are gone go, too.
            failed.retain(|it| terminal.position(it).map(|it| rows.push(it.row.into())).is_some());
            let view = terminal.scroll_position();
            next(&rows, view.first, view.first + view.shown >= view.total, around)
        });
        let Some(to) = to else { return false };
        self.go(Scroll::To(to), cx);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn down_and_around() {
        let rows = [10, 20, 40];
        assert_eq!(next(&rows, 0, false, false), Some(10));
        assert_eq!(next(&rows, 10, false, false), Some(20));
        assert_eq!(next(&rows, 15, false, false), Some(20));
        assert_eq!(next(&rows, 40, false, false), None);
        assert_eq!(next(&rows, 40, false, true), Some(10));
        // At the end of it all what is below is seen.
        assert_eq!((next(&rows, 35, true, false), next(&rows, 35, true, true)), (None, Some(10)));
        // The only one, and there already.
        assert_eq!((next(&[40], 40, false, true), next(&[], 40, false, true)), (None, None));
    }
}
