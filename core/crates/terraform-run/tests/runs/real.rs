//! What the real terraform does at the end of an apply, and what is said of it here:
//!
//! ```text
//! OVERTERM_TF_TESTS=1 cargo test -p overterm-terraform-run --test runs real::
//! ```
//!
//! The program is `OVERTERM_TF_TEST_TERRAFORM`, else Homebrew's. It runs in a folder of the
//! test's own and with nothing of the shell's environment, may fetch no provider, reaches
//! nothing but a server of the test's, and has only `terraform_data`, which is built in.

use std::fs;
use std::io::{BufRead as _, BufReader, Read as _, Write as _};
use std::net::{TcpListener, TcpStream};
use std::os::unix::fs::PermissionsExt as _;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use futures::executor::block_on;
use overterm_terraform::marked::{About, Files, Mark, Marked};
use overterm_terraform_run::session::{Place, PlanNow, PlanRun, Session};
use overterm_terraform_run::{
    ApplyEnd, ApplyHow, ApplyRun, Ask, Asked, Now, Outcome, Runs, Scope, Terraform, Unsaved, Yes,
};
use serde_json::Value;

use crate::desk::{Desk, free};

const ROOT: &str = "envs/dev";
const LONG: Duration = Duration::from_secs(60);
const LOCAL: &str = "terraform {\n  backend \"local\" {}\n}\n";

/// More than fits into eight blocks.
fn large() -> String {
    data(&"x".repeat(20_000))
}

fn data(input: &str) -> String {
    format!("resource \"terraform_data\" \"acme\" {{\n  input = \"{input}\"\n}}\n")
}

/// Terraform's `http` backend: a state, its lock, and which methods it refuses.
#[derive(Default)]
struct Kept {
    state: Vec<u8>,
    lock: Option<Vec<u8>>,
    refuses: Option<&'static str>,
    /// It takes its time to save a state.
    is_slow: bool,
}

struct Server {
    kept: Arc<Mutex<Kept>>,
    address: String,
}

impl Server {
    fn new() -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = format!("http://{}/state", listener.local_addr().unwrap());
        let kept = Arc::<Mutex<Kept>>::default();
        let its = Arc::clone(&kept);
        // It goes with the test's process.
        std::thread::spawn(move || {
            for stream in listener.incoming().flatten() {
                let _ = answer(stream, &its);
            }
        });
        Self { kept, address }
    }

    fn config(&self) -> String {
        let at = &self.address;
        format!(
            "terraform {{\n  backend \"http\" {{\n    address = \"{at}\"\n    lock_address = \
             \"{at}\"\n    unlock_address = \"{at}\"\n    retry_max = 0\n  }}\n}}\n"
        )
    }

    fn refuses(&self, method: Option<&'static str>) {
        self.kept.lock().unwrap().refuses = method;
    }

    fn has_a_state(&self) -> bool {
        !self.kept.lock().unwrap().state.is_empty()
    }
}

fn answer(stream: TcpStream, kept: &Mutex<Kept>) -> std::io::Result<()> {
    let mut asks = BufReader::new(stream);
    let mut line = String::new();
    asks.read_line(&mut line)?;
    let method = line.split(' ').next().unwrap_or_default().to_owned();
    let mut length = 0;
    loop {
        line.clear();
        asks.read_line(&mut line)?;
        let Some((name, value)) = line.trim().split_once(':') else { break };
        if name.eq_ignore_ascii_case("content-length") {
            length = value.trim().parse().unwrap_or(0);
        }
    }
    let mut body = vec![0; length];
    asks.read_exact(&mut body)?;
    if method == "POST" && kept.lock().unwrap().is_slow {
        std::thread::sleep(Duration::from_secs(1));
    }
    let mut kept = kept.lock().unwrap();
    let (status, says) = match &*method {
        refused if kept.refuses == Some(refused) => ("403 Forbidden", Vec::new()),
        "GET" if kept.state.is_empty() => ("204 No Content", Vec::new()),
        "GET" => ("200 OK", kept.state.clone()),
        "LOCK" => match &kept.lock {
            Some(lock) => ("423 Locked", lock.clone()),
            None => {
                kept.lock = Some(body);
                ("200 OK", Vec::new())
            }
        },
        "UNLOCK" => {
            kept.lock = None;
            ("200 OK", Vec::new())
        }
        _ => {
            kept.state = body;
            ("200 OK", Vec::new())
        }
    };
    let mut stream = asks.into_inner();
    let head =
        format!("HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", says.len());
    stream.write_all(head.as_bytes())?;
    stream.write_all(&says)
}

