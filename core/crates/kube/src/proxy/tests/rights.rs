//! Who may connect to a unix socket on Windows. This only reports.
//!
//! Microsoft writes that a process that connects needs write permission on the
//! socket's file, as on Linux:
//! <https://devblogs.microsoft.com/commandline/af_unix-comes-to-windows/>. The first
//! run on GitHub's machine didn't show it: an administrator connected although
//! writing was denied to everybody. So here are sockets with one right after the
//! other taken away, and three who try each: this process, one with this user's
//! token without its administrator's part, and another user.
//!
//! The other user is `LOCAL SERVICE`, which every Windows has and which may do no
//! more than any user: no account is made. It runs a scheduled task, removed right
//! after.

use std::fmt::Write as _;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use socket2::{Domain, SockAddr, Socket, Type};

use super::real::connect;

/// Set by a workflow, for GitHub's machines alone.
const ASKED: &str = "OVERTERM_TEST_OTHER_USERS";

const EVERYBODY: &str = "*S-1-1-0";
const SYSTEM: &str = "*S-1-5-18";
const ADMINISTRATORS: &str = "*S-1-5-32-544";
const LOCAL_SERVICE: &str = "*S-1-5-19";

/// As `icacls` calls them.
const RIGHTS: &[&str] = &[
    "RD", "WD", "AD", "REA", "WEA", "X", "DC", "RA", "WA", "DE", "RC", "WDAC", "WO", "S", "GR",
    "GW", "GE", "R", "W", "RX", "M", "F",
];

/// Not `eprintln!`: of a test that passes, that isn't shown.
fn say(text: &str) {
    let _ = writeln!(std::io::stderr().lock(), "{text}");
}

fn run(program: &str, arguments: &[&str]) -> String {
    match Command::new(program).args(arguments).output() {
        Ok(run) => {
            let said =
                [run.stdout, run.stderr].map(|said| String::from_utf8_lossy(&said).into_owned());
            let said = said.concat().replace('\r', "");
            if run.status.success() { said } else { format!("({}) {said}", run.status) }
        }
        Err(error) => format!("{program} didn't start: {error}"),
    }
}

/// `/L` is for the file itself, which can't be opened as another is.
fn icacls(path: &Path, arguments: &[&str]) {
    let path = path.to_str().unwrap();
    let said = run("icacls", &[&[path], arguments, &["/L"]].concat());
    if said.starts_with('(') || said.contains("didn't start") {
        say(&format!("  icacls {path} {arguments:?}: {}", said.trim()));
    }
}

/// What each who asks is to try: a name, `socket` or `file`, and where.
#[derive(Default)]
struct Tries {
    all: Vec<(String, &'static str, PathBuf)>,
    listening: Vec<Socket>,
}

impl Tries {
    fn socket(&mut self, name: &str, path: PathBuf) -> PathBuf {
        let socket = Socket::new(Domain::UNIX, Type::STREAM, None).unwrap();
        socket.bind(&SockAddr::unix(&path).unwrap()).unwrap();
        socket.listen(32).unwrap();
        self.listening.push(socket);
        self.all.push((name.into(), "socket", path.clone()));
        path
    }

