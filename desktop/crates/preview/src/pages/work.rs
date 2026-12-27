//! The document on a thread of its own, which is told what is wanted most and
//! does one thing after the other. What nobody wants any more isn't done.

use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use futures::channel::mpsc::UnboundedSender;
use gpui::RenderImage;
use overterm_pages::{Area, Document, Undone};
use overterm_reader::Cancel;

use super::words::Words;
use crate::bitmap::Bitmap;
use crate::surface::image;

/// Nobody wanted anything for so long: the program that reads it needn't be
/// there.
const REST: Duration = Duration::from_secs(60);

/// What isn't wanted any more is finished, if it takes no longer than this:
/// ending the program costs as much.
pub(crate) const PATIENCE: Duration = Duration::from_secs(1);

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Wish {
    Draw(Area),
    /// The words of a page.
    Read(usize),
}

pub(crate) enum Got {
    Drawn(Area, Arc<RenderImage>),
    Words(usize, Words),
    /// A sentence instead.
    Not(Wish, String),
}

pub(crate) struct Worker(Arc<Shared>);

#[derive(Default)]
struct Shared {
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    /// The first is wanted most.
    wishes: Vec<Wish>,
    doing: Option<(Wish, Instant, Cancel)>,
    is_over: bool,
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl Worker {
    /// `got` is told everything that comes of it.
    pub fn new(document: Document, got: UnboundedSender<Got>) -> Self {
        let shared = Arc::new(Shared::default());
        let own = Arc::clone(&shared);
        let work = move || work(document, &own, &got);
        // Without a thread nothing is ever drawn, as without any memory.
        let _ = std::thread::Builder::new().name("overterm-pages".to_owned()).spawn(work);
        Self(shared)
    }

    /// In place of all that was wanted. Whether something is still being done
    /// that nobody wants: to be asked again in a while.
    pub fn want(&self, mut wishes: Vec<Wish>) -> bool {
        let mut state = self.0.lock();
        let mut is_vain = false;
        if let Some((doing, since, cancel)) = &state.doing
            && !cancel.is_cancelled()
        {
            match wishes.iter().position(|wish| wish == doing) {
                Some(at) => drop(wishes.remove(at)),
                None if wishes.is_empty() => {}
                None if since.elapsed() >= PATIENCE => cancel.cancel(),
                None => is_vain = true,
            }
        }
        state.wishes = wishes;
        self.0.changed.notify_all();
        is_vain
    }

    /// Nothing is wanted, and nothing done.
    #[cfg(any(test, feature = "diagnose"))]
    pub fn is_idle(&self) -> bool {
        let state = self.0.lock();
        state.wishes.is_empty() && state.doing.is_none()
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let mut state = self.0.lock();
        state.is_over = true;
        if let Some((_, _, cancel)) = &state.doing {
            cancel.cancel();
        }
        self.0.changed.notify_all();
    }
}

fn work(mut document: Document, shared: &Shared, got: &UnboundedSender<Got>) {
    while let Some((wish, cancel)) = next(&mut document, shared) {
        let done = match wish {
            Wish::Draw(area) => document.draw(&area, &cancel).map(|picture| {
                let (width, height) = (picture.width, picture.height);
                match image(Bitmap { width, height, bgra: picture.bgra }) {
                    Some(picture) => Got::Drawn(area, picture),
                    // Said, or it would be asked for again and again.
                    None => Got::Not(wish, "This page can't be shown.".to_owned()),
                }
            }),
            Wish::Read(page) => {
                let read = document.read(page, &cancel);
                read.map(|letters| Got::Words(page, Words::of(letters)))
            }
        };
        let done = match done {
            Ok(done) => Some(done),
            Err(Undone::Stopped) => None,
            Err(Undone::Sentence(why)) => Some(Got::Not(wish, why)),
        };
        // Told first: who asks whether it is done has it then.
        if done.is_some_and(|done| got.unbounded_send(done).is_err()) {
            return;
        }
        shared.lock().doing = None;
    }
}

/// Waits for a wish; none once nobody looks at the document any more.
fn next(document: &mut Document, shared: &Shared) -> Option<(Wish, Cancel)> {
    let mut state = shared.lock();
    let mut is_resting = false;
    loop {
        if state.is_over {
            return None;
        }
        if !state.wishes.is_empty() {
            let wish = state.wishes.remove(0);
            let cancel = Cancel::new();
            state.doing = Some((wish, Instant::now(), cancel.clone()));
            return Some((wish, cancel));
        }
        if is_resting {
            state = shared.changed.wait(state).unwrap_or_else(PoisonError::into_inner);
            continue;
        }
        let waited = shared.changed.wait_timeout(state, REST);
        let (again, time) = waited.unwrap_or_else(PoisonError::into_inner);
        state = again;
        if time.timed_out() && state.wishes.is_empty() {
            document.rest();
            is_resting = true;
        }
    }
}
