//! What the tests have for a terraform. It writes down how it was started, and does what
//! the files beside it say for its command, whatever else it is asked: `state-list` is
//! `terraform state list`'s. Not part of any app.
//!
//! - `plan.stdout`, `plan.stderr`, `plan.exit`: what it says, and its exit code.
//! - `plan.out`: goes where `-out=` tells.
//! - `plan.leaves`: programs beside it that it starts and leaves running, one on a line. One
//!   with a word after its name does what the files of that word say, and any other sleeps.
//! - `plan.then`: said after the rest, once there is a `plan.go`. It waits once there is a
//!   `plan.ready`.
//! - `plan.hears`: meanwhile an interrupt doesn't end it, and `plan.heard` says how many
//!   there were.
//! - `plan.hangs`: then it doesn't end.
//! - `plan.sh`: a shell script that does all this in its place, on Unix, with the same
//!   arguments.
//! - `fmt-given.stdout` and the like: where it reads a text on its input.
//!
//! As the app: `--app ROOT` plans and applies the root in a computer that a test has made,
//! and goes on until it is killed, or its input ends.

use std::fs::{self, File};
use std::io::{self, Read as _, Write as _};
use std::path::Path;
use std::time::Duration;

/// The variables whose values are written down: ours, and none with a secret in it. Of
/// the others only the name.
const VALUES: [&str; 7] = [
    "CHECKPOINT_DISABLE",
    "HOME",
    "TF_CLI_CONFIG_FILE",
    "TF_DATA_DIR",
    "TF_INPUT",
    "TF_PLUGIN_CACHE_DIR",
    "TF_WORKSPACE",
];

/// One that was let go outlives a test that fails, and not for long.
const LONGEST: Duration = Duration::from_secs(30);

fn main() {
    // An app's launcher and its warden are the app's own program again, and here that is
    // this.
    overterm_platform::process::warden::run_if_asked();
    let program = std::env::current_exe().unwrap();
    let here = program.parent().unwrap();
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    match arguments.iter().map(String::as_str).collect::<Vec<_>>()[..] {
        ["--app", root] => return app::run(Path::new(root)),
        ["--sleeps"] => return std::thread::sleep(LONGEST),
        _ => {}
    }
    let words = arguments.iter().map(String::as_str).take_while(|word| !word.starts_with('-'));
    let name = words.collect::<Vec<_>>().join("-");

    let mut call = String::new();
    let mut note = |what: &str, value: &str| call.push_str(&format!("{what} {value}\n"));
    note("program", program.file_stem().unwrap().to_str().unwrap());
    note("folder", std::env::current_dir().unwrap().to_str().unwrap());
    note("process", &std::process::id().to_string());
    arguments.iter().for_each(|argument| note("argument", argument));
    for (name, value) in std::env::vars() {
        note("variable", &name);
        if VALUES.contains(&&*name) {
            note(&name, &value);
        }
    }
    let mut input = String::new();
    if arguments.last().is_some_and(|last| last == "-") {
        io::stdin().read_to_string(&mut input).unwrap();
        note("input", &format!("{input:?}"));
    }
    // They are given a plan, by a path or as a descriptor.
    let has_plan = matches!(&*name, "show" | "apply");
    if let Some(plan) = arguments.last().filter(|last| has_plan && !last.starts_with('-')) {
        note("plan", &format!("{:?}", fs::read_to_string(plan).unwrap()));
    }
    write_down(here, &call);

    let is_given = arguments.last().is_some_and(|last| last == "-");
    let said = |of: &str| {
        let given = here.join(format!("{name}-given.{of}"));
        let path =
            if is_given && given.exists() { given } else { here.join(format!("{name}.{of}")) };
        fs::read(path)
    };
    #[cfg(unix)]
    if let Ok(script) = said("sh") {
        use std::os::unix::process::CommandExt as _;
        let script = String::from_utf8(script).unwrap();
        let mut shell = std::process::Command::new("/bin/sh");
        panic!("{}", shell.args(["-c", &script, "sh"]).args(&arguments).exec());
    }
    // As terraform does, before it says anything (main.go and commands.go of 1.17.3).
    if said("hears").is_ok() {
        interrupts::hear();
    }
    let answer = said("stdout").unwrap_or_else(|_| input.into_bytes());
    io::stdout().write_all(&answer).unwrap();
    io::stdout().flush().unwrap();
    io::stderr().write_all(&said("stderr").unwrap_or_default()).unwrap();
    let out = arguments.iter().find_map(|argument| argument.strip_prefix("-out="));
    if let (Some(out), Ok(plan)) = (out, said("out")) {
        fs::write(out, plan).unwrap();
    }
    #[allow(clippy::zombie_processes, reason = "leaving them is the point")]
    for left in String::from_utf8(said("leaves").unwrap_or_default()).unwrap().lines() {
        let (left, word) = left.split_once(' ').unwrap_or((left, "--sleeps"));
        let left = here.join(format!("{left}{}", std::env::consts::EXE_SUFFIX));
        std::process::Command::new(left).arg(word).spawn().unwrap();
    }
    if let Ok(more) = said("then") {
        let beside = |of: &str| here.join(format!("{name}.{of}"));
        fs::write(beside("ready"), "").unwrap();
        let mut heard = 0;
        const STEP: Duration = Duration::from_millis(5);
        for _ in 0..LONGEST.as_millis() / STEP.as_millis() {
            if said("go").is_ok() {
                break;
            }
            std::thread::sleep(STEP);
            if interrupts::count() != heard {
                heard = interrupts::count();
                fs::write(beside("heard"), heard.to_string()).unwrap();
            }
        }
        io::stdout().write_all(&more).unwrap();
    }
    if here.join(format!("{name}.hangs")).exists() {
        std::thread::sleep(Duration::from_secs(1000));
    }
    let exit = said("exit").map(|code| String::from_utf8(code).unwrap().parse().unwrap());
    std::process::exit(exit.unwrap_or(0));
}

