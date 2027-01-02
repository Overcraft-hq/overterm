//! What is there when a detached program ends, though the app may not be: the
//! app's own program again, started with an argument of its own.
//!
//! The app has no console, being made for windows, and neither has its
//! launcher: nobody can press Ctrl-Break for it. So who wants to interrupt the
//! program rings an event whose name follows from the launcher's id, and the
//! launcher presses the key in the program's console. It hears nothing of that
//! itself: the program is in a group of its own.
//!
//! The program is in a job of its own too, which the launcher ends once the
//! program has ended. That it ends with the launcher's handle is taken from it
//! before: a launcher that is killed leaves the program running.

#![allow(unsafe_code, reason = "a handle that was handed on by its number")]

use std::ffi::OsString;
use std::io;
use std::os::windows::io::{AsHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use windows::Win32::Foundation::{ERROR_INVALID_PARAMETER, HANDLE};

use super::job::Job;
use super::leader::code;
use super::line::Word;
use super::script::Start;
use super::spawn::{How, Plan, Started};
use super::warden::{press, press_for};
use crate::process::outcome::{Listed, One, end_the_rest};
use crate::process::{Began, Command, Environment, Exit, Outcome, ProcessError, ProcessId, Stream};
use crate::sealed::Lent;
use crate::win32::{Event, inheritable, owned, raw, wait_for};

pub(super) const ARGUMENT: &str = "--overterm-launch";

/// How long a program may take from its start to its console.
const CONSOLE: Duration = Duration::from_secs(2);

/// What is rung to interrupt the program that `launcher` launched. Whoever
/// comes first makes it: the app does before the launcher runs.
pub(super) fn bell(launcher: &ProcessId) -> io::Result<Event> {
    Event::named(&name(launcher))
}

/// Rings it. False when `id` is no launcher, or none of this logon.
pub(super) fn interrupt(id: &ProcessId) -> bool {
    Event::find(&name(id)).is_some_and(|bell| {
        bell.ring();
        true
    })
}

fn name(launcher: &ProcessId) -> String {
    format!(r"Local\overterm-launcher-{launcher}")
}

/// The launcher in place of `command`, with all that was to be the program's.
/// The copy it reads stays the caller's until the launcher runs.
pub(super) fn plan(
    launcher: &Path,
    mut command: Command,
    outcome: &Path,
    helpers: &str,
) -> Result<(Plan, Option<Lent>), ProcessError> {
    if command.confined.is_some() {
        return Err(ProcessError::Refused("a confined program ends with the app"));
    }
    // What the launcher could only say as a number.
    let folder = command.directory.as_deref();
    Start::of(&command.program, &command.arguments, &command.environment, folder)?;
    let lent = command.lent.take();
    // The launcher closes it before it deletes the copy, so it is told which
    // of its handles that is.
    let open = lent.as_ref().and_then(|lent| lent.0.file()).map(inheritable).transpose();
    let open = open.map_err(ProcessError::io("prepare a program's files"))?;
    let copy = lent.as_ref().map(|lent| lent.name().to_owned()).unwrap_or_default();
    let number = open.as_ref().map_or(0, |open| raw(open).0 as usize);
    let mut words: Vec<Word> = [
        ARGUMENT.into(),
        outcome.into(),
        helpers.into(),
        copy,
        number.to_string().into(),
        OsString::from(command.program),
    ]
    .map(Word::Argument)
    .into();
    for word in command.arguments {
        match word {
            Word::Argument(_) => words.push(word),
            Word::Raw(_) => {
                return Err(ProcessError::Refused("a launched program has whole arguments only"));
            }
        }
    }
    let command = Command { program: launcher.to_owned(), arguments: words, ..command };
    let mut plan = Plan::new(command)?;
    plan.handles.extend(open);
    Ok((plan, lent))
}

/// The launcher's whole life. What it ends with is as the program did, for an
/// app that is still there to see it.
pub(super) fn launch(mut arguments: impl Iterator<Item = OsString>) -> i32 {
    // Its streams are the program's, and get no word of its own.
    std::panic::set_hook(Box::new(|_| {}));
    let mut next = || arguments.next();
    let (Some(file), Some(helpers), Some(copy), Some(number), Some(program)) =
        (next(), next(), next(), next(), next())
    else {
        return 125;
    };
    let (file, helpers) = (PathBuf::from(file), helpers.to_string_lossy());
    let number = number.to_str().and_then(|number| number.parse::<usize>().ok()).unwrap_or(0);
    // SAFETY: the app had this process inherit the handle for this alone, and
    // tells nobody else of its number.
    let open = (number != 0).then(|| unsafe { owned(HANDLE(number as *mut _)) });
    let (outcome, left) = run(&PathBuf::from(program), arguments, open, &file, &helpers);
    if !copy.is_empty() {
        let copy = Path::new(&copy);
        // Nobody has it open any more but what looks at each new file for a
        // moment. Unless somebody was left: it may have inherited the
        // program's handle, and goes on for as long as it likes. Nobody is to
        // wait for that before they are told that it is there. The copy is for
        // who empties the run's folder then.
        let _ = match left.is_empty() {
            true => crate::sealed::remove(copy),
            false => std::fs::remove_file(copy),
        };
    }
    // Nobody is there to be told that it can't be written. An app that is still there
    // sees the code.
    let _ = outcome.write(&file, &left);
    outcome.code()
}

fn run(
    program: &Path,
    arguments: impl Iterator<Item = OsString>,
    open: Option<OwnedHandle>,
    file: &Path,
    helpers: &str,
) -> (Outcome, Vec<ProcessId>) {
    let started =
        bell(&ProcessId::current()).map_err(ProcessError::io("listen")).and_then(|bell| {
            if bell.is_rung() {
                return Ok(None);
            }
            // Whoever comes after couldn't tell otherwise whether it had started.
            Began::Starting.write(file).map_err(ProcessError::io("write it down"))?;
            let (started, job) = start(program, arguments, open)?;
            Ok(Some((bell, started, job)))
        });
    let (bell, started, job) = match started {
        Ok(Some(started)) => started,
        Ok(None) => return (Outcome::Interrupted, Vec::new()),
        Err(error) => return (Outcome::NotStarted(number(&error)), Vec::new()),
    };
    if let Some(id) = ProcessId::of(started.pid) {
        let _ = Began::As(id).write(file);
    }
    let mut was_interrupted = false;
    loop {
        match wait_for(&[raw(&started.process), bell.raw()], None) {
            Some(0) => break,
            Some(_) => {
                was_interrupted = true;
                interrupt_program(&started);
            }
            None => {}
        }
    }
    let exit = code(raw(&started.process));
    let outcome = Outcome::Ended(exit.map_or(Exit::Unknown, |code| Exit::Code(code.cast_signed())));
    // A job counts none any more a moment before the last of them has ended.
    let mut ending = Vec::new();
    if helpers.is_empty() {
        ending.extend(job.listed().pids.into_iter().filter_map(ProcessId::of));
        let _ = job.terminate();
    }
    // Who is behind a script is in its console, and in the group that it led.
    let pass_on = |behind: &ProcessId| {
        if bell.is_rung() {
            press_for(behind.pid(), started.pid);
        }
    };
    end_the_rest(outcome, was_interrupted, file, program, helpers, pass_on, || {
        let listed = job.listed();
        let rest = listed.pids.into_iter().filter_map(ProcessId::of);
        let rest = rest.filter(|id| !id.is_a_consoles_host());
        // Where nobody is to stay, those too that can't be asked about.
        ending.retain(ProcessId::is_running);
        let is_whole =
            listed.is_whole && ending.is_empty() && (!helpers.is_empty() || job.is_empty());
        Listed { all: rest.map(One::of).collect(), is_whole }
    })
}

fn start(
    program: &Path,
    arguments: impl Iterator<Item = OsString>,
    open: Option<OwnedHandle>,
) -> Result<(Started, Job), ProcessError> {
    let own = |stream: io::Result<OwnedHandle>| {
        stream.map(|stream| Stream::File(stream.into())).unwrap_or_default()
    };
    // A name that begins with `=` is `cmd`'s own way to remember folders.
    let environment: Environment = std::env::vars_os()
        .filter(|(name, _)| !name.as_encoded_bytes().starts_with(b"="))
        .collect();
    let mut command = Command::new(program, environment)
        .args(arguments)
        .stdin(own(io::stdin().as_handle().try_clone_to_owned()))
        .stdout(own(io::stdout().as_handle().try_clone_to_owned()))
        .stderr(own(io::stderr().as_handle().try_clone_to_owned()));
    if let Some(open) = open {
        // From here on the program alone keeps the copy as it is.
        command = command.keeps_open(open);
    }
    let failed = || ProcessError::io("make a job for a program");
    let job = Job::new().map_err(failed())?;
    job.let_go().map_err(failed())?;
    let (started, _) = Plan::new(command)?
        .start(How::Beside, &job)
        .map_err(|source| ProcessError::Start { program: program.to_owned(), source })?;
    Ok((started, job))
}

fn number(error: &ProcessError) -> i32 {
    let source = match error {
        ProcessError::Start { source, .. } | ProcessError::Io { source, .. } => source,
        _ => return ERROR_INVALID_PARAMETER.0.cast_signed(),
    };
    source.raw_os_error().unwrap_or(0)
}

/// Its console is there a moment after it is, and for one made for windows
/// never.
fn interrupt_program(started: &Started) {
    let until = Instant::now() + CONSOLE;
    while !press(started.pid) && Instant::now() < until {
        if wait_for(&[raw(&started.process)], Some(Duration::from_millis(20))).is_some() {
            return;
        }
    }
}
