use crate::frame::{Frame, Renderer};
use crate::{Error, Options, Output, Terminal};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

/// A terminal the thread that reads the pty and the interface's share.
/// Cloning gives another hand on the same one.
///
/// Output is parsed a little at a time, and whoever waits goes in between: a
/// frame, or anything asked of the terminal, mostly waits for a part of a
/// millisecond of parsing, however much there is to parse. One sequence is
/// never cut, so a costly one (a large image) is waited for whole.
#[derive(Clone)]
pub struct SharedTerminal {
    shared: Arc<Shared>,
}

struct Shared {
    /// Held by whoever is next. A plain lock goes to whom it likes, and a
    /// thread that lets go and takes it again at once mostly gets it: with
    /// this one the parser queues behind the interface.
    next: Mutex<()>,
    terminal: Mutex<Terminal>,
    renderer: Arc<Mutex<Renderer>>,
    /// How many wait for the terminal, so that the parser lets go only then.
    waiting: AtomicUsize,
    /// The escapes the parser takes in one go, from one `feed` to the next.
    escapes: AtomicUsize,
    fed: AtomicU64,
}

/// What the parser takes in one go should not take longer.
const TURN: Duration = Duration::from_micros(500);
/// Text is cheap; escape sequences are not all, and eight bytes can ask for
/// 65,535 characters. So a go is measured in both, and by how long one took.
const MOST_BYTES: usize = 8 << 10;
const MOST_ESCAPES: usize = 32;

/// Where to cut `bytes` so that no more than `escapes` begin before it.
fn cut(bytes: &[u8], escapes: usize) -> usize {
    let most = bytes.len().min(MOST_BYTES);
    let mut begin = bytes[..most].iter().enumerate().filter(|(_, byte)| **byte == 0x1b);
    // The next one's place, but never none at all.
    begin.nth(escapes).map_or(most, |(at, _)| at.max(1))
}

impl SharedTerminal {
    pub fn new(options: &Options) -> Result<Self, Error> {
        let terminal = Terminal::new(options)?;
        let renderer = terminal.renderer();
        let shared = Shared {
            next: Mutex::new(()),
            terminal: Mutex::new(terminal),
            renderer,
            waiting: AtomicUsize::new(0),
            escapes: AtomicUsize::new(MOST_ESCAPES),
            fed: AtomicU64::new(0),
        };
        Ok(Self { shared: Arc::new(shared) })
    }

    fn lock(&self) -> MutexGuard<'_, Terminal> {
        // A panic in `with` leaves the terminal as sound as any call does.
        self.shared.waiting.fetch_add(1, Ordering::Relaxed);
        let next = self.shared.next.lock().unwrap_or_else(PoisonError::into_inner);
        let terminal = self.shared.terminal.lock().unwrap_or_else(PoisonError::into_inner);
        drop(next);
        self.shared.waiting.fetch_sub(1, Ordering::Relaxed);
        terminal
    }

    /// Parses output. From one thread, and not the interface's: it takes as
    /// long as the parsing does.
    pub fn feed(&self, bytes: &[u8]) -> Output {
        let shared = &*self.shared;
        let mut escapes = shared.escapes.load(Ordering::Relaxed);
        let mut output = Output::default();
        let mut terminal = self.lock();
        let mut rest = bytes;
        while !rest.is_empty() {
            let (now, later) = rest.split_at(cut(rest, escapes));
            rest = later;
            let start = Instant::now();
            terminal.feed(now);
            let took = start.elapsed();
            if took > TURN {
                escapes = (escapes / 4).max(1);
            } else if took < TURN / 4 {
                escapes = (escapes * 2).min(MOST_ESCAPES);
            }
            terminal.keep_up(now.len());
            if rest.is_empty() || shared.waiting.load(Ordering::Relaxed) > 0 {
                let said = terminal.take_output();
                output.replies.extend(said.replies);
                output.events.extend(said.events);
                if !rest.is_empty() {
                    drop(terminal);
                    terminal = self.lock();
                }
            }
        }
        shared.escapes.store(escapes, Ordering::Relaxed);
        shared.fed.fetch_add(1, Ordering::Relaxed);
        output
    }

    /// Another number than before when something was fed since.
    pub fn fed(&self) -> u64 {
        self.shared.fed.load(Ordering::Relaxed)
    }

    /// The viewport as it is now. The terminal is held only while what changed
    /// is copied; the rest is done beside the parser.
    pub fn frame(&self) -> Arc<Frame> {
        self.frame_with(|_| ()).0
    }

    /// The viewport, and what is asked of the terminal at that very moment:
    /// places in it are the frame's.
    pub fn frame_with<R>(&self, ask: impl FnOnce(&mut Terminal) -> R) -> (Arc<Frame>, R) {
        let mut terminal = self.lock();
        let mut renderer = self.shared.renderer.lock().unwrap_or_else(PoisonError::into_inner);
        // SAFETY: the terminal is locked.
        unsafe { renderer.capture(terminal.raw()) };
        let answer = ask(&mut terminal);
        drop(terminal);
        (renderer.frame(), answer)
    }

    /// Anything else, with the terminal to itself: keep it short.
    pub fn with<R>(&self, ask: impl FnOnce(&mut Terminal) -> R) -> R {
        ask(&mut self.lock())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_is_cut_before_an_escape_too_many() {
        assert_eq!(cut(b"text", 1), 4);
        assert_eq!(cut(b"a\x1b[mb\x1b[mc", 1), 5);
        assert_eq!(cut(b"\x1b\x1b\x1b", 1), 1);
        assert_eq!(cut(b"\x1b[m", 0), 1);
        assert_eq!(cut(&[b'a'; 20_000], 1), MOST_BYTES);
    }
}
