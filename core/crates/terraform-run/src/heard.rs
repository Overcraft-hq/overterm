//! What terraform says, taken from the thread that reads it.

use std::collections::VecDeque;
use std::future::poll_fn;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Poll, Waker};

use overterm_terraform::diagnostic::{Diagnostic, Own, Severity};
use overterm_terraform::hidden::Hidden;
use overterm_terraform::lock::Lock;
use overterm_terraform::stream::{Counts, Lines, Message, Tally, TestMessage};

use crate::turns::Place;

/// Of a longer line nothing is kept, as [`Lines`] has it.
const LONGEST_LINE: usize = 1 << 20;
/// So many bytes of lines wait for somebody to ask for them.
const WAITING: usize = 16 << 20;
/// So many errors are kept for the end, and so many warnings.
const DIAGNOSTICS: usize = 100;
/// So many addresses of what tests left, and so many of their files.
const LEFT: usize = 2_000;

/// What it has said since it was last asked.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Heard {
    pub messages: Vec<Message>,
    /// Older ones that are gone: nobody asked for a long time.
    pub missed: usize,
}

/// What is kept of all that a run said, for its end.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Told {
    /// The first of its errors and of its warnings, as they came.
    pub diagnostics: Vec<Diagnostic>,
    /// How many more there were.
    pub more: usize,
    /// Who has the state's lock, where that is in the way.
    pub lock: Option<Lock>,
    pub counts: Option<Counts>,
    pub tests: Option<Tally>,
    /// What tests made and didn't take away, by address: it is there and nobody's state
    /// has it.
    pub left: Vec<String>,
    /// Test files that were begun and not ended. What they made may still be there.
    pub unfinished: Vec<String>,
    /// It has warned that a provider is another than the lock file has
    /// (`dev_overrides`).
    pub has_overrides: bool,
    /// What it has said of the state that it couldn't save: the state isn't where it
    /// belongs, no file could be made for it, nor could it be printed.
    pub(crate) is_unsaved: bool,
    pub(crate) is_in_no_file: bool,
    pub(crate) is_lost: bool,
    /// Why it has failed. That it couldn't save the state right after an interrupt is no
    /// reason: it tries again.
    pub(crate) has_said_why: bool,
    /// It has said anything at all.
    pub(crate) has_begun: bool,
    /// Something is missing from what it said: a line without its end or broken in the
    /// middle, as on a full disk.
    pub(crate) is_cut: bool,
    /// So many lines were held back, whole or in part ([`Ears::holding_back`]).
    pub held_back: usize,
}

impl Told {
    pub fn errors(&self) -> impl Iterator<Item = &Diagnostic> {
        self.diagnostics.iter().filter(|it| it.severity == Severity::Error)
    }

    /// Whether nothing else went wrong but that the lock wasn't released: whatever fails
    /// before that has an error of its own.
    pub(crate) fn is_only_locked(&self) -> bool {
        let is_all = !self.is_cut && self.more == 0;
        is_all && self.errors().map(|it| it.own).eq([Some(Own::NotReleased)])
    }

    /// Whether the folder isn't set up.
    pub fn asks_for_init(&self) -> bool {
        self.diagnostics.iter().any(Diagnostic::asks_for_init)
    }

    fn hear(&mut self, message: &Message) {
        match message {
            Message::Summary(counts) => self.counts = Some(counts.clone()),
            Message::Test(TestMessage::Summary(tally)) => self.tests = Some(tally.clone()),
            Message::Test(TestMessage::File { path, progress, .. }) => {
                self.unfinished.retain(|begun| begun != path);
                if progress != "complete" && self.unfinished.len() < LEFT {
                    self.unfinished.push(path.clone());
                }
            }
            Message::Test(TestMessage::Left(resources)) => {
                let room = LEFT.saturating_sub(self.left.len());
                self.left.extend(resources.iter().take(room).cloned());
            }
            Message::Diagnostic(diagnostic)
            | Message::Test(TestMessage::Diagnostic { diagnostic, .. }) => {
                if self.lock.is_none() {
                    self.lock = Lock::of(diagnostic);
                }
                let own = diagnostic.own;
                self.has_overrides |= own == Some(Own::Overrides);
                self.is_unsaved |= own.is_some_and(Own::is_unsaved);
                self.is_in_no_file |= own == Some(Own::NotInAFile);
                self.is_lost |= own == Some(Own::Lost);
                self.has_said_why |=
                    diagnostic.severity == Severity::Error && own != Some(Own::NotSavedAtOnce);
                let of_its_kind =
                    self.diagnostics.iter().filter(|it| it.severity == diagnostic.severity);
                match of_its_kind.count() < DIAGNOSTICS {
                    true => self.diagnostics.push(diagnostic.clone()),
                    false => self.more += 1,
                }
            }
            _ => {}
        }
    }
}

