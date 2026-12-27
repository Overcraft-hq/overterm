//! `.proto` files compiled by the `protoc` on this machine into the
//! descriptors a call needs (Swift's `GRPCProtoc`) — as Bruno reads its
//! collection's proto files. Run through `overterm-platform`'s processes;
//! its descriptor set, written to a file of the run's own, read with
//! [`overterm_api::protobuf::file_set`].

use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use overterm_api::protobuf::{self, Registry};
use overterm_platform::process::{Command, Environment, Exit, Keep, Run, Runner, find_program};

use crate::grpc::Failure;

/// Where Homebrew puts it, after the `PATH`.
pub const FALLBACK_FOLDERS: [&str; 2] = ["/opt/homebrew/bin", "/usr/local/bin"];

/// What protoc may say on stderr that is kept: its errors are a line a
/// problem.
const SAID: usize = 64 * 1024;

/// How long a compile may take.
const TIMEOUT: Duration = Duration::from_secs(60);

/// `protoc` on `environment`'s `PATH` (the login shell's, for an app
/// started from the Finder), else where Homebrew puts it. Only looked for,
/// never run.
pub fn locate(environment: &Environment) -> Option<PathBuf> {
    find_program("protoc", environment).or_else(|| {
        let fallback = Environment::empty().with("PATH", FALLBACK_FOLDERS.join(":"));
        find_program("protoc", &fallback)
    })
}

/// protoc's arguments: every import folder, then each file's own folder
/// not already among them, then the files.
pub fn arguments(files: &[PathBuf], import_paths: &[PathBuf], output: &Path) -> Vec<OsString> {
    let mut includes: Vec<PathBuf> = import_paths.to_vec();
    for file in files {
        let folder = file.parent().map(Path::to_path_buf).unwrap_or_default();
        if !includes.contains(&folder) {
            includes.push(folder);
        }
    }
    let mut out: Vec<OsString> = vec!["--include_imports".into()];
    let mut set = OsString::from("--descriptor_set_out=");
    set.push(output);
    out.push(set);
    for folder in includes {
        let mut include = OsString::from("-I");
        include.push(folder);
        out.push(include);
    }
    out.extend(files.iter().map(|it| it.as_os_str().to_owned()));
    out
}

/// What runs protoc.
#[derive(Clone)]
pub struct Protoc {
    pub runner: Runner,
    /// The environment it runs in: the login shell's, as the platform gives it.
    pub environment: Environment,
    /// Which protoc; `None`: [`locate`]d.
    pub program: Option<PathBuf>,
    /// Where its descriptor set is written, a file a run, removed after:
    /// the app's temporary folder.
    pub scratch: PathBuf,
}

impl Protoc {
    /// The registry `files` describe, their imports found in `import_paths`
    /// and beside each file.
    pub async fn registry(
        &self,
        files: &[PathBuf],
        import_paths: &[PathBuf],
    ) -> Result<Registry, Failure> {
        let Some(program) = self.program.clone().or_else(|| locate(&self.environment)) else {
            return Err(Failure {
                message: "protoc isn't installed — `brew install protobuf` — or use a server with reflection."
                    .into(),
            });
        };
        let mut random = [0u8; 8];
        getrandom::fill(&mut random)
            .map_err(|error| Failure { message: format!("protoc: {error}") })?;
        let name: String = random.iter().map(|it| format!("{it:02x}")).collect();
        let output = self.scratch.join(format!("overterm-{name}.pb"));
        let command = Command::new(program, self.environment.clone()).args(arguments(
            files,
            import_paths,
            &output,
        ));
        let run = Run::new(command)
            .timeout(Some(TIMEOUT))
            .keep_stdout(Keep::First(0))
            .keep_stderr(Keep::First(SAID));
        let finished = self.runner.run(run).await;
        let read = std::fs::read(&output);
        let _ = std::fs::remove_file(&output);
        let finished = finished.map_err(|error| Failure { message: format!("protoc: {error}") })?;
        if finished.exit != Exit::Code(0) {
            let said = String::from_utf8_lossy(&finished.stderr).trim().to_owned();
            return Err(Failure { message: format!("protoc: {said}") });
        }
        let bytes = read.map_err(|error| Failure {
            message: format!("protoc wrote no descriptor set: {error}"),
        })?;
        let files =
            protobuf::file_set(&bytes).map_err(|error| Failure { message: error.to_string() })?;
        Ok(Registry::new(&files))
    }
}
