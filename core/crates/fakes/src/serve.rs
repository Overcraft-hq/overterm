//! A fake serving: connections taken on a thread of its own, each one served
//! on another, until it is dropped.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};

use crate::place::{Bound, Connection, Place};

/// A fake that answers until it is dropped. Dropped, it takes no more
/// connections, and its socket is gone; one being served goes on until its
/// client closes it.
pub struct Server {
    place: Place,
    stopped: Arc<AtomicBool>,
    accepting: Option<JoinHandle<()>>,
}

impl Server {
    /// Serves `bound`, each connection by `serve` on a thread of its own.
    pub fn start(bound: Bound, serve: impl Fn(Connection) + Send + Sync + 'static) -> Server {
        let Bound { place, listener } = bound;
        let stopped = Arc::new(AtomicBool::new(false));
        let serve = Arc::new(serve);
        let accepting = {
            let stopped = stopped.clone();
            thread::spawn(move || {
                loop {
                    let connection = listener.accept();
                    if stopped.load(Ordering::SeqCst) {
                        break;
                    }
                    let Ok(connection) = connection else { continue };
                    let serve = serve.clone();
                    thread::spawn(move || serve(connection));
                }
            })
        };
        Server { place, stopped, accepting: Some(accepting) }
    }

    /// Where it answers.
    pub fn place(&self) -> &Place {
        &self.place
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stopped.store(true, Ordering::SeqCst);
        // The thread waits in accept: a connection of our own wakes it, and it
        // sees it is stopped.
        let _ = self.place.connect();
        if let Some(accepting) = self.accepting.take() {
            let _ = accepting.join();
        }
        if let Place::Socket(path) = &self.place {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// What a fake was asked, in order, for the test to read back. Clones are the
/// same log.
pub struct Log<T>(Arc<Mutex<Vec<T>>>);

impl<T> Log<T> {
    pub fn new() -> Self {
        Log(Arc::default())
    }

    pub fn push(&self, entry: T) {
        self.lock().push(entry);
    }

    /// How many so far.
    pub fn len(&self) -> usize {
        self.lock().len()
    }

    pub fn is_empty(&self) -> bool {
        self.lock().is_empty()
    }

    // A test that failed while holding it leaves what was logged readable.
    fn lock(&self) -> MutexGuard<'_, Vec<T>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

impl<T: Clone> Log<T> {
    /// Every entry so far.
    pub fn all(&self) -> Vec<T> {
        self.lock().clone()
    }
}

impl<T> Clone for Log<T> {
    fn clone(&self) -> Self {
        Log(self.0.clone())
    }
}

impl<T> Default for Log<T> {
    fn default() -> Self {
        Log::new()
    }
}
