//! The computer that a test has to itself.

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use futures::executor::block_on;
use overterm_platform::process::warden::Guard;
use overterm_platform::process::{Environment, Processes};
use overterm_platform::{App, Folder, Platform};
use overterm_terraform::disk::{Checkout, Root};
use overterm_terraform_run::{Asked, Runs, Terraform};

pub const STAND_IN: &str = env!("CARGO_BIN_EXE_overterm-terraform-stand-in");
pub const SECRET: &str = "acme-hunter2";

/// For a script that has to wait: until there is this file, and no longer than half a
/// minute. One that is let go outlives a test that fails.
#[cfg(unix)]
const WAIT_FOR: &str = "wait_for() { n=0; while [ ! -e \"$1\" ] && [ $n -lt 1500 ]; do \
                            n=$((n+1)); /bin/sleep 0.02; done; }; ";

/// A computer of the test's own, with a checkout and a stand-in in `~/bin`.
pub struct Desk {
    pub platform: Platform,
    pub processes: Processes,
    // The last to go.
    root: tempfile::TempDir,
}

impl Desk {
    pub fn new() -> Self {
        // Where the stand-in was built, so that it can be linked.
        let root = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
        let platform = Platform::isolated_in(App::OVERTERM, root.path()).unwrap();
        let desk = Self { platform, processes: Processes::new(Guard::Nobody).unwrap(), root };
        desk.program("bin", "terraform");
        fs::create_dir_all(desk.checkout().join("envs/dev")).unwrap();
        desk
    }

    pub fn home(&self) -> PathBuf {
        self.platform.folders().path(Folder::Home).to_owned()
    }

    pub fn bin(&self) -> PathBuf {
        self.home().join("bin")
    }

    pub fn checkout(&self) -> PathBuf {
        self.root.path().join("acme")
    }

    pub fn folder(&self) -> PathBuf {
        self.checkout().join("envs/dev")
    }

    /// A stand-in called `name` in a folder of the home.
    pub fn program(&self, folder: &str, name: &str) -> PathBuf {
        let folder = self.home().join(folder);
        fs::create_dir_all(&folder).unwrap();
        let program = folder.join(format!("{name}{}", std::env::consts::EXE_SUFFIX));
        // Linux starts no program that is open for writing, and a copy may still be, in a
        // child that another test starts. macOS kills one that is linked elsewhere while
        // it looks at its signature.
        let is_linked = cfg!(target_os = "linux") && fs::hard_link(STAND_IN, &program).is_ok();
        if !is_linked {
            fs::copy(STAND_IN, &program).unwrap();
        }
        program
    }

    /// What `~/bin/terraform` says to `file`'s command.
    pub fn says(&self, file: &str, text: impl AsRef<[u8]>) {
        fs::write(self.bin().join(file), text).unwrap();
    }

    /// A script in the place of `command`, which runs beside what is said here.
    #[cfg(unix)]
    pub fn does(&self, command: &str, script: &str) {
        let script = format!("cd '{}'; {WAIT_FOR}{script}", self.bin().display());
        self.says(&format!("{command}.sh"), script);
    }

    /// A shell's, with what no terraform here may have.
    pub fn environment(&self, path: &[&str]) -> Environment {
        let path = path.iter().map(|folder| self.home().join(folder));
        self.platform
            .environment()
            .with("PATH", std::env::join_paths(path).unwrap())
            .with("AWS_SECRET_ACCESS_KEY", SECRET)
            .with("TF_CLI_ARGS_fmt", "-write=true")
            .with("TF_LOG", "trace")
            .with("TF_TOKEN_app_terraform_io", SECRET)
            .with("TF_VAR_password", SECRET)
            .with("TF_WORKSPACE", "live")
            .with("SSH_AUTH_SOCK", "/nowhere")
    }

    pub fn runs(&self, path: &[&str]) -> Runs {
        Runs::new(&self.platform, &self.processes, &self.environment(path))
    }

    pub fn terraform(&self) -> Terraform {
        block_on(self.runs(&["bin"]).find(&self.folder(), Asked::default())).unwrap()
    }

    /// The terraform of a folder of the checkout.
    pub fn find(&self, runs: &Runs, folder: &str) -> Terraform {
        block_on(runs.find(&self.checkout().join(folder), Asked::default())).unwrap()
    }

    pub fn open(&self) -> Checkout {
        Checkout::open(&self.checkout(), &self.home()).unwrap()
    }

    /// A root of the checkout with this for its configuration.
    pub fn root(&self, folder: &str, config: &str) -> Root {
        self.has(&format!("{folder}/main.tf"), config);
        self.read(folder)
    }

    pub fn read(&self, folder: &str) -> Root {
        self.open().root(folder).unwrap()
    }

    /// Writes a file of the checkout.
    pub fn has(&self, path: &str, text: &str) {
        let path = self.checkout().join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    }

    pub fn calls(&self) -> Vec<Call> {
        let place = |number: usize| self.bin().join("calls").join(number.to_string());
        (0..).map_while(|number| fs::read_to_string(place(number)).ok()).map(Call).collect()
    }
}

/// How the stand-in was started.
pub struct Call(pub String);

impl Call {
    pub fn all(&self, what: &str) -> Vec<&str> {
        self.0.lines().filter_map(|line| line.strip_prefix(what)?.strip_prefix(' ')).collect()
    }

    pub fn one(&self, what: &str) -> &str {
        self.all(what)[0]
    }
}

#[track_caller]
pub fn eventually(what: &str, is_it: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !is_it() {
        assert!(Instant::now() < deadline, "{what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}