/// How much room the disk has for an apply.
#[derive(Clone, Copy)]
enum Room {
    Enough,
    /// None for the state, nor for `errored.tfstate`.
    ForWords,
    /// Nor for what terraform says, which goes to a file too.
    Little,
}

struct Office {
    desk: Desk,
    session: Session,
    terraform: PathBuf,
}

impl Office {
    /// `None` where nobody has asked for the real one, or it isn't here.
    fn new(config: &str) -> Option<Self> {
        std::env::var_os("OVERTERM_TF_TESTS").filter(|it| it == "1")?;
        let own = std::env::var_os("OVERTERM_TF_TEST_TERRAFORM").map(PathBuf::from);
        let homebrews = ["/opt/homebrew/bin/terraform", "/usr/local/bin/terraform"];
        let mut all = own.into_iter().chain(homebrews.map(PathBuf::from));
        let Some(terraform) = all.find(|it| it.is_file()) else {
            eprintln!("there is no terraform here, and none is fetched");
            return None;
        };
        let desk = Desk::launching();
        let none = "provider_installation {\n  direct {\n    exclude = [\"*/*/*\"]\n  }\n}\n";
        fs::write(desk.home().join("terraformrc"), none).unwrap();
        let office = Self { desk, session: Session::default(), terraform };
        office.installs();
        office.has(Room::Enough);
        office.desk.root(ROOT, config);
        let terraform = office.find();
        let init = block_on(terraform.init(&office.desk.read(ROOT), &[])).unwrap();
        let init = block_on(block_on(init).ended()).unwrap();
        assert!(matches!(init.outcome, Outcome::Done(())), "{init:?}");
        Some(office)
    }

    /// What is found as terraform: the real one, which reaches nobody. It stays the same file,
    /// or nothing would be applied with it.
    fn installs(&self) {
        let (home, terraform) = (self.desk.home(), self.terraform.display());
        let script = format!(
            "#!/bin/sh\n\
             export CHECKPOINT_DISABLE=1 TF_CLI_CONFIG_FILE='{home}/terraformrc'\n\
             export HTTP_PROXY=http://127.0.0.1:9 HTTPS_PROXY=http://127.0.0.1:9 NO_PROXY=127.0.0.1\n\
             [ \"$1\" = apply ] || exec {terraform} \"$@\"\n\
             . '{home}/room'\n",
            home = home.display()
        );
        let place = self.desk.bin().join("terraform");
        fs::remove_file(&place).unwrap();
        fs::write(&place, script).unwrap();
        fs::set_permissions(&place, fs::Permissions::from_mode(0o755)).unwrap();
    }

    fn has(&self, room: Room) {
        let (home, terraform) = (self.desk.home(), self.terraform.display());
        // A program under a limit has its files end where a full disk would end them.
        let limit = "trap '' XFSZ; ulimit -f 8";
        let applies = match room {
            Room::Enough => format!("exec {terraform} \"$@\""),
            Room::Little => format!("{limit}; exec {terraform} \"$@\""),
            Room::ForWords => {
                let code = home.join("code");
                let code = code.display();
                format!(
                    "({limit}; {terraform} \"$@\"; echo $? > '{code}') | /bin/cat\n\
                     exit $(/bin/cat '{code}')"
                )
            }
        };
        fs::write(home.join("room"), applies).unwrap();
    }

