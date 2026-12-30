//! `simctl`, run as the rest of the app runs a program (Swift's
//! `SimulatorControl`): through `overterm-platform`'s [`Processes`], on the
//! caller's thread — hand it to a [`Runner`](overterm_platform::process::Runner)
//! from the interface's — bounded in time, never through a shell.
//!
//! Nothing here boots, erases or reads a device by itself; each call is one
//! line of [`verbs`](crate::verbs) or [`setting`](crate::setting). An isolated
//! run (a test, a scenario) finds no simctl: it gets a stand-in, and changes
//! nobody's simulators.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

use overterm_platform::Platform;
use overterm_platform::process::{
    Cancel, Command, Environment, Exit, Finished, Keep, ProcessError, Processes, Run, Stopped,
};

use crate::list::{self, Device};
use crate::setting::{Reading, Setting};
use crate::tools::Control;
use crate::verbs::{self, Picture, Verb};

/// Where macOS keeps `xcrun` and `xcode-select`: on every Mac, with or
/// without Xcode.
pub const XCRUN: &str = "/usr/bin/xcrun";
pub const XCODE_SELECT: &str = "/usr/bin/xcode-select";

/// What a scenario's run is handed for `xcrun`: its stand-in.
pub const STAND_IN: &str = "OVERTERM_XCRUN";

/// What a run keeps of simctl's output: its device list is a few hundred
/// KB on a Mac with every runtime.
const OUTPUT: usize = 8 << 20;

/// Why simctl did nothing: its own words, or why it said none.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Failure {
    /// It ran and refused: what it wrote, as it wrote it.
    Refused(String),
    TimedOut(Duration),
    Cancelled,
    /// It couldn't be started.
    NotRun(String),
}

impl Failure {
    /// What the note line and an agent read after the verb's own words.
    pub fn said(&self) -> String {
        match self {
            Failure::Refused(words) => words.clone(),
            Failure::TimedOut(after) => format!("simctl timed out after {} s", after.as_secs()),
            Failure::Cancelled => "simctl was stopped".to_owned(),
            Failure::NotRun(why) => why.clone(),
        }
    }
}

/// `xcrun simctl`, where it is.
#[derive(Debug, Clone)]
pub struct Simctl {
    processes: Processes,
    xcrun: PathBuf,
    environment: Environment,
    /// Where a screenshot is written for a moment: a folder of this run's own.
    scratch: PathBuf,
}

/// Each screenshot's own file name in the scratch folder.
static SHOTS: AtomicU64 = AtomicU64::new(0);

impl Simctl {
    /// The Mac's `xcrun`; none off macOS, or where it isn't. An isolated
    /// run reaches no simulator of the person's: only the stand-in its
    /// harness handed as `OVERTERM_XCRUN`, an absolute path to a file.
    pub fn find(processes: &Processes, platform: &Platform, scratch: PathBuf) -> Option<Simctl> {
        if !cfg!(target_os = "macos") {
            return None;
        }
        let environment = platform.environment();
        let program = if platform.is_isolated() {
            let handed = PathBuf::from(environment.get(STAND_IN)?);
            if !handed.is_absolute() {
                return None;
            }
            handed
        } else {
            PathBuf::from(XCRUN)
        };
        program.is_file().then(|| Simctl::at(processes, program, environment, scratch))
    }

    /// `xcrun` at `program`: the Mac's, or a test's stand-in.
    pub fn at(
        processes: &Processes,
        program: impl Into<PathBuf>,
        environment: Environment,
        scratch: PathBuf,
    ) -> Simctl {
        Simctl { processes: processes.clone(), xcrun: program.into(), environment, scratch }
    }

    /// Runs `arguments` (`simctl …`), stopped at `timeout`: what it printed
    /// when it ended with one of `success`.
    pub fn run(
        &self,
        arguments: &[String],
        timeout: Duration,
        success: &[i32],
        cancel: &Cancel,
    ) -> Result<Vec<u8>, Failure> {
        let command = Command::new(&self.xcrun, self.environment.clone())
            .args(arguments.iter().map(String::as_str))
            .directory(&self.scratch);
        let run = Run::new(command).timeout(Some(timeout)).keep_stdout(Keep::First(OUTPUT));
        answer(self.processes.run(run, cancel), timeout, success)
    }

    /// Every available device, booted first; none when simctl couldn't say.
    /// The run's own folder its screenshots are written to.
    pub fn scratch(&self) -> &std::path::Path {
        &self.scratch
    }

    pub fn devices(&self, cancel: &Cancel) -> Vec<Device> {
        let arguments: Vec<String> = verbs::LIST.iter().map(|it| (*it).to_owned()).collect();
        match self.run(&arguments, verbs::LIST_TIMEOUT, &[0], cancel) {
            Ok(json) => list::devices(&json),
            Err(_) => Vec::new(),
        }
    }

    /// Boots `udid` and leaves it booted; one already up is no failure.
    pub fn boot(&self, udid: &str, cancel: &Cancel) -> Result<(), Failure> {
        self.run(&verbs::boot(udid), verbs::BOOT_TIMEOUT, &verbs::BOOT_SUCCESS, cancel).map(drop)
    }

    /// One of the Device menu's verbs on a booted device.
    pub fn perform(&self, verb: &Verb, udid: &str, cancel: &Cancel) -> Result<(), Failure> {
        self.run(&verb.arguments(udid), verbs::VERB_TIMEOUT, &[0], cancel).map(drop)
    }

