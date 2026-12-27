//! What the tests have for a terraform. It writes down how it was started, and does what
//! the files beside it say for its command, whatever else it is asked: `state-list` is
//! `terraform state list`'s. Not part of any app.
//!
//! - `plan.stdout`, `plan.stderr`, `plan.exit`: what it says, and its exit code.
//! - `plan.out`: goes where `-out=` tells.
//! - `plan.then`: said after the rest, once there is a `plan.go`.
//! - `plan.hangs`: then it doesn't end.
//! - `plan.sh`: a shell script that does all this in its place, on Unix.
//! - `fmt-given.stdout` and the like: where it reads a text on its input.

use std::fs::{self, File};
use std::io::{self, Read as _, Write as _};
use std::path::Path;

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

fn main() {
    // An app's launcher and its warden are the app's own program again, and here that is
    // this.
    overterm_platform::process::warden::run_if_asked();
    let program = std::env::current_exe().unwrap();
    let here = program.parent().unwrap();
    let arguments: Vec<String> = std::env::args().skip(1).collect();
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
        panic!("{}", std::process::Command::new("/bin/sh").args(["-c", &script]).exec());
    }
    let answer = said("stdout").unwrap_or_else(|_| input.into_bytes());
    io::stdout().write_all(&answer).unwrap();
    io::stdout().flush().unwrap();
    io::stderr().write_all(&said("stderr").unwrap_or_default()).unwrap();
    let out = arguments.iter().find_map(|argument| argument.strip_prefix("-out="));
    if let (Some(out), Ok(plan)) = (out, said("out")) {
        fs::write(out, plan).unwrap();
    }
    if let Ok(more) = said("then") {
        // One that was let go outlives a test that fails, and not for long.
        for _ in 0..6_000 {
            if said("go").is_ok() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        io::stdout().write_all(&more).unwrap();
    }
    if here.join(format!("{name}.hangs")).exists() {
        std::thread::sleep(std::time::Duration::from_secs(1000));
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
