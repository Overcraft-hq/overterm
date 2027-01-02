//! The program of a pane: threads of its own read what it writes and write
//! what is typed, so that the interface waits for neither.

use crate::integration::is_a_shell;
use futures::channel::mpsc;
use ghostty_vt::{Event, SharedTerminal, Size};
use overterm_platform::process::{Command, Exit, ProcessId, Processes, Pty, PtySize};
use std::io::Read as _;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc as queue;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

/// What the program said since the interface last looked.
#[derive(Debug, Default)]
pub struct News {
    pub events: Vec<Event>,
    pub ended: Option<Ended>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ended {
    /// How, and how long it had run.
    Exited(Exit, Duration),
    /// It never started; why.
    Failed(String),
}

/// No more events than this wait for the interface: a program can say things
/// faster than any person could look.
const MOST_EVENTS: usize = 1024;

impl News {
    /// Adds what was said, leaving out what a later word makes old.
    fn add(&mut self, events: Vec<Event>) {
        for event in events {
            let replaced = |old: &Event| {
                matches!(
                    (old, &event),
                    (Event::Title(_), Event::Title(_))
                        | (Event::Directory(_), Event::Directory(_))
                        | (Event::Modes(_), Event::Modes(_))
                        | (Event::Pointer(_), Event::Pointer(_))
                        | (Event::Progress(_), Event::Progress(_))
                        | (Event::Bell, Event::Bell)
                )
            };
            self.events.retain(|old| !replaced(old));
            if self.events.len() < MOST_EVENTS {
                self.events.push(event);
            }
        }
    }
}

#[derive(Default)]
struct Shared {
    news: Mutex<News>,
    hushed: AtomicBool,
    pty: Mutex<Option<Arc<Pty>>>,
    /// The program is in a console that asked for keys as records.
    records: AtomicBool,
    /// When what was typed last had gone to the program.
    #[cfg(feature = "diagnose")]
    wrote: Mutex<Option<Instant>>,
    /// For a test that waits in vain.
    #[cfg(test)]
    seen: Mutex<Seen>,
}

#[cfg(test)]
#[derive(Default)]
struct Seen {
    program: std::path::PathBuf,
    bytes: usize,
    /// So much was given to it of what was typed, and is on its side by now.
    typed: usize,
    /// The end of what it wrote.
    last: Vec<u8>,
}

pub(crate) fn lock<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Dropped, it hangs up on the program.
pub struct Session {
    shared: Arc<Shared>,
    typed: queue::Sender<Vec<u8>>,
}

impl Session {
    /// Starts a program and tells `wake` whenever there is news or something
    /// new to draw. Returns at once; what is typed meanwhile waits for it.
    /// `command` is made on the session's own thread, as it may read the disk;
    /// its error is why there is nothing to start.
    pub fn start(
        terminal: SharedTerminal,
        processes: Processes,
        size: Size,
        command: impl FnOnce() -> Result<Command, String> + Send + 'static,
        wake: mpsc::Sender<()>,
    ) -> Self {
        let shared = Arc::new(Shared::default());
        let (typed, to_write) = queue::channel();
        let weak = Arc::downgrade(&shared);
        let session = Self { shared, typed: typed.clone() };
        let started = thread::Builder::new().name("terminal reader".into()).spawn(move || {
            let mut wake = wake;
            let begun = Instant::now();
            let pty = command().and_then(|command| {
                #[cfg(test)]
                if let Some(shared) = weak.upgrade() {
                    command.program().clone_into(&mut lock(&shared.seen).program);
                }
                processes.open_pty(command, pty_size(size)).map_err(|error| error.to_string())
            });
            let ended = match pty {
                Ok(pty) => {
                    let pty = Arc::new(pty);
                    match weak.upgrade() {
                        Some(shared) => *lock(&shared.pty) = Some(Arc::clone(&pty)),
                        // The pane is gone already.
                        None => return,
                    }
                    // The size may have changed while it started.
                    let now = terminal.with(ghostty_vt::Terminal::size);
                    if now != size {
                        let _ = pty.resize(pty_size(now));
                    }
                    let writer = pty.writer();
                    let writing = thread::Builder::new().name("terminal writer".into());
                    let wrote = weak.clone();
                    let _ = writing.spawn(move || write(writer, &to_write, &wrote));
                    read(&pty, &terminal, &typed, &weak, &mut wake);
                    Ended::Exited(pty.wait(), begun.elapsed())
                }
                Err(reason) => Ended::Failed(reason),
            };
            if let Some(shared) = weak.upgrade() {
                lock(&shared.news).ended = Some(ended);
                let _ = wake.try_send(());
            }
        });
        if let Err(error) = started {
            lock(&session.shared.news).ended = Some(Ended::Failed(error.to_string()));
        }
        session
    }

