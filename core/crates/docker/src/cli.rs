//! The `docker` command (and its runtimes' — `orb`, `colima`, `podman`), for
//! what the Engine API doesn't answer: Docker Desktop's own status, Compose's
//! resolved files, buildx's history, Scout's report. Found where the
//! installers put it, since an app started from the Dock has none of them on
//! its `PATH`; started through `overterm-platform`, told to reach the engine
//! Overterm does. Swift's `DockerCLI`.
//!
//! What it answers is read by the readers that exist already
//! ([`ComposeConfig`], [`BuildRecord`], [`BuildDetail`], [`builds::decode`],
//! [`Report`], [`Runtime::status`]). Tests run a stand-in executable, never the
//! real `docker`.

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::Duration;

use overterm_platform::process::{
    Cancel, Command, Environment, Keep, ProcessError, Processes, Run, Stopped,
};

use crate::builds::{self, BuildDetail, BuildRecord};
use crate::compose::ComposeConfig;
use crate::endpoint::Endpoint;
use crate::frames::LineSplitter;
use crate::image_updates::{self, RegistryDigest, UpdateFailure};
use crate::runtime::{Runtime, Status};
use crate::scout::{self, Failure, Report};

/// What marks the CLI as one of Overterm's children (Swift's
/// `OvertermRun.Helper.dockerCLI`).
pub const HELPER: &str = "docker-cli";

/// Folders the installers use, after the `PATH` Overterm was given; each once.
pub fn folders(home: &Path, path: Option<&str>) -> Vec<String> {
    let at = |folder: &str| home.join(folder).to_string_lossy().into_owned();
    let known = [
        "/usr/local/bin".to_owned(),
        "/opt/homebrew/bin".to_owned(),
        at(".docker/bin"),
        at(".orbstack/bin"),
        "/Applications/Docker.app/Contents/Resources/bin".to_owned(),
        at(".rd/bin"),
        "/opt/podman/bin".to_owned(),
    ];
    let mut seen = std::collections::HashSet::new();
    path.unwrap_or("")
        .split(':')
        .map(str::to_owned)
        .chain(known)
        .filter(|it| !it.is_empty() && seen.insert(it.clone()))
        .collect()
}

/// The first of [`folders`] holding an executable `tool`.
pub fn locate(
    tool: &str,
    home: &Path,
    path: Option<&str>,
    is_executable: impl Fn(&Path) -> bool,
) -> Option<PathBuf> {
    folders(home, path).into_iter().map(|it| Path::new(&it).join(tool)).find(|it| is_executable(it))
}

/// Where the CLI looks for its plugins (`docker-scout`, `docker-mcp`):
/// `$DOCKER_CONFIG/cli-plugins`, `~/.docker/cli-plugins`, Docker Desktop's,
/// the system's.
pub fn plugin_folders(home: &Path, docker_config: &Path) -> Vec<String> {
    vec![
        docker_config.join("cli-plugins").to_string_lossy().into_owned(),
        home.join(".docker/cli-plugins").to_string_lossy().into_owned(),
        "/Applications/Docker.app/Contents/Resources/cli-plugins".to_owned(),
        "/usr/local/lib/docker/cli-plugins".to_owned(),
        "/opt/homebrew/lib/docker/cli-plugins".to_owned(),
        "/usr/local/libexec/docker/cli-plugins".to_owned(),
        "/usr/libexec/docker/cli-plugins".to_owned(),
    ]
}

/// Whether `docker <name>` is a plugin that is there.
pub fn has_plugin(
    name: &str,
    home: &Path,
    docker_config: &Path,
    is_executable: impl Fn(&Path) -> bool,
) -> bool {
    plugin_folders(home, docker_config)
        .iter()
        .any(|it| is_executable(&Path::new(it).join(format!("docker-{name}"))))
}

/// A file that may be run: a file, with an execute bit where there are any.
pub fn is_executable(path: &Path) -> bool {
    let Ok(metadata) = std::fs::metadata(path) else { return false };
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        metadata.is_file() && metadata.permissions().mode() & 0o111 != 0
    }
    #[cfg(not(unix))]
    {
        metadata.is_file()
    }
}

/// Why a run gave no answer, as Swift's `GitError` says it: the status (-1
/// for no answer in time, 127 for a program that didn't start, 128 and a
/// signal's number) and what it said on stderr.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum CliError {
    Exited { status: i32, stderr: String },
    Cancelled,
}

impl CliError {
    pub fn status(&self) -> Option<i32> {
        match self {
            CliError::Exited { status, .. } => Some(*status),
            CliError::Cancelled => None,
        }
    }

    pub fn stderr(&self) -> &str {
        match self {
            CliError::Exited { stderr, .. } => stderr,
            CliError::Cancelled => "",
        }
    }
}

