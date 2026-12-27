//! Starting a child: `CreateProcessW`, given exactly what it is to have.
//!
//! - **The job is given with the start** (`PROC_THREAD_ATTRIBUTE_JOB_LIST`):
//!   there is no moment when the child runs outside it, and an app killed
//!   right then leaves nothing. But for one that has to leave a job first
//!   ([`Plan::leave`]).
//! - **The handles too** (`PROC_THREAD_ATTRIBUTE_HANDLE_LIST`): the child has
//!   its three streams, what it was given to keep open and no other of ours,
//!   whatever else can be inherited.
//! - **And the container of a confined one**, which could not be put in it
//!   once it runs.
//! - **A program on a terminal** gets the terminal and no handle at all; what
//!   this process has for its own streams would otherwise be passed on.

#![allow(
    unsafe_code,
    reason = "the standard library can't start a program in a job or on a ConPTY"
)]

use std::ffi::c_void;
use std::fs::File;
use std::io;
use std::os::windows::io::OwnedHandle;
use std::path::Path;

use windows::Win32::Foundation::{HANDLE, INVALID_HANDLE_VALUE};
use windows::Win32::System::Console::HPCON;
use windows::Win32::System::Threading::{
    CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW, CREATE_SUSPENDED,
    CREATE_UNICODE_ENVIRONMENT, CreateProcessW, DETACHED_PROCESS, DeleteProcThreadAttributeList,
    EXTENDED_STARTUPINFO_PRESENT, InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST,
    PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROC_THREAD_ATTRIBUTE_JOB_LIST,
    PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE, PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES,
    PROCESS_CREATION_FLAGS, PROCESS_INFORMATION, ResumeThread, STARTF_USESTDHANDLES,
    STARTUPINFOEXW, TerminateProcess, UpdateProcThreadAttribute,
};
use windows::core::{PCWSTR, PWSTR};

use super::container::{Container, Passing};
use super::job::Job;
use super::line::{environment_block, wide};
use super::script::{Start, system};
use crate::process::{Command, ProcessError, Stream};
use crate::sealed::Lent;
use crate::win32::{error, inheritable, owned, plain, raw};

/// Everything a child is given, in the form the system takes.
pub(super) struct Plan {
    program: Vec<u16>,
    line: Vec<u16>,
    environment: Vec<u16>,
    directory: Option<Vec<u16>>,
    /// Its three streams and then what it only keeps open. Empty for one on a
    /// terminal.
    pub(super) handles: Vec<OwnedHandle>,
    container: Option<Container>,
    lent: Option<Lent>,
}

/// How it is to run.
#[derive(Clone, Copy)]
pub(super) enum How {
    /// With no window, and a group of its own that Ctrl-Break can be sent to.
    Beside,
    /// The same, not begun yet, and out of the job this process is in.
    Held,
    /// On this terminal.
    On(HPCON),
}

pub(super) struct Started {
    pub(super) pid: u32,
    pub(super) process: OwnedHandle,
    /// Of a confined one that isn't the person's app's.
    pub(super) passing: Option<Passing>,
    /// What it reads, to be deleted after it.
    pub(super) lent: Option<Lent>,
    /// It is in the job of somebody else, whose end may be its own.
    pub(super) is_in_anothers: bool,
}

impl Plan {
    /// `command`'s streams that are piped must have been replaced by now.
    pub(super) fn new(mut command: Command) -> Result<Self, ProcessError> {
        // The system puts the container's folder in place of it, and starts
        // nothing without one to replace.
        if command.confined.is_some() && (command.lent.is_some() || !command.kept.is_empty()) {
            return Err(ProcessError::Refused("a confined program has its three streams alone"));
        }
        if command.confined.is_some() && command.environment.get("LOCALAPPDATA").is_none() {
            command.environment.set("LOCALAPPDATA", system());
        }
        let streams = [(true, command.stdin), (false, command.stdout), (false, command.stderr)];
        let mut plan = Self::on_a_terminal(
            &command.program,
            &command.arguments,
            &command.environment,
            command.directory.as_deref(),
        )?;
        for (is_input, stream) in streams {
            let file = match stream {
                Stream::File(file) => file,
                Stream::Null => File::options()
                    .read(is_input)
                    .write(!is_input)
                    .open("NUL")
                    .map_err(ProcessError::io("open NUL"))?,
                Stream::Piped => {
                    return Err(ProcessError::Refused("its output can't go to the app here"));
                }
            };
            let handle = inheritable(&file).map_err(ProcessError::io("prepare a program's files"));
            plan.handles.push(handle?);
        }
        let lent = command.lent.as_ref().and_then(|lent| lent.0.file()).map(inheritable);
        for handle in lent.into_iter().chain(command.kept.iter().map(inheritable)) {
            plan.handles.push(handle.map_err(ProcessError::io("prepare a program's files"))?);
        }
        plan.lent = command.lent;
        if command.confined.is_some() {
            let container = Container::new().map_err(ProcessError::io("confine a program"));
            plan.container = Some(container?);
            // It can't read this process's folder.
            if plan.directory.is_none() {
                plan.directory = Some(wide(system().as_os_str())?);
            }
        }
        Ok(plan)
    }