    /// The program, from when it runs. One that is over keeps its name.
    pub fn root(&self) -> Option<ProcessId> {
        lock(&self.shared.pty).as_ref().map(|pty| pty.id())
    }

    /// Bytes for the program, in the order they are given.
    pub fn write(&self, bytes: Vec<u8>) {
        if !bytes.is_empty() {
            let _ = self.typed.send(bytes);
        }
    }

    pub fn news(&self) -> News {
        std::mem::take(&mut lock(&self.shared.news))
    }

    /// Whether output alone is worth no word: a frame is due already, or nobody
    /// is looking. Events are told of all the same.
    pub fn hush(&self, hush: bool) {
        self.shared.hushed.store(hush, Ordering::SeqCst);
    }

    /// Whether keys go as [`records`](crate::records).
    pub fn takes_records(&self) -> bool {
        self.shared.records.load(Ordering::Relaxed)
    }

    /// What was started and the end of what it wrote.
    #[cfg(test)]
    pub fn seen(&self) -> String {
        let Seen { program, bytes, typed, last } = &*lock(&self.shared.seen);
        let (program, last) = (program.display(), last.escape_ascii());
        format!("{program} was given {typed} bytes and wrote {bytes}, the last of them: {last}")
    }

    #[cfg(feature = "diagnose")]
    pub fn wrote_at(&self) -> Option<Instant> {
        *lock(&self.shared.wrote)
    }

    /// Whether the program reads a password now.
    pub fn asks_for_password(&self) -> Asks {
        let shared = Arc::downgrade(&self.shared);
        Arc::new(move || {
            let pty = shared.upgrade().and_then(|shared| lock(&shared.pty).clone());
            pty.is_some_and(|pty| pty.asks_for_password())
        })
    }

    /// Whether another program has the terminal than the one it was made for.
    pub fn runs_something(&self) -> impl Fn() -> bool + Send + use<> {
        let shared = Arc::downgrade(&self.shared);
        move || {
            let pty = shared.upgrade().and_then(|shared| lock(&shared.pty).clone());
            pty.is_some_and(|pty| pty.foreground().is_some_and(|front| front != pty.id().pid()))
        }
    }

    /// Whether the shell that was started has the terminal itself and is still a shell:
    /// `exec` puts another program in its place. No where that can't be told. It asks
    /// the system, on Windows about every process: not on the interface's thread.
    pub fn is_shells(&self) -> impl Fn() -> bool + Send + use<> {
        let shared = Arc::downgrade(&self.shared);
        move || {
            let pty = shared.upgrade().and_then(|shared| lock(&shared.pty).clone());
            pty.is_some_and(|pty| {
                let shell = pty.id();
                pty.foreground() == Some(shell.pid())
                    && shell.program().is_some_and(|it| is_a_shell(&it))
            })
        }
    }

    /// Whether that shell reads letter by letter, as it does once it waits for a line.
    /// Before that the terminal puts lines together for it, and cuts a long one.
    pub fn reads_letters(&self) -> impl Fn() -> bool + Send + use<> {
        let (shared, is_shells) = (Arc::downgrade(&self.shared), self.is_shells());
        move || {
            let pty = shared.upgrade().and_then(|shared| lock(&shared.pty).clone());
            is_shells() && pty.is_some_and(|pty| !pty.takes_whole_lines())
        }
    }