impl std::fmt::Display for CliError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            CliError::Exited { status, stderr } => {
                let said = stderr.trim();
                if said.is_empty() {
                    write!(f, "docker exited with {status}")
                } else {
                    f.write_str(said)
                }
            }
            CliError::Cancelled => f.write_str("cancelled"),
        }
    }
}

impl std::error::Error for CliError {}

/// Which stream [`Cli::lines`] hands over (BuildKit's progress is stderr).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Output {
    Stdout,
    Stderr,
}

type Hear = Box<dyn FnMut(&[u8]) + Send>;

/// One tool where it is, told which engine to reach.
#[derive(Clone, Debug)]
pub struct Cli {
    processes: Processes,
    program: PathBuf,
    environment: Environment,
    home: PathBuf,
}

impl Cli {
    /// `program`, started by `processes`, with `base` (the platform's environment), the engine's
    /// variables (`DOCKER_CONTEXT` or `DOCKER_HOST`) and a `PATH` with the
    /// tool's own folder first — where `docker` finds its credential helpers
    /// and plugins. It runs in `home` unless told another folder.
    pub fn new(
        processes: &Processes,
        program: impl Into<PathBuf>,
        endpoint: Option<&Endpoint>,
        base: &Environment,
        home: impl Into<PathBuf>,
    ) -> Cli {
        let program = program.into();
        let environment = Cli::environment(endpoint, &program, base);
        Cli { processes: processes.clone(), program, environment, home: home.into() }
    }

    /// The tool's environment: `base`, the engine's, `PATH`, the helper's mark.
    pub fn environment(
        endpoint: Option<&Endpoint>,
        program: &Path,
        base: &Environment,
    ) -> Environment {
        let mut environment = base.clone();
        for (name, value) in endpoint.map(Endpoint::environment).unwrap_or_default() {
            environment.set(name, value);
        }
        let folder =
            program.parent().map(|it| it.to_string_lossy().into_owned()).unwrap_or_default();
        let path = base.get("PATH").map(|it| it.to_string_lossy().into_owned());
        environment.set("PATH", format!("{folder}:{}", path.as_deref().unwrap_or("/usr/bin:/bin")));
        environment.set("OVERTERM_HELPER", HELPER);
        environment
    }

    pub fn program(&self) -> &Path {
        &self.program
    }

    fn command(&self, arguments: &[String], folder: Option<&Path>) -> Command {
        Command::new(&self.program, self.environment.clone())
            .args(arguments)
            .directory(folder.unwrap_or(&self.home))
    }

    /// Runs it, its stdout back. `success`: the exits that are an answer.
    /// `stderr`: what it says there, as it comes, while stdout is kept whole
    /// (Scout's progress, then its report). Blocks.
    pub fn run(
        &self,
        arguments: &[String],
        folder: Option<&Path>,
        success: &[i32],
        timeout: Duration,
        stderr: Option<Hear>,
        cancel: &Cancel,
    ) -> Result<String, CliError> {
        let mut run = Run::new(self.command(arguments, folder)).timeout(Some(timeout));
        if let Some(hear) = stderr {
            run = run.on_stderr(hear);
        }
        let finished = match self.processes.run(run, cancel) {
            Ok(finished) => finished,
            Err(ProcessError::Cancelled) => return Err(CliError::Cancelled),
            Err(error) => return Err(CliError::Exited { status: 127, stderr: error.to_string() }),
        };
        let text = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
        match finished.stopped {
            Some(Stopped::Cancelled | Stopped::Quit | Stopped::LetGo) => {
                return Err(CliError::Cancelled);
            }
            Some(Stopped::TimedOut) => {
                return Err(CliError::Exited {
                    status: -1,
                    stderr: format!("{} timed out after {} s", self.name(), timeout.as_secs()),
                });
            }
            Some(Stopped::HadEnough) | None => {}
        }
        let status = finished.exit.shell_code().unwrap_or(-1);
        if success.contains(&status) {
            Ok(text(&finished.stdout))
        } else {
            Err(CliError::Exited { status, stderr: text(&finished.stderr) })
        }
    }

    fn name(&self) -> String {
        self.program.file_name().map(|it| it.to_string_lossy().into_owned()).unwrap_or_default()
    }