    /// An isolated run's environment has nothing of the shell's but its `PATH`, and here not
    /// even that.
    fn find(&self) -> Terraform {
        let environment = self.desk.platform.environment().with("PATH", self.desk.bin());
        let (platform, processes) = (&self.desk.platform, &self.desk.processes);
        let runs = Runs::new(platform, processes, &environment, &self.session);
        block_on(runs.find(&self.desk.folder(), Asked::default())).unwrap()
    }

    fn plans(&self, scope: Scope) -> PlanNow {
        self.planned(scope).1.wait(LONG)
    }

    fn planned(&self, scope: Scope) -> (Terraform, PlanRun) {
        let (terraform, checkout) = (self.find(), self.desk.open().top().to_owned());
        let workspace = "default".to_owned();
        let place = Place { checkout, root: ROOT.to_owned(), workspace };
        let ask = Ask { scope, ..Ask::default() };
        let root = self.desk.read(ROOT);
        let plan = self.session.plan(&terraform, &root, place, Mark::default(), &ask, free());
        let plan = block_on(plan).unwrap();
        (terraform, plan)
    }

    /// Whether a plan finds that all is as the state has it.
    #[track_caller]
    fn is_settled(&self) -> bool {
        match self.plans(Scope::All) {
            PlanNow::Planned(shown) => !shown.has_changes,
            other => panic!("{other:?}"),
        }
    }

    fn begins(&self, scope: Scope, before: impl FnOnce()) -> ApplyRun {
        let (terraform, plan) = self.planned(scope);
        assert!(matches!(plan.wait(LONG), PlanNow::Planned(_)), "{:?}", plan.now());
        let checkout = self.desk.open();
        let root = self.desk.read(ROOT);
        let about = About {
            checkout: checkout.top(),
            root: ROOT,
            workspace: Some("default"),
            files: Files::Of(&root),
            var_files: &[],
            profile: None,
            is_terragrunts: false,
            states: &[],
        };
        let judged = || Marked::default().judge(&about);
        let now = Now {
            checkout: &checkout,
            judged: &judged,
            carried: &|| None,
            state_elsewhere: None,
            most_age: Now::MOST_AGE,
        };
        before();
        let ready = block_on(self.session.ready(&terraform, &plan, &now)).unwrap();
        let typed = ready.question().typed.clone().unwrap_or_default();
        block_on(ready.apply(&now, Yes { typed: &typed, ..Yes::default() })).unwrap()
    }

    /// `before`: between the plan and its apply.
    fn applies(&self, scope: Scope, before: impl FnOnce()) -> (ApplyRun, ApplyEnd) {
        let run = self.begins(scope, before);
        let end = run.wait(LONG).end.expect("it goes on");
        (run, end)
    }

    /// As a person does who follows what is said, in the root's folder.
    #[track_caller]
    fn pushes(&self) {
        let mut push = Command::new(self.desk.bin().join("terraform"));
        push.args(["state", "push", "errored.tfstate"]).current_dir(self.desk.folder());
        let pushed = push.env_clear().env("HOME", self.desk.home()).output().unwrap();
        assert!(pushed.status.success(), "{pushed:?}");
        fs::remove_file(self.desk.folder().join("errored.tfstate")).unwrap();
    }
}

/// Everything goes by this: "applied" is a code of 0 and the summary.
#[test]
fn its_summary_comes_once_the_state_is_saved() {
    let server = Server::new();
    server.kept.lock().unwrap().is_slow = true;
    let output = "output \"acme\" {\n  value = \"a\"\n}\n";
    let Some(office) = Office::new(&(server.config() + &data("one"))) else { return };
    let run = office.begins(Scope::All, || {});
    while !run.is_over() {
        // First what is there, then what was said of it.
        let was_said = run.now().progress.counts.is_some();
        assert!(!was_said || server.has_a_state());
        std::thread::sleep(Duration::from_millis(5));
    }
    let end = run.now().end.unwrap();
    assert_eq!((end.how, end.counts.unwrap().add), (ApplyHow::Applied, 1));
    assert!(office.is_settled());

    // Those that make nothing say so too.
    office.desk.root(ROOT, &(server.config() + &data("one") + output));
    for (scope, removed) in [(Scope::All, 0), (Scope::Destroy, 1)] {
        let (_, end) = office.applies(scope.clone(), || {});
        assert_eq!(end.how, ApplyHow::Applied, "{scope:?}");
        assert_eq!((end.counts.unwrap().remove, end.unsaved), (removed, None), "{scope:?}");
        assert_eq!(end.left_behind, None, "{scope:?}");
    }
}

