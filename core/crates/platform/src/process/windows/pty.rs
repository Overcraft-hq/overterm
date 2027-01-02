use std::fmt;
use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use super::console::Console;
use super::pipes::{Reading, Writing};
use super::processes::{Ending, Inner, Member};
use crate::process::{Command, Exit, ProcessError, ProcessId, PtySize, Signal};

const GRACE: Duration = Duration::from_secs(2);

/// A terminal's program, and our side of the terminal. Dropped, it is hung up.
pub struct Pty {
    inner: Arc<Inner>,
    member: Arc<Member>,
    console: Arc<Console>,
}

impl Pty {
    pub(super) fn open(
        inner: &Arc<Inner>,
        command: Command,
        size: PtySize,
    ) -> Result<Self, ProcessError> {
        Self::open_on(inner, command, size, Console::end_with_its_programs)
    }

    /// `release` lets the console end with its programs, or says it can't.
    fn open_on(
        inner: &Arc<Inner>,
        command: Command,
        size: PtySize,
        release: impl Fn(&Console) -> bool,
    ) -> Result<Self, ProcessError> {
        let console = Console::open(size).map_err(ProcessError::io("open a terminal"))?;
        let console = Arc::new(console);
        let member = inner.start(command, Some(console.clone()), Ending::by(Signal::HangUp))?;
        let pty = Self { inner: inner.clone(), member, console };
        if !release(&pty.console) {
            pty.end_with_the_shell()?;
        }
        Ok(pty)
    }

    /// Before Windows 11 24H2: the console is closed when the shell ends, or
    /// its output would never end.
    fn end_with_the_shell(&self) -> Result<(), ProcessError> {
        let member = self.member.clone();
        let wait = move || {
            member.leader.wait(None);
            if let Some(console) = &member.console {
                console.close_beside();
            }
        };
        std::thread::Builder::new()
            .name("overterm-shell".to_owned())
            .spawn(wait)
            .map(drop)
            .map_err(ProcessError::io("start a thread to wait for a shell"))
    }

    /// The program on it: a shell most often.
    pub fn id(&self) -> ProcessId {
        self.member.leader.id
    }

    /// What the programs on it write. One reader at a time: two would each
    /// have half. Its reads block, and end at the hang-up, or when no program
    /// is in the terminal any more, which may be long after the shell's
    /// [`exit`](Self::exit). Before Windows 11 24H2 they end with the shell,
    /// and so does whatever else is in the terminal.
    ///
    /// It has to be read all the while, to that end: a program whose output
    /// nobody reads waits.
    pub fn reader(&self) -> PtyReader {
        PtyReader { console: self.console.clone(), reading: None, piece: Vec::new(), told: 0 }
    }

    /// What is typed. Its writes block while the console takes nothing, and
    /// fail after the hang-up: not the interface's thread's to call.
    pub fn writer(&self) -> PtyWriter {
        PtyWriter { console: self.console.clone(), writing: None }
    }

    /// Tells the programs on it the new size. Pixels are told to nobody: a
    /// console has only cells.
    pub fn resize(&self, size: PtySize) -> io::Result<()> {
        self.console.resize(size)
    }

    /// What it was last given.
    pub fn size(&self) -> io::Result<PtySize> {
        Ok(self.console.size())
    }

    /// The program that has the terminal now, as far as can be told from
    /// outside: the newest that the shell has started, if it is a console's
    /// program in this console, and the shell itself when there is none.
    /// `None` when the shell has ended.
    ///
    /// Right for as long as the shell waits for what it starts. It is wrong
    /// about what was started beside the prompt in the same console
    /// (`start /b`, `Start-Process -NoNewWindow`, a job of Git's bash), which
    /// is said to be in front until it ends: a shell that marks its prompts
    /// knows better. Of `wsl` only that is seen, not what runs in it, and of
    /// Git's bash only Windows' programs: its own (`less`, `vim`) are started
    /// through a process that has ended by then, and it says the shell. It
    /// asks about every process, which takes milliseconds.
    pub fn foreground(&self) -> Option<u32> {
        let leader = &self.member.leader;
        leader.exit().is_none().then(|| super::front::front(leader.id))
    }

