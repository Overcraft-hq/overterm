//! Where a server's program is on this computer.
//!
//! First where the person's shell finds it, then where such programs are
//! installed without being on a `PATH`, then with Apple's developer tools,
//! then what Zed has downloaded for itself. Nothing is downloaded, nobody is
//! asked to install anything, and a checkout has no say: neither what is in
//! its folders (`node_modules/.bin`) nor the versions it names count.

use std::cmp::Reverse;
use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::Duration;

use overterm_platform::process::{
    Cancel, Command, Environment, Keep, Processes, Run, Shim, find_program,
};

use crate::environment::{full_folders, get};
use crate::list::{Candidate, Spec};

/// A program and what it is told on its command line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Launch {
    pub(crate) program: PathBuf,
    pub(crate) arguments: Vec<String>,
    /// The `.cmd` that would start it.
    shim: Option<Shim>,
}

impl Launch {
    /// `program` itself.
    pub(crate) fn new(program: PathBuf, arguments: Vec<String>) -> Self {
        Self { program, arguments, shim: None }
    }

    /// The server's, with what a `.cmd` of pnpm's says of where packages are.
    pub(crate) fn environment(&self, environment: Environment) -> Environment {
        match &self.shim {
            Some(shim) => shim.environment(environment),
            None => environment,
        }
    }
}

/// Version managers whose folder `shims` has a stand-in for every program,
/// which asks for the version the folder it stands in names. Each says what
/// it stands for when asked `which`.
const MANAGERS: &[&str] = &["mise", "asdf", "pyenv", "nodenv", "goenv"];

/// Apple's developer tools' folders, looked in before xcrun is asked.
const DEVELOPER: [&str; 2] = [
    "/Applications/Xcode.app/Contents/Developer/Toolchains/XcodeDefault.xctoolchain/usr/bin",
    "/Library/Developer/CommandLineTools/usr/bin",
];

/// Where to look.
#[derive(Debug, Clone)]
pub(crate) struct Places {
    environment: Environment,
    home: PathBuf,
    /// Full folders: the person's `PATH`, then others.
    folders: Vec<PathBuf>,
    developer: Vec<PathBuf>,
    zed: Option<PathBuf>,
    /// None in a test: nothing is run to find out.
    processes: Option<Processes>,
}

impl Places {
    /// `environment` is the login shell's.
    pub(crate) fn of(environment: &Environment, home: &Path, processes: Processes) -> Self {
        let mut folders: Vec<PathBuf> = Vec::new();
        let path = get(environment, "PATH").unwrap_or_default();
        for folder in full_folders(path).chain(installs(environment, home)) {
            if !folders.contains(&folder) {
                folders.push(folder);
            }
        }
        Self {
            environment: environment.clone(),
            home: home.to_owned(),
            folders,
            developer: DEVELOPER.map(PathBuf::from).to_vec(),
            zed: zeds(environment, home),
            processes: Some(processes),
        }
    }

    /// Where a look that runs nothing finds programs (the Setup page's, Swift's
    /// `SetupPanelProbe`): the folders installers put them in — never the shell's `PATH`,
    /// whose version managers' stand-ins would have to be asked —, Apple's developer
    /// folders without xcrun, and Zed's downloads.
    pub(crate) fn look_only(environment: &Environment, home: &Path) -> Self {
        Self {
            environment: environment.clone(),
            home: home.to_owned(),
            folders: installs(environment, home),
            developer: DEVELOPER.map(PathBuf::from).to_vec(),
            zed: zeds(environment, home),
            processes: None,
        }
    }

    /// The same folders as a server's `PATH`: gopls runs `go`, rust-analyzer
    /// `cargo`, and node scripts node.
    pub(crate) fn path(&self) -> OsString {
        // One that can't be in a list (`:` in its name) isn't.
        std::env::join_paths(&self.folders)
            .unwrap_or_else(|_| get(&self.environment, "PATH").unwrap_or_default().to_owned())
    }

    /// The first there is. It may run a version manager or xcrun, for seconds.
    pub(crate) fn find(&self, spec: &Spec) -> Option<Launch> {
        spec.candidates.iter().find_map(|candidate| self.candidate(*candidate))
    }