#[test]
fn a_state_that_is_refused_is_pushed_as_a_person_is_told() {
    let server = Server::new();
    let Some(office) = Office::new(&(server.config() + &data("one"))) else { return };
    let (run, end) = office.applies(Scope::All, || server.refuses(Some("POST")));
    assert_eq!(end.how, ApplyHow::Failed("Failed to save state".to_owned()));
    assert!(end.counts.is_none() && matches!(end.unsaved, Some(Unsaved::File(..))), "{end:?}");
    let said = end.left_behind.unwrap();
    assert!(said.contains("Run “terraform state push errored.tfstate” in"), "{said}");

    server.refuses(None);
    office.pushes();
    run.state_was_saved().unwrap();
    assert!(office.is_settled());
}

#[test]
fn a_lock_that_isnt_released_is_named_by_the_next_plan() {
    let server = Server::new();
    let Some(office) = Office::new(&(server.config() + &data("one"))) else { return };
    let (_, end) = office.applies(Scope::All, || server.refuses(Some("UNLOCK")));
    assert_eq!((&end.how, &end.unsaved), (&ApplyHow::StillLocked, &None), "{end:?}");
    assert!(server.has_a_state());
    server.refuses(None);
    let next = office.plans(Scope::All);
    let PlanNow::Failed(why) = next else { panic!("{next:?}") };
    assert!(why.told.lock.is_some(), "{why:?}");
}

/// The state is there once, on a line of what terraform has said. The file that it belongs
/// in is cut as well, and terraform pushes nothing into that.
#[test]
fn a_disk_without_room_for_a_state_leaves_it_in_the_words() {
    let Some(office) = Office::new(&(LOCAL.to_owned() + &data("one"))) else { return };
    assert_eq!(office.applies(Scope::All, || {}).1.how, ApplyHow::Applied);
    office.desk.root(ROOT, &(LOCAL.to_owned() + &large()));
    let (run, end) = office.applies(Scope::All, || office.has(Room::ForWords));
    assert!(matches!(end.how, ApplyHow::Failed(_)) && end.counts.is_none(), "{:?}", end.how);
    let Some(Unsaved::Said(words)) = &end.unsaved else { panic!("{:?}", end.unsaved) };
    let said = end.left_behind.unwrap();
    assert!(said.contains("terraform.tfstate was cut short too: move it aside first"), "{said}");

    let words = fs::read_to_string(words).unwrap();
    let state = words.lines().find(|line| line.contains("Emergency state dump")).unwrap();
    let state: Value = serde_json::from_str(state).unwrap();
    let folder = office.desk.folder();
    fs::write(folder.join("errored.tfstate"), state["state"].to_string()).unwrap();
    fs::rename(folder.join("terraform.tfstate"), folder.join("aside")).unwrap();
    office.pushes();
    run.state_was_saved().unwrap();
    assert!(office.is_settled());
}

/// Nor is there room for its words: all of the state is nowhere.
#[test]
fn a_full_disk_leaves_a_piece_that_nobody_is_told_to_push() {
    let Some(office) = Office::new(&(LOCAL.to_owned() + &large())) else { return };
    let (_, end) = office.applies(Scope::All, || office.has(Room::Little));
    assert!(!matches!(end.how, ApplyHow::Applied | ApplyHow::StillLocked), "{:?}", end.how);
    let Some(Unsaved::NotKnown(Some(piece))) = &end.unsaved else { panic!("{:?}", end.unsaved) };
    assert!(serde_json::from_slice::<Value>(&fs::read(piece).unwrap()).is_err());
    let said = end.left_behind.unwrap();
    assert!(said.contains("is broken") && !said.contains("state push"), "{said}");
    assert!(piece.exists() && said.contains("don't delete it"), "{said}");
}
