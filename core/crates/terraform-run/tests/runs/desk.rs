//! The computer that a test has to itself.

use std::fs;
use std::io::{BufRead as _, BufReader};
use std::path::PathBuf;
use std::process::{Child, Stdio};
use std::time::{Duration, Instant};

use futures::executor::block_on;
use overterm_platform::process::warden::Guard;
use overterm_platform::process::{Environment, Processes};
use overterm_platform::{App, Folder, Platform};
use overterm_terraform::disk::{Checkout, Root};
use overterm_terraform_run::session::{LastLook, Session};
use overterm_terraform_run::{Asked, Runs, Terraform};

use crate::STAND_IN;

pub const SECRET: &str = "acme-hunter2";

/// For a script that has to wait: until there is this file, and no longer than half a
/// minute. One that is let go outlives a test that fails.
#[cfg(unix)]
const WAIT_FOR: &str = "wait_for() { n=0; while [ ! -e \"$1\" ] && [ $n -lt 1500 ]; do \
                            n=$((n+1)); /bin/sleep 0.02; done; }; ";

/// Ends when there is the file `go`, and writes down who has interrupted it until then,
/// each by its number. A shell's `trap` doesn't say who, and that its children die of the
/// same interrupt is one more thing to think of.
#[cfg(unix)]
const HEARS: &str = r#"
use POSIX ();
my $hears = POSIX::SigAction->new(sub {
    open my $file, '>>', 'heard';
    syswrite $file, $_[1]{pid} . "\n";
}, POSIX::SigSet->new(), POSIX::SA_SIGINFO());
$hears->safe(0);
POSIX::sigaction(POSIX::SIGINT(), $hears);
open my $ready, '>', 'ready';
close $ready;
for (1..1500) { last if -e 'go'; select undef, undef, undef, 0.02; }
exit 1;
"#;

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

    /// With somebody to look after what outlives the app.
    pub fn launching() -> Self {
        let mut desk = Self::new();
        desk.processes = Processes::new(Guard::Program(STAND_IN.into())).unwrap();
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

    /// `command` hears interrupts, once there is the file `ready`.
    #[cfg(unix)]
    pub fn hears(&self, command: &str) {
        self.says("hears.pl", HEARS);
        self.does(command, "exec /usr/bin/perl hears.pl");
    }

    /// How often it was interrupted, all by this process: `at_least` times, and as often as
    /// more have come a while after that.
    #[cfg(unix)]
    #[track_caller]
    pub fn interrupts(&self, at_least: usize) -> usize {
        let heard = || fs::read_to_string(self.bin().join("heard")).unwrap_or_default();
        eventually("it is interrupted", || heard().lines().count() >= at_least);
        std::thread::sleep(Duration::from_millis(300));
        let own = std::process::id().to_string();
        assert!(heard().lines().all(|by| by == own), "{own}: {}", heard());
        heard().lines().count()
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
        self.runs_of(path, &Session::default())
    }

    pub fn runs_of(&self, path: &[&str], session: &Session) -> Runs {
        Runs::new(&self.platform, &self.processes, &self.environment(path), session)
    }

    /// Another Overterm on this computer, which plans `envs/dev` and applies it. It is there
    /// once it does.
    pub fn app(&self) -> OtherApp {
        let mut app = std::process::Command::new(STAND_IN)
            .arg("--app")
            .arg(self.root.path())
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map(OtherApp)
            .unwrap();
        let mut said = String::new();
        BufReader::new(app.0.stdout.take().unwrap()).read_line(&mut said).unwrap();
        assert_eq!(said.trim(), "applies");
        app
    }

    /// How often the terraform that waits as `command` was interrupted: `at_least` times, and
    /// as often as more have come a while after that.
    #[track_caller]
    pub fn heard(&self, command: &str, at_least: usize) -> usize {
        let heard = || {
            let said = fs::read_to_string(self.bin().join(format!("{command}.heard")));
            said.ok().and_then(|count| count.parse().ok()).unwrap_or(0)
        };
        eventually("it is interrupted", || heard() >= at_least);
        std::thread::sleep(Duration::from_millis(300));
        heard()
    }

    /// It waits, and hears what comes.
    #[track_caller]
    pub fn waits(&self, command: &str) {
        eventually("it waits", || self.bin().join(format!("{command}.ready")).exists());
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

/// It goes with this, killed.
pub struct OtherApp(Child);

impl OtherApp {
    pub fn dies(mut self) {
        self.0.kill().unwrap();
        self.0.wait().unwrap();
    }

    pub fn quits(mut self) {
        drop(self.0.stdin.take());
        assert!(self.0.wait().unwrap().success());
    }
}

impl Drop for OtherApp {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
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

/// Of a folder whose repository brings nothing.
pub fn free() -> LastLook {
    Box::new(|| Ok(None))
}
