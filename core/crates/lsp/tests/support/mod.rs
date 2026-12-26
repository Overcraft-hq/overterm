//! A checkout in a temporary folder, the fake server, and time that runs out.
#![allow(dead_code, reason = "each test file uses some of it")]

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::{Duration, Instant};

use overterm_lsp::{Limits, OpenText, Servers, Status};
use overterm_platform::process::warden::Guard;
use overterm_platform::process::{Command, Environment, Processes, Stream};
use overterm_platform::{App, Platform};
use overterm_text::{Buffer, Change, Edit, Kind, Rope};
use serde_json::Value;

pub const FAKE: &str = env!("CARGO_BIN_EXE_overterm-lsp-fake");

/// Long enough for a busy computer.
pub const LONG: Duration = Duration::from_secs(20);

pub struct Bench {
    folder: tempfile::TempDir,
    _platform: Platform,
    pub processes: Processes,
    pub servers: Servers,
    pub woken: Receiver<()>,
    wake: Sender<()>,
}

/// Where programs can't be run yet, there is nothing to test.
fn runs_programs() -> bool {
    let command = Command::new(FAKE, Environment::empty()).arg("sleep").stdin(Stream::Null);
    let processes = Processes::new(Guard::Nobody).unwrap();
    match processes.spawn(command) {
        Ok(_) => {
            processes.shutdown(Duration::ZERO);
            true
        }
        Err(error) if error.to_string().contains("Windows yet") => false,
        Err(error) => panic!("{error}"),
    }
}

/// A Go server that is the fake one, with `arguments`; its log is `log`.
pub fn bench(arguments: &[&str]) -> Option<Bench> {
    bench_with(arguments, Limits::default())
}

pub fn bench_with(arguments: &[&str], limits: Limits) -> Option<Bench> {
    runs_programs().then(|| {
        let folder = tempfile::tempdir().unwrap();
        let repo = folder.path().join("repo");
        fs::create_dir_all(repo.join(".git")).unwrap();
        let platform = Platform::isolated(App::OVERTERM).unwrap();
        let processes = Processes::new(Guard::Nobody).unwrap();
        let servers = Servers::new(&platform, processes.clone(), environment()).with_limits(limits);
        let (wake, woken) = channel();
        let bench = Bench { folder, _platform: platform, processes, servers, woken, wake };
        bench.serve("go", arguments);
        bench
    })
}

fn environment() -> Environment {
    let windows = std::env::var_os("SystemRoot").map(|folder| ("SystemRoot", folder));
    let own = Environment::empty().with("PATH", "/usr/bin").with("AWS_PROFILE", "acme");
    windows.into_iter().fold(own, |own, (name, value)| own.with(name, value))
}

/// As the app ends. Nobody guards a test's programs, so one that hangs would
/// outlive it.
impl Drop for Bench {
    fn drop(&mut self) {
        self.processes.shutdown(Duration::ZERO);
    }
}

impl Bench {
    /// The fake as the server of `language`. `FILE` in an argument is the
    /// folder of this test.
    pub fn serve(&self, language: &str, arguments: &[&str]) {
        let here = format!("{}{}", self.folder.path().display(), std::path::MAIN_SEPARATOR);
        let mut arguments: Vec<_> =
            arguments.iter().map(|one| one.replace("FILE", &here)).collect();
        arguments.push(format!("log={here}log"));
        self.servers.set_program(language, Some((FAKE.into(), arguments)));
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.folder.path().join(name)
    }

    pub fn write(&self, name: &str, text: &str) -> PathBuf {
        let path = self.path(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, text).unwrap();
        path
    }

    pub fn open(&self, name: &str, text: &str) -> Editor {
        let path = self.write(name, text);
        self.open_at(&path, text)
    }

    pub fn open_at(&self, path: &Path, text: &str) -> Editor {
        let buffer = Buffer::new(Rope::from_str(text));
        let wake = self.wake.clone();
        let wake = move || {
            let _ = wake.send(());
        };
        let server = self.servers.open(path, buffer.text(), wake).unwrap();
        Editor { buffer, server }
    }

    /// Everything the server got, how it was started before it.
    pub fn log(&self) -> Vec<Value> {
        let log = fs::read_to_string(self.path("log")).unwrap_or_default();
        // The last line may be on its way.
        let whole = log.split_inclusive('\n').filter(|line| line.ends_with('\n'));
        whole.map(|line| serde_json::from_str(line).unwrap()).collect()
    }

    pub fn starts(&self) -> usize {
        self.log().iter().filter(|line| !line["started"].is_null()).count()
    }

    pub fn methods(&self) -> Vec<String> {
        let log = self.log();
        log.iter().filter_map(|line| line["method"].as_str()).map(str::to_owned).collect()
    }

    /// The params of each message with this method.
    pub fn told(&self, method: &str) -> Vec<Value> {
        let log = self.log().into_iter();
        log.filter(|line| line["method"] == method).map(|mut line| line["params"].take()).collect()
    }
}

/// A buffer whose text a server has.
pub struct Editor {
    pub buffer: Buffer,
    pub server: OpenText,
}

impl Editor {
    pub fn edit(&mut self, changes: Vec<Change>) {
        let edit = Edit { changes, selections: vec![] };
        let applied = self.buffer.edit(edit, Kind::Command, &[]).unwrap();
        self.server.changed(&applied.splices, self.buffer.text());
    }

    pub fn put(&mut self, at: usize, text: &str) {
        self.edit(vec![Change::new(at..at, text)]);
    }

    pub fn text(&self) -> String {
        self.buffer.text().to_string()
    }

    /// The text as the fake has it.
    pub fn served(&self) -> String {
        self.server.hover(0).wait().unwrap().map_or_else(String::new, |hover| hover.markdown)
    }

    /// The texts under its diagnostics.
    pub fn bad(&self) -> Vec<String> {
        let found = self.server.diagnostics();
        let text = self.buffer.text();
        found.iter().map(|one| text.slice(one.range.clone()).to_string()).collect()
    }

    pub fn is_running(&self) -> bool {
        self.server.status() == Status::Running
    }
}

pub fn until(what: &str, is_so: impl Fn() -> bool) {
    let limit = Instant::now() + LONG;
    while !is_so() {
        assert!(Instant::now() < limit, "not in time: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}
