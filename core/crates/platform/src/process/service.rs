use std::collections::HashMap;
use std::fmt;
use std::hash::Hash;
use std::io::Read;
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use super::cancel::Wake;
use super::run::{Keep, Kept};
use super::{Cancel, Child, Command, Exit, ProcessError, Processes, Stream};

/// How much of what a service says is kept: it lives as long as the app, and
/// ssh adds a line for every refused connection.
const KEPT: usize = 16 << 10;

/// What says a service is ready.
pub enum Ready {
    /// A line on its stdout (`Starting to serve on …`).
    Line(Box<dyn Fn(&str) -> bool + Send>),
    /// A socket at this path that takes a connection.
    Socket(PathBuf),
    /// A TCP port that takes a connection (`ssh -L`'s local end, which ssh
    /// binds only once it is in).
    Tcp(SocketAddr),
}

impl Ready {
    pub fn line(says: impl Fn(&str) -> bool + Send + 'static) -> Self {
        Self::Line(Box::new(says))
    }
}

/// A program that is started once and used while it runs: a tunnel, a proxy,
/// a language server.
pub struct ServiceStart {
    pub command: Command,
    pub ready: Ready,
    /// How long it may take to be ready.
    pub timeout: Duration,
    /// Files it makes (its socket). Removed before it starts, since one left
    /// by a process that died is no use, and again when it is closed.
    pub removing: Vec<PathBuf>,
}

#[derive(Debug, thiserror::Error)]
pub enum ServiceError {
    #[error(transparent)]
    Process(#[from] ProcessError),
    #[error("it ended before it was ready ({exit}): {said}")]
    Ended {
        exit: Exit,
        /// The last of its stderr.
        said: String,
    },
    #[error("it was not ready in time: {said}")]
    NotReady { said: String },
}

/// One that is ready. Closed when dropped, and by
/// [`Processes::shutdown`].
pub struct Service {
    child: Child,
    stdout: Arc<Said>,
    stderr: Arc<Said>,
    removing: Vec<PathBuf>,
}

impl Service {
    /// Starts it and waits until it is ready. Blocks; whatever goes wrong,
    /// nothing of it is left running.
    pub fn start(
        processes: &Processes,
        start: ServiceStart,
        cancel: &Cancel,
    ) -> Result<Self, ServiceError> {
        let ServiceStart { command, ready, timeout, removing } = start;
        remove(&removing);
        let command = command.stdin(Stream::Null).stdout(Stream::Piped).stderr(Stream::Piped);
        let mut child = processes.spawn(command)?;
        let news = Arc::new(News::default());
        let stdout = Said::follow(child.take_stdout(), &news)?;
        let stderr = Said::follow(child.take_stderr(), &news)?;
        let service = Self { child, stdout, stderr, removing };
        let waker: Arc<dyn Wake> = news.clone();
        cancel.tell(&waker);

        let deadline = Instant::now() + timeout;
        loop {
            let seen = news.count();
            if cancel.is_cancelled() {
                return Err(ProcessError::Cancelled.into());
            }
            // Asked before whether it is ready: a line it said as it ended
            // is not a service.
            if let Some(exit) = service.child.exit() {
                service.stderr.settle(Duration::from_millis(500));
                return Err(ServiceError::Ended { exit, said: service.stderr() });
            }
            let is_ready = match &ready {
                Ready::Line(says) => service.stdout().lines().any(says),
                Ready::Socket(path) => takes_connections(path),
                Ready::Tcp(address) => {
                    TcpStream::connect_timeout(address, Duration::from_millis(200)).is_ok()
                }
            };
            if is_ready {
                return Ok(service);
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return Err(ServiceError::NotReady { said: service.stderr() });
            }
            news.wait(seen, left.min(Duration::from_millis(50)));
        }
    }

    pub fn is_running(&self) -> bool {
        self.child.is_running()
    }

    pub fn child(&self) -> &Child {
        &self.child
    }

