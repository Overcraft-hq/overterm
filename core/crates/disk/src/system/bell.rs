//! What a thread waits at for a time, until somebody rings. On macOS the
//! system rings too, when a disk gets full.

#[cfg(not(target_os = "macos"))]
pub use self::plain::Bell;
#[cfg(target_os = "macos")]
pub use self::with_notice::Bell;

#[cfg(not(target_os = "macos"))]
mod plain {
    use std::sync::{Condvar, Mutex, PoisonError};
    use std::time::Duration;

    #[derive(Debug, Default)]
    pub struct Bell {
        has_rung: Mutex<bool>,
        rings: Condvar,
    }

    impl Bell {
        pub fn new(_listens: bool) -> Self {
            Self::default()
        }

        pub fn ring(&self) {
            *self.has_rung.lock().unwrap_or_else(PoisonError::into_inner) = true;
            self.rings.notify_all();
        }

        /// Until it rings, or has rung since the last wait, `longest` at most.
        pub fn wait(&self, longest: Duration) {
            let has_rung = self.has_rung.lock().unwrap_or_else(PoisonError::into_inner);
            let waited = self.rings.wait_timeout_while(has_rung, longest, |has_rung| !*has_rung);
            *waited.unwrap_or_else(PoisonError::into_inner).0 = false;
        }
    }
}

#[cfg(target_os = "macos")]
mod with_notice {
    #![allow(unsafe_code, reason = "notify.h is C's")]

    use std::ffi::{CStr, c_char, c_int};
    use std::io::{PipeReader, PipeWriter, Read, Write};
    use std::os::fd::{AsFd, BorrowedFd};
    use std::thread;
    use std::time::Duration;

    use rustix::event::{PollFd, PollFlags, Timespec, poll};
    use rustix::fs::{OFlags, fcntl_setfl};

    unsafe extern "C" {
        fn notify_register_file_descriptor(
            name: *const c_char,
            fd: *mut c_int,
            flags: c_int,
            token: *mut c_int,
        ) -> u32;
        fn notify_cancel(token: c_int) -> u32;
    }

    /// What macOS says to all when a disk gets full.
    const LOW: &CStr = c"com.apple.system.lowdiskspace";

    /// The system writes to `fd` whenever it says so.
    #[derive(Debug)]
    struct Notice {
        fd: c_int,
        token: c_int,
    }

    impl Notice {
        fn new() -> Option<Self> {
            let (mut fd, mut token) = (-1, -1);
            // SAFETY: a string that ends with its zero, and two numbers to
            // write to, for the length of the call.
            let status = unsafe {
                notify_register_file_descriptor(LOW.as_ptr(), &raw mut fd, 0, &raw mut token)
            };
            (status == 0 && fd >= 0).then_some(Self { fd, token })
        }

        fn fd(&self) -> BorrowedFd<'_> {
            // SAFETY: the system keeps it open until the token is given back,
            // which only `drop` does.
            unsafe { BorrowedFd::borrow_raw(self.fd) }
        }
    }

    impl Drop for Notice {
        fn drop(&mut self) {
            // SAFETY: it is this one's own token, given back once. It closes
            // the descriptor.
            unsafe { notify_cancel(self.token) };
        }
    }

    #[derive(Debug)]
    pub struct Bell {
        /// `None`: there was no descriptor to be had, and nobody can ring.
        pipe: Option<(PipeReader, PipeWriter)>,
        notice: Option<Notice>,
    }

    impl Bell {
        /// `listens`: to the system too.
        pub fn new(listens: bool) -> Self {
            let pipe = std::io::pipe().ok().filter(|(reader, writer)| {
                let ends = [reader.as_fd(), writer.as_fd()];
                ends.iter().all(|end| fcntl_setfl(end, OFlags::NONBLOCK).is_ok())
            });
            Self { pipe, notice: listens.then(Notice::new).flatten() }
        }

        pub fn ring(&self) {
            // Full, it has been rung.
            let _ = self.pipe.as_ref().map(|(_, writer)| (&mut &*writer).write(&[1]));
        }

        /// Until it rings, or has rung since the last wait, `longest` at most.
        pub fn wait(&self, longest: Duration) {
            let Some((reader, _)) = &self.pipe else {
                thread::sleep(longest);
                return;
            };
            let mut fds = vec![PollFd::new(reader, PollFlags::IN)];
            let notice = self.notice.as_ref().map(Notice::fd);
            fds.extend(notice.as_ref().map(|notice| PollFd::new(notice, PollFlags::IN)));
            let longest = Timespec::try_from(longest).ok();
            if poll(&mut fds, longest.as_ref()).is_err() {
                // Interrupted: as good as a ring.
                return;
            }
            let has_notice = fds.get(1).is_some_and(|fd| fd.revents().contains(PollFlags::IN));
            let mut room = [0; 256];
            while (&mut &*reader).read(&mut room).is_ok_and(|read| read == room.len()) {}
            if let Some(notice) = notice.filter(|_| has_notice) {
                // There is something to read, so it doesn't wait.
                let _ = rustix::io::read(notice, &mut room);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::thread;
    use std::time::{Duration, Instant};

    use super::*;

    #[test]
    fn it_waits_for_a_ring_and_for_so_long_only() {
        for listens in [false, true] {
            let bell = Arc::new(Bell::new(listens));
            let start = Instant::now();
            bell.wait(Duration::from_millis(30));
            assert!(start.elapsed() >= Duration::from_millis(29));
            bell.ring();
            bell.ring();
            let long = Duration::from_secs(20);
            let start = Instant::now();
            bell.wait(long);
            let other = bell.clone();
            let ringer = thread::spawn(move || {
                thread::sleep(Duration::from_millis(20));
                other.ring();
            });
            bell.wait(long);
            assert!(start.elapsed() < long);
            assert!(start.elapsed() >= Duration::from_millis(19), "two rings are one");
            ringer.join().unwrap();
        }
    }
}