    fn candidate(&self, candidate: Candidate) -> Option<Launch> {
        let with = |mut launch: Launch, arguments: &[&str]| {
            launch.arguments.extend(arguments.iter().map(|&argument| argument.to_owned()));
            launch
        };
        match candidate {
            Candidate::Program(name, arguments) => Some(with(self.program(name)?, arguments)),
            Candidate::Developer(name) if cfg!(target_os = "macos") => {
                Some(plain(self.developers(name)?))
            }
            Candidate::Developer(name) => self.program(name),
            Candidate::ZedGopls => Some(plain(self.zed_gopls()?)),
            Candidate::ZedTerraform => {
                let folder = self.zed.as_ref()?.join("extensions/work/terraform");
                let program = |version: PathBuf| runnable(&version, "terraform-ls");
                let newest = newest(&folder, "terraform-ls-").find_map(program)?;
                Some(with(plain(newest), &["serve"]))
            }
            Candidate::ZedNode(script, arguments) => {
                let script = self.zed.as_ref()?.join("languages").join(script);
                Some(with(self.script(&script)?, arguments))
            }
        }
    }

    fn program(&self, name: &str) -> Option<Launch> {
        self.folders.iter().find_map(|folder| {
            // What macOS has there for its developer tools asks to install
            // them when they aren't here.
            if cfg!(target_os = "macos")
                && folder == Path::new("/usr/bin")
                && matches!(name, "clangd" | "sourcekit-lsp")
            {
                return None;
            }
            let there = runnable(folder, name)?;
            match manager(folder, &there) {
                Some(manager) => self.launch(&self.ask(manager, name)?),
                None if name == "rust-analyzer" && self.is_empty_proxy(folder, &there) => None,
                None => self.launch(&there),
            }
        })
    }

    /// How to run a program that is there.
    pub(crate) fn launch(&self, program: &Path) -> Option<Launch> {
        let is_batch = ["cmd", "bat"]
            .iter()
            .any(|known| program.extension().is_some_and(|it| it.eq_ignore_ascii_case(known)));
        if !is_batch {
            return Some(plain(program.to_owned()));
        }
        // npm's for Windows, which only runs a script with node: the node that
        // is found here, and not what `PATH` has for the checkout. Whatever
        // else such a file does is not looked into, and it is none.
        let shim = Shim::read(program)?;
        // Beside it, or by its path.
        let starts = shim.program(&Environment::empty()).filter(|program| program.is_file());
        let starts = match shim.name() {
            Some("node") => starts.or_else(|| self.node()),
            _ => starts,
        };
        let arguments = shim.arguments().iter().map(|argument| argument.to_str());
        let arguments: Vec<_> = arguments.map(|it| it.map(str::to_owned)).collect::<Option<_>>()?;
        let is_there = |argument: &String| !Path::new(argument).is_absolute() || is_file(argument);
        arguments
            .iter()
            .all(is_there)
            .then_some(Launch { shim: Some(shim), ..Launch::new(starts?, arguments) })
    }

    /// A script of node's.
    fn script(&self, script: &Path) -> Option<Launch> {
        let arguments = vec![script.to_str().filter(|script| is_file(script))?.to_owned()];
        Some(Launch::new(self.node()?, arguments))
    }

    fn node(&self) -> Option<PathBuf> {
        if let Some(node) = self.program("node").filter(|node| node.arguments.is_empty()) {
            return Some(node.program);
        }
        let inside = if cfg!(windows) { "" } else { "bin" };
        newest(&self.zed.as_ref()?.join("node"), "node-")
            .find_map(|version| runnable(&version.join(inside), "node"))
    }

    fn zed_gopls(&self) -> Option<PathBuf> {
        let folder = self.zed.as_ref()?.join("languages/gopls");
        let program = |there: PathBuf| {
            if there.is_dir() {
                return runnable(&there, "gopls");
            }
            runnable(there.parent()?, there.file_name()?.to_str()?)
        };
        newest(&folder, "gopls_")
            .find_map(program)
            .or_else(|| runnable(&folder.join("gobin"), "gopls"))
    }

    /// In Xcode's tools or the command line ones, else in another Xcode that
    /// was chosen. That is only asked where there are any: without them the
    /// question is a dialog that offers to install them.
    fn developers(&self, name: &str) -> Option<PathBuf> {
        if let Some(found) = self.developer.iter().find_map(|folder| runnable(folder, name)) {
            return Some(found);
        }
        let has_tools = ["/Library/Developer/CommandLineTools", "/Applications/Xcode.app"]
            .iter()
            .any(|folder| Path::new(folder).exists());
        has_tools.then(|| self.answer(Path::new("/usr/bin/xcrun"), &["--find", name]))?
    }

    fn ask(&self, manager: &str, name: &str) -> Option<PathBuf> {
        let manager = self.folders.iter().find_map(|folder| runnable(folder, manager))?;
        self.answer(&manager, &["which", name])
    }