/// What was said and not yet asked for.
#[derive(Clone, Default)]
pub(crate) struct Board(Arc<Mutex<Notes>>);

#[derive(Default)]
struct Notes {
    /// Each with the length of its line.
    messages: VecDeque<(usize, Message)>,
    bytes: usize,
    missed: usize,
    told: Told,
    is_over: bool,
    waker: Option<Waker>,
}

impl Board {
    fn notes(&self) -> MutexGuard<'_, Notes> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Waits for something to be said; `None` once all of it was asked for and nothing
    /// more will come.
    pub(crate) async fn next(&self) -> Option<Heard> {
        poll_fn(|context| {
            let mut notes = self.notes();
            if !notes.messages.is_empty() {
                notes.bytes = 0;
                let messages = std::mem::take(&mut notes.messages);
                let messages = messages.into_iter().map(|(_, message)| message).collect();
                let missed = std::mem::take(&mut notes.missed);
                return Poll::Ready(Some(Heard { messages, missed }));
            }
            if notes.is_over {
                return Poll::Ready(None);
            }
            notes.waker = Some(context.waker().clone());
            Poll::Pending
        })
        .await
    }

    /// The test files that aren't done and what they left, as far as it is known.
    /// `None` once the run is over.
    pub(crate) fn left(&self) -> Option<(Vec<String>, Vec<String>)> {
        let notes = self.notes();
        let Told { unfinished, left, .. } = &notes.told;
        (!notes.is_over).then(|| (unfinished.clone(), left.clone()))
    }

    pub(crate) fn held_back(&self) -> usize {
        self.notes().told.held_back
    }

    /// After the end.
    /// What it has told so far, which stays there.
    pub(crate) fn so_far<T>(&self, look: impl FnOnce(&Told) -> T) -> T {
        look(&self.notes().told)
    }

    pub(crate) fn told(&self) -> Told {
        std::mem::take(&mut self.notes().told)
    }
}

/// On the run's own thread, and gone when the run is over, whoever waits for it.
pub(crate) struct Ears {
    board: Board,
    lines: Lines,
    /// The beginning of a line whose end hasn't come.
    rest: Vec<u8>,
    /// How many bytes of it are gone already, where it is too long.
    dropped: usize,
    /// The state is free again when terraform is gone, and not before.
    place: Option<Place>,
    /// Nobody knows any more which values are secret.
    holds_back: bool,
}

impl Ears {
    pub(crate) fn new(board: &Board, hidden: &Hidden, place: Place) -> Self {
        let lines = Lines::new(hidden);
        let (board, rest) = (board.clone(), Vec::new());
        Self { board, lines, rest, dropped: 0, place: Some(place), holds_back: false }
    }

    /// The same for a run whose plan is gone, and with it what is marked as sensitive:
    /// what may have a value in it isn't passed on ([`Message::held_back`]).
    pub(crate) fn holding_back(board: &Board, place: Place) -> Self {
        let mut ears = Self::new(board, &Hidden::default(), place);
        ears.holds_back = true;
        ears
    }

    pub(crate) fn hear(&mut self, bytes: &[u8]) {
        self.board.notes().told.has_begun |= !bytes.is_empty();
        let mut said = Vec::new();
        let mut pieces = bytes.split(|byte| *byte == b'\n');
        let last = pieces.next_back().unwrap_or_default();
        for piece in pieces {
            self.add(piece);
            said.extend(self.line());
        }
        self.add(last);
        self.post(said);
    }

    fn add(&mut self, piece: &[u8]) {
        if self.dropped > 0 || self.rest.len() + piece.len() > LONGEST_LINE {
            self.dropped += self.rest.len() + piece.len();
            self.rest = Vec::new();
        } else {
            self.rest.extend_from_slice(piece);
        }
    }

    /// The line that has come to its end.
    fn line(&mut self) -> Option<(usize, Message)> {
        let dropped = std::mem::take(&mut self.dropped);
        let line = std::mem::take(&mut self.rest);
        if dropped > 0 {
            return Some((0, Message::Unread(dropped)));
        }
        let is_empty = line.trim_ascii().is_empty();
        (!is_empty).then(|| {
            let message = self.lines.read(&line);
            // No longer line than is read, and none of JSON's.
            if matches!(message, Message::Unread(_)) {
                self.board.notes().told.is_cut = true;
            }
            (line.len(), message)
        })
    }