    /// Tells the program its size. Blocks for a moment: not on the interface's
    /// thread.
    pub fn resizer(&self) -> impl Fn(Size) + Send + use<> {
        let shared = Arc::downgrade(&self.shared);
        move |size| {
            let pty = shared.upgrade().and_then(|shared| lock(&shared.pty).clone());
            if let Some(pty) = pty {
                let _ = pty.resize(pty_size(size));
            }
        }
    }
}

/// Asked beside the interface.
pub type Asks = Arc<dyn Fn() -> bool + Send + Sync>;

impl Drop for Session {
    fn drop(&mut self) {
        // The threads end once the program's side is closed, which this does.
        if let Some(pty) = lock(&self.shared.pty).take() {
            let closing = thread::Builder::new().name("terminal closer".into());
            let _ = closing.spawn(move || pty.hang_up());
        }
    }
}

/// `win32-input-mode`.
const ASKS: &[u8] = b"\x1b[?9001h";

/// Whether the console asks for records, from all it has written so far; none
/// until that is known. It asks before a program's first word: at once, or in
/// newer ones after `CSI 1 t`, `CSI c` and `CSI ? 1004 h`. It never takes it
/// back while a program is in it, and one from before 2020 doesn't ask.
fn asks_for_records(so_far: &[u8]) -> Option<bool> {
    const GREETING: usize = 32;
    let greeting = &so_far[..so_far.len().min(GREETING)];
    if greeting.windows(ASKS.len()).any(|part| part == ASKS) {
        return Some(true);
    }
    (greeting.len() == GREETING || !greeting.starts_with(&ASKS[..greeting.len().min(2)]))
        .then_some(false)
}

/// To the end, whatever comes: a program whose output is not read never ends.
fn read(
    pty: &Pty,
    terminal: &SharedTerminal,
    typed: &queue::Sender<Vec<u8>>,
    shared: &std::sync::Weak<Shared>,
    wake: &mut mpsc::Sender<()>,
) {
    let mut reader = pty.reader();
    let mut buffer = vec![0; 64 << 10];
    let mut head = cfg!(windows).then(Vec::new);
    loop {
        let count = match reader.read(&mut buffer) {
            Ok(0) => return,
            Ok(count) => count,
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return,
        };
        if let Some(so_far) = &mut head {
            so_far.extend_from_slice(&buffer[..count]);
            if let Some(asks) = asks_for_records(so_far) {
                if let Some(shared) = shared.upgrade() {
                    shared.records.store(asks, Ordering::Relaxed);
                }
                head = None;
            }
        }
        let output = terminal.feed(&buffer[..count]);
        if !output.replies.is_empty() {
            let _ = typed.send(output.replies);
        }
        let Some(shared) = shared.upgrade() else { continue };
        #[cfg(test)]
        {
            let mut seen = lock(&shared.seen);
            seen.bytes += count;
            seen.last.extend_from_slice(&buffer[..count]);
            let old = seen.last.len().saturating_sub(1000);
            seen.last.drain(..old);
        }
        let quiet = output.events.is_empty();
        if !quiet {
            lock(&shared.news).add(output.events);
        }
        // Looked at after the terminal has the output: a frame taken since the
        // hush was lifted has it, or this tells of it.
        if !quiet || !shared.hushed.load(Ordering::SeqCst) {
            // Full means it has been told and has not looked yet.
            let _ = wake.try_send(());
        }
    }
}

fn write(
    mut writer: impl std::io::Write,
    typed: &queue::Receiver<Vec<u8>>,
    _shared: &std::sync::Weak<Shared>,
) {
    while let Ok(bytes) = typed.recv() {
        if writer.write_all(&bytes).and_then(|()| writer.flush()).is_err() {
            return;
        }
        #[cfg(feature = "diagnose")]
        if let Some(shared) = _shared.upgrade() {
            *lock(&shared.wrote) = Some(Instant::now());
        }
        #[cfg(test)]
        if let Some(shared) = _shared.upgrade() {
            lock(&shared.seen).typed += bytes.len();
        }
    }
}

fn pty_size(size: Size) -> PtySize {
    let pixels = |cells: u16, cell: u32| {
        u16::try_from(u32::from(cells).saturating_mul(cell)).unwrap_or(u16::MAX)
    };
    PtySize {
        rows: size.rows,
        columns: size.cols,
        width: pixels(size.cols, size.cell_width),
        height: pixels(size.rows, size.cell_height),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_last_word_of_a_kind_waits() {
        let mut news = News::default();
        news.add(vec![Event::Title("one".into()), Event::Bell, Event::Title("two".into())]);
        news.add(vec![Event::Bell]);
        assert_eq!(news.events, [Event::Title("two".into()), Event::Bell]);
        let note = || Event::Notification { title: String::new(), body: String::new() };
        news.add((0..5_000).map(|_| note()).collect());
        assert_eq!(news.events.len(), MOST_EVENTS);
    }

    #[test]
    fn a_size_in_pixels_is_no_more_than_a_pty_can_hold() {
        let size = Size { cols: 4000, rows: 10, cell_width: 20, cell_height: 40 };
        let size = pty_size(size);
        assert_eq!((size.width, size.height), (u16::MAX, 400));
    }

    #[test]
    fn a_console_asks_for_records_at_once_or_after_a_few_words() {
        assert_eq!(asks_for_records(b"\x1b[?9001h\x1b[?1004h"), Some(true));
        assert_eq!(asks_for_records(b"\x1b[1t\x1b[c\x1b[?1004h\x1b[?9001h"), Some(true));
        assert_eq!(asks_for_records(b"\x1b[1t\x1b[c\x1b[?10"), None);
        assert_eq!(asks_for_records(b"\x1b"), None);
        assert_eq!(asks_for_records(b"C:\\>"), Some(false));
        assert_eq!(asks_for_records(&[b"\x1b[2J", &[b' '; 40][..]].concat()), Some(false));
    }

    #[cfg(windows)]
    mod with_a_console {
        use super::*;
        use futures::StreamExt as _;
        use ghostty_vt::Options;
        use overterm_platform::process::find_program;
        use overterm_platform::process::warden::Guard;
        use overterm_platform::{App, Platform};

        #[test]
        fn cmd_answers_what_is_typed_before_it_began_and_its_end_is_told_last() {
            let platform = Platform::isolated(App::OVERTERM).unwrap();
            let kept = platform.clone();
            let processes = Processes::new(Guard::Nobody).unwrap();
            let size = Size { cols: 60, rows: 12, ..Size::default() };
            let terminal = SharedTerminal::new(&Options { size, ..Options::default() }).unwrap();
            let (wake, mut woken) = mpsc::channel(1);
            let command = move || {
                let environment = platform.environment().with("PROMPT", "$$ ");
                Ok(Command::new(find_program("cmd", &environment).unwrap(), environment))
            };
            let session = Session::start(terminal.clone(), processes, size, command, wake);
            session.write(b"set /a 40+2\r".to_vec());
            session.write(b"exit 3\r".to_vec());
            let ended = loop {
                futures::executor::block_on(woken.next());
                if let Some(ended) = session.news().ended {
                    break ended;
                }
            };
            let text = terminal.frame().text();
            assert!(text.contains("42") && text.contains("exit 3"), "{text}");
            assert!(matches!(ended, Ended::Exited(Exit::Code(3), _)), "{ended:?}");
            drop((session, kept));
        }
    }

    #[cfg(unix)]
    mod with_a_shell {
        use super::*;
        use futures::StreamExt as _;
        use ghostty_vt::Options;
        use overterm_platform::process::warden::Guard;
        use overterm_platform::{App, Folder, Platform};

        /// Runs `/bin/sh` in a home of its own and gives what the screen says
        /// once `done` likes it.
        fn screen(typed: &[&str], done: impl Fn(&str) -> bool) -> (String, Option<Ended>) {
            let platform = Platform::isolated(App::OVERTERM).unwrap();
            // Its folder goes with the last of these.
            let kept = platform.clone();
            let processes = Processes::new(Guard::Nobody).unwrap();
            let size = Size { cols: 60, rows: 12, ..Size::default() };
            let terminal = SharedTerminal::new(&Options { size, ..Options::default() }).unwrap();
            let (wake, mut woken) = mpsc::channel(1);
            let session = Session::start(
                terminal.clone(),
                processes,
                size,
                move || {
                    let home = platform.folders().path(Folder::Home).to_owned();
                    let environment = platform.environment().with("PS1", "$ ");
                    Ok(Command::new("/bin/sh", environment).arg("-i").directory(home))
                },
                wake,
            );
            for text in typed {
                session.write(text.as_bytes().to_vec());
            }
            let mut ended = None;
            let deadline = Instant::now() + Duration::from_secs(20);
            loop {
                futures::executor::block_on(woken.next());
                ended = session.news().ended.or(ended);
                let text = terminal.frame().text();
                if done(&text) || ended.is_some() || Instant::now() > deadline {
                    drop((session, kept));
                    return (text, ended);
                }
            }
        }

        #[test]
        fn a_shell_answers_what_is_typed_before_it_began() {
            let (text, ended) =
                screen(&["echo $((40 + 2)); stty size\r"], |text| text.contains("12 60"));
            assert!(text.contains("42"), "{text}");
            assert_eq!(ended, None);
        }

        #[test]
        fn a_password_prompt_is_seen_and_its_end() {
            let platform = Platform::isolated(App::OVERTERM).unwrap();
            let processes = Processes::new(Guard::Nobody).unwrap();
            let terminal = SharedTerminal::new(&Options::default()).unwrap();
            let (wake, mut woken) = mpsc::channel(1);
            let script = "printf before; read go; stty -echo; printf password; read go; \
                          stty echo; printf after; read go; stty raw -echo; printf raw; read go";
            let command = Command::new("/bin/sh", platform.environment()).args(["-c", script]);
            let size = Size::default();
            let session = Session::start(terminal.clone(), processes, size, || Ok(command), wake);
            let asks = session.asks_for_password();
            for (words, asked) in
                [("before", false), ("password", true), ("after", false), ("raw", false)]
            {
                while !terminal.frame().text().contains(words) {
                    futures::executor::block_on(woken.next());
                }
                assert_eq!(asks(), asked, "{words}");
                session.write(b"\r".to_vec());
            }
            drop(session);
            assert!(!asks());
        }

        #[test]
        fn hushed_it_tells_of_events_and_the_end_alone() {
            let platform = Platform::isolated(App::OVERTERM).unwrap();
            let processes = Processes::new(Guard::Nobody).unwrap();
            let terminal = SharedTerminal::new(&Options::default()).unwrap();
            let (wake, mut woken) = mpsc::channel(1);
            let environment = platform.environment();
            let script = "read go; for i in 1 2 3 4 5; do echo $i; sleep 0.02; done; \
                          printf '\\033]2;named\\007'; read go";
            let command = Command::new("/bin/sh", environment).args(["-c", script]);
            let size = Size::default();
            let session = Session::start(terminal.clone(), processes, size, || Ok(command), wake);
            session.hush(true);
            session.write(b"\r".to_vec());
            futures::executor::block_on(woken.next());
            assert_eq!(session.news().events, [Event::Title("named".into())]);
            assert!(terminal.frame().text().contains('5'));
            session.write(b"\r".to_vec());
            while session.news().ended.is_none() {
                futures::executor::block_on(woken.next());
            }
        }

        #[test]
        fn its_end_is_told_after_all_it_wrote() {
            let (text, ended) = screen(&["echo last; exit 3\r"], |_| false);
            assert!(text.contains("last"), "{text}");
            assert!(matches!(ended, Some(Ended::Exited(exit, _)) if exit.shell_code() == Some(3)));
        }
    }
}