    /// Runs it and hands over what it writes to `output` in whole lines as
    /// they come, until it ends or `cancel`. Another exit than `success`
    /// fails with its last four lines. Blocks.
    pub fn lines(
        &self,
        arguments: &[String],
        output: Output,
        success: &[i32],
        cancel: &Cancel,
        hear: impl FnMut(Vec<String>) + Send + 'static,
    ) -> Result<(), CliError> {
        struct Heard {
            splitter: LineSplitter,
            last: Vec<String>,
            hear: Box<dyn FnMut(Vec<String>) + Send>,
        }
        impl Heard {
            fn give(&mut self, lines: Vec<Vec<u8>>) {
                if lines.is_empty() {
                    return;
                }
                let lines: Vec<String> =
                    lines.iter().map(|it| String::from_utf8_lossy(it).into_owned()).collect();
                self.last.extend(lines.iter().cloned());
                let over = self.last.len().saturating_sub(4);
                self.last.drain(..over);
                (self.hear)(lines);
            }
        }
        let heard = Arc::new(Mutex::new(Heard {
            splitter: LineSplitter::new(),
            last: Vec::new(),
            hear: Box::new(hear),
        }));
        let feeding = heard.clone();
        let feed = move |chunk: &[u8]| {
            let mut heard = feeding.lock().unwrap_or_else(PoisonError::into_inner);
            let lines = heard.splitter.feed(chunk);
            heard.give(lines);
        };
        let run = Run::new(self.command(arguments, None)).timeout(None);
        let run = match output {
            Output::Stdout => run.on_stdout(feed).keep_stderr(Keep::Last(0)),
            Output::Stderr => run.on_stderr(feed).keep_stdout(Keep::Last(0)),
        };
        let finished = match self.processes.run(run, cancel) {
            Ok(finished) => finished,
            Err(ProcessError::Cancelled) => return Err(CliError::Cancelled),
            Err(error) => return Err(CliError::Exited { status: 127, stderr: error.to_string() }),
        };
        let mut heard = heard.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(rest) = heard.splitter.finish() {
            heard.give(vec![rest]);
        }
        if finished.stopped.is_some_and(|it| it != Stopped::HadEnough) {
            return Err(CliError::Cancelled);
        }
        let status = finished.exit.shell_code().unwrap_or(-1);
        if success.contains(&status) {
            Ok(())
        } else {
            Err(CliError::Exited { status, stderr: heard.last.join("\n") })
        }
    }

    /// `docker compose … config …`, with Compose's env files' contents left
    /// out where Compose knows how (2.35 and later), asked again without the
    /// flag where it doesn't.
    pub fn compose_config(
        &self,
        arguments: &[String],
        folder: Option<&Path>,
        timeout: Duration,
        cancel: &Cancel,
    ) -> Result<String, CliError> {
        let mut flagged = arguments.to_vec();
        flagged.push(ComposeConfig::NO_ENV_RESOLUTION.to_owned());
        match self.run(&flagged, folder, &[0], timeout, None, cancel) {
            Err(error) if ComposeConfig::lacks_env_resolution(error.stderr()) => {
                self.run(arguments, folder, &[0], timeout, None, cancel)
            }
            other => other,
        }
    }

    /// `buildx history ls --format json`, read.
    pub fn build_records(&self, cancel: &Cancel) -> Result<Vec<BuildRecord>, CliError> {
        let arguments = words(&["buildx", "history", "ls", "--format", "json"]);
        let output = self.run(&arguments, None, &[0], TIMEOUT, None, cancel)?;
        Ok(BuildRecord::parse(&output))
    }

    /// `buildx history inspect <ref> --format json`, read; buildx 0.20
    /// refuses the flag, and its plain table is read then. None when neither
    /// answers.
    pub fn build_detail(&self, reference: &str, cancel: &Cancel) -> Option<BuildDetail> {
        let mut arguments = words(&["buildx", "history", "inspect", reference]);
        let plain = arguments.clone();
        arguments.extend(words(&["--format", "json"]));
        match self.run(&arguments, None, &[0], TIMEOUT, None, cancel) {
            Ok(output) => BuildDetail::parse(&output),
            Err(error) if error.stderr().contains("unknown flag") => {
                let output = self.run(&plain, None, &[0], TIMEOUT, None, cancel).ok()?;
                BuildDetail::parse_plain(&output)
            }
            Err(_) => None,
        }
    }

    /// `buildx history logs --progress rawjson <ref>`: BuildKit's updates as
    /// they come, until the build's log ends or `cancel`.
    pub fn build_log(
        &self,
        reference: &str,
        cancel: &Cancel,
        mut hear: impl FnMut(Vec<builds::Update>) + Send + 'static,
    ) -> Result<(), CliError> {
        let arguments = words(&["buildx", "history", "logs", "--progress", "rawjson", reference]);
        self.lines(&arguments, Output::Stderr, &[0], cancel, move |lines| {
            let updates: Vec<builds::Update> =
                lines.iter().filter_map(|it| builds::decode(it)).collect();
            if !updates.is_empty() {
                hear(updates);
            }
        })
    }