    /// The path a program answers with. Asked in the home folder, where no
    /// checkout's files are looked at.
    fn answer(&self, program: &Path, arguments: &[&str]) -> Option<PathBuf> {
        let environment = self.environment.clone().with("PATH", self.path());
        let command = Command::new(program, environment)
            .args(arguments.iter().copied())
            .directory(&self.home);
        let run = Run::new(command)
            .timeout(Some(Duration::from_secs(5)))
            .keep_stdout(Keep::First(16 << 10));
        let finished = self.processes.as_ref()?.run(run, &Cancel::new()).ok()?;
        let answer = String::from_utf8(finished.stdout).ok()?;
        let path = PathBuf::from(answer.lines().next()?.trim());
        (finished.exit.succeeded() && path.is_absolute() && path.is_file()).then_some(path)
    }

    /// rustup's stand-in for a part that isn't installed only says so: it
    /// counts if some toolchain has the program.
    fn is_empty_proxy(&self, folder: &Path, program: &Path) -> bool {
        let is_rustup = |path: &Path| path.file_stem().is_some_and(|name| name == "rustup");
        let length = |path: &Path| fs::metadata(path).map(|file| file.len()).ok();
        // A link to it, or a copy.
        let is_proxy = program.canonicalize().is_ok_and(|real| is_rustup(&real))
            || runnable(folder, "rustup").is_some_and(|rustup| length(&rustup) == length(program));
        let rustup = get(&self.environment, "RUSTUP_HOME").map(PathBuf::from);
        let toolchains = rustup.unwrap_or_else(|| self.home.join(".rustup")).join("toolchains");
        is_proxy
            && !entries(&toolchains)
                .any(|toolchain| runnable(&toolchain.join("bin"), "rust-analyzer").is_some())
    }
}

fn plain(program: PathBuf) -> Launch {
    Launch::new(program, Vec::new())
}

fn is_file(path: &str) -> bool {
    Path::new(path).is_file()
}

/// `name` in `folder`, if it may be run; on Windows `name.exe`, or `name.cmd`.
fn runnable(folder: &Path, name: &str) -> Option<PathBuf> {
    let path = std::env::join_paths([folder]).ok()?;
    find_program(name, &Environment::empty().with("PATH", path))
}

/// The version manager whose stand-in this is.
fn manager(folder: &Path, program: &Path) -> Option<&'static str> {
    let known = |name: &str| MANAGERS.iter().find(|&&known| known == name).copied();
    // A link to the manager itself, as mise makes them.
    let real = program.canonicalize().ok()?;
    let linked = real.file_stem().and_then(|name| known(name.to_str()?));
    if linked.is_some() && real.file_name() != program.file_name() {
        return linked;
    }
    match undotted(folder)? {
        "shims" => known(undotted(folder.parent()?)?),
        "bin" if undotted(folder.parent()?)? == "volta" => Some("volta"),
        _ => None,
    }
}

/// `asdf` of `/home/x/.asdf`.
fn undotted(folder: &Path) -> Option<&str> {
    Some(folder.file_name()?.to_str()?.trim_start_matches('.'))
}

/// What begins with `beginning` in `folder`, the highest version first.
fn newest(folder: &Path, beginning: &str) -> impl Iterator<Item = PathBuf> {
    let mut named: Vec<(Vec<u64>, PathBuf)> = entries(folder)
        .filter_map(|path| {
            let version = path.file_name()?.to_str()?.strip_prefix(beginning)?;
            let numbers = version.split(|letter: char| !letter.is_ascii_digit());
            Some((numbers.filter_map(|number| number.parse().ok()).collect(), path))
        })
        .collect();
    named.sort_by_cached_key(|(version, _)| Reverse(version.clone()));
    named.into_iter().map(|(_, path)| path)
}

fn entries(folder: &Path) -> impl Iterator<Item = PathBuf> {
    fs::read_dir(folder).into_iter().flatten().flatten().map(|entry| entry.path())
}

