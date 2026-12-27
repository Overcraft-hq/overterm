//! Terraform found, started, read and ended, with a stand-in for it: no real one is run
//! and none is looked for.

use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use futures::executor::block_on;
use overterm_platform::process::warden::Guard;
use overterm_platform::process::{Environment, ProcessId, Processes};
use overterm_platform::{App, Folder, Platform};
use overterm_terraform::disk::Checkout;
use overterm_terraform_run::{Asked, Error, Files, NotFound, Runs, Terraform};

const STAND_IN: &str = env!("CARGO_BIN_EXE_overterm-terraform-stand-in");
const SECRET: &str = "acme-hunter2";

/// A computer of the test's own, with a checkout and a stand-in in `~/bin`.
struct Desk {
    platform: Platform,
    processes: Processes,
    // The last to go.
    root: tempfile::TempDir,
}

impl Desk {
    fn new() -> Self {
        // Where the stand-in was built, so that it can be linked.
        let root = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
        let platform = Platform::isolated_in(App::OVERTERM, root.path()).unwrap();
        let desk = Self { platform, processes: Processes::new(Guard::Nobody).unwrap(), root };
        desk.program("bin", "terraform");
        fs::create_dir_all(desk.checkout().join("envs/dev")).unwrap();
        desk
    }

    fn home(&self) -> PathBuf {
        self.platform.folders().path(Folder::Home).to_owned()
    }

    fn bin(&self) -> PathBuf {
        self.home().join("bin")
    }

    fn checkout(&self) -> PathBuf {
        self.root.path().canonicalize().unwrap().join("acme")
    }

    fn folder(&self) -> PathBuf {
        self.checkout().join("envs/dev")
    }