    /// The last 16 KB of its stdout.
    pub fn stdout(&self) -> String {
        self.stdout.since(0)
    }

    /// The last 16 KB of its stderr: why it fails.
    pub fn stderr(&self) -> String {
        self.stderr.since(0)
    }

    /// How many bytes it has said on its stderr by now, those too that aren't kept.
    pub fn stderr_length(&self) -> u64 {
        self.stderr.length()
    }

    /// What it said on its stderr after so many bytes, and of that the last 16 KB. What
    /// it said just before may still be on its way when they are counted.
    pub fn stderr_since(&self, length: u64) -> String {
        self.stderr.since(length)
    }

    /// Ends it and what it started. Returns at once, as [`Child::close`].
    pub fn close(&self) {
        self.child.close();
        remove(&self.removing);
    }
}

impl Drop for Service {
    fn drop(&mut self) {
        self.close();
    }
}

impl fmt::Debug for Service {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Service").field("child", &self.child).finish_non_exhaustive()
    }
}

fn remove(files: &[PathBuf]) {
    for file in files {
        // Most often there is none.
        let _ = std::fs::remove_file(file);
    }
}

#[cfg(unix)]
fn takes_connections(path: &Path) -> bool {
    std::os::unix::net::UnixStream::connect(path).is_ok()
}

/// A pipe's name: opened as a file.
#[cfg(windows)]
fn takes_connections(path: &Path) -> bool {
    std::fs::OpenOptions::new().read(true).write(true).open(path).is_ok()
}

fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Tells who waits for a service that something came.
#[derive(Default)]
struct News {
    count: Mutex<u64>,
    came: Condvar,
}

impl News {
    fn count(&self) -> u64 {
        *lock(&self.count)
    }

    fn wait(&self, seen: u64, most: Duration) {
        let count = lock(&self.count);
        drop(self.came.wait_timeout_while(count, most, |count| *count == seen));
    }
}

impl Wake for News {
    fn wake(&self) {
        *lock(&self.count) += 1;
        self.came.notify_all();
    }
}

/// What came on one stream, read by a thread for as long as the stream is
/// open: a pipe nobody empties fills, and the program stops at its next word.
struct Said {
    kept: Mutex<(Kept, bool)>,
    ended: Condvar,
}

impl Said {
    fn follow(
        pipe: Option<std::io::PipeReader>,
        news: &Arc<News>,
    ) -> Result<Arc<Self>, ProcessError> {
        let said = Arc::new(Self {
            kept: Mutex::new((Kept::new(Keep::Last(KEPT)), pipe.is_none())),
            ended: Condvar::new(),
        });
        let Some(mut pipe) = pipe else { return Ok(said) };
        let (reader, news) = (said.clone(), news.clone());
        std::thread::Builder::new()
            .name("overterm-service".to_owned())
            .spawn(move || {
                let mut buffer = [0; 8 << 10];
                loop {
                    match pipe.read(&mut buffer) {
                        Ok(0) => break,
                        Ok(count) => {
                            lock(&reader.kept).0.add(&buffer[..count]);
                            news.wake();
                        }
                        Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
                        Err(_) => break,
                    }
                }
                lock(&reader.kept).1 = true;
                reader.ended.notify_all();
                news.wake();
            })
            .map_err(|source| ProcessError::Io { doing: "start a thread to read it", source })?;
        Ok(said)
    }

    fn length(&self) -> u64 {
        let kept = lock(&self.kept);
        kept.0.before + kept.0.bytes.len() as u64
    }

    fn since(&self, length: u64) -> String {
        let kept = lock(&self.kept);
        let (bytes, before) = (&kept.0.bytes, kept.0.before);
        let from = usize::try_from(length.saturating_sub(before)).unwrap_or(usize::MAX);
        let from = from.max(bytes.len().saturating_sub(KEPT)).min(bytes.len());
        String::from_utf8_lossy(&bytes[from..]).into_owned()
    }

