//! What is pressed and typed to answer an agent, and when: one key for a choice,
//! and a Return after a reply once its words are there.
//!
//! An agent that is asked twice in a row opens the next question the moment the
//! first is answered, and one Return allows what that asks. So no key is pressed
//! that a question on the screen doesn't take: each is decided on the screen as it
//! is then, and whoever presses waits and reads it again in between.
//!
//! ```no_run
//! # use overterm_agents::{answer::{Next, Press}, question::Question, screen::Screen};
//! # fn screen() -> Screen { unimplemented!() }
//! # fn press(_: Press) {}
//! # fn sleep(_: std::time::Duration) {}
//! # fn deny(question: &Question) -> Option<()> {
//! let mut answer = question.answer(3, &screen())?;
//! press(answer.press());
//! loop {
//!     sleep(answer.wait());
//!     match answer.look(&screen()) {
//!         Next::Look => continue,
//!         Next::Return => press(Press::Return),
//!         Next::Done => {}
//!     }
//!     break Some(());
//! }
//! # }
//! ```

use std::time::Duration;

use crate::question::{Asks, Question};
use crate::queue::with_lines;
use crate::screen::{Row, Screen};

/// A key, pressed as one. Typed as text a digit is a paste, and a list of choices
/// passes a paste by.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Press {
    Return,
    Digit(u8),
}

/// What there is to do after the screen was read again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Next {
    /// Wait, and read it once more.
    Look,
    Return,
    /// Nothing more may be pressed.
    Done,
}

/// A choice taken: its key, and what may follow.
#[derive(Debug, Clone)]
pub struct Answer {
    question: Question,
    number: u8,
    press: Press,
    /// So often the mark was seen to have moved to the choice.
    seen: u8,
    /// So often it still was where it had been.
    waited: u8,
}

impl Question {
    /// How the choice `number` is taken, if this question still stands on `now`:
    /// the same one about the same, and the newest thing there.
    ///
    /// Return takes the marked one, whatever the agent. Another is taken by its
    /// digit, which has to be all of its number: a 1 for 12 takes the first. The
    /// write that Terraform is asked for nobody allows from here.
    pub fn answer(&self, number: u8, now: &Screen) -> Option<Answer> {
        let Asks::Question(standing) = now.asks() else { return None };
        if self.terraform.is_some() || !standing.is(self) {
            return None;
        }
        // As it is marked now, not when the card was made.
        let choice = standing.choices.iter().find(|it| it.number == number)?;
        let press = match choice.number {
            _ if choice.is_marked && !standing.takes_digits() => Press::Return,
            digit @ 1..=9 => Press::Digit(digit),
            _ if choice.is_marked => Press::Return,
            _ => return None,
        };
        Some(Answer { question: standing, number, press, seen: 0, waited: 0 })
    }
}

impl Answer {
    /// So many looks a mark that didn't move yet is given.
    const PATIENCE: u8 = 5;

    pub fn press(&self) -> Press {
        self.press
    }

    /// So long until the screen shows what the key did.
    pub fn wait(&self) -> Duration {
        Duration::from_millis(450)
    }

    /// Codex and Gemini CLI take a choice by its digit. Of a list that only moved
    /// its mark there, the same question stands on two screens after another with
    /// that choice marked: a Return takes it. On any other screen it would answer
    /// something else.
    pub fn look(&mut self, now: &Screen) -> Next {
        if self.press == Press::Return || self.question.takes_digits() {
            return Next::Done;
        }
        let Asks::Question(standing) = now.asks() else { return Next::Done };
        let marked = standing.marked().number;
        if !standing.is(&self.question) {
            return Next::Done;
        }
        if marked != self.number {
            // On a busy computer the agent may not have read the key yet.
            let is_unread = self.seen == 0 && marked == self.question.marked().number;
            self.waited += 1;
            return if is_unread && self.waited < Self::PATIENCE { Next::Look } else { Next::Done };
        }
        self.seen += 1;
        if self.seen < 2 { Next::Look } else { Next::Return }
    }
}

/// Words for an agent that waits with a question of no choices.
#[derive(Clone)]
pub struct Reply {
    line: String,
    before: Screen,
    looks: u8,
}

impl Reply {
    /// More isn't typed into a terminal's one line.
    pub const LONGEST: usize = 2000;

    /// `None` where nothing is left to say, and where words can't go to the agent:
    /// a dialog drops them, and the Return after them takes what it has marked.
    pub fn new(text: &str, now: &Screen) -> Option<Self> {
        Self::one_line(text).and_then(|line| Self::of(line, now))
    }

    /// The same of a prompt that a [queue](crate::queue) has given: with its lines.
    pub fn of(prompt: String, now: &Screen) -> Option<Self> {
        let is_taken = !prompt.is_empty() && now.asks().takes_words();
        is_taken.then(|| Self { line: prompt, before: now.clone(), looks: 0 })
    }

    /// The same of `text` as somebody wrote it, whole and with its lines: see
    /// [`is_by_lines`](Self::is_by_lines).
    pub fn with_lines(text: &str, now: &Screen) -> Option<Self> {
        Self::of(with_lines(text), now)
    }

    /// Whether it may only go to a program that takes a paste as one. Any other would take
    /// each end of a line for a Return, and a tab for a key.
    pub fn is_by_lines(&self) -> bool {
        self.line.contains(['\n', '\t'])
    }