    /// A stand-in called `name` in a folder of the home.
    fn program(&self, folder: &str, name: &str) -> PathBuf {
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
    fn says(&self, file: &str, text: impl AsRef<[u8]>) {
        fs::write(self.bin().join(file), text).unwrap();
    }

    /// A shell's, with what no terraform here may have.
    fn environment(&self, path: &[&str]) -> Environment {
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

    fn runs(&self, path: &[&str]) -> Runs {
        Runs::new(&self.platform, &self.processes, &self.environment(path))
    }

    fn terraform(&self) -> Terraform {
        block_on(self.runs(&["bin"]).find(&self.folder(), Asked::default())).unwrap()
    }

    fn calls(&self) -> Vec<Call> {
        let place = |number: usize| self.bin().join("calls").join(number.to_string());
        (0..).map_while(|number| fs::read_to_string(place(number)).ok()).map(Call).collect()
    }
}

/// How the stand-in was started.
struct Call(String);

impl Call {
    fn all(&self, what: &str) -> Vec<&str> {
        self.0.lines().filter_map(|line| line.strip_prefix(what)?.strip_prefix(' ')).collect()
    }

    fn one(&self, what: &str) -> &str {
        self.all(what)[0]
    }
}

#[track_caller]
fn eventually(what: &str, is_it: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !is_it() {
        assert!(Instant::now() < deadline, "{what}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn each_has_its_line_its_folder_and_no_credential() {
    let desk = Desk::new();
    desk.says("version.stdout", r#"{"terraform_version":"1.9.3"}"#);
    desk.says("validate.stdout", r#"{"format_version":"1.0","valid":true,"diagnostics":[]}"#);
    let terraform = desk.terraform();
    assert_eq!(
        terraform.program(),
        desk.bin().join("terraform").with_extension(std::env::consts::EXE_EXTENSION)
    );
    let checkout = Checkout::open(&desk.checkout(), &desk.home()).unwrap();
    assert_eq!(block_on(terraform.version()).unwrap().to_string(), "1.9.3");
    assert!(block_on(terraform.validate()).unwrap().is_valid);
    assert_eq!(block_on(terraform.format("a = 1\n")).unwrap(), "a = 1\n");
    desk.says("fmt.stdout", "");
    assert!(block_on(terraform.unformatted(Files::OfTheFolder)).unwrap().is_empty());
    assert!(block_on(terraform.unformatted(Files::Below(&checkout))).unwrap().is_empty());

    let calls = desk.calls();
    let lines: Vec<_> = calls.iter().map(|call| call.all("argument").join(" ")).collect();
    assert_eq!(
        lines,
        [
            "version -json",
            "validate -json -no-color",
            "fmt -no-color -",
            "fmt -check -list=true -no-color",
            "fmt -check -list=true -no-color -recursive",
        ]
    );
    assert_eq!(calls[2].one("input"), r#""a = 1\n""#);
    let scratch = desk.platform.folders().path(Folder::Cache).join("terraform");
    for (at, call) in calls.iter().enumerate() {
        let folder = if at == 4 { desk.checkout() } else { desk.folder() };
        assert_eq!(
            Path::new(call.one("folder")).canonicalize().unwrap(),
            folder.canonicalize().unwrap()
        );
        assert!(!call.0.contains(SECRET));
        for name in call.all("variable") {
            let is_known = ["HOME", "PATH", "TERM", "TZ", "USER", "LOGNAME", "SHELL", "TMPDIR"]
                .contains(&name)
                || ["LANG", "LC_", "TENV_", "TFENV_AUTO", "TF_IN", "CHECKPOINT_"]
                    .iter()
                    .any(|beginning| name.starts_with(beginning))
                || matches!(name, "TF_CLI_CONFIG_FILE" | "TF_DATA_DIR")
                // What macOS gives every process.
                || name == "__CF_USER_TEXT_ENCODING"
                || cfg!(windows);
            assert!(is_known, "{name}");
            let is_theirs = name.starts_with("TF_CLI_ARGS")
                || matches!(name, "TF_LOG" | "TF_WORKSPACE" | "SSH_AUTH_SOCK")
                || name.starts_with("AWS_")
                || name.starts_with("TF_VAR_");
            assert!(!is_theirs, "{name}");
        }
        assert_eq!(Path::new(call.one("HOME")), scratch.join("home"));
        assert_eq!(Path::new(call.one("TF_CLI_CONFIG_FILE")), scratch.join("terraformrc"));
        assert_eq!(Path::new(call.one("TF_DATA_DIR")), folder.join(".terraform"));
        assert_eq!((call.one("TF_INPUT"), call.one("CHECKPOINT_DISABLE")), ("0", "1"));
    }
}

#[test]
fn a_text_is_formatted_or_the_error_says_its_line_and_no_code() {
    let desk = Desk::new();
    let terraform = desk.terraform();
    let error = || block_on(terraform.format("password = \"acme-hunter2")).unwrap_err();
    let stderr = "\nError: Invalid multi-line string\n\n  on <stdin> line 1:\n   \
                  1: password = \"acme-hunter2\n\nQuoted strings may not be split.\n";
    desk.says("fmt.stderr", stderr);
    desk.says("fmt.exit", "2");
    let first = error();
    assert!(matches!(first, Error::Failed { line: Some(1), .. }), "{first:?}");
    assert_eq!(error().to_string(), "line 1: Invalid multi-line string");
    assert!(!format!("{:?}", error()).contains(SECRET));
    desk.says("fmt.stderr", "");
    assert_eq!(error().to_string(), "terraform fmt failed (exit code 2)");
    desk.says("fmt.exit", "0");
    desk.says("fmt.stdout", b"a = \"\xff\"\n");
    assert!(matches!(error(), Error::Unreadable(_)));
    desk.says("fmt.stdout", vec![b' '; (4 << 20) + 1]);
    assert!(matches!(error(), Error::TooMuch(_)), "half a file would be written over the whole");
}

#[test]
fn files_that_are_not_formatted_are_named() {
    let desk = Desk::new();
    let terraform = desk.terraform();
    let of_the_folder = || block_on(terraform.unformatted(Files::OfTheFolder));
    desk.says("fmt.exit", "3");
    desk.says("fmt.stdout", "main.tf\r\nmodules/net/a b.tf\n");
    assert_eq!(of_the_folder().unwrap(), ["main.tf", "modules/net/a b.tf"]);
    desk.says("fmt.stdout", "");
    assert!(matches!(of_the_folder(), Err(Error::Failed { .. })), "it names none");
    desk.says("fmt.stdout", "main.tf\n");
    desk.says("fmt.stderr", "Error: Unsupported block type\n");
    desk.says("fmt.exit", "2");
    assert_eq!(of_the_folder().unwrap_err().to_string(), "Unsupported block type");
}

#[test]
fn what_is_wrong_with_a_folder_is_its_answer() {
    let desk = Desk::new();
    let terraform = desk.terraform();
    desk.says("validate.exit", "1");
    desk.says(
        "validate.stdout",
        r#"{"format_version":"1.0","valid":false,"diagnostics":[{"severity":"error",
            "summary":"Missing required provider","detail":"run terraform init"}]}"#,
    );
    let validation = block_on(terraform.validate()).unwrap();
    assert!(!validation.is_valid && validation.asks_for_init());
    desk.says("validate.stdout", format!("panic: {SECRET}"));
    desk.says("validate.stderr", "No version is set for command terraform\n");
    let error = block_on(terraform.validate()).unwrap_err();
    assert_eq!(error.to_string(), "No version is set for command terraform");
    desk.says("validate.exit", "0");
    let error = block_on(terraform.validate()).unwrap_err();
    assert!(matches!(error, Error::Answer(..)));
    assert!(!format!("{error} {error:?}").contains(SECRET));
}

#[test]
fn one_that_hangs_ends_at_its_time_or_with_who_waits_for_it() {
    let desk = Desk::new();
    desk.says("validate.hangs", "");
    let runs = desk.runs(&["bin"]);
    let find = |runs: &Runs| block_on(runs.find(&desk.folder(), Asked::default())).unwrap();
    let process = |at: usize| {
        eventually("it is started", || desk.calls().len() > at);
        ProcessId::of(desk.calls()[at].one("process").parse().unwrap())
    };
    let short = find(&runs.clone().within(Duration::from_millis(1500)));
    let error = block_on(short.validate()).unwrap_err();
    assert!(matches!(error, Error::TimedOut("terraform validate", _)), "{error:?}");
    assert_eq!(process(0), None);

    let patient = find(&runs);
    let mut validating = Box::pin(patient.validate());
    let context = &mut std::task::Context::from_waker(std::task::Waker::noop());
    assert!(validating.as_mut().poll(context).is_pending());
    let id = process(1).expect("it runs");
    drop(validating);
    eventually("it ends", || !id.is_running());
}

/// Terraform gives a lock back on an interrupt, and on nothing that comes after it.
#[cfg(unix)]
#[test]
fn it_is_asked_to_end_with_an_interrupt() {
    let desk = Desk::new();
    let asked = desk.bin().join("asked");
    let traps = format!(
        "trap 'echo interrupt > \"{0}\"; exit 1' INT; trap 'echo other > \"{0}\"; exit 1' TERM HUP; \
         while :; do sleep 0.05; done",
        asked.display()
    );
    desk.says("validate.sh", traps);
    let runs = desk.runs(&["bin"]).within(Duration::from_secs(1));
    let terraform = block_on(runs.find(&desk.folder(), Asked::default())).unwrap();
    assert!(matches!(block_on(terraform.validate()), Err(Error::TimedOut(..))));
    assert_eq!(fs::read_to_string(asked).unwrap(), "interrupt\n");
}

#[test]
fn the_app_ends_and_nothing_starts() {
    let desk = Desk::new();
    let terraform = desk.terraform();
    desk.processes.shutdown(Duration::ZERO);
    assert_eq!(block_on(terraform.version()).unwrap_err().to_string(), "the app is quitting");
    assert!(desk.calls().is_empty());
}

fn found(desk: &Desk, path: &[&str], asked: Asked) -> Result<PathBuf, NotFound> {
    let found = block_on(desk.runs(path).find(&desk.folder(), asked));
    found.map(|terraform| terraform.program().to_owned())
}

#[test]
fn the_first_on_the_path_or_the_one_that_was_named() {
    let desk = Desk::new();
    let (first, other) = (desk.bin().join("terraform"), desk.program("other", "terraform"));
    let first = first.with_extension(std::env::consts::EXE_EXTENSION);
    fs::create_dir_all(desk.home().join("empty/terraform")).unwrap();
    let path = ["empty", "bin", "other"];
    assert_eq!(found(&desk, &path, Asked::default()), Ok(first));
    let named = |setting: &str| {
        let setting = Some(Path::new(setting));
        found(&desk, &path, Asked { setting, is_pinned: true })
    };
    assert_eq!(named(other.to_str().unwrap()), Ok(other.clone()));
    assert_eq!(named("~/other/terraform"), Ok(other));
    for none in ["~/other/tofu", "terraform", "other/terraform", "~/other", "~", "/", ""] {
        assert_eq!(named(none), Err(NotFound::Setting(none.into())), "{none}");
    }
    assert_eq!(found(&desk, &["empty"], Asked::default()), Err(NotFound::Nowhere));
    // The stand-in lies outside the run's own home, as the person's terraform does.
    let theirs = Path::new(STAND_IN).parent().unwrap().to_str().unwrap();
    assert_eq!(found(&desk, &[theirs], Asked::default()), Err(NotFound::Nowhere));
}

#[test]
fn a_version_manager_is_asked_which_it_stands_for() {
    let desk = Desk::new();
    let own = desk.bin().join("terraform").with_extension(std::env::consts::EXE_EXTENSION);
    let pinned = desk.program("versions/1.9.3", "terraform");
    let is_pinned = Asked { is_pinned: true, ..Asked::default() };
    assert_eq!(found(&desk, &["bin"], is_pinned), Ok(own.clone()), "there is no mise");

    desk.program("bin", "mise");
    assert_eq!(found(&desk, &["bin"], is_pinned), Ok(own.clone()), "mise has none");
    desk.says("which.stdout", format!("{}\n", pinned.display()));
    assert_eq!(found(&desk, &["bin"], is_pinned), Ok(pinned.clone()));
    assert_eq!(found(&desk, &["bin"], Asked::default()), Ok(own.clone()), "nobody asks for one");
    let call = desk.calls().pop().unwrap();
    assert_eq!((call.one("program"), call.all("argument")), ("mise", vec!["which", "terraform"]));
    assert_eq!(Path::new(call.one("HOME")), desk.home(), "its versions are there");
    let theirs = ["AWS_SECRET_ACCESS_KEY", "SSH_AUTH_SOCK", "TF_VAR_password"];
    assert!(call.all("variable").iter().all(|name| !theirs.contains(name)));

    // What it stands for is run, and never a stand-in, which finds nothing from the home
    // that terraform gets.
    let shim = desk.program(".asdf/shims", "terraform");
    desk.program("bin", "asdf");
    assert_eq!(found(&desk, &[".asdf/shims", "bin"], Asked::default()), Ok(pinned.clone()));
    assert_eq!(desk.calls().pop().unwrap().one("program"), "asdf");
    let setting = Asked { setting: Some(&shim), is_pinned: false };
    assert_eq!(found(&desk, &["bin"], setting), Ok(pinned));
    for nothing in ["", "terraform", "/nowhere/terraform", "acme-hunter2 is no path"] {
        desk.says("which.stdout", nothing);
        assert_eq!(found(&desk, &[".asdf/shims", "bin"], Asked::default()), Ok(own.clone()));
        assert_eq!(found(&desk, &["bin"], setting), Err(NotFound::Setting(shim.clone())));
    }
}

#[cfg(unix)]
#[test]
fn mises_stand_ins_are_links_to_itself() {
    let desk = Desk::new();
    let mise = desk.program("bin", "mise");
    let pinned = desk.program("versions/1.9.3", "terraform");
    fs::create_dir_all(desk.home().join("data/shims")).unwrap();
    std::os::unix::fs::symlink(mise, desk.home().join("data/shims/terraform")).unwrap();
    desk.says("which.stdout", pinned.to_str().unwrap());
    assert_eq!(found(&desk, &["data/shims", "bin"], Asked::default()), Ok(pinned));
}
