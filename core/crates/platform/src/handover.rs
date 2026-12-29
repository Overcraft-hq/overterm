//! What a second start of the app was given, a link or a file, handed to the app that
//! already runs. Linux and Windows start a program anew for each; macOS brings them to the
//! one that runs, so nothing here is used there.
//!
//! **Who is first** is who holds a lock on a file in [`Folder::Runtime`]: the system lets go
//! of it with the process, so nothing that a crash left can be taken for an app. Whoever
//! holds it listens, on Linux on a socket in that folder, on Windows on a named pipe. The
//! names are the app's own: a preview and the final app never meet.
//!
//! **What comes over** is one text with its length before it, [`MOST`] bytes at most, within
//! [`TURN`], and only from this user. The first reads it as untrusted text and says whether
//! it takes it. Nothing else is asked or told: no command, no environment, no folder.
//!
//! **It lands once.** The first says that it takes it, the second that it leaves it to the
//! first, and only then is it done. One that gives up before has said nothing, and is the
//! app itself. So the first waits for that word for as long as the second may say it: one
//! that has said it is gone, and nobody else would do it.

#[cfg_attr(unix, path = "handover/unix.rs")]
#[cfg_attr(windows, path = "handover/windows.rs")]
mod system;

use std::fs::{File, TryLockError};
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use crate::{Folder, Platform};
use system::{Line, Listener, Stop};

/// The longest text. Windows' longest path has as many letters.
pub const MOST: usize = 32 << 10;
/// How long a second start tries before it is an app itself.
const PATIENCE: Duration = Duration::from_secs(3);
/// How long the first listens to one: less, so that one that says nothing keeps no other
/// from being heard.
const TURN: Duration = Duration::from_secs(1);

const REFUSED: u8 = 0;
const TAKEN: u8 = 1;
/// The second's word that it does nothing itself.
const YOURS: u8 = 2;

/// Where the starts of one app find each other.
#[derive(Clone, Debug)]
pub struct Place {
    lock: PathBuf,
    address: system::Address,
}

/// What a start is.
pub enum Start {
    /// The app that runs has it: there is nothing left to do.
    Handed,
    /// The app. It takes what others are given until the door is dropped.
    App(Door),
    /// The app, and no other start will find it: why.
    Alone(io::Error),
}

/// Open while it is there.
#[must_use]
pub struct Door {
    _ringer: system::Ringer,
}

impl Place {
    /// None in an isolated run, which nobody else may reach, and none on macOS.
    pub fn of(platform: &Platform) -> io::Result<Option<Self>> {
        if platform.is_isolated() || cfg!(target_os = "macos") {
            return Ok(None);
        }
        let folder = platform.folders().make(Folder::Runtime)?;
        Ok(Some(Self::under(&folder, &system::name(platform.app())?)))
    }

    /// A test's own: `name`, which has 25 bytes at most, is the pipe's on Windows and only
    /// the files' in `folder` elsewhere.
    pub fn under(folder: &Path, name: &str) -> Self {
        Self { lock: folder.join(format!("{name}.lock")), address: system::address(folder, name) }
    }

