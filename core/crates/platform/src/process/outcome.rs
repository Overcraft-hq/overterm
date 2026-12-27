use std::io::{self, Write};
use std::path::{Path, PathBuf};

use super::{Command, Exit, ProcessError, ProcessId};

/// How a program ended that was started with
/// [`hold_launched`](super::Processes::hold_launched), as its launcher wrote it
/// down. Nothing of the program's is in there: not its name, no argument, no
/// variable, no output.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Ended(Exit),
    /// It never ran, for this reason, by the system's number.
    NotStarted(i32),
    /// It never ran: it was to be interrupted before it began.
    Interrupted,
}

impl Outcome {
    /// `None` while it runs, and for good where the launcher was killed or the
    /// computer went down. So the launcher is looked for first
    /// ([`ProcessId::is_running`](super::ProcessId::is_running)) and this read
    /// after. Once it is there, the program's helpers have ended too.
    pub fn read(file: &Path) -> io::Result<Option<Self>> {
        Ok(Self::read_all(file)?.map(|(outcome, _)| outcome))
    }

    /// What the program had started and left running, besides its helpers. They
    /// may have ended since.
    pub fn left(file: &Path) -> io::Result<Vec<ProcessId>> {
        Ok(Self::read_all(file)?.map(|(_, left)| left).unwrap_or_default())
    }

    fn read_all(file: &Path) -> io::Result<Option<(Self, Vec<ProcessId>)>> {
        let Some(text) = read(file)? else { return Ok(None) };
        let parsed = text.strip_suffix('\n').and_then(|text| {
            let mut lines = text.split('\n');
            let outcome = Self::parse(lines.next()?)?;
            let left = lines.map(|line| line.strip_prefix("left ")?.parse().ok());
            Some((outcome, left.collect::<Option<Vec<_>>>()?))
        });
        parsed.map(Some).ok_or_else(|| odd("it says no outcome"))
    }

    fn parse(line: &str) -> Option<Self> {
        let (word, number) = line
            .split_once(' ')
            .map_or((line, None), |(word, number)| (word, Some(number.parse().ok())));
        match (word, number) {
            ("code", Some(Some(code))) => Some(Self::Ended(Exit::Code(code))),
            ("signal", Some(Some(signal))) => Some(Self::Ended(Exit::Signal(signal))),
            ("ended", None) => Some(Self::Ended(Exit::Unknown)),
            ("error", Some(Some(error))) => Some(Self::NotStarted(error)),
            ("interrupted", None) => Some(Self::Interrupted),
            _ => None,
        }
    }

    fn text(self) -> String {
        match self {
            Self::Ended(Exit::Code(code)) => format!("code {code}\n"),
            Self::Ended(Exit::Signal(signal)) => format!("signal {signal}\n"),
            Self::Ended(Exit::Unknown) => "ended\n".to_owned(),
            Self::NotStarted(error) => format!("error {error}\n"),
            Self::Interrupted => "interrupted\n".to_owned(),
        }
    }

    /// Once this is there nobody needs what was written at the beginning.
    pub(crate) fn write(self, file: &Path, left: &[ProcessId]) -> io::Result<()> {
        let left = left.iter().map(|id| format!("left {id}\n"));
        write(file, &(self.text() + &left.collect::<String>()))?;
        let _ = std::fs::remove_file(beginning(file));
        Ok(())
    }

    /// What the launcher ends with, as a shell says it.
    pub(crate) fn code(self) -> i32 {
        match self {
            Self::Ended(exit) => exit.shell_code().unwrap_or(125),
            Self::NotStarted(_) => 127,
            Self::Interrupted => 130,
        }
    }
}

/// How far the start of a [launched](super::Processes::hold_launched) program has
/// come, as its launcher writes it down beside the outcome. It is gone once there is
/// that.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Began {
    /// The program was never started: this is written before it is.
    No,
    /// It may have been.
    Starting,
    /// It runs its own code, or did. So it hears an interrupt from here on, and it is
    /// known whether it still runs when its launcher was killed.
    As(ProcessId),
}

impl Began {
    pub fn read(outcome: &Path) -> io::Result<Self> {
        match read(&beginning(outcome))?.as_deref() {
            None => Ok(Self::No),
            Some("starting\n") => Ok(Self::Starting),
            Some(text) => {
                let id = text.strip_suffix('\n').and_then(|id| id.parse().ok());
                id.map(Self::As).ok_or_else(|| odd("it says no beginning"))
            }
        }
    }

    pub(crate) fn write(self, outcome: &Path) -> io::Result<()> {
        let text = match self {
            Self::No => return Ok(()),
            Self::Starting => "starting\n".to_owned(),
            Self::As(id) => format!("{id}\n"),
        };
        write(&beginning(outcome), &text)
    }
}

fn beginning(outcome: &Path) -> PathBuf {
    let mut name = outcome.as_os_str().to_owned();
    name.push(".began");
    name.into()
}