    /// Light or dark appearance.
    pub fn set_appearance(&self, udid: &str, dark: bool, cancel: &Cancel) -> Result<(), Failure> {
        self.run(&verbs::appearance(udid, dark), verbs::APPEARANCE_TIMEOUT, &[0], cancel).map(drop)
    }

    /// One of Device ▸'s settings.
    pub fn apply(&self, setting: &Setting, udid: &str, cancel: &Cancel) -> Result<(), Failure> {
        self.run(&setting.arguments(udid), setting.timeout(), &[0], cancel).map(drop)
    }

    /// What `simctl ui` prints for one option; none when it couldn't say.
    pub fn read(&self, reading: Reading, udid: &str, cancel: &Cancel) -> Option<String> {
        let printed = self.run(&reading.arguments(udid), Reading::TIMEOUT, &[0], cancel).ok()?;
        Some(String::from_utf8_lossy(&printed).into_owned())
    }

    /// The device's own screen, straight out of CoreSimulator — no window
    /// and no screen recording — written to the scratch folder, read, and
    /// deleted. None when simctl took none: shut down, or shutting down.
    pub fn screenshot(&self, udid: &str, picture: Picture, cancel: &Cancel) -> Option<Vec<u8>> {
        let shot = SHOTS.fetch_add(1, Ordering::Relaxed);
        let file = self.scratch.join(format!("screenshot-{shot}.{}", picture.extension()));
        let taken = self.run(
            &verbs::screenshot(udid, picture, &file),
            verbs::SCREENSHOT_TIMEOUT,
            &[0],
            cancel,
        );
        let read = taken.ok().and_then(|_| std::fs::read(&file).ok());
        let _ = std::fs::remove_file(&file);
        read.filter(|it| !it.is_empty())
    }
}

impl Control for Simctl {
    fn devices(&self) -> Vec<Device> {
        Simctl::devices(self, &Cancel::new())
    }

    fn run(&self, arguments: &[String]) -> Option<String> {
        let timeout = if arguments.get(1).map(String::as_str) == Some("ui") {
            verbs::APPEARANCE_TIMEOUT
        } else {
            verbs::VERB_TIMEOUT
        };
        Simctl::run(self, arguments, timeout, &[0], &Cancel::new()).err().map(|it| it.said())
    }
}

/// What a finished run of simctl answers.
fn answer(
    ended: Result<Finished, ProcessError>,
    timeout: Duration,
    success: &[i32],
) -> Result<Vec<u8>, Failure> {
    let ended = match ended {
        Ok(ended) => ended,
        Err(ProcessError::Cancelled) => return Err(Failure::Cancelled),
        Err(error) => return Err(Failure::NotRun(error.to_string())),
    };
    match ended.stopped {
        None | Some(Stopped::HadEnough) => {}
        Some(Stopped::TimedOut) => return Err(Failure::TimedOut(timeout)),
        Some(_) => return Err(Failure::Cancelled),
    }
    match ended.exit {
        Exit::Code(code) if success.contains(&code) => Ok(ended.stdout),
        exit => {
            let said = |bytes: &[u8]| String::from_utf8_lossy(bytes).trim().to_owned();
            let words = [said(&ended.stderr), said(&ended.stdout)]
                .into_iter()
                .find(|it| !it.is_empty())
                .unwrap_or_else(|| match exit {
                    Exit::Code(code) => format!("simctl exited with {code}"),
                    Exit::Signal(signal) => format!("simctl ended by signal {signal}"),
                    Exit::Unknown => "simctl ended".to_owned(),
                });
            Err(Failure::Refused(words))
        }
    }
}

/// `xcode-select -p`: the developer folder Simulator.app and the simulator
/// frameworks live under; none without one that is there.
pub fn developer_directory(
    processes: &Processes,
    xcode_select: &Path,
    environment: Environment,
    cancel: &Cancel,
) -> Option<PathBuf> {
    let command = Command::new(xcode_select, environment).arg("-p");
    let run = Run::new(command).timeout(Some(Duration::from_secs(10)));
    let printed = answer(processes.run(run, cancel), Duration::from_secs(10), &[0]).ok()?;
    let path = PathBuf::from(String::from_utf8_lossy(&printed).trim());
    (path.is_absolute() && path.is_dir()).then_some(path)
}

/// Where macOS keeps `plutil`, which reads any property list: an app built
/// for the simulator has a binary `Info.plist`.
pub const PLUTIL: &str = "/usr/bin/plutil";

/// An app bundle's identifier, read from its `Info.plist` by `plutil`: what
/// Launch and Terminate name after an install. None when it has none, or
/// none that `simctl` may be handed (`agent::bundle_id`).
pub fn bundle_identifier(
    processes: &Processes,
    plutil: &Path,
    environment: Environment,
    app: &Path,
    cancel: &Cancel,
) -> Option<String> {
    let command = Command::new(plutil, environment)
        .args(["-extract", "CFBundleIdentifier", "raw", "-o", "-"])
        .arg(app.join("Info.plist"));
    let run =
        Run::new(command).timeout(Some(Duration::from_secs(10))).keep_stdout(Keep::First(4096));
    let printed = answer(processes.run(run, cancel), Duration::from_secs(10), &[0]).ok()?;
    crate::agent::bundle_id(&String::from_utf8_lossy(&printed))
}