    fn post(&self, said: Vec<(usize, Message)>) {
        if said.is_empty() {
            return;
        }
        let mut notes = self.board.notes();
        for (bytes, message) in said {
            let message = match self.holds_back {
                true => {
                    let (shown, is_whole) = message.held_back();
                    notes.told.held_back += usize::from(!is_whole);
                    shown
                }
                false => Some(message),
            };
            let Some(message) = message else { continue };
            notes.told.hear(&message);
            notes.bytes += bytes;
            notes.messages.push_back((bytes, message));
        }
        while notes.bytes > WAITING
            && let Some((bytes, _)) = notes.messages.pop_front()
        {
            notes.bytes -= bytes;
            notes.missed += 1;
        }
        let waker = notes.waker.take();
        drop(notes);
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

impl Ears {
    /// The end, for who has something to do before the state is free: that is once what this
    /// returns is dropped.
    pub(crate) fn end(mut self) -> Option<Place> {
        self.place.take()
    }
}

impl Drop for Ears {
    fn drop(&mut self) {
        // One without an end: terraform was killed in the middle of it, or the disk was
        // full.
        if !self.rest.is_empty() {
            self.board.notes().told.is_cut = true;
        }
        let last = self.line();
        self.post(last.into_iter().collect());
        // Whoever hears of the end finds the state free.
        self.place = None;
        let mut notes = self.board.notes();
        notes.is_over = true;
        let waker = notes.waker.take();
        drop(notes);
        if let Some(waker) = waker {
            waker.wake();
        }
    }
}

#[cfg(test)]
mod tests {
    use futures::executor::block_on;

    use super::*;
    use crate::turns::{Does, Shared, Turns, Who};

    fn ears() -> (Board, Ears) {
        let who = Who { does: Does::Plan, folder: "acme".into() };
        let place = Turns::default().line_up(vec![Shared::Folder("acme".into())], who);
        let board = Board::default();
        let ears = Ears::new(&board, &Hidden::default(), place);
        (board, ears)
    }

    fn said(heard: &Heard) -> Vec<String> {
        heard.messages.iter().map(|message| message.said().into_owned()).collect()
    }

    fn diagnostic(severity: &str, summary: &str) -> String {
        format!(
            "{{\"type\":\"diagnostic\",\"diagnostic\":{{\"severity\":\"{severity}\",\
             \"summary\":\"{summary}\",\"detail\":\"\"}}}}\n"
        )
    }

    #[test]
    fn a_line_is_heard_whole_however_it_comes() {
        let line = r#"{"type":"refresh_start","hook":{"resource":{"addr":"acme_disk.é"}}}"#;
        let text = format!("{line}\r\n\n  \n{line}\nlast");
        for size in [1, 2, 7, 1000] {
            let (board, mut ears) = ears();
            text.as_bytes().chunks(size).for_each(|bytes| ears.hear(bytes));
            let heard = block_on(board.next()).unwrap();
            let line = "acme_disk.é: refreshing state…";
            assert_eq!(said(&heard), [line, line], "{size}");
            drop(ears);
            assert_eq!(said(&block_on(board.next()).unwrap()), ["last"]);
            assert_eq!(block_on(board.next()), None);
            assert_eq!(block_on(board.next()), None);
        }
    }

    #[test]
    fn a_line_without_an_end_takes_no_memory() {
        let (board, mut ears) = ears();
        for _ in 0..40 {
            ears.hear(&[b'x'; 64 << 10]);
            assert!(ears.rest.capacity() <= 2 * LONGEST_LINE);
        }
        ears.hear(b"yz\nnext\n");
        let heard = block_on(board.next()).unwrap();
        assert_eq!(heard.messages[0], Message::Unread(40 * (64 << 10) + 2));
        assert_eq!(heard.messages[1], Message::Raw("next".to_owned()));
    }

    #[test]
    fn what_nobody_asks_for_is_missed_but_the_errors() {
        let (board, mut ears) = ears();
        ears.hear(diagnostic("error", "No such bucket").as_bytes());
        let long = format!("{{\"type\":\"a\",\"b\":\"{}\"}}\n", "x".repeat(LONGEST_LINE / 2));
        let count = 2 * WAITING / long.len();
        for _ in 0..count {
            ears.hear(long.as_bytes());
        }
        let heard = block_on(board.next()).unwrap();
        assert_eq!(heard.messages.len() + heard.missed, count + 1);
        assert!(heard.messages.len() * long.len() <= WAITING + long.len());
        drop(ears);
        let told = board.told();
        assert_eq!(told.errors().next().unwrap().summary, "No such bucket");
    }

    #[test]
    fn so_many_warnings_leave_room_for_an_error() {
        let (board, mut ears) = ears();
        for _ in 0..DIAGNOSTICS + 5 {
            ears.hear(diagnostic("warning", "Deprecated").as_bytes());
        }
        ears.hear(diagnostic("error", "No such bucket").as_bytes());
        drop(ears);
        let told = board.told();
        assert_eq!((told.errors().count(), told.diagnostics.len()), (1, DIAGNOSTICS + 1));
        assert_eq!(told.more, 5);
    }
}