fn read(file: &Path) -> io::Result<Option<String>> {
    match std::fs::read_to_string(file) {
        Ok(text) => Ok(Some(text)),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

/// There whole or not at all, also when the computer goes down.
fn write(file: &Path, text: &str) -> io::Result<()> {
    let folder = file.parent().unwrap_or(file);
    let mut part = tempfile::Builder::new().prefix(".outcome-").tempfile_in(folder)?;
    part.write_all(text.as_bytes())?;
    part.as_file().sync_all()?;
    part.persist(file)?;
    // Its name is the folder's, which is written by itself. Windows opens no folder to
    // write it, and keeps a journal of its names.
    #[cfg(unix)]
    std::fs::File::open(folder)?.sync_all()?;
    Ok(())
}

fn odd(what: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, what)
}

/// What a program that has ended left behind, `rest`, by what becomes of it.
pub(crate) struct Rest {
    /// The program itself. What was started was something before it that didn't wait: a
    /// script by the same name, which an interrupt has ended.
    pub(crate) program: Option<ProcessId>,
    /// Its helpers that serve nobody any more.
    pub(crate) helpers: Vec<ProcessId>,
    pub(crate) others: Vec<ProcessId>,
}

impl Rest {
    /// `helpers` is how the names of those begin, `""` for whatever there is.
    pub(crate) fn of(rest: Vec<ProcessId>, program: &Path, helpers: &str) -> Self {
        let name = |id: &ProcessId| {
            let program = id.program()?;
            Some(program.file_name()?.to_string_lossy().into_owned())
        };
        if helpers.is_empty() {
            return Self { program: None, helpers: rest, others: Vec::new() };
        }
        let own = program.file_name().map(|name| name.to_string_lossy());
        let is_program = |id: &&ProcessId| own.is_some() && name(id).as_deref() == own.as_deref();
        if let Some(program) = rest.iter().find(is_program).copied() {
            return Self { program: Some(program), helpers: Vec::new(), others: Vec::new() };
        }
        let is_helper = |id: &ProcessId| {
            // One whose parent goes on is of use to that.
            let parent = id.parent().filter(|parent| rest.contains(parent));
            parent.is_none() && name(id).is_some_and(|name| name.starts_with(helpers))
        };
        let (helpers, others) = rest.iter().copied().partition(is_helper);
        Self { program: None, helpers, others }
    }
}

/// What the launcher could only say in the file is said before it is started.
pub(crate) fn check(command: &Command, outcome: &Path) -> Result<(), ProcessError> {
    if !outcome.is_absolute() {
        return Err(ProcessError::Refused("the file for the outcome is named by its full path"));
    }
    // It would be taken for this program's.
    if outcome.symlink_metadata().is_ok() {
        return Err(ProcessError::Refused("the file for the outcome is there already"));
    }
    let program = &command.program;
    if !program.is_absolute() {
        return Err(ProcessError::Refused("a program is named by its full path"));
    }
    if let Some(folder) = command.directory.as_ref().filter(|folder| !folder.is_dir()) {
        let (program, folder) = (program.clone(), folder.clone());
        return Err(ProcessError::NoFolder { program, folder });
    }
    match program.metadata() {
        Ok(_) => Ok(()),
        Err(source) => Err(ProcessError::Start { program: program.clone(), source }),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_outcome_is_read_back() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("outcome");
        assert_eq!(Outcome::read(&file).unwrap(), None);
        for outcome in [
            Outcome::Ended(Exit::Code(0)),
            Outcome::Ended(Exit::Code(-1_073_741_510)),
            Outcome::Ended(Exit::Signal(9)),
            Outcome::Ended(Exit::Unknown),
            Outcome::NotStarted(13),
            Outcome::Interrupted,
        ] {
            for left in [&[][..], &[ProcessId::current(), ProcessId::current()]] {
                Began::Starting.write(&file).unwrap();
                outcome.write(&file, left).unwrap();
                assert_eq!(Outcome::read(&file).unwrap(), Some(outcome));
                assert_eq!(Outcome::left(&file).unwrap(), left);
            }
        }
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 1);
    }

    #[test]
    fn a_beginning_is_read_back() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("outcome");
        for began in [Began::No, Began::Starting, Began::As(ProcessId::current())] {
            began.write(&file).unwrap();
            assert_eq!(Began::read(&file).unwrap(), began);
        }
        std::fs::write(beginning(&file), "4711\n").unwrap();
        assert!(Began::read(&file).is_err());
    }

    /// Success is said by one text alone.
    #[test]
    fn what_says_no_outcome_is_an_error() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("outcome");
        for text in [
            "",
            "code 0",
            "code\n",
            "code \n",
            "code 0 0\n",
            "ended 0\n",
            "0\n",
            "code 0\nleft\n",
            "code 0\nleft 1\n",
            "code 0\n\n",
        ] {
            std::fs::write(&file, text).unwrap();
            assert!(Outcome::read(&file).is_err(), "{text:?}");
        }
    }
}
