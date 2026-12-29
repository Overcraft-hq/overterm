//! What the tests run: an app they can kill, and programs that tell what they
//! were given. Not part of any app.

fn main() {
    overterm_platform::process::warden::run_if_asked();
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match arguments.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["read", path] => return read(path),
        ["seal", path] => return seal(path),
        ["launch", folder] => return launch(folder.as_ref()),
        ["plan"] => return plan(),
        ["quit", folder] => return quit(folder.as_ref()),
        ["starts", program, go] => return starts(program, go.as_ref()),
        ["read-later", path, go] => {
            while !std::path::Path::new(go).exists() {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            return read(path);
        }
        // Whatever becomes of the test, it isn't left for good.
        ["read-and-stay", path, go] => {
            read(path);
            let begun = std::time::Instant::now();
            while !std::path::Path::new(go).exists() && begun.elapsed().as_secs() < 120 {
                std::thread::sleep(std::time::Duration::from_millis(5));
            }
            return;
        }
        _ => {}
    }
    #[cfg(unix)]
    unix::main();
    #[cfg(windows)]
    windows::main();
}

/// Says what is in a file, opened as programs in Go open one: without giving
/// anybody leave to delete it meanwhile.
fn read(path: &str) {
    let mut how = std::fs::File::options();
    how.read(true);
    #[cfg(windows)]
    {
        use ::windows::Win32::Storage::FileSystem::{FILE_SHARE_READ, FILE_SHARE_WRITE};
        std::os::windows::fs::OpenOptionsExt::share_mode(
            &mut how,
            (FILE_SHARE_READ | FILE_SHARE_WRITE).0,
        );
    }
    std::io::copy(&mut how.open(path).unwrap(), &mut std::io::stdout()).unwrap();
}