    /// Hands `word` to the app that runs, else is the app. `read` makes of a text what it
    /// stands for, or refuses it; `take` gets each in turn. Both are called on a thread of
    /// the door's.
    ///
    /// Of two that start at once one has the lock, and the other waits until that listens.
    /// Where nobody answers in time it is an app, too, and takes over once the first is
    /// gone.
    pub fn start<T: 'static>(
        &self,
        word: Option<&str>,
        read: impl Fn(&str) -> Option<T> + Send + 'static,
        take: impl Fn(T) + Send + 'static,
    ) -> Start {
        self.start_within(PATIENCE, word, read, take)
    }

    fn start_within<T: 'static>(
        &self,
        patience: Duration,
        word: Option<&str>,
        read: impl Fn(&str) -> Option<T> + Send + 'static,
        take: impl Fn(T) + Send + 'static,
    ) -> Start {
        let lock = match File::options().create(true).write(true).truncate(false).open(&self.lock) {
            Ok(lock) => lock,
            Err(error) => return Start::Alone(error),
        };
        let deadline = Instant::now() + patience;
        let is_first = loop {
            match lock.try_lock() {
                Ok(()) => break true,
                Err(TryLockError::WouldBlock) => {}
                Err(TryLockError::Error(error)) => return Start::Alone(error),
            }
            let Some(word) = word.filter(|it| (1..=MOST).contains(&it.len())) else { break false };
            match system::connect(&self.address).and_then(|line| hand(line, word, deadline)) {
                Ok(true) => return Start::Handed,
                Ok(false) => break false,
                Err(_) if Instant::now() >= deadline => break false,
                // It doesn't listen yet, has another at the door, or is about to go.
                Err(_) => std::thread::sleep(Duration::from_millis(10)),
            }
        };
        self.open(lock, is_first, read, take).unwrap_or_else(Start::Alone)
    }

    fn open<T: 'static>(
        &self,
        lock: File,
        is_first: bool,
        read: impl Fn(&str) -> Option<T> + Send + 'static,
        take: impl Fn(T) + Send + 'static,
    ) -> io::Result<Start> {
        let (ringer, stop) = system::bell()?;
        let address = self.address.clone();
        // At once where it can be, so that why it can't is told.
        let listens = is_first.then(|| Listener::open(&address)).transpose()?;
        std::thread::Builder::new().name("handover".into()).spawn(move || {
            let listener = match listens {
                Some(listener) => Ok(listener),
                // Ends with the first one's process. If it can't be had then, the next start
                // is an app itself.
                None => lock.lock().and_then(|()| Listener::open(&address)),
            };
            let Ok(mut listener) = listener else { return };
            while let Some(line) = listener.next(&stop) {
                if let Ok(Some(it)) = line.and_then(|line| hear(line, &read, &stop)) {
                    take(it);
                }
            }
            // Not before nobody listens.
            drop(listener);
            drop(lock);
        })?;
        Ok(Start::App(Door { _ringer: ringer }))
    }
}

/// Whether the first took it. After an error it didn't.
fn hand(mut line: Line, word: &str, deadline: Instant) -> io::Result<bool> {
    let mut message = (word.len() as u32).to_le_bytes().to_vec();
    message.extend(word.as_bytes());
    line.write(&message, deadline)?;
    let mut answer = [REFUSED];
    line.read(&mut answer, deadline)?;
    if answer != [TAKEN] {
        return Ok(false);
    }
    line.write(&[YOURS], deadline)?;
    Ok(true)
}

/// What the other start leaves to this one.
fn hear<T>(
    mut line: Line,
    read: &impl Fn(&str) -> Option<T>,
    stop: &Stop,
) -> io::Result<Option<T>> {
    let deadline = Instant::now() + TURN;
    let mut size = [0; 4];
    line.read(&mut size, deadline)?;
    let size = u32::from_le_bytes(size) as usize;
    let mut text = Vec::new();
    if size <= MOST {
        text.resize(size, 0);
        line.read(&mut text, deadline)?;
    }
    let it = std::str::from_utf8(&text).ok().filter(|it| !it.is_empty()).and_then(read);
    // An app that is about to end takes nothing: the other finds the lock free soon.
    if stop.is_rung() {
        return Ok(None);
    }
    line.write(&[if it.is_some() { TAKEN } else { REFUSED }], deadline)?;
    // Its answer; or its going, so that it isn't cut off before it has read ours. A computer
    // that is busy may have used up the turn by now, and the answer still counts.
    let mut answer = [REFUSED];
    line.read(&mut answer, Instant::now() + PATIENCE)?;
    Ok(it.filter(|_| answer == [YOURS]))
}

/// What is left until `deadline`, or that it is over.
fn left(deadline: Instant) -> io::Result<Duration> {
    let left = deadline.saturating_duration_since(Instant::now());
    if left.is_zero() { Err(io::ErrorKind::TimedOut.into()) } else { Ok(left) }
}

#[cfg(test)]
mod tests;
