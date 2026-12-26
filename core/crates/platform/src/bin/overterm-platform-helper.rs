//! What the tests run: an app they can kill, and programs that tell what they
//! were given. Not part of any app.

#[cfg(not(unix))]
fn main() {}

#[cfg(unix)]
fn main() {
    overterm_platform::process::warden::run_if_asked();
    unix::main();
}

#[cfg(unix)]
mod unix {
    use std::path::Path;
    use std::time::Duration;

    use overterm_platform::process::warden::Guard;
    use overterm_platform::process::{Command, Environment, Processes, PtySize, Signal, Stream};

    pub fn main() {
        let arguments: Vec<String> = std::env::args().skip(1).collect();
        match arguments.iter().map(String::as_str).collect::<Vec<_>>()[..] {
            ["app", folder] => app(Path::new(folder), false),
            ["quitting-app", folder] => app(Path::new(folder), true),
            ["storm", marker] => storm(marker),
            ["killed-warden", folder] => killed_warden(Path::new(folder)),
            ["descriptors"] => descriptors(),
            ["signals"] => signals(),
            _ => {
                eprintln!("overterm-platform-helper: see its source");
                std::process::exit(2);
            }
        }
    }

    /// Every descriptor this program was started with.
    #[allow(unsafe_code, reason = "asking about descriptors that may not be there")]
    fn descriptors() {
        let open: Vec<String> = (0..1024)
            // SAFETY: it only asks, and answers an error for one that isn't open.
            .filter(|descriptor| unsafe { libc::fcntl(*descriptor, libc::F_GETFD) } >= 0)
            .map(|descriptor| descriptor.to_string())
            .collect();
        println!("{}", open.join(" "));
    }

    /// The signals this program was started with ignored or blocked.
    #[allow(unsafe_code, reason = "reading signals' dispositions")]
    fn signals() {
        for signal in 1..32 {
            // Rust's own start ignores SIGPIPE.
            if signal == libc::SIGPIPE {
                continue;
            }
            // SAFETY: both structures are written by the calls that read
            // them, and nothing is changed.
            let (is_ignored, is_blocked) = unsafe {
                let mut action: libc::sigaction = std::mem::zeroed();
                libc::sigaction(signal, std::ptr::null(), &raw mut action);
                let mut mask: libc::sigset_t = std::mem::zeroed();
                libc::sigprocmask(libc::SIG_SETMASK, std::ptr::null(), &raw mut mask);
                (
                    action.sa_sigaction == libc::SIG_IGN,
                    libc::sigismember(&raw const mask, signal) == 1,
                )
            };
            if is_ignored || is_blocked {
                println!("{signal}");
            }
        }
    }

    /// An app with one of each kind of child. It writes their numbers into
    /// `folder` as `<name>`, then `ready`, and waits to be killed.
    fn app(folder: &Path, quits: bool) {
        let processes = Processes::new(Guard::ThisProgram).unwrap();
        let shell = |script: &str| {
            Command::new("/bin/sh", std::env::vars_os().collect())
                .arg("-c")
                .arg(script)
                .directory(folder)
        };
        // One that ends when asked, with a child of its own that doesn't, and
        // a grandchild whose parent is gone.
        let plain = processes
            .spawn(shell(
                "sh -c 'trap \"\" TERM; echo $$ > stubborn; while :; do sleep 1; done' & \
                 sh -c 'sleep 1000 & echo $! > orphan'; \
                 echo $$ > plain; wait",
            ))
            .unwrap();
        // One that left the group: a session of its own.
        let stray = processes
            .spawn(shell(
                "perl -MPOSIX -e 'POSIX::setsid(); open F, \">\", \"stray\"; print F $$; close F; sleep 1000' & \
                 wait",
            ))
            .unwrap();
        let suspended = processes.spawn(shell("echo $$ > suspended; exec sleep 1000")).unwrap();
        // A shell with jobs of its own, one in front and one kept with nohup.
        let terminal = processes
            .open_pty(
                shell("set -m; nohup sleep 1000 >/dev/null 2>&1 & echo $! > nohup; echo $$ > shell; sleep 1000"),
                PtySize::cells(24, 80),
            )
            .unwrap();
        // The far end of a pipe that nobody reads would stop it.
        let mut reader = terminal.reader();
        std::thread::spawn(move || std::io::copy(&mut reader, &mut std::io::sink()));
        let detached = processes
            .hold_detached(shell("echo $$ > detached; exec sleep 1000").stdout(Stream::Null))
            .unwrap()
            .release()
            .unwrap();
        // Held and never let go: it must never run.
        let held = processes.hold_detached(shell("echo $$ > held-ran")).unwrap();
        std::fs::write(folder.join("held"), held.id().pid().to_string()).unwrap();
        for name in
            ["plain", "stubborn", "orphan", "stray", "suspended", "nohup", "shell", "detached"]
        {
            while std::fs::read_to_string(folder.join(name)).unwrap_or_default().trim().is_empty() {
                std::thread::sleep(Duration::from_millis(5));
            }
        }
        suspended.signal(Signal::Suspend).unwrap();
        std::fs::write(folder.join("ready.new"), "").unwrap();
        std::fs::rename(folder.join("ready.new"), folder.join("ready")).unwrap();
        if quits {
            processes.shutdown(Duration::from_secs(1));
            return;
        }
        let everything = (plain, stray, terminal, detached, held);
        std::thread::sleep(Duration::from_secs(1000));
        drop(everything);
    }

    /// Starts children without a pause, each with `marker` among its
    /// arguments, until it is killed.
    fn storm(marker: &str) {
        let processes = Processes::new(Guard::ThisProgram).unwrap();
        let mut everything = Vec::new();
        let mut terminals = Vec::new();
        for count in 0..=u32::MAX {
            let sleep = || Command::new("/bin/sleep", Environment::empty()).arg(marker);
            if count == 8 {
                println!("begun");
            }
            if count % 4 == 0 && count < 200 {
                terminals.push(processes.open_pty(sleep(), PtySize::cells(24, 80)).unwrap());
            } else if count < 400 {
                everything.push(processes.spawn(sleep()).unwrap());
            } else {
                std::thread::sleep(Duration::from_secs(1000));
            }
        }
    }

    /// Its warden is killed between two children.
    fn killed_warden(folder: &Path) {
        let processes = Processes::new(Guard::ThisProgram).unwrap();
        let sleep = |name: &str| {
            let command = Command::new("/bin/sleep", Environment::empty()).arg("1000");
            let child = processes.spawn(command).unwrap();
            std::fs::write(folder.join(name), child.id().pid().to_string()).unwrap();
            child
        };
        let before = sleep("before");
        let list = std::process::Command::new("/bin/ps")
            .args(["-axo", "pid=,ppid=,args="])
            .output()
            .unwrap();
        let list = String::from_utf8(list.stdout).unwrap();
        let warden = list
            .lines()
            .filter(|line| line.contains("--overterm-warden"))
            .find_map(|line| {
                let mut words = line.split_whitespace();
                let (pid, parent) = (words.next()?, words.next()?);
                (parent == std::process::id().to_string()).then(|| pid.parse().ok()).flatten()
            })
            .expect("a warden");
        let warden = rustix::process::Pid::from_raw(warden).unwrap();
        rustix::process::kill_process(warden, rustix::process::Signal::KILL).unwrap();
        std::thread::sleep(Duration::from_millis(100));
        let after = sleep("after");
        std::fs::write(folder.join("ready"), "").unwrap();
        std::thread::sleep(Duration::from_secs(1000));
        drop((before, after));
    }
}
