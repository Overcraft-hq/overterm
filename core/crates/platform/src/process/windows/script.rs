//! What is started for a `.cmd` or a `.bat`. The system would start `cmd.exe`
//! with the line as it is, and `cmd` reads `&` in what was one quoted argument
//! as the next command.

use std::borrow::Cow;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};

use super::line::{Word, command_line, script_line};
use super::spawn::start_error;
use crate::process::{Environment, ProcessError, Shim};
use crate::win32::plain;

pub(super) struct Start<'a> {
    pub(super) program: PathBuf,
    pub(super) line: Vec<u16>,
    pub(super) environment: Cow<'a, Environment>,
}

impl<'a> Start<'a> {
    /// `program` itself if it is no script.
    pub(super) fn of(
        program: &Path,
        words: &[Word],
        environment: &'a Environment,
        folder: Option<&Path>,
    ) -> Result<Self, ProcessError> {
        let mut words = Cow::Borrowed(words);
        let mut environment = Cow::Borrowed(environment);
        let mut next = plain(program);
        // yarn's starts one of npm's, which starts node: that is three.
        for _ in 0..8 {
            if !is_script(&next) {
                let line = command_line(&next, &words)?;
                return Ok(Self { program: next, line, environment });
            }
            // `cmd` would only say so, and in the person's language.
            if let Err(error) = next.metadata() {
                return Err(start_error(program, folder, error));
            }
            let shim = Shim::read(&next);
            let starts = shim.and_then(|shim| Some((shim.program(&environment)?, shim)));
            let Some((starts, shim)) = starts else {
                let cmd = cmd();
                let line = script_line(&cmd, &next, &words)?;
                return Ok(Self { program: cmd, line, environment });
            };
            let own = shim.arguments().iter().cloned().map(Word::Argument);
            words = own.chain(words.iter().cloned()).collect();
            environment = Cow::Owned(shim.environment(environment.into_owned()));
            next = plain(&starts);
        }
        Err(ProcessError::Refused("the .cmd file starts another, that the next, and so on"))
    }
}

fn is_script(program: &Path) -> bool {
    let is =
        |ending: &OsStr| ending.eq_ignore_ascii_case("bat") || ending.eq_ignore_ascii_case("cmd");
    program.extension().is_some_and(is)
}

/// The system's own, whatever `ComSpec` says: others read a line differently.
fn cmd() -> PathBuf {
    system().join("cmd.exe")
}

/// The folder of the system's own programs.
pub(super) fn system() -> PathBuf {
    let system = std::env::var_os("SystemRoot").unwrap_or_else(|| r"C:\Windows".into());
    Path::new(&system).join("System32")
}