    /// Waits for the stream's end, but not for good: something the program
    /// started may hold it open long after (ssh's ProxyCommand did).
    fn settle(&self, most: Duration) {
        let kept = lock(&self.kept);
        drop(self.ended.wait_timeout_while(kept, most, |kept| !kept.1));
    }
}

/// What a [`Pool`] keeps.
pub trait Pooled: Send + Sync {
    fn is_open(&self) -> bool;
    fn close(&self);
}

impl Pooled for Service {
    fn is_open(&self) -> bool {
        self.is_running()
    }

    fn close(&self) {
        Service::close(self);
    }
}

type Place<V> = Arc<Mutex<Option<Arc<V>>>>;

/// One a key (a host, a cluster), opened by the first use, and again by the
/// next use after it died: the network changed, the computer slept. Uses that
/// come while it opens wait for that one. Blocks: the caller is on a thread
/// that may.
pub struct Pool<K, V>(Mutex<HashMap<K, Place<V>>>);

impl<K: Eq + Hash, V: Pooled> Default for Pool<K, V> {
    fn default() -> Self {
        Self::new()
    }
}

impl<K: Eq + Hash, V: Pooled> Pool<K, V> {
    pub fn new() -> Self {
        Self(Mutex::new(HashMap::new()))
    }

    /// The open one for `key`, opened with `open` when there is none.
    pub fn get<E>(&self, key: K, open: impl FnOnce() -> Result<V, E>) -> Result<Arc<V>, E> {
        let place = lock(&self.0).entry(key).or_default().clone();
        let mut kept = lock(&place);
        if let Some(value) = kept.as_ref() {
            if value.is_open() {
                return Ok(value.clone());
            }
            value.close();
            *kept = None;
        }
        let value = Arc::new(open()?);
        *kept = Some(value.clone());
        Ok(value)
    }

    /// The one for `key` if it is open, without opening one. One that is just
    /// opening is waited for.
    pub fn existing(&self, key: &K) -> Option<Arc<V>> {
        let place = lock(&self.0).get(key).cloned()?;
        let kept = lock(&place);
        kept.as_ref().filter(|value| value.is_open()).cloned()
    }

    /// Closes the one for `key`, whoever still holds it. One that is just
    /// opening is waited for.
    pub fn close(&self, key: &K) {
        let place = lock(&self.0).remove(key);
        if let Some(value) = place.and_then(|place| lock(&place).take()) {
            value.close();
        }
    }

    pub fn close_all(&self) {
        let places = std::mem::take(&mut *lock(&self.0));
        for place in places.into_values() {
            if let Some(value) = lock(&place).take() {
                value.close();
            }
        }
    }
}

impl<K, V> fmt::Debug for Pool<K, V> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Pool({})", lock(&self.0).len())
    }
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use super::*;

    #[test]
    fn what_was_said_since_is_told_from_what_was_said_before() {
        let (reader, mut writer) = std::io::pipe().unwrap();
        let said = Said::follow(Some(reader), &Arc::default()).unwrap();
        let mut written = 0;
        let mut say = |text: &str| {
            writer.write_all(text.as_bytes()).unwrap();
            written += text.len() as u64;
            while said.length() < written {
                std::thread::sleep(Duration::from_millis(1));
            }
            written
        };
        let first = say("one\n");
        assert_eq!((said.since(0), said.since(first)), ("one\n".into(), String::new()));
        say("two\n");
        assert_eq!((&*said.since(0), &*said.since(first)), ("one\ntwo\n", "two\n"));
        // So much is said that the beginning is gone, and the count goes on.
        let long = "a".repeat(5 << 10);
        let before = (0..20).map(|_| say(&long)).last().unwrap();
        assert_eq!(said.since(first).len(), KEPT);
        assert_eq!(said.since(before), "");
        say("three\n");
        assert_eq!(said.since(before), "three\n");
        for _ in 0..20 {
            say(&long);
        }
        assert_eq!(said.since(before).len(), KEPT, "of what came since, the last");
        assert_eq!(said.since(u64::MAX), "");
    }
}
