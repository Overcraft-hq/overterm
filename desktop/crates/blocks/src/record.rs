//! What a pane has run, by its shell's word (OSC 133): each command's line as the shell said
//! it, and how it ended. Rows aren't kept: a command's output is found in the pane's text by
//! its line (`overterm_blocks::list::outputs`), which is what the Swift app does too, since a
//! row of the scrollback can't be named there either.

use std::time::SystemTime;

use ghostty_vt::{CommandStep, PromptKind};
use overterm_blocks::CommandBlock;

/// The most that are kept: Swift's `CommandLedger.limit`.
pub const MOST: usize = 200;

#[derive(Clone, Debug, Default)]
pub struct Record {
    blocks: Vec<CommandBlock>,
    next: i64,
    /// The shell marked a prompt: it has its integration.
    reported: bool,
    /// The one running was typed with a space first: the shells' way to keep a
    /// line out of history.
    quiet: bool,
}

impl Record {
    /// One more step the shell said; the command it ended, if it did one that may
    /// go into the history.
    pub fn step(&mut self, step: &CommandStep, now: SystemTime) -> Option<CommandBlock> {
        match step {
            CommandStep::Prompt(PromptKind::Primary) => self.reported = true,
            CommandStep::Output { command: Some(line) } if !line.trim().is_empty() => {
                // One that never said it ended is over by now.
                if let Some(last) = self.blocks.last_mut().filter(|it| it.is_running()) {
                    last.seconds = Some(0.0);
                }
                self.next += 1;
                self.quiet = line.starts_with(' ');
                self.blocks.push(CommandBlock::new(self.next, line.trim(), 0, 0));
                let over = self.blocks.len().saturating_sub(MOST);
                self.blocks.drain(..over);
            }
            CommandStep::End { exit_code, ran } => {
                let last = self.blocks.last_mut().filter(|it| it.is_running())?;
                last.exit = exit_code.map(i64::from);
                last.seconds = Some(ran.map_or(0.0, |it| it.as_secs_f64()));
                last.finished_at = Some(now);
                return (!self.quiet).then(|| last.clone());
            }
            _ => {}
        }
        None
    }

    /// The oldest first.
    pub fn blocks(&self) -> &[CommandBlock] {
        &self.blocks
    }

    pub fn running(&self) -> Option<&CommandBlock> {
        self.blocks.last().filter(|it| it.is_running())
    }

    pub fn last_finished(&self) -> Option<&CommandBlock> {
        self.blocks.iter().rev().find(|it| !it.is_running())
    }

    /// What a pane says when it has nothing finished to act on: Swift's
    /// `PaneBlocks.nothingRecorded`, its first words.
    pub fn nothing(&self) -> String {
        if let Some(running) = self.running() {
            let name = overterm_blocks::list::short(&running.command);
            return format!("Nothing finished here yet: {name} is still running");
        }
        if self.reported {
            "No command recorded here yet".into()
        } else {
            "No commands recorded here. Shell integration isn't loaded".into()
        }
    }
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, SystemTime};

    use ghostty_vt::{CommandStep, PromptKind};

    use super::{MOST, Record};

    fn ran(record: &mut Record, line: &str, exit: Option<i32>) {
        let now = SystemTime::UNIX_EPOCH;
        record.step(&CommandStep::Prompt(PromptKind::Primary), now);
        record.step(&CommandStep::Output { command: Some(line.into()) }, now);
        let ran = Some(Duration::from_millis(1_500));
        record.step(&CommandStep::End { exit_code: exit, ran }, now);
    }

    #[test]
    fn a_command_is_its_line_and_how_it_ended() {
        let mut record = Record::default();
        assert_eq!(record.nothing(), "No commands recorded here. Shell integration isn't loaded");
        record.step(&CommandStep::Prompt(PromptKind::Primary), SystemTime::UNIX_EPOCH);
        assert_eq!(record.nothing(), "No command recorded here yet");
        ran(&mut record, "make test", Some(2));
        ran(&mut record, "ls", Some(0));
        let blocks = record.blocks();
        assert_eq!(blocks.len(), 2);
        assert_eq!((blocks[0].command.as_str(), blocks[0].exit), ("make test", Some(2)));
        assert!(blocks[0].failed());
        assert_eq!(blocks[0].detail(), "exit 2 · 1.5 s");
        assert_eq!(record.last_finished().map(|it| it.id), Some(2));
    }

    #[test]
    fn one_that_runs_is_said_and_never_finished() {
        let mut record = Record::default();
        ran(&mut record, "ls", Some(0));
        let now = SystemTime::UNIX_EPOCH;
        record.step(&CommandStep::Output { command: Some("ssh far".into()) }, now);
        assert_eq!(record.running().map(|it| it.command.as_str()), Some("ssh far"));
        assert_eq!(record.last_finished().map(|it| it.command.as_str()), Some("ls"));
        assert_eq!(record.nothing(), "Nothing finished here yet: ssh far is still running");
        // Control-C: it ended, though nobody said how.
        record.step(&CommandStep::End { exit_code: None, ran: None }, now);
        assert!(record.running().is_none());
        // An empty line's end ends nothing.
        record.step(&CommandStep::End { exit_code: Some(1), ran: None }, now);
        assert_eq!(record.blocks()[1].exit, None);
    }

    #[test]
    fn it_keeps_the_newest() {
        let mut record = Record::default();
        for at in 0..MOST + 5 {
            ran(&mut record, &format!("echo {at}"), Some(0));
        }
        assert_eq!(record.blocks().len(), MOST);
        assert_eq!(record.blocks()[0].command, "echo 5");
    }
}
