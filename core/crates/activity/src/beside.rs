//! What isn't read with the processes, because it takes a file or a program of
//! the system's: launchd's jobs, and on macOS what other users listen on. It
//! is asked for when somebody looks at the ports, never with every reading.

#[cfg(target_os = "macos")]
use std::path::PathBuf;
use std::sync::{Condvar, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

#[cfg(target_os = "macos")]
use jiff::Timestamp;
use overterm_platform::Platform;
use overterm_platform::process::Processes;
#[cfg(target_os = "macos")]
use overterm_platform::process::{Cancel, Command, Environment, Finished, Keep, Run};

use crate::ports::Launchd;
use crate::ports::is_plain_label;
use crate::ports::{Asked, Expected, Others};
use crate::process::Os;
#[cfg(target_os = "macos")]
use crate::system::mac::launchd::JobFiles;

/// One for the app. Whatever reads blocks: for a thread that may wait.
pub struct Sources {
    #[cfg(target_os = "macos")]
    mac: Mac,
    others: Mutex<Reading>,
    is_read: Condvar,
    /// Of a made-up computer.
    made: Option<(String, u32)>,
}

#[derive(Default)]
struct Reading {
    is_running: bool,
    /// How many have ended.
    ended: usize,
    last: Option<Asked>,
}

impl Sources {
    /// How often it is worth asking what others listen on while somebody
    /// looks: each time costs a tenth of a second of the processor.
    pub const EVERY: Duration = Duration::from_secs(10);

    pub fn new(platform: &Platform, processes: &Processes) -> Self {
        let _ = (platform, processes);
        Self {
            #[cfg(target_os = "macos")]
            mac: Mac::new(platform, processes),
            others: Mutex::default(),
            is_read: Condvar::new(),
            made: None,
        }
    }

    /// As if launchd ran `pid` for the job `label`: for a [made-up](crate::made)
    /// computer, whose processes the real one knows nothing of.
    pub fn with_job(self, label: &str, pid: u32) -> Self {
        Self { made: Some((label.to_owned(), pid)), ..self }
    }

    fn reading(&self) -> MutexGuard<'_, Reading> {
        self.others.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The jobs and sockets that launchd was told of; nothing on another
    /// system. The files are read again when their folder changed.
    pub fn launchd(&self) -> Launchd {
        #[cfg(target_os = "macos")]
        return self.mac.files.lock().unwrap_or_else(PoisonError::into_inner).read();
        #[cfg(not(target_os = "macos"))]
        Launchd::default()
    }

    /// The process that launchd runs for this user's job `label`, asked of
    /// launchd: what a program says of itself proves nothing.
    pub fn job_process(&self, label: &str) -> Option<u32> {
        if !is_plain_label(label) {
            return None;
        }
        if let Some((_, pid)) = self.made.as_ref().filter(|it| it.0 == label) {
            return Some(*pid);
        }
        #[cfg(target_os = "macos")]
        return self.mac.job_process(label);
        #[cfg(not(target_os = "macos"))]
        None
    }

    /// Whether [`ask_others`](Self::ask_others) has anybody to ask.
    pub fn can_ask_others(&self) -> bool {
        #[cfg(target_os = "macos")]
        return self.mac.nettop.is_some();
        #[cfg(not(target_os = "macos"))]
        false
    }

    /// What the list of ports says of others' listeners, from the last answer.
    /// `is_wanted`: the person wants to see them. `now`: what this user
    /// listens on ([`expected`](crate::ports::expected)).
    pub fn others(&self, is_wanted: bool, now: &Expected) -> Others {
        match Os::HERE {
            Os::Linux => return Others::Known { with_process: false },
            Os::Windows => return Others::Known { with_process: true },
            Os::Mac => {}
        }
        if !is_wanted {
            return Others::Off;
        }
        if !self.can_ask_others() {
            return Others::Unavailable("not read in a test run".to_owned());
        }
        match &self.reading().last {
            Some(asked) => Others::Asked { asked: asked.checked_again(now), every: Self::EVERY },
            None => Others::Reading,
        }
    }

    /// Asks what others listen on. One at a time: whoever comes meanwhile gets
    /// the same answer. `None` where nobody can be asked.
    pub fn ask_others(&self, expected: &Expected) -> Option<Asked> {
        if !self.can_ask_others() {
            return None;
        }
        let mut reading = self.reading();
        if reading.is_running {
            let before = reading.ended;
            while reading.ended == before {
                reading = self.is_read.wait(reading).unwrap_or_else(PoisonError::into_inner);
            }
            return reading.last.clone();
        }
        reading.is_running = true;
        drop(reading);
        // Whatever happens, whoever waits is let go.
        let mut ended = Ended { sources: self, asked: None };
        ended.asked = self.ask_nettop(expected);
        ended.asked.clone()
    }

    #[cfg(target_os = "macos")]
    fn ask_nettop(&self, expected: &Expected) -> Option<Asked> {
        self.mac.ask_nettop(expected)
    }

    #[cfg(not(target_os = "macos"))]
    fn ask_nettop(&self, _: &Expected) -> Option<Asked> {
        None
    }
}

struct Ended<'a> {
    sources: &'a Sources,
    asked: Option<Asked>,
}