    pub(super) fn on_a_terminal(
        program: &Path,
        arguments: &[super::line::Word],
        environment: &crate::process::Environment,
        directory: Option<&Path>,
    ) -> Result<Self, ProcessError> {
        // A relative one would be looked for in this process's folder, the
        // child's and all of PATH.
        if !program.is_absolute() {
            return Err(ProcessError::Refused("a program is named by its full path"));
        }
        let start = Start::of(program, arguments, environment, directory)?;
        let directory = directory.map(|folder| wide(plain(folder).as_os_str())).transpose()?;
        Ok(Self {
            line: start.line,
            program: wide(start.program.as_os_str())?,
            environment: environment_block(&start.environment)?,
            directory,
            handles: Vec::new(),
            container: None,
            lent: None,
        })
    }

    /// Starts it in `job`. The second handle is its first thread's.
    pub(super) fn start(self, how: How, job: &Job) -> io::Result<(Started, OwnedHandle)> {
        let mut flags = EXTENDED_STARTUPINFO_PRESENT | CREATE_UNICODE_ENVIRONMENT;
        match how {
            // In a group of its own Ctrl-C is off, which a shell needs.
            How::On(_) => {}
            // A console is another program, and one that talks to it.
            How::Beside if self.container.is_some() => flags |= DETACHED_PROCESS,
            How::Beside => flags |= CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP,
            How::Held => {
                flags |= CREATE_NO_WINDOW | CREATE_NEW_PROCESS_GROUP | CREATE_SUSPENDED;
            }
        }
        let (mut started, thread) = match how {
            How::Held if super::job::is_this_in_any() => self.leave(how, job, flags)?,
            _ => self.create(how, Some(job), flags)?,
        };
        started.passing = self.container.and_then(Container::passing);
        started.lent = self.lent;
        Ok((started, thread))
    }

    /// Starts it out of the jobs this process is in, as far as they let it.
    /// They may do so in part: one job can be in another. So the process is
    /// asked whether it still is in any, which it can only be while it isn't in
    /// `job`. An app that is killed just then leaves one that never runs.
    fn leave(
        &self,
        how: How,
        job: &Job,
        flags: PROCESS_CREATION_FLAGS,
    ) -> io::Result<(Started, OwnedHandle)> {
        let mut away = self.create(how, None, flags | CREATE_BREAKAWAY_FROM_JOB);
        // Refused where nobody may leave, or everybody does without asking.
        if away.as_ref().is_err_and(|error| error.kind() == io::ErrorKind::PermissionDenied) {
            away = self.create(how, None, flags);
        }
        let (mut started, thread) = away?;
        started.is_in_anothers = super::job::is_in_any(raw(&started.process));
        if let Err(error) = job.take(raw(&started.process)) {
            // SAFETY: the handle is its own, with every right to it.
            let _ = unsafe { TerminateProcess(raw(&started.process), super::job::KILLED) };
            return Err(error);
        }
        Ok((started, thread))
    }