    fn file(&mut self, name: &str, path: PathBuf) -> PathBuf {
        std::fs::write(&path, "x").unwrap();
        self.all.push((name.into(), "file", path.clone()));
        path
    }
}

/// One try after the other, a line to each.
fn tries(all: &str) -> String {
    let mut said = run("whoami", &["/user", "/fo", "csv", "/nh"]);
    let groups = run("whoami", &["/groups", "/fo", "csv", "/nh"]);
    let administrators = groups.lines().find(|group| group.contains("S-1-5-32-544"));
    let _ = writeln!(said, "  administrators: {}", administrators.unwrap_or("not one of them"));
    for line in all.lines() {
        let Some((name, rest)) = line.split_once('\t') else { continue };
        let Some((what, path)) = rest.split_once('\t') else { continue };
        let done = if what == "socket" {
            connect(Path::new(path)).map(|_| ())
        } else {
            std::fs::OpenOptions::new().write(true).open(path).map(|_| ())
        };
        let done = match done {
            Ok(()) => "OPEN".to_owned(),
            Err(error) => format!("refused, {:?}: {error}", error.raw_os_error()),
        };
        let _ = writeln!(said, "  {what} {name}: {done}");
    }
    said
}

/// What another process is started as, a copy of this one: it finds what to try
/// beside it, and writes there what came of it.
#[test]
#[ignore = "what `who_may_connect_to_a_socket` starts as somebody else"]
fn tries_for_somebody_else() {
    let folder = std::env::current_exe().unwrap().parent().unwrap().to_owned();
    let said = tries(&std::fs::read_to_string(folder.join("tries")).unwrap());
    std::fs::write(folder.join("coming"), said).unwrap();
    std::fs::rename(folder.join("coming"), folder.join("said")).unwrap();
}

/// Has a copy of this program try in a folder it may write to; `starts` is given its
/// command line.
fn somebody_else(folder: &Path, tries: &str, starts: impl FnOnce(&str) -> String) -> String {
    std::fs::create_dir_all(folder).unwrap();
    icacls(folder, &["/grant", &format!("{EVERYBODY}:(OI)(CI)(M)")]);
    let program = folder.join("tries.exe");
    std::fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
    std::fs::write(folder.join("tries"), tries).unwrap();
    let test = "proxy::tests::rights::tries_for_somebody_else";
    let started = starts(&format!("{} --ignored --exact {test}", program.display()));
    let since = Instant::now();
    while since.elapsed() < Duration::from_secs(60) {
        if let Ok(said) = std::fs::read_to_string(folder.join("said")) {
            return said;
        }
        std::thread::sleep(Duration::from_millis(100));
    }
    format!("  it never said anything. Starting it: {}\n", started.trim())
}

#[test]
fn who_may_connect_to_a_socket() {
    if std::env::var_os("GITHUB_ACTIONS").is_none() || std::env::var_os(ASKED).is_none() {
        eprintln!("only on GitHub's machines, and where {ASKED} is set");
        return;
    }
    let mut all = Tries::default();
    // Where a proxy's would be.
    let world = super::World::new(super::PLAIN);
    let private = world.platform.folders().make(overterm_platform::Folder::Runtime).unwrap();
    all.socket("in the run's folder", private.join("a.sock"));
    all.file("in the run's folder", private.join("a.txt"));

    // Where anybody comes.
    let public = PathBuf::from(std::env::var_os("ProgramData").unwrap_or_else(|| "/tmp".into()));
    let public = public.join(format!("ot-rights-{}", std::process::id()));
    std::fs::create_dir_all(&public).unwrap();
    let everybody = |right: &str| format!("{EVERYBODY}:({right})");
    let user = format!("{}:(F)", run("whoami", &[]).trim());
    let only = |path: &Path, who: &[&str]| {
        icacls(path, &[&["/inheritance:r"], who].concat());
    };

    let open = all.socket("for everybody", public.join("open.sock"));
    icacls(&open, &["/grant", &everybody("F")]);
    let file = all.file("for everybody", public.join("open.txt"));
    icacls(&file, &["/grant", &everybody("F")]);
    for (name, who) in [
        ("only for this user", vec!["/grant", &*user]),
        ("only for the system", vec!["/grant", &format!("{SYSTEM}:(F)")]),
        ("only for administrators", vec!["/grant", &format!("{ADMINISTRATORS}:(F)")]),
        ("for everybody to read", vec!["/grant", &everybody("R")]),
        ("for everybody to write", vec!["/grant", &everybody("W")]),
        ("for nobody", vec![]),
    ] {
        let short = name.replace(' ', "-");
        only(&all.socket(name, public.join(format!("{short}.sock"))), &who);
        only(&all.file(name, public.join(format!("{short}.txt"))), &who);
    }
    for right in RIGHTS {
        let name = format!("denied {right}");
        let socket = all.socket(&name, public.join(format!("no-{right}.sock")));
        icacls(&socket, &["/grant", &everybody("F")]);
        icacls(&socket, &["/deny", &everybody(right)]);
    }
    let file = all.file("denied W", public.join("no-W.txt"));
    icacls(&file, &["/grant", &everybody("F")]);
    icacls(&file, &["/deny", &everybody("W")]);

    // The same on the folder, over sockets that are for everybody.
    for right in ["X", "RD", "R", "RX", "F"] {
        let folder = public.join(format!("folder-no-{right}"));
        std::fs::create_dir_all(&folder).unwrap();
        let name = format!("in a folder denied {right}");
        let socket = all.socket(&name, folder.join("a.sock"));
        icacls(&socket, &["/grant", &everybody("F")]);
        icacls(&folder, &["/deny", &everybody(right)]);
    }
    let folder = public.join("folder-mine");
    std::fs::create_dir_all(&folder).unwrap();
    let socket = all.socket("for everybody, in a folder of this user's", folder.join("a.sock"));
    icacls(&socket, &["/grant", &everybody("F")]);
    only(&folder, &["/grant", &user]);

    let list: String = all
        .all
        .iter()
        .map(|(name, what, path)| format!("{name}\t{what}\t{}\n", path.display()))
        .collect();
    say(&format!("== this process\n{}", tries(&list)));
    let said = somebody_else(&public.join("same"), &list, |line| {
        run("runas", &["/trustlevel:0x20000", line])
    });
    say(&format!("== this user, without the administrator's part\n{said}"));
    let task = format!("ot-rights-{}", std::process::id());
    let said = somebody_else(&public.join("other"), &list, |line| {
        let other = LOCAL_SERVICE.trim_start_matches('*');
        let made = run(
            "schtasks",
            &[
                "/create", "/f", "/tn", &task, "/ru", other, "/sc", "once", "/st", "23:59", "/tr",
                line,
            ],
        );
        made + &run("schtasks", &["/run", "/tn", &task])
    });
    let state = run("schtasks", &["/query", "/v", "/fo", "list", "/tn", &task]);
    let result = state.lines().find(|line| line.starts_with("Last Result")).unwrap_or_default();
    say(&format!("== another user\n{said}  the task: {result}"));
    run("schtasks", &["/delete", "/f", "/tn", &task]);

    say("== the lists of rights");
    for (name, what, path) in &all.all {
        let said = run("icacls", &[path.to_str().unwrap(), "/L"]);
        let said: Vec<_> = said.lines().map(str::trim).filter(|line| !line.is_empty()).collect();
        say(&format!("  {what} {name}: {}", said.join(" | ")));
    }
    drop(all);
    let _ = std::fs::remove_dir_all(&public);
}