    /// Always `false`: how a program reads from a console is known only to
    /// those in it.
    pub fn asks_for_password(&self) -> bool {
        false
    }

    /// Always `false`, for the same reason. What is typed waits in the console, however
    /// long it is.
    pub fn takes_whole_lines(&self) -> bool {
        false
    }

    /// Always empty: a pseudoconsole has no name.
    pub fn device(&self) -> &Path {
        Path::new("")
    }

    pub fn exit(&self) -> Option<Exit> {
        self.member.leader.exit()
    }

    /// Waits until the shell has ended.
    pub fn wait(&self) -> Exit {
        self.member.leader.wait(None).unwrap_or(Exit::Unknown)
    }

    pub fn wait_for(&self, most: Duration) -> Option<Exit> {
        self.member.leader.wait(Some(most))
    }

    /// [`Signal::HangUp`] closes the console, [`Signal::Kill`] ends what
    /// [`hang_up`](Self::hang_up) would. The others can't be sent: Ctrl-C is a byte (3) written to it,
    /// and goes where it should.
    pub fn signal(&self, signal: Signal) -> io::Result<()> {
        self.inner.signal(&self.member, signal)
    }

    /// Hangs up: the reader ends, every program in the console is told that
    /// it closes, and everything the shell started, in the console or not, is
    /// ended if it is there two seconds later. Answers at once.
    ///
    /// What stays, here and at the app's
    /// [`shutdown`](super::Processes::shutdown): a program made for windows
    /// with all it started, since no console was ever its own, and one that
    /// asked to be apart when it started (`CREATE_BREAKAWAY_FROM_JOB`). When
    /// the app is killed only the latter does. Git's bash asks that for every
    /// program it starts: those end because their console closes, and a helper
    /// that has none stays.
    pub fn hang_up(&self) {
        if self.console.hung_up.is_rung() {
            return;
        }
        self.console.hung_up.ring();
        let (inner, member) = (self.inner.clone(), self.member.clone());
        let end = move || inner.end(&member, Signal::HangUp, GRACE);
        if std::thread::Builder::new().name("overterm-close".to_owned()).spawn(end).is_err() {
            self.inner.end(&self.member, Signal::HangUp, Duration::ZERO);
        }
    }
}

impl Drop for Pty {
    fn drop(&mut self) {
        self.hang_up();
    }
}

impl fmt::Debug for Pty {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Pty({})", self.id())
    }
}

/// See [`Pty::reader`].
pub struct PtyReader {
    console: Arc<Console>,
    reading: Option<Reading>,
    /// What was read and not yet handed on, for one who asks for less.
    piece: Vec<u8>,
    told: usize,
}

impl Read for PtyReader {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        if self.told == self.piece.len() {
            let reading = match &mut self.reading {
                Some(reading) => reading,
                none => none.insert(Reading::new(self.console.output.clone())?),
            };
            let Some(piece) = reading.next(&self.console.hung_up) else { return Ok(0) };
            if piece.len() <= buffer.len() {
                buffer[..piece.len()].copy_from_slice(piece);
                return Ok(piece.len());
            }
            self.piece.clear();
            self.piece.extend_from_slice(piece);
            self.told = 0;
        }
        let left = &self.piece[self.told..];
        let count = left.len().min(buffer.len());
        buffer[..count].copy_from_slice(&left[..count]);
        self.told += count;
        Ok(count)
    }
}

/// See [`Pty::writer`].
pub struct PtyWriter {
    console: Arc<Console>,
    writing: Option<Writing>,
}

impl Write for PtyWriter {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        if bytes.is_empty() {
            return Ok(0);
        }
        let writing = match &mut self.writing {
            Some(writing) => writing,
            none => none.insert(Writing::new(self.console.input.clone())?),
        };
        writing.write(bytes, &self.console.hung_up)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

impl fmt::Debug for PtyReader {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PtyReader")
    }
}

