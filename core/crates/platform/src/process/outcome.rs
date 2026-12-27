use std::io::{self, Write};
use std::path::Path;

use super::{Command, Exit, ProcessError};

/// How a program ended that was started with
/// [`hold_launched`](super::Processes::hold_launched), as its launcher wrote it
/// down. One line, and nothing of the program's: not its name, no argument, no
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
    /// after. Once it is there, all that the program had started has ended too.
    pub fn read(file: &Path) -> io::Result<Option<Self>> {
        match std::fs::read_to_string(file) {
            Ok(text) => Self::parse(&text)
                .map(Some)
                .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "it says no outcome")),
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
            Err(error) => Err(error),
        }
    }

    fn parse(text: &str) -> Option<Self> {
        let line = text.strip_suffix('\n')?;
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

    /// There whole or not at all, also when the computer goes down.
    pub(crate) fn write(self, file: &Path) -> io::Result<()> {
        let folder = file.parent().unwrap_or(file);
        let mut part = tempfile::Builder::new().prefix(".outcome-").tempfile_in(folder)?;
        part.write_all(self.text().as_bytes())?;
        part.as_file().sync_all()?;
        part.persist(file)?;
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
            outcome.write(&file).unwrap();
            assert_eq!(Outcome::read(&file).unwrap(), Some(outcome));
        }
        assert_eq!(std::fs::read_dir(folder.path()).unwrap().count(), 1);
    }

    /// Success is said by one text alone.
    #[test]
    fn what_says_no_outcome_is_an_error() {
        let folder = tempfile::tempdir().unwrap();
        let file = folder.path().join("outcome");
        for text in ["", "code 0", "code\n", "code \n", "code 0 0\n", "ended 0\n", "0\n"] {
            std::fs::write(&file, text).unwrap();
            assert!(Outcome::read(&file).is_err(), "{text:?}");
        }
    }
}
