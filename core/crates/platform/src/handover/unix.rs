use std::io::{self, Read, Write};
use std::os::fd::{AsFd, OwnedFd};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rustix::event::{PollFd, PollFlags, Timespec, poll};
use rustix::io::Errno;

use super::left;
use crate::folders::App;

pub(super) type Address = PathBuf;

/// The folder is the app's already.
pub(super) fn name(_: App) -> io::Result<String> {
    Ok("link".to_owned())
}

pub(super) fn address(folder: &Path, name: &str) -> Address {
    folder.join(format!("{name}.sock"))
}

/// A pipe nothing is written to: it ends as this end of it goes.
pub(super) struct Ringer(#[expect(dead_code, reason = "it is there to be closed")] OwnedFd);
pub(super) struct Stop(OwnedFd);

pub(super) fn bell() -> io::Result<(Ringer, Stop)> {
    let (theirs, ours) = io::pipe()?;
    Ok((Ringer(ours.into()), Stop(theirs.into())))
}

impl Stop {
    pub(super) fn is_rung(&self) -> bool {
        let mut look = [PollFd::new(&self.0, PollFlags::IN)];
        poll(&mut look, Some(&Timespec::default())).is_ok_and(|many| many > 0)
    }
}

/// Whoever has the lock.
pub(super) struct Listener(UnixListener);

impl Listener {
    pub(super) fn open(address: &Address) -> io::Result<Self> {
        // One that a crash left: nobody listens there, for the lock is ours.
        match std::fs::remove_file(address) {
            Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(error),
            _ => {}
        }
        let listener = UnixListener::bind(address)?;
        // Who came may be gone again when it is asked for.
        listener.set_nonblocking(true)?;
        Ok(Self(listener))
    }

    /// The next one's line, or why it has none; nothing once `stop` is rung.
    pub(super) fn next(&mut self, stop: &Stop) -> Option<io::Result<Line>> {
        let flags = PollFlags::IN;
        let mut look = [PollFd::new(&stop.0, flags), PollFd::new(&self.0, flags)];
        match poll(&mut look, None) {
            Ok(_) | Err(Errno::INTR) => {}
            Err(_) => return None,
        }
        if !look[0].revents().is_empty() {
            return None;
        }
        let came = self.0.accept();
        if came.as_ref().is_err_and(|it| it.kind() != io::ErrorKind::WouldBlock) {
            // No descriptors left, maybe: not asked again at once.
            std::thread::sleep(Duration::from_millis(50));
        }
        Some(came.and_then(|(stream, _)| Line::of(stream)))
    }
}

pub(super) struct Line(UnixStream);

pub(super) fn connect(address: &Address) -> io::Result<Line> {
    Line::of(UnixStream::connect(address)?)
}

impl Line {
    /// Only with this user, whatever the folder's rights are.
    fn of(stream: UnixStream) -> io::Result<Self> {
        if user_of(&stream)? != rustix::process::getuid().as_raw() {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        stream.set_nonblocking(false)?;
        Ok(Self(stream))
    }

    /// All of `into`, or an error.
    pub(super) fn read(&mut self, into: &mut [u8], deadline: Instant) -> io::Result<()> {
        let mut at = 0;
        while at < into.len() {
            // Not by a timeout of the socket's: a Mac sets none any more once the other end
            // is closed, and what it said before it went would be lost.
            let limit = Timespec::try_from(left(deadline)?).unwrap_or_default();
            match poll(&mut [PollFd::new(&self.0, PollFlags::IN)], Some(&limit)) {
                Ok(0) => return Err(io::ErrorKind::TimedOut.into()),
                Ok(_) => {}
                Err(Errno::INTR) => continue,
                Err(error) => return Err(error.into()),
            }
            match self.0.read(&mut into[at..]) {
                Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
                Ok(count) => at += count,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    /// All of `bytes`, or an error.
    pub(super) fn write(&mut self, mut bytes: &[u8], deadline: Instant) -> io::Result<()> {
        while !bytes.is_empty() {
            self.0.set_write_timeout(Some(left(deadline)?))?;
            match self.0.write(bytes) {
                Ok(count) => bytes = &bytes[count..],
                Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }
}

/// Who made the other end, by the system's word (`SO_PEERCRED`).
#[cfg(target_os = "linux")]
fn user_of(stream: &UnixStream) -> io::Result<u32> {
    Ok(rustix::net::sockopt::socket_peercred(stream.as_fd())?.uid.as_raw())
}

/// The same for the tests on a Mac, where the app has no use for it.
#[cfg(not(target_os = "linux"))]
#[allow(unsafe_code, reason = "getpeereid has no safe wrapper")]
fn user_of(stream: &UnixStream) -> io::Result<u32> {
    use std::os::fd::AsRawFd;
    let (mut user, mut group) = (0, 0);
    let socket = stream.as_fd().as_raw_fd();
    // SAFETY: the socket is open, and both are there to be written to.
    match unsafe { libc::getpeereid(socket, &raw mut user, &raw mut group) } {
        0 => Ok(user),
        _ => Err(io::Error::last_os_error()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_said_before_the_other_went_is_read() {
        let (ours, mut theirs) = UnixStream::pair().unwrap();
        theirs.write_all(b"yes").unwrap();
        drop(theirs);
        let (mut line, soon) = (Line::of(ours).unwrap(), Instant::now() + Duration::from_secs(20));
        let mut said = [0; 3];
        line.read(&mut said, soon).unwrap();
        assert_eq!(&said, b"yes");
        assert!(line.read(&mut said, soon).is_err(), "and there is no more");
    }

    #[test]
    fn one_that_says_nothing_is_waited_for_only_so_long() {
        let (ours, _theirs) = UnixStream::pair().unwrap();
        let mut line = Line::of(ours).unwrap();
        let error = line.read(&mut [0], Instant::now() + Duration::from_millis(30)).unwrap_err();
        assert_eq!(error.kind(), io::ErrorKind::TimedOut);
    }
}