impl fmt::Debug for PtyWriter {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("PtyWriter")
    }
}

#[cfg(test)]
#[path = "../../../tests/console/mod.rs"]
mod console;

#[cfg(test)]
mod tests {
    use super::super::id::everyone;
    use super::super::windowed::One;
    use super::console::shown;
    use super::*;
    use crate::process::{Environment, Processes, find_program, warden::Guard};
    use std::path::PathBuf;
    use std::sync::Mutex;
    use std::time::Instant;

    /// As before Windows 11 24H2, where nothing says that a console may end.
    #[test]
    fn a_console_that_cannot_be_released_ends_with_its_shell() {
        let processes = Processes::new(Guard::Nobody).unwrap();
        let environment: Environment = std::env::vars_os().collect();
        let shell = Command::new(find_program("cmd", &environment).unwrap(), environment);
        let command = shell.args(["/d", "/c", "echo last words"]);
        let pty = Pty::open_on(&processes.0, command, PtySize::cells(24, 80), |_| false).unwrap();
        let mut said = Vec::new();
        pty.reader().read_to_end(&mut said).unwrap();
        assert!(shown(&said).contains("last words"), "{}", String::from_utf8_lossy(&said));
        assert_eq!(pty.wait(), Exit::Code(0));
    }

    /// The one that people start, in Git's usual places.
    fn gits_bash() -> Option<PathBuf> {
        let places = [
            ("ProgramFiles", r"Git\bin\bash.exe"),
            ("ProgramFiles(x86)", r"Git\bin\bash.exe"),
            ("LocalAppData", r"Programs\Git\bin\bash.exe"),
        ];
        let found = places.into_iter().find_map(|(folder, rest)| {
            let program = PathBuf::from(std::env::var_os(folder)?).join(rest);
            program.is_file().then_some(program)
        });
        // GitHub's machines have it: there a test that did nothing would say
        // that all is well.
        let must = std::env::var_os("GITHUB_ACTIONS").is_some();
        assert!(found.is_some() || !must, "Git isn't in its usual places");
        found
    }