    /// `text` as it is typed: on one line, without what a terminal would take for a
    /// key.
    pub fn one_line(text: &str) -> Option<String> {
        let line: String = without_keys(text).chars().take(Self::LONGEST).collect();
        (!line.is_empty()).then_some(line)
    }

    /// What is typed, as a paste.
    pub fn line(&self) -> &str {
        &self.line
    }

    /// A Return that comes in one burst with a paste is part of it.
    pub fn wait(&self) -> Duration {
        Duration::from_millis(300)
    }

    /// Return once the words are there and still nothing asks for a key; and never,
    /// if they don't come in time.
    pub fn look(&mut self, now: &Screen) -> Next {
        const LOOKS: u8 = 15;
        self.looks += 1;
        if self.has_arrived(now) {
            // Words that are a numbered list look like choices behind the agent's own mark.
            let is_free = now.asks().takes_words() || now.without(&self.line).asks().takes_words();
            return if is_free { Next::Return } else { Next::Done };
        }
        if self.looks < LOOKS { Next::Look } else { Next::Done }
    }

    /// Whether the end of the line is on the screen once more than before, wherever
    /// its box broke it; or one more of the notes that a long paste is folded into.
    fn has_arrived(&self, now: &Screen) -> bool {
        const END: usize = 24;
        const FOLDED: &str = "[Pasted";
        let whole = without_spaces(&self.line);
        let end = whole.char_indices().rev().nth(END - 1).map_or(0, |(at, _)| at);
        let (before, now) = (self.before.without_spaces(), now.without_spaces());
        [&whole[end..], FOLDED]
            .iter()
            .any(|part| now.matches(part).count() > before.matches(part).count())
    }
}

/// `text` on one line, and nothing in it that a terminal takes for a key.
pub(crate) fn without_keys(text: &str) -> String {
    let spaced = text.replace(['\n', '\r', '\t'], " ");
    spaced.chars().filter(|it| !it.is_control()).collect::<String>().trim().to_owned()
}

fn without_spaces(text: &str) -> String {
    text.chars().filter(|it| !it.is_whitespace()).collect()
}

impl Screen {
    fn without_spaces(&self) -> String {
        self.rows.iter().map(|it| without_spaces(&it.text)).collect()
    }

    /// Without the rows that `words` stand on, as they were typed: of a box that shows only
    /// their end, that. Whatever else is there stays, a question that came meanwhile too.
    fn without(&self, words: &str) -> Self {
        /// Less than that may be there by chance.
        const LEAST: usize = 24;
        let whole = without_spaces(words);
        let mut best = (LEAST.min(whole.len()), 0..0);
        for last in 0..self.rows.len() {
            let (mut left, mut first) = (whole.as_str(), last + 1);
            for (at, row) in self.rows[..=last].iter().enumerate().rev() {
                let text = without_spaces(&row.text);
                let unmarked = text.trim_start_matches(['❯', '›', '>', '▌']);
                if let Some(rest) = left.strip_suffix(&*text) {
                    (left, first) = (rest, at);
                } else if left == unmarked {
                    (left, first) = ("", at);
                } else {
                    break;
                }
                if left.is_empty() {
                    break;
                }
            }
            let found = whole.len() - left.len();
            if found >= best.0 {
                best = (found, first..last + 1);
            }
        }
        let mut other = self.clone();
        other.rows[best.1].fill_with(Row::default);
        other
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = "1. Fix the cart\n2. Test it\n\n3. Say what you did";

    /// What follows once `words` were typed at an empty prompt and `now` is there.
    fn look(words: &str, now: &str) -> Next {
        let mut reply = Reply::with_lines(words, &Screen::new("❯ ", 60)).unwrap();
        reply.look(&Screen::new(now, 60))
    }

    #[test]
    fn a_task_that_is_a_list_is_no_question() {
        let typed = "❯ 1. Fix the cart\n  2. Test it\n\n  3. Say what you did";
        assert!(!Screen::new(typed, 60).asks().takes_words(), "as choices look");
        assert_eq!(look(LIST, typed), Next::Return);
        let boxed = "\
╭────────────────────────╮
│ > 1. Fix the cart      │
│   2. Test it           │
│                        │
│   3. Say what you did  │
╰────────────────────────╯
  ? for shortcuts";
        assert_eq!(look(LIST, boxed), Next::Return);
        // The box broke a line, and shows no more than the end.
        let long = "Do this:\n1. Fix the cart of the shop\n2. Test it as it was meant to be";
        let end = "❯ 1. Fix the cart of the\n  shop\n  2. Test it as it was\n  meant to be";
        assert_eq!(look(long, end), Next::Return);
    }

    #[test]
    fn a_question_that_came_meanwhile_gets_no_return() {
        let asks = "Do you trust the files in this folder?\n\n❯ 1. Yes, proceed\n  2. No, exit";
        for typed in [
            format!("> 1. Fix the cart\n  2. Test it\n\n  3. Say what you did\n\n{asks}"),
            format!("{asks}\n\n> 1. Fix the cart\n  2. Test it\n\n  3. Say what you did"),
        ] {
            assert_eq!(look(LIST, &typed), Next::Done, "{typed}");
        }
        assert_eq!(look("Fix the cart", &format!("> Fix the cart\n\n{asks}")), Next::Done);
    }
}