/// Where programs are put that a `PATH` may not have.
fn installs(environment: &Environment, home: &Path) -> Vec<PathBuf> {
    let mut folders: Vec<PathBuf> = Vec::new();
    if cfg!(windows) {
        let below = |name: &str, rest: &str| Some(Path::new(get(environment, name)?).join(rest));
        folders.extend(below("APPDATA", "npm"));
        folders.extend(below("ProgramFiles", "nodejs"));
        folders.extend(below("ProgramFiles", "Go\\bin"));
        folders.extend(below("ProgramFiles", "LLVM\\bin"));
    } else if cfg!(target_os = "macos") {
        folders.extend(["/opt/homebrew/bin", "/usr/local/bin"].map(PathBuf::from));
    } else {
        folders.extend(["/usr/local/bin", "/home/linuxbrew/.linuxbrew/bin"].map(PathBuf::from));
    }
    folders.extend(["go/bin", ".cargo/bin", ".local/bin"].map(|below| home.join(below)));
    if cfg!(target_os = "linux") {
        folders.push("/snap/bin".into());
    }
    if !cfg!(windows) {
        folders.push("/usr/bin".into());
    }
    folders.retain(|folder| folder.is_absolute());
    folders
}

fn zeds(environment: &Environment, home: &Path) -> Option<PathBuf> {
    if cfg!(target_os = "macos") {
        return Some(home.join("Library/Application Support/Zed"));
    }
    if cfg!(windows) {
        return Some(Path::new(get(environment, "LOCALAPPDATA")?).join("Zed"));
    }
    let data = get(environment, "XDG_DATA_HOME").map(PathBuf::from);
    Some(data.unwrap_or_else(|| home.join(".local/share")).join("zed"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::list::SPECS;

    struct Computer {
        home: tempfile::TempDir,
        places: Places,
    }

    /// One with nothing on it but the folder `bin` on the `PATH`.
    fn computer() -> Computer {
        let home = tempfile::tempdir().unwrap();
        let places = Places {
            environment: Environment::empty(),
            home: home.path().to_owned(),
            folders: vec![home.path().join("bin")],
            developer: vec![],
            zed: Some(home.path().join("zed")),
            processes: None,
        };
        Computer { home, places }
    }

    impl Computer {
        fn path(&self, name: &str) -> PathBuf {
            self.home.path().join(name)
        }

        fn file(&self, name: &str, text: &str) -> PathBuf {
            let path = self.path(name);
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(&path, text).unwrap();
            path
        }

        fn program(&self, name: &str) -> PathBuf {
            let ending = if cfg!(windows) { ".exe" } else { "" };
            let path = self.file(&format!("{name}{ending}"), name);
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt as _;
                fs::set_permissions(&path, fs::Permissions::from_mode(0o755)).unwrap();
            }
            path
        }

        fn find(&self, id: &str) -> Option<(PathBuf, Vec<String>)> {
            let spec = SPECS.iter().find(|spec| spec.id == id).unwrap();
            self.places.find(spec).map(|launch| (launch.program, launch.arguments))
        }
    }

    #[test]
    fn nothing_is_found_where_nothing_is() {
        let computer = computer();
        for spec in SPECS {
            // Where the tests run on a Mac with Xcode, xcrun isn't asked.
            assert_eq!(computer.places.find(spec), None, "{}", spec.id);
        }
    }

    #[test]
    fn the_persons_own_comes_before_zeds_newest() {
        let computer = computer();
        for version in ["0.9.0_go_1.20", "0.23.0_go_1.27.0", "0.16.0_go_1.22"] {
            computer.program(&format!("zed/languages/gopls/gopls_{version}"));
        }
        let found = computer.find("go").unwrap();
        assert!(found.0.to_str().unwrap().contains("gopls_0.23.0_go_1.27.0"), "{found:?}");
        let own = computer.program("bin/gopls");
        assert_eq!(computer.find("go"), Some((own, vec![])));
        assert_eq!(computer.places.path(), *computer.path("bin"));
    }

    #[test]
    fn zeds_scripts_run_with_a_node_there_is() {
        let computer = computer();
        let script = computer
            .file("zed/languages/vtsls/node_modules/@vtsls/language-server/bin/vtsls.js", "");
        assert_eq!(computer.find("typescript"), None, "a script without node");
        let inside = if cfg!(windows) { "" } else { "bin/" };
        computer.program(&format!("zed/node/node-v9.1.0-x/{inside}node"));
        let zeds = computer.program(&format!("zed/node/node-v22.5.1-x/{inside}node"));
        let arguments = [script.to_str().unwrap().to_owned(), "--stdio".to_owned()];
        // Its folders are joined with `/` in the list: the same file on Windows.
        let found = computer.find("typescript").unwrap();
        assert_eq!(found.0, zeds);
        assert_eq!(found.1[1..], arguments[1..]);
        assert!(Path::new(&found.1[0]) == script);
        let own = computer.program("bin/node");
        assert_eq!(computer.find("typescript").unwrap().0, own);
        let server = computer.program("bin/vtsls");
        assert_eq!(computer.find("typescript"), Some((server, vec!["--stdio".to_owned()])));
    }

    #[test]
    fn zeds_terraform_server_is_the_newest_that_is_whole() {
        let computer = computer();
        for version in ["0.9.0", "v0.36.4", "0.34.2"] {
            computer.program(&format!(
                "zed/extensions/work/terraform/terraform-ls-{version}/terraform-ls"
            ));
        }
        // A download that was cut short.
        fs::create_dir_all(computer.path("zed/extensions/work/terraform/terraform-ls-0.40.0"))
            .unwrap();
        let (program, arguments) = computer.find("terraform").unwrap();
        assert!(program.to_str().unwrap().contains("terraform-ls-v0.36.4"), "{program:?}");
        assert_eq!(arguments, ["serve"]);
        let own = computer.program("bin/terraform-ls");
        assert_eq!(computer.find("terraform"), Some((own, vec!["serve".to_owned()])));
    }

    #[test]
    fn a_rustup_stand_in_alone_is_no_server() {
        let computer = computer();
        let rustup = computer.program("bin/rustup");
        let proxy = computer.program("bin/rust-analyzer");
        #[cfg(unix)]
        {
            fs::remove_file(&proxy).unwrap();
            std::os::unix::fs::symlink(&rustup, &proxy).unwrap();
        }
        #[cfg(windows)]
        fs::copy(&rustup, &proxy).unwrap();
        fs::create_dir_all(computer.path(".rustup/toolchains/stable/bin")).unwrap();
        assert_eq!(computer.find("rust"), None);
        computer.program(".rustup/toolchains/stable/bin/rust-analyzer");
        assert_eq!(computer.find("rust"), Some((proxy.clone(), vec![])));
        // One of its own beside rustup is one.
        fs::remove_dir_all(computer.path(".rustup")).unwrap();
        fs::remove_file(&proxy).unwrap();
        computer.program("bin/rust-analyzer");
        assert_eq!(computer.find("rust"), Some((proxy, vec![])));
    }

    #[test]
    fn a_version_managers_stand_in_is_never_run_itself() {
        for folder in ["mise/shims", ".asdf/shims", ".pyenv/shims", ".volta/bin"] {
            let mut computer = computer();
            computer.program(&format!("{folder}/gopls"));
            computer.places.folders = vec![computer.path(folder), computer.path("bin")];
            assert_eq!(computer.find("go"), None, "{folder}");
            let own = computer.program("bin/gopls");
            assert_eq!(computer.find("go"), Some((own, vec![])), "{folder}");
        }
        let computer = computer();
        let scoops = computer.program("scoop/shims/gopls");
        assert_eq!(manager(&computer.path("scoop/shims"), &scoops), None);
        #[cfg(unix)]
        {
            let mise = computer.program("opt/mise");
            let linked = computer.path("bin/gopls");
            fs::create_dir_all(computer.path("bin")).unwrap();
            std::os::unix::fs::symlink(&mise, &linked).unwrap();
            assert_eq!(manager(&computer.path("bin"), &linked), Some("mise"));
            let real = mise.canonicalize().unwrap();
            assert_eq!(manager(real.parent().unwrap(), &real), None, "mise itself");
        }
    }

    /// It is asked what it stands for, in the home folder.
    #[cfg(unix)]
    #[test]
    fn a_version_manager_says_where_the_program_is() {
        use overterm_platform::process::warden::Guard;
        let mut computer = computer();
        computer.program("mise/shims/gopls");
        let real = computer.program("mise/installs/gopls/0.24.0/gopls");
        let mise = computer.program("bin/mise");
        let answer = format!(
            "#!/bin/sh\n[ \"$1 $2\" = 'which gopls' ] && [ \"$(pwd -P)\" = '{}' ] && echo '{}'\n",
            computer.home.path().canonicalize().unwrap().display(),
            real.display()
        );
        fs::write(mise, answer).unwrap();
        computer.places.folders = ["mise/shims", "bin"].map(|name| computer.path(name)).to_vec();
        computer.places.processes = Some(Processes::new(Guard::Nobody).unwrap());
        assert_eq!(computer.find("go"), Some((real.clone(), vec![])));
        // One it only has a stand-in for.
        fs::remove_file(real).unwrap();
        assert_eq!(computer.find("go"), None);
    }

    const NPM: &str = r#"@ECHO off
GOTO start
:find_dp0
SET dp0=%~dp0
EXIT /b
:start
SETLOCAL
CALL :find_dp0

IF EXIST "%dp0%\node.exe" (
  SET "_prog=%dp0%\node.exe"
) ELSE (
  SET "_prog=node"
  SET PATHEXT=%PATHEXT:;.JS;=;%
)

endLocal & goto #_undefined_# 2>NUL || title %COMSPEC% & "%_prog%"  "%dp0%\node_modules\typescript-language-server\lib\cli.mjs" %*
"#;

    #[test]
    fn npms_scripts_for_windows_are_read_not_run() {
        let computer = computer();
        let shim = computer.file("npm/typescript-language-server.cmd", NPM);
        let script = "npm/node_modules/typescript-language-server/lib/cli.mjs";
        let node = computer.program("bin/node");
        assert_eq!(computer.places.launch(&shim), None, "its script isn't there");
        let script = computer.file(script, "");
        let launch = computer.places.launch(&shim).unwrap();
        assert_eq!(launch.program, node);
        assert_eq!(launch.arguments.iter().map(Path::new).collect::<Vec<_>>(), [&script]);
        let beside = computer.program("npm/node");
        assert_eq!(computer.places.launch(&shim).unwrap().program, beside);
        // pnpm's, which says where else packages are.
        let own = "@SETLOCAL\r\n@SET \"NODE_PATH=C:\\pnpm\"\r\n";
        let pnpm = format!("{own}@node  \"%~dp0\\x.js\" %*\r\n@node  \"%~dp0\\x.js\" %*\r\n");
        let pnpm = computer.file("npm/x.cmd", &pnpm);
        computer.file("npm/x.js", "");
        let environment = computer.places.launch(&pnpm).unwrap().environment(Environment::empty());
        assert_eq!(environment.get("NODE_PATH").unwrap(), "C:\\pnpm");
        for other in ["@echo off\r\nmise x -- gopls %*", "", "python \"%~dp0\\x.js\" %*"] {
            let other = computer.file("npm/other.cmd", other);
            assert_eq!(computer.places.launch(&other), None);
        }
    }

    /// Of all it finds by a name it is only on Windows that it is one of these.
    #[cfg(windows)]
    #[test]
    fn a_server_of_npms_is_found_by_its_name() {
        let computer = computer();
        computer.file("bin/typescript-language-server.cmd", NPM);
        // For another shell.
        computer.file("bin/typescript-language-server", "#!/bin/sh");
        let script = "bin/node_modules/typescript-language-server/lib/cli.mjs";
        let script = computer.file(script, "");
        let node = computer.program("bin/node");
        let (program, arguments) = computer.find("typescript").unwrap();
        assert_eq!((program, Path::new(&arguments[0])), (node, &*script));
        assert_eq!(arguments[1..], ["--stdio"]);
    }

    #[test]
    fn a_shells_path_comes_first_and_only_its_full_folders() {
        let root = if cfg!(windows) { "C:\\" } else { "/" };
        let home = Path::new(root).join("home");
        let own = Path::new(root).join("own");
        let path = std::env::join_paths([Path::new("."), &own, &home.join("go/bin")]).unwrap();
        let environment = Environment::empty().with("PATH", path);
        let folders = {
            let mut folders: Vec<PathBuf> = Vec::new();
            folders.extend(full_folders(get(&environment, "PATH").unwrap()));
            folders.extend(installs(&environment, &home));
            folders
        };
        assert_eq!(folders[..2], [own, home.join("go/bin")]);
        assert!(folders.iter().all(|folder| folder.is_absolute()));
        assert!(folders.contains(&home.join(".cargo/bin")));
    }

    #[test]
    fn a_look_only_reads_no_path_and_runs_nothing() {
        let computer = computer();
        let own = computer.path("bin");
        let environment = Environment::empty().with("PATH", own.as_os_str());
        let home = computer.home.path();
        let places = Places::look_only(&environment, home);
        assert!(places.processes.is_none(), "nothing may be run");
        assert_eq!(places.folders, installs(&environment, home), "only where installers put them");
        assert!(!places.folders.contains(&own), "the shell's PATH isn't looked in");
        // A version manager's stand-in there is passed over, not asked.
        let shims = computer.path(".asdf/shims");
        let places = Places { folders: vec![shims], ..places };
        computer.program(".asdf/shims/gopls");
        computer.program(".asdf/shims/asdf");
        assert_eq!(places.find(SPECS.iter().find(|it| it.id == "go").unwrap()), None);
    }
}