/// Has a program of its own, and leaves it when there is the file `go`. No interrupt ends
/// it, and on Unix neither does one end the other. On Windows `heard` says how many there
/// were.
#[allow(clippy::zombie_processes, reason = "leaving it is the point")]
fn starts(program: &str, go: &std::path::Path) {
    #[cfg(unix)]
    unix::ignore_interrupts();
    #[cfg(windows)]
    windows::count_interrupts();
    let child =
        std::process::Command::new(program).args(["read-later", "none", "never"]).spawn().unwrap();
    std::fs::write("started", child.id().to_string()).unwrap();
    let mut heard = 0;
    while !go.exists() {
        let asked = ASKED.load(std::sync::atomic::Ordering::SeqCst);
        if asked != heard {
            heard = asked;
            std::fs::write("heard", heard.to_string()).unwrap();
        }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
}

/// Has a file as the app has a plan, until it is killed.
fn seal(path: &str) {
    let sealed = overterm_platform::sealed::Sealed::take(path.as_ref()).unwrap();
    println!("sealed");
    std::thread::sleep(std::time::Duration::from_secs(1000));
    drop(sealed);
}

/// An app that launches what reads its plan, and is killed before that has.
fn launch(folder: &std::path::Path) {
    use overterm_platform::process::warden::Guard;
    use overterm_platform::process::{Command, Processes, Stream};
    let stream = |name: &str| Stream::File(std::fs::File::create(folder.join(name)).unwrap());
    let sealed = overterm_platform::sealed::Sealed::take(&folder.join("plan")).unwrap();
    let lent = sealed.lend(folder).unwrap();
    let program = std::env::current_exe().unwrap();
    let command = Command::new(program, std::env::vars_os().collect())
        .arg("read-later")
        .arg(lent.name())
        .arg(folder.join("go"))
        .stdout(stream("out"))
        .stderr(stream("err"))
        .reading(lent);
    let processes = Processes::new(Guard::ThisProgram).unwrap();
    let held = processes.hold_launched(command, &folder.join("outcome"), "").unwrap();
    let id = held.id();
    let _launched = held.release().unwrap();
    println!("{id}");
    std::thread::sleep(std::time::Duration::from_secs(1000));
}

/// How often this program was asked to end.
static ASKED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

/// As a plan of Terraform's: asked to end, it does so in its own time, which is
/// when the file `go` is there. Then it says more than two pipes hold, and only
/// after that writes `done`, with how often it was asked.
fn plan() {
    use std::fs;
    use std::sync::atomic::Ordering::SeqCst;
    use std::time::{Duration, Instant};
    #[cfg(unix)]
    unix::count_interrupts();
    #[cfg(windows)]
    windows::count_interrupts();
    let write = |name: &str, number: u32| {
        fs::write("part", number.to_string()).unwrap();
        fs::rename("part", name).unwrap();
    };
    println!("planning");
    write("plan", std::process::id());
    let (begun, mut asked) = (Instant::now(), 0);
    while !fs::exists("go").unwrap() {
        // Whatever becomes of the test, it isn't left for good.
        assert!(begun.elapsed() < Duration::from_secs(120));
        if ASKED.load(SeqCst) != asked {
            asked = ASKED.load(SeqCst);
            write("asked", asked);
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    for _ in 0..4000 {
        println!("{}", "0123456789".repeat(4));
        eprintln!("{}", "0123456789".repeat(4));
    }
    write("done", ASKED.load(SeqCst));
}

/// An app that quits right after a person stopped its plan.
fn quit(folder: &std::path::Path) {
    use overterm_platform::process::warden::Guard;
    use overterm_platform::process::{Cancel, Command, Processes, Run, Signal};
    use std::time::Duration;
    let processes = Processes::new(Guard::ThisProgram).unwrap();
    let command = Command::new(std::env::current_exe().unwrap(), std::env::vars_os().collect())
        .arg("plan")
        .directory(folder);
    let run = Run::new(command)
        .stopped_by(Signal::Interrupt, Duration::from_secs(100))
        .let_go_when_quitting();
    let stop = Cancel::new();
    let plan = {
        let (processes, stop) = (processes.clone(), stop.clone());
        std::thread::spawn(move || processes.run(run, &stop).unwrap())
    };
    let wait_for = |name: &str| {
        while !folder.join(name).exists() {
            std::thread::sleep(Duration::from_millis(5));
        }
    };
    wait_for("plan");
    stop.cancel();
    wait_for("asked");
    processes.shutdown(Duration::from_millis(200));
    println!("{:?}", plan.join().unwrap().stopped);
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

    #[allow(unsafe_code, reason = "setting a signal's handler")]
    pub fn count_interrupts() {
        extern "C" fn count(_: libc::c_int) {
            super::ASKED.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
        let count: extern "C" fn(libc::c_int) = count;
        // SAFETY: the handler does nothing but count.
        unsafe { libc::signal(libc::SIGINT, count as libc::sighandler_t) };
    }

    /// And what this starts does too.
    #[allow(unsafe_code, reason = "ignoring a signal")]
    pub fn ignore_interrupts() {
        // SAFETY: nothing of this program's is called by it.
        unsafe { libc::signal(libc::SIGINT, libc::SIG_IGN) };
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

#[cfg(windows)]
#[allow(unsafe_code, reason = "console modes, Ctrl-Break and a handle's number")]
#[allow(clippy::zombie_processes, reason = "there are none here, and leaving some is the point")]
mod windows {
    use std::io::{Read, Write};
    use std::os::windows::process::CommandExt;
    use std::path::Path;
    use std::sync::atomic::{AtomicI32, Ordering};
    use std::time::Duration;

    use overterm_platform::process::warden::Guard;
    use overterm_platform::process::{Command, Confined, Processes, PtySize};
    use windows::Win32::Foundation::HANDLE;
    use windows::Win32::Storage::FileSystem::{FILE_TYPE_DISK, GetFileType};
    use windows::Win32::System::Console::{
        CONSOLE_MODE, CTRL_BREAK_EVENT, CTRL_C_EVENT, CTRL_CLOSE_EVENT,
        ENABLE_VIRTUAL_TERMINAL_INPUT, GetConsoleMode, GetStdHandle, STD_INPUT_HANDLE,
        SetConsoleCtrlHandler, SetConsoleMode,
    };
    use windows::Win32::System::Threading::{
        CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW,
    };
    use windows::core::BOOL;

    const FOREVER: Duration = Duration::from_secs(1000);

    pub fn main() {
        let arguments: Vec<String> = std::env::args().skip(1).collect();
        match arguments.iter().map(String::as_str).collect::<Vec<_>>()[..] {
            ["arguments", ..] => arguments[1..].iter().for_each(|word| println!("[{word}]")),
            ["environment"] => {
                std::env::vars().for_each(|(name, value)| println!("{name}={value}"))
            }
            ["folder"] => println!("{}", std::env::current_dir().unwrap().display()),
            ["say", out, err, code] => {
                print!("{out}");
                eprint!("{err}");
                std::process::exit(code.parse().unwrap());
            }
            ["crash"] => std::process::abort(),
            ["cat"] => drop(std::io::copy(&mut std::io::stdin(), &mut std::io::stdout())),
            // Both streams, line by line.
            ["much", lines] => (0..lines.parse().unwrap()).for_each(|_: u32| {
                println!("{}", "0123456789".repeat(4));
                eprintln!("{}", "0123456789".repeat(4));
            }),
            ["forever", word] => loop {
                println!("{word}");
            },
            ["wait", file, seconds] => {
                write_pid(file);
                std::thread::sleep(Duration::from_secs_f32(seconds.parse().unwrap()));
                println!("whole");
            }
            ["asked", file, code] => asked(file, code.parse().unwrap()),
            ["until", word, file] => {
                eprintln!("{word}");
                while !Path::new(file).exists() {
                    std::thread::sleep(Duration::from_millis(10));
                }
                eprintln!("second");
            }
            ["ready", word] => {
                println!("hello");
                std::thread::sleep(Duration::from_millis(100));
                println!("{word}");
                std::thread::sleep(FOREVER);
            }
            // Leaves one running and ends.
            // One of its own by the name of `program`, and another.
            ["leave-two", program] => {
                start_as(program, &["wait", "one", "1000"], 0);
                start(&["wait", "two", "1000"], 0);
                ["one", "two"].into_iter().for_each(wait_for);
            }
            // One before the program `real` that waits for it, and does nothing about an
            // interrupt.
            ["shim", real, helper, go] => {
                let child = start_as(real, &["starts", helper, go], 0);
                std::fs::write("ran", child.id().to_string()).unwrap();
                std::thread::sleep(FOREVER);
            }
            ["leave", file] => {
                println!("out");
                start(&["wait", file, "1000"], 0);
                wait_for(file);
            }
            // A shell that waits for one program, and has a newer one in a
            // console of its own and another with windows.
            ["shell", window] => {
                start(&["wait", "front", "1000"], 0);
                wait_for("front");
                start(&["wait", "hidden", "1000"], CREATE_NO_WINDOW.0);
                let console = std::env::current_exe().unwrap();
                start_as(window, &["window", "window", console.to_str().unwrap()], 0);
                ["hidden", "window"].iter().for_each(wait_for);
                write_pid("shell");
                std::thread::sleep(FOREVER);
            }
            // One that is only there for the shell it starts.
            ["launcher", shell, window] => {
                start_as(shell, &["shell", window], 0).wait().unwrap();
            }
            ["family", folder] => family(Path::new(folder)),
            // A program made for windows, with a helper that has none.
            ["window", file, console] => {
                let helper = format!("{file}-helper");
                start_as(console, &["wait", &helper, "1000"], CREATE_NO_WINDOW.0);
                wait_for(&helper);
                write_pid(file);
                std::thread::sleep(FOREVER);
            }
            // A shell from which windows were opened, by itself and by a
            // script that has ended, with a helper of its own.
            ["desk", window] => {
                let console = std::env::current_exe().unwrap();
                let console = console.to_str().unwrap();
                start_as(window, &["window", "window", console], 0);
                start(&["open", window, console], 0).wait().unwrap();
                start(&["wait", "helper", "1000"], CREATE_NO_WINDOW.0);
                ["window", "opened", "helper"].iter().for_each(wait_for);
                write_pid("desk");
                std::thread::sleep(FOREVER);
            }
            ["open", window, console] => {
                start_as(window, &["window", "opened", console], 0);
                wait_for("opened");
            }
            ["handle", number] => {
                let handle = HANDLE(number.parse::<usize>().unwrap() as *mut _);
                // SAFETY: it only asks, and answers "unknown" for none.
                println!("{}", unsafe { GetFileType(handle) } == FILE_TYPE_DISK);
            }
            ["keys"] => keys(),
            ["ways-out", folder, port, other] => {
                let [port, other] = [port, other].map(|port| port.parse().unwrap());
                ways_out(Path::new(folder), port, other);
            }
            // Another process with a confined program, until it is killed.
            ["confine", file] => {
                // Without it, it would be taken for the app people use.
                assert!(std::env::var_os("OVERTERM_ISOLATED").is_some_and(|is| is == "1"));
                let processes = Processes::new(Guard::Nobody).unwrap();
                let program = std::env::current_exe().unwrap();
                let bounds = Confined { memory: 256 << 20, processor: Duration::from_secs(60) };
                let command = Command::new(program, std::env::vars_os().collect())
                    .args(["ready", "word"])
                    .confined(bounds);
                let _child = processes.spawn(command).unwrap();
                write_pid(file);
                std::thread::sleep(FOREVER);
            }
            // An app that starts, once it is told to, what is to outlive it.
            ["detaches", file] => {
                wait_for(format!("{file}-go"));
                let processes = Processes::new(Guard::Nobody).unwrap();
                let program = std::env::current_exe().unwrap();
                let command = Command::new(program, std::env::vars_os().collect());
                let held = processes.hold_detached(command.args(["wait", file, "1000"])).unwrap();
                assert_eq!(processes.can_outlive_the_app(), held.outlives_the_app());
                println!("{}", held.outlives_the_app());
                held.release().unwrap();
                std::thread::sleep(FOREVER);
            }
            ["take", megabytes] => {
                let bytes = megabytes.parse::<usize>().unwrap() << 20;
                let mut taken = Vec::<u8>::new();
                let given = taken.try_reserve_exact(bytes).is_ok();
                std::hint::black_box(&taken);
                println!("{}", if given { "given" } else { "refused" });
            }
            ["busy"] => loop {
                std::hint::spin_loop();
            },
            ["app", folder] => app(Path::new(folder), false),
            ["quitting-app", folder] => app(Path::new(folder), true),
            ["storm", marker] => storm(marker),
            _ => {
                eprintln!("overterm-platform-helper: see its source");
                std::process::exit(2);
            }
        }
    }

    /// Tries each and says whether it was open. `folder` has a file `file`,
    /// and at `port` somebody listens. A datagram goes to `other`, and only who
    /// is there knows whether it came: Windows drops a confined program's and
    /// tells it that it was sent.
    fn ways_out(folder: &Path, port: u16, other: u16) {
        use std::net::{TcpStream, UdpSocket};
        let says = |what: &str, open: bool| {
            println!("{what}: {}", if open { "open" } else { "refused" });
        };
        let place = ([127, 0, 0, 1], port).into();
        says("reading", std::fs::read(folder.join("file")).is_ok());
        says("listing", std::fs::read_dir(folder).is_ok());
        says("writing", std::fs::write(folder.join("written"), "out").is_ok());
        says("connecting", TcpStream::connect_timeout(&place, Duration::from_secs(2)).is_ok());
        let _ = UdpSocket::bind(("127.0.0.1", 0))
            .and_then(|own| own.send_to(b"out", ("127.0.0.1", other)));
        let program = std::env::current_exe().unwrap();
        let other = std::process::Command::new(program).args(["say", "", "", "0"]).status();
        says("programs", other.is_ok_and(|exit| exit.success()));
    }

    /// The number is there whole or not at all.
    fn write_pid(file: &str) {
        let part = format!("{file}.new");
        std::fs::write(&part, std::process::id().to_string()).unwrap();
        std::fs::rename(part, file).unwrap();
    }

    fn wait_for(file: impl AsRef<Path>) {
        while !file.as_ref().exists() {
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    /// Starts this program again, by the system's ordinary means.
    fn start(arguments: &[&str], flags: u32) -> std::process::Child {
        start_as(std::env::current_exe().unwrap().to_str().unwrap(), arguments, flags)
    }

    fn start_as(program: &str, arguments: &[&str], flags: u32) -> std::process::Child {
        std::process::Command::new(program).args(arguments).creation_flags(flags).spawn().unwrap()
    }

    pub fn count_interrupts() {
        unsafe extern "system" fn count(_: u32) -> BOOL {
            super::ASKED.fetch_add(1, Ordering::SeqCst);
            true.into()
        }
        // SAFETY: the function stays for as long as the program.
        unsafe { SetConsoleCtrlHandler(Some(count), true) }.unwrap();
    }

    static CODE: AtomicI32 = AtomicI32::new(-1);

    /// Says what it was asked by, and ends with its code; with 0 it stays.
    fn asked(file: &str, code: i32) {
        unsafe extern "system" fn hear(event: u32) -> BOOL {
            let word = match event {
                CTRL_BREAK_EVENT => "break",
                CTRL_C_EVENT => "interrupt",
                CTRL_CLOSE_EVENT => "close",
                _ => "something",
            };
            println!("{word}");
            let _ = std::io::stdout().flush();
            let code = CODE.load(Ordering::SeqCst);
            if code == 0 {
                // The system ends it once this answers to a close.
                std::thread::sleep(FOREVER);
            }
            std::process::exit(code)
        }
        CODE.store(code, Ordering::SeqCst);
        // SAFETY: the function stays for as long as the program.
        unsafe { SetConsoleCtrlHandler(Some(hear), true) }.unwrap();
        write_pid(file);
        std::thread::sleep(FOREVER);
    }

    /// One of each kind of what a program can start, by the names of the files
    /// their numbers are in.
    fn family(folder: &Path) {
        let named = |name: &str| folder.join(name).to_str().unwrap().to_owned();
        // Its parent is gone; no walk from here finds it.
        start(&["leave", &named("orphan")], 0).wait().unwrap();
        start(&["asked", &named("stubborn"), "0"], 0);
        // A console of its own, which no Ctrl-Break of ours reaches.
        let apart = CREATE_NO_WINDOW.0 | CREATE_NEW_PROCESS_GROUP.0;
        start(&["wait", &named("console"), "1000"], apart);
        // Asked to be apart, as an installer does.
        start(&["wait", &named("away"), "1000"], apart | CREATE_BREAKAWAY_FROM_JOB.0);
        for name in ["stubborn", "console", "away"] {
            wait_for(named(name));
        }
        write_pid(&named("family"));
        std::thread::sleep(FOREVER);
    }

    /// Writes down each byte the console gives a program that asked for a
    /// terminal's: `q` ends it.
    fn keys() {
        // SAFETY: the handle is the console's own for as long as this runs.
        unsafe {
            let input = GetStdHandle(STD_INPUT_HANDLE).unwrap();
            let mut mode = CONSOLE_MODE::default();
            GetConsoleMode(input, &raw mut mode).unwrap();
            SetConsoleMode(input, ENABLE_VIRTUAL_TERMINAL_INPUT).unwrap();
        }
        println!("ready");
        let mut buffer = [0; 256];
        loop {
            let count = std::io::stdin().read(&mut buffer).unwrap();
            for byte in &buffer[..count] {
                print!("{byte:02x} ");
            }
            println!();
            if buffer[..count].contains(&b'q') {
                return;
            }
        }
    }

    /// An app with one of each kind of child. It writes their numbers into
    /// `folder`, then `ready`, and waits to be killed, or for `quit` to be
    /// there. In `folder` is a program made for windows.
    fn app(folder: &Path, quits: bool) {
        let window = folder.join("windowed.exe");
        let processes = Processes::new(Guard::ThisProgram).unwrap();
        let helper = |arguments: &[&str]| {
            Command::new(std::env::current_exe().unwrap(), std::env::vars_os().collect())
                .args(arguments.iter().copied())
                .directory(folder)
        };
        let plain = processes.spawn(helper(&["family", "."])).unwrap();
        let terminal = processes
            .open_pty(helper(&["desk", window.to_str().unwrap()]), PtySize::cells(24, 80))
            .unwrap();
        let mut reader = terminal.reader();
        std::thread::spawn(move || std::io::copy(&mut reader, &mut std::io::sink()));
        let detached = processes
            .hold_detached(helper(&["wait", "detached", "1000"]))
            .unwrap()
            .release()
            .unwrap();
        // Held and never let go: it must never run.
        let held = processes.hold_detached(helper(&["wait", "held-ran", "1000"])).unwrap();
        std::fs::write(folder.join("held"), held.id().pid().to_string()).unwrap();
        for name in ["family", "desk", "detached"] {
            wait_for(folder.join(name));
        }
        std::fs::write(folder.join("ready.new"), "").unwrap();
        std::fs::rename(folder.join("ready.new"), folder.join("ready")).unwrap();
        if quits {
            wait_for(folder.join("quit"));
            processes.shutdown(Duration::from_secs(1));
            return;
        }
        let everything = (plain, terminal, detached, held);
        std::thread::sleep(FOREVER);
        drop(everything);
    }

    /// Starts children without a pause, each of them writing its number into
    /// `folder`, until it is killed.
    fn storm(folder: &str) {
        let processes = Processes::new(Guard::ThisProgram).unwrap();
        let mut everything = Vec::new();
        let mut terminals = Vec::new();
        for count in 0..200 {
            let child = || {
                Command::new(std::env::current_exe().unwrap(), std::env::vars_os().collect())
                    .args(["wait", &format!("{folder}\\{count}"), "1000"])
            };
            if count == 8 {
                println!("begun");
            }
            if count % 4 == 0 {
                terminals.push(processes.open_pty(child(), PtySize::cells(24, 80)).unwrap());
            } else {
                everything.push(processes.spawn(child()).unwrap());
            }
        }
        std::thread::sleep(FOREVER);
    }
}