/// Whole at once: the tests read it while others are written.
fn write_down(here: &Path, call: &str) {
    let calls = here.join("calls");
    fs::create_dir_all(&calls).unwrap();
    let own = calls.join(format!("{}.new", std::process::id()));
    File::create(&own).unwrap().write_all(call.as_bytes()).unwrap();
    let place = (0..).map(|number| calls.join(format!("{number}"))).find(|place| {
        // Refused where there is one already, which a rename isn't.
        fs::hard_link(&own, place).is_ok()
    });
    place.unwrap();
    fs::remove_file(own).unwrap();
}

/// How often this was interrupted: Ctrl-C's signal, or Ctrl-Break on Windows.
#[allow(unsafe_code, reason = "two calls of the systems', for a test's program alone")]
mod interrupts {
    use std::sync::atomic::{AtomicUsize, Ordering};

    static COUNT: AtomicUsize = AtomicUsize::new(0);

    pub fn count() -> usize {
        COUNT.load(Ordering::Relaxed)
    }

    #[cfg(unix)]
    pub fn hear() {
        unsafe extern "C" {
            fn signal(number: i32, handler: extern "C" fn(i32)) -> usize;
        }
        extern "C" fn heard(_: i32) {
            COUNT.fetch_add(1, Ordering::Relaxed);
        }
        const SIGINT: i32 = 2;
        // SAFETY: it does nothing but count, and is there for good.
        unsafe { signal(SIGINT, heard) };
    }

    #[cfg(windows)]
    pub fn hear() {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn SetConsoleCtrlHandler(handler: extern "system" fn(u32) -> i32, add: i32) -> i32;
        }
        extern "system" fn heard(_: u32) -> i32 {
            COUNT.fetch_add(1, Ordering::Relaxed);
            1
        }
        // SAFETY: it does nothing but count, and is there for good.
        assert!(unsafe { SetConsoleCtrlHandler(heard, 1) } != 0);
    }
}

mod app {
    use std::io::Read as _;
    use std::path::Path;
    use std::pin::pin;
    use std::sync::Arc;
    use std::task::{Context, Poll, Wake};
    use std::thread::{self, Thread};
    use std::time::Duration;

    use overterm_platform::process::Processes;
    use overterm_platform::process::warden::Guard;
    use overterm_platform::{App, Folder, Platform};
    use overterm_terraform::disk::Checkout;
    use overterm_terraform::marked::{Answer, Judged, Mark};
    use overterm_terraform_run::session::{Place, PlanNow, Session};
    use overterm_terraform_run::{Ask, Asked, Now, Runs, Yes};

    struct Unpark(Thread);

    impl Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }

    fn block_on<T>(future: impl Future<Output = T>) -> T {
        let waker = Arc::new(Unpark(thread::current())).into();
        let mut future = pin!(future);
        loop {
            match future.as_mut().poll(&mut Context::from_waker(&waker)) {
                Poll::Ready(value) => return value,
                Poll::Pending => thread::park(),
            }
        }
    }

    /// The root is `envs/dev` of the checkout `acme` in `root`, as the tests' desk has it.
    pub fn run(root: &Path) {
        const ROOT: &str = "envs/dev";
        let platform = Platform::isolated_in(App::OVERTERM, root).unwrap();
        let processes = Processes::new(Guard::ThisProgram).unwrap();
        let home = platform.folders().path(Folder::Home);
        let environment = platform.environment().with("PATH", home.join("bin"));
        let session = Session::default();
        let runs = Runs::new(&platform, &processes, &environment, &session);
        let checkout = Checkout::open(&root.join("acme"), home).unwrap();
        let folder = checkout.top().join(ROOT);
        let terraform = block_on(runs.find(&folder, Asked::default())).unwrap();
        let place = Place {
            checkout: checkout.top().to_owned(),
            root: ROOT.to_owned(),
            workspace: "default".to_owned(),
        };
        let unmarked = || Judged {
            answer: Answer::NotMarked { unseen: Vec::new() },
            is_writable: None,
            has_marks: false,
        };
        let planned = checkout.root(ROOT).unwrap();
        let ask = Ask::default();
        let plan = block_on(session.plan(
            &terraform,
            &planned,
            place,
            Mark::default(),
            &ask,
            Box::new(|| Ok(None)),
        ))
        .unwrap();
        let now = plan.wait(Duration::from_secs(20));
        assert!(matches!(now, PlanNow::Planned(_)), "{now:?}");
        let now = Now {
            checkout: &checkout,
            judged: &unmarked,
            carried: &|| None,
            state_elsewhere: None,
            most_age: Now::MOST_AGE,
        };
        let ready = block_on(session.ready(&terraform, &plan, &now)).unwrap();
        let _run = block_on(ready.apply(&now, Yes::default())).unwrap();
        println!("applies");
        // As an app that quits.
        let _ = std::io::stdin().read(&mut [0]);
        processes.shutdown(Duration::from_secs(1));
    }
}