impl Drop for Ended<'_> {
    fn drop(&mut self) {
        let mut reading = self.sources.reading();
        reading.is_running = false;
        reading.ended += 1;
        if let Some(asked) = self.asked.take() {
            reading.last = Some(asked);
        }
        drop(reading);
        self.sources.is_read.notify_all();
    }
}

#[cfg(target_os = "macos")]
struct Mac {
    files: Mutex<JobFiles>,
    processes: Processes,
    user: u32,
    /// Neither is run in an isolated run: they tell of the person's own.
    nettop: Option<PathBuf>,
    launchctl: Option<PathBuf>,
}

#[cfg(target_os = "macos")]
impl Mac {
    fn new(platform: &Platform, processes: &Processes) -> Self {
        let home = platform.folders().path(overterm_platform::Folder::Home);
        let is_real = !platform.is_isolated();
        let files = if is_real {
            JobFiles::of_this_computer(home)
        } else {
            JobFiles::new(vec![JobFiles::own(home)])
        };
        Self {
            files: Mutex::new(files),
            processes: processes.clone(),
            user: rustix::process::geteuid().as_raw(),
            nettop: is_real.then(|| crate::ports::NETTOP.into()),
            launchctl: is_real.then(|| "/bin/launchctl".into()),
        }
    }

    /// With nothing of the app's environment.
    fn run(&self, command: Command, time: Duration, most: usize) -> Result<Finished, String> {
        let run = Run::new(command).timeout(Some(time)).keep_stdout(Keep::FirstThenStop(most));
        self.processes.run(run, &Cancel::new()).map_err(|error| error.to_string())
    }

    fn command(program: &std::path::Path) -> Command {
        let environment = Environment::empty().with("PATH", "/usr/bin:/bin").with("LC_ALL", "C");
        Command::new(program, environment)
    }

    fn job_process(&self, label: &str) -> Option<u32> {
        let job = format!("gui/{}/{label}", self.user);
        let command = Self::command(self.launchctl.as_deref()?).args(["print", &job]);
        let finished = self.run(command, Duration::from_secs(2), 256 << 10).ok()?;
        let printed = finished.succeeded().then_some(finished.stdout)?;
        crate::ports::job_process(&String::from_utf8_lossy(&printed))
    }

    fn ask_nettop(&self, expected: &Expected) -> Option<Asked> {
        use overterm_platform::process::Stopped;

        let at = Timestamp::now();
        let nettop = self.nettop.as_deref()?;
        let command = Self::command(nettop).args(crate::ports::NETTOP_ARGUMENTS);
        let finished = self.run(command, Asked::TIME, Asked::LONGEST);
        let printed = finished.and_then(|finished| match finished.stopped {
            Some(Stopped::TimedOut) => {
                Err(format!("nettop didn’t answer in {} s", Asked::TIME.as_secs()))
            }
            Some(Stopped::HadEnough) => Err("nettop’s answer was over 1 MB".to_owned()),
            Some(_) => Err("nettop was stopped".to_owned()),
            None if !finished.succeeded() => Err(format!("nettop failed ({})", finished.exit)),
            None => Ok(String::from_utf8_lossy(&finished.stdout).into_owned()),
        });
        let printed = match &printed {
            Ok(text) => Ok(text.as_str()),
            Err(why) => Err(why.clone()),
        };
        Some(Asked::new(printed, at, expected.clone()))
    }
}

#[cfg(test)]
mod tests;