    fn create(
        &self,
        how: How,
        job: Option<&Job>,
        flags: PROCESS_CREATION_FLAGS,
    ) -> io::Result<(Started, OwnedHandle)> {
        let jobs = job.map(|job| [job.raw()]);
        let handles: Vec<HANDLE> = self.handles.iter().map(raw).collect();
        let capabilities = self.container.as_ref().map(Container::capabilities);
        let mut attributes = Attributes::new(3)?;
        if let Some(jobs) = &jobs {
            let size = size_of_val(jobs);
            attributes.set(PROC_THREAD_ATTRIBUTE_JOB_LIST, jobs.as_ptr().cast(), size)?;
        }
        if let Some(capabilities) = &capabilities {
            let size = size_of_val(capabilities);
            let capabilities = (&raw const *capabilities).cast();
            attributes.set(PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES, capabilities, size)?;
        }
        let mut startup = STARTUPINFOEXW::default();
        startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        if let How::On(console) = how {
            // The value is the console itself and not where it is.
            let console_size = size_of::<HPCON>();
            attributes.set(
                PROC_THREAD_ATTRIBUTE_PSEUDOCONSOLE,
                console.0 as *const c_void,
                console_size,
            )?;
            startup.StartupInfo.hStdInput = INVALID_HANDLE_VALUE;
            startup.StartupInfo.hStdOutput = INVALID_HANDLE_VALUE;
            startup.StartupInfo.hStdError = INVALID_HANDLE_VALUE;
        } else {
            let size = size_of_val(handles.as_slice());
            attributes.set(PROC_THREAD_ATTRIBUTE_HANDLE_LIST, handles.as_ptr().cast(), size)?;
            startup.StartupInfo.hStdInput = handles[0];
            startup.StartupInfo.hStdOutput = handles[1];
            startup.StartupInfo.hStdError = handles[2];
        }
        startup.lpAttributeList = attributes.raw();

        // The system writes into the line.
        let mut line = self.line.clone();
        let directory = self.directory.as_ref();
        let mut started = PROCESS_INFORMATION::default();
        // SAFETY: every text is ended by a zero, the environment by two, and
        // all of them, the attributes and what they point at are there until
        // the call returns. Its two handles are nobody else's.
        unsafe {
            CreateProcessW(
                PCWSTR(self.program.as_ptr()),
                Some(PWSTR(line.as_mut_ptr())),
                None,
                None,
                !handles.is_empty(),
                flags,
                Some(self.environment.as_ptr().cast()),
                directory.map_or(PCWSTR::null(), |directory| PCWSTR(directory.as_ptr())),
                &raw const startup.StartupInfo,
                &raw mut started,
            )
            .map_err(error)?;
            let thread = owned(started.hThread);
            let process = owned(started.hProcess);
            let pid = started.dwProcessId;
            let started =
                Started { pid, process, passing: None, lent: None, is_in_anothers: false };
            Ok((started, thread))
        }
    }
}

/// A list of what a start is given beyond its arguments.
struct Attributes(Vec<usize>);

impl Attributes {
    fn new(count: u32) -> io::Result<Self> {
        let mut size = 0;
        // SAFETY: without a list it only says how large one is; it calls that
        // an error.
        let _ = unsafe { InitializeProcThreadAttributeList(None, count, None, &raw mut size) };
        let mut list = Self(vec![0; size.div_ceil(size_of::<usize>())]);
        // SAFETY: the list is as large as was asked for.
        unsafe { InitializeProcThreadAttributeList(Some(list.raw()), count, None, &raw mut size) }
            .map_err(error)?;
        Ok(list)
    }

    fn raw(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        LPPROC_THREAD_ATTRIBUTE_LIST(self.0.as_mut_ptr().cast())
    }

    /// `value` stays where it is until the start: only its place is kept.
    fn set(&mut self, attribute: u32, value: *const c_void, size: usize) -> io::Result<()> {
        // SAFETY: the list was made for as many as are set.
        unsafe {
            UpdateProcThreadAttribute(
                self.raw(),
                0,
                attribute as usize,
                Some(value),
                size,
                None,
                None,
            )
        }
        .map_err(error)
    }
}

impl Drop for Attributes {
    fn drop(&mut self) {
        // SAFETY: it was made whole, or `new` gave none.
        unsafe { DeleteProcThreadAttributeList(self.raw()) };
    }
}

/// Lets one run that was [held](How::Held), by its first thread.
pub(super) fn resume(thread: &OwnedHandle) -> io::Result<()> {
    // SAFETY: the handle is a thread's, with every right to it.
    if unsafe { ResumeThread(raw(thread)) } == u32::MAX {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

pub(super) fn start_error(
    program: &Path,
    folder: Option<&Path>,
    source: io::Error,
) -> ProcessError {
    match folder {
        Some(folder) if !folder.is_dir() => {
            ProcessError::NoFolder { program: program.to_owned(), folder: folder.to_owned() }
        }
        _ => ProcessError::Start { program: program.to_owned(), source },
    }
}
