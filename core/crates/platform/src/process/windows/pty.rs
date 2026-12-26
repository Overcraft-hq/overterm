use std::fmt;
use std::io::{self, Read, Write};
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use super::console::Console;
use super::pipes::{Reading, Writing};
use super::processes::{Inner, Member};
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
        let member = inner.start(command, Some(console.clone()), Signal::HangUp, false)?;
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
    /// knows better. Of `wsl` only that is seen, not what runs in it. It asks
    /// about every process, which takes milliseconds.
    pub fn foreground(&self) -> Option<u32> {
        let leader = &self.member.leader;
        leader.exit().is_none().then(|| super::front::front(leader.id, &leader.job))
    }

    /// Always `false`: how a program reads from a console is known only to
    /// those in it.
    pub fn asks_for_password(&self) -> bool {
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
    /// the app is killed only the latter does.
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
mod tests {
    use super::*;
    use crate::process::{Environment, Processes, find_program, warden::Guard};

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
        assert!(String::from_utf8_lossy(&said).contains("last words"));
        assert_eq!(pty.wait(), Exit::Code(0));
    }
}