    /// Those that began after `first`, with what `foreground` goes by, and the
    /// consoles this process has. Other tests' are among them.
    struct Since<'a>(&'a Member);

    impl Since<'_> {
        fn all(&self) -> Vec<(ProcessId, u32, bool, PathBuf)> {
            let leader = &self.0.leader;
            let all = everyone().into_iter().filter_map(|one| {
                let (id, is_ours) = (ProcessId::of(one.pid)?, one.parent == std::process::id());
                let program = id.program()?;
                let is_console = is_ours && program.ends_with("conhost.exe");
                if id.start < leader.id.start && !is_console {
                    return None;
                }
                Some((id, one.parent, One::of(one.pid)?.is_in(&leader.job), program))
            });
            all.collect()
        }

        /// The one of this name, and whether it is in the job.
        fn named(&self, name: &str) -> Option<(ProcessId, bool)> {
            let is_it = |program: &Path| program.file_name().is_some_and(|file| file == name);
            let found = self.all().into_iter().find(|(.., program)| is_it(program));
            found.map(|(id, _, is_in, _)| (id, is_in))
        }

        /// Waits for it.
        fn begun(&self, name: &str) -> (ProcessId, bool) {
            self.until(format_args!("{name} runs"), || self.named(name).is_some());
            self.named(name).unwrap()
        }

        /// `what` is asked at the end, for what has come by then.
        fn until(&self, what: impl fmt::Display, is_so: impl Fn() -> bool) {
            let begun = Instant::now();
            while !is_so() {
                let is_late = begun.elapsed() > Duration::from_secs(30);
                assert!(!is_late, "not so: {what}\n{self}");
                std::thread::sleep(Duration::from_millis(10));
            }
        }
    }

    impl fmt::Display for Since<'_> {
        fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
            let first = self.0.leader.id;
            writeln!(
                f,
                "the terminal's is {}; pid, parent, start, in its job, program:",
                first.pid
            )?;
            let mut all = self.all();
            all.sort_by_key(|(id, ..)| id.start);
            for (id, parent, is_in, program) in all {
                let after = (id.start.cast_signed() - first.start.cast_signed()) / 10;
                writeln!(f, "{} {parent} {after} µs {is_in} {}", id.pid, program.display())?;
            }
            Ok(())
        }
    }

    #[test]
    fn gits_bash_is_in_front_at_its_prompt_and_a_program_while_it_runs() {
        let Some(bash) = gits_bash() else {
            eprintln!("skipped: Git for Windows isn't here");
            return;
        };
        let home = tempfile::tempdir().unwrap();
        let root = std::env::var_os("SystemRoot").unwrap();
        let environment = Environment::empty()
            .with("PATH", Path::new(&root).join("System32"))
            .with("SystemRoot", root)
            .with("HOME", home.path())
            .with("PS1", "$ ");
        let command = Command::new(bash, environment).args(["--noprofile", "--norc", "-i"]);
        let processes = Processes::new(Guard::Nobody).unwrap();
        let pty = processes.open_pty(command, PtySize::cells(24, 100)).unwrap();
        let member = pty.member.clone();
        let since = Since(&member);
        let shell = pty.id().pid;
        // On a thread, so that what never comes is said and not waited for.
        let said = Arc::new(Mutex::new((Vec::new(), None)));
        let (hearing, mut reader) = (said.clone(), pty.reader());
        let reads = std::thread::spawn(move || {
            let mut buffer = [0; 1024];
            loop {
                match reader.read(&mut buffer) {
                    Ok(count @ 1..) => {
                        hearing.lock().unwrap().0.extend_from_slice(&buffer[..count]);
                    }
                    end => {
                        hearing.lock().unwrap().1 = Some(end);
                        return;
                    }
                }
            }
        });
        let shows = |word: &str| {
            let what = fmt::from_fn(|f| {
                let (said, end) = &*said.lock().unwrap();
                let (text, all) = (shown(said), String::from_utf8_lossy(said));
                write!(f, "{word:?} is in {text:?}, by {all:?}, whose reading ended: {end:?}")
            });
            since.until(what, || shown(&said.lock().unwrap().0).contains(word));
        };
        let mut writer = pty.writer();
        let mut say = |text: &str| writer.write_all(text.as_bytes()).unwrap();
        // All of it is told at once: a run elsewhere takes its time.
        let mut wrong = Vec::new();
        let mut is = |what: &str, found: String, expected: String| {
            if found != expected {
                wrong.push(format!("{what}: {found} and not {expected}; {since}"));
            }
        };
        let front = || pty.foreground().unwrap_or_default().to_string();

        shows("$ ");
        is("in front at the prompt", front(), shell.to_string());

        // Git's bash has what it starts leave the job. If that is no longer
        // so, the limit is gone that `hang_up` and docs/rust.md tell of.
        let place = |is_in: bool| if is_in { "in the job" } else { "apart" }.to_owned();
        say("findstr.exe one\r");
        let (program, is_in) = since.begun("findstr.exe");
        is("Windows' own", place(is_in), place(false));
        is("in front, Windows' own", front(), program.pid.to_string());
        say("\x03");
        since.until("findstr ends", || !program.is_running());
        since.until("the shell is in front again", || pty.foreground() == Some(shell));

        // Git's own are started through one that has ended by then, so nothing
        // says any more whose they are.
        say("sed -u s/h/w/\r");
        say("hello\r");
        shows("wello");
        let (program, is_in) = since.begun("sed.exe");
        is("Git's own", place(is_in), place(false));
        is("in front, Git's own", front(), shell.to_string());
        say("\x04");
        since.until("sed ends", || !program.is_running());

        // They end with their console.
        say("sed -u s/h/w/ | findstr.exe one\r");
        let ends = ["sed.exe", "findstr.exe", "bash.exe"];
        since.begun("sed.exe");
        since.begun("findstr.exe");
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
        drop(pty);
        reads.join().unwrap();
        since.until("all of them end", || ends.iter().all(|name| since.named(name).is_none()));
    }
}