    /// One scan: `docker scout cves --format sarif local://<image>`, its
    /// progress handed over line by line. None when it was cancelled.
    pub fn scout(
        &self,
        image: &str,
        platform: Option<&str>,
        timeout: Duration,
        progress: impl FnMut(String) + Send + 'static,
        cancel: &Cancel,
    ) -> Option<Result<Report, Failure>> {
        let said = Arc::new(Mutex::new((scout::Output::default(), progress)));
        let hearing = said.clone();
        let hear: Hear = Box::new(move |chunk| {
            let mut said = hearing.lock().unwrap_or_else(PoisonError::into_inner);
            if let Some(line) = said.0.append(chunk) {
                (said.1)(line);
            }
        });
        let minutes = i64::try_from(timeout.as_secs().div_ceil(60).max(1)).unwrap_or(i64::MAX);
        let arguments = scout::arguments(image, platform);
        let outcome = self.run(&arguments, None, &[0], timeout, Some(hear), cancel);
        let text = said.lock().unwrap_or_else(PoisonError::into_inner).0.text();
        Some(match outcome {
            Ok(out) => match Report::parse(&out) {
                Some(mut report) => {
                    report.packages_indexed = scout::indexed_packages(&scout::clean(&text));
                    Ok(report)
                }
                None => {
                    // Not a report: whatever it said instead — a sign-in, most likely.
                    let failure = Failure::classify(0, &text, &out, image, minutes);
                    if matches!(failure, Failure::Failed(_)) && !out.trim().is_empty() {
                        Err(Failure::Unreadable)
                    } else {
                        Err(failure)
                    }
                }
            },
            Err(CliError::Cancelled) => return None,
            Err(CliError::Exited { status, stderr }) => {
                let stderr = if stderr.is_empty() { text } else { stderr };
                Err(Failure::classify(status, &stderr, "", image, minutes))
            }
        })
    }
}

impl Cli {
    /// `docker buildx imagetools inspect <ref>`: what its registry names now.
    pub fn imagetools(
        &self,
        reference: &str,
        registry: &str,
        cancel: &Cancel,
    ) -> Result<RegistryDigest, UpdateFailure> {
        match self.run(&image_updates::arguments(reference), None, &[0], TIMEOUT, None, cancel) {
            Ok(output) => RegistryDigest::parse(&output)
                .ok_or_else(|| UpdateFailure::Reason("buildx's answer couldn't be read.".into())),
            Err(CliError::Cancelled) => Err(UpdateFailure::Cancelled),
            Err(_) if cancel.is_cancelled() => Err(UpdateFailure::Cancelled),
            Err(CliError::Exited { stderr, .. }) => {
                Err(UpdateFailure::of(&stderr, reference, registry))
            }
        }
    }
}

const TIMEOUT: Duration = Duration::from_secs(30);

fn words(words: &[&str]) -> Vec<String> {
    words.iter().map(|it| (*it).to_owned()).collect()
}

/// A runtime's own word on whether it is up, or `Unknown` when its tool
/// isn't there (`locate` finds none) or says nothing readable. The engine is
/// told only to `docker`.
pub fn runtime_status(
    runtime: Runtime,
    endpoint: Option<&Endpoint>,
    locate: impl Fn(&str, Option<&Endpoint>) -> Option<Cli>,
    cancel: &Cancel,
) -> Status {
    let Some((tool, arguments)) =
        runtime.status_command(endpoint.and_then(|it| it.context.as_deref()))
    else {
        return Status::Unknown;
    };
    let Some(cli) = locate(tool, if tool == "docker" { endpoint } else { None }) else {
        return Status::Unknown;
    };
    // Colima exits 1 while stopped; its silence is the answer.
    match cli.run(&arguments, None, &[0, 1], Duration::from_secs(10), None, cancel) {
        Ok(output) => runtime.status(&output),
        Err(_) => Status::Unknown,
    }
}

impl Cli {
    /// `docker compose version --short`; None when it doesn't answer.
    pub fn compose_version(&self, cancel: &Cancel) -> Option<String> {
        let arguments = words(&["compose", "version", "--short"]);
        let output =
            self.run(&arguments, None, &[0], Duration::from_secs(10), None, cancel).ok()?;
        let version = output.trim();
        (!version.is_empty()).then(|| version.to_owned())
    }

    /// What a checkout's stack would publish: Compose's own reading of
    /// `base` in `folder`, every profile's, env files left out.
    pub fn stack_config(
        &self,
        base: &[String],
        folder: &Path,
        cancel: &Cancel,
    ) -> Option<ComposeConfig> {
        let arguments = crate::compose_ports::config_arguments(base);
        let json =
            self.compose_config(&arguments, Some(folder), Duration::from_secs(15), cancel).ok()?;
        ComposeConfig::parse(&json).ok()
    }
}
