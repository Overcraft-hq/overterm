use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::task::{Context, Poll, Waker};
use std::time::Duration;

use futures::executor::block_on;
#[cfg(unix)]
use overterm_platform::process::Pressed;
use overterm_platform::process::ProcessId;
use overterm_terraform::disk::Root;
use overterm_terraform_run::session::{How, Place, Session};
use overterm_terraform_run::{
    Ask, Asked, Does, Error, Going, Out, Outcome, Plan, Planned, Refused, Runs, Terraform, Waiting,
    Who,
};

use crate::desk::{Desk, SECRET, eventually, free};

const S3: &str =
    "terraform {\n  backend \"s3\" {\n    bucket = \"acme\"\n    key = \"net.tfstate\"\n  }\n}\n";
const PLANNED: &str = r#"{"type":"planned_change","change":{"resource":{"addr":"acme_disk.a"},"action":"create"}}
{"type":"change_summary","changes":{"add":1,"import":0,"change":0,"remove":0,"operation":"plan"}}
"#;

/// A file in a folder of the test's. What the app has is the platform's.
#[derive(Debug)]
pub struct File(PathBuf);

impl File {
    pub fn new(desk: &Desk) -> Self {
        Self(desk.bin().join("the plan"))
    }
}

impl Out for File {
    type Plan = String;

    fn path(&self) -> &Path {
        &self.0
    }

    fn take(self) -> io::Result<String> {
        fs::read_to_string(&self.0)
    }
}

impl Drop for File {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}

fn line_up(
    desk: &Desk,
    terraform: &Terraform,
    root: &Root,
) -> Result<Waiting<Plan<File>>, Refused> {
    block_on(terraform.plan(root, &Ask::default(), File::new(desk)))
}

/// A plan of `envs/dev` on its way.
fn plan(desk: &Desk) -> Going<Plan<File>> {
    let root = desk.root("envs/dev", S3);
    block_on(line_up(desk, &desk.terraform(), &root).unwrap())
}

fn is_ready<F: Future + Unpin>(future: &mut F) -> Option<F::Output> {
    match std::pin::Pin::new(future).poll(&mut Context::from_waker(Waker::noop())) {
        Poll::Ready(output) => Some(output),
        Poll::Pending => None,
    }
}

fn process(desk: &Desk, call: usize) -> ProcessId {
    eventually("it is started", || desk.calls().len() > call);
    ProcessId::of(desk.calls()[call].one("process").parse().unwrap()).expect("it runs")
}

#[test]
fn the_exit_code_says_whether_there_is_a_plan() {
    let desk = Desk::new();
    desk.says("plan.stdout", PLANNED);
    desk.says("plan.out", "a plan");
    let ended = |exit: &str| {
        desk.says("plan.exit", exit);
        block_on(plan(&desk).ended()).unwrap()
    };
    let changed = ended("2");
    let Outcome::Done(Planned { plan, has_changes: true, .. }) = changed.outcome else {
        panic!("{changed:?}")
    };
    assert_eq!((&*plan, changed.told.counts.unwrap().add), ("a plan", 1));
    assert!(matches!(ended("0").outcome, Outcome::Done(Planned { has_changes: false, .. })));

    // It has written one all the same.
    let failed = ended("1");
    assert!(
        matches!(&failed.outcome, Outcome::Failed(why)
        if why == "terraform plan failed (exit code 1)"),
        "{failed:?}"
    );
    assert!(!failed.was_cut_off);
    assert!(!desk.bin().join("the plan").exists(), "nobody has it");

    fs::remove_file(desk.bin().join("plan.out")).unwrap();
    assert!(matches!(ended("2").outcome, Outcome::Lost(_)));
    // A program that broke down.
    assert!(ended("11").was_cut_off);
}

#[test]
fn a_plan_has_the_persons_variables_its_line_and_its_workspace() {
    let desk = Desk::new();
    let ended = block_on(plan(&desk).ended()).unwrap();
    let call = desk.calls().pop().unwrap();
    let out = format!("-out={}", desk.bin().join("the plan").display());
    let line = ["plan", "-input=false", "-json", "-detailed-exitcode", "-lock=true"];
    assert_eq!(call.all("argument"), [&line[..], &["-lock-timeout=10s", &out]].concat());
    let variables = call.all("variable");
    for name in ["AWS_SECRET_ACCESS_KEY", "SSH_AUTH_SOCK", "TF_VAR_password"] {
        assert!(variables.contains(&name), "{name}");
    }
    assert!(!variables.iter().any(|name| name.starts_with("TF_CLI_ARGS") || *name == "TF_LOG"));
    assert_eq!(call.one("TF_WORKSPACE"), "default", "and not the shell's");
    assert_eq!(Path::new(call.one("HOME")), desk.home());
    assert!(!call.0.contains(SECRET) && !format!("{ended:?}").contains(SECRET));
}

#[test]
fn an_init_says_how_far_it_is_and_fails_with_its_first_error() {
    let desk = Desk::new();
    let root = desk.root("envs/dev", S3);
    let init = || block_on(block_on(desk.terraform().init(&root, &[])).unwrap());
    desk.says(
        "init.stdout",
        "{\"@message\":\"Initializing the backend...\",\"type\":\"init_output\"}\n",
    );
    desk.says("init.then", "{\"@message\":\"done\",\"type\":\"init_output\"}\n");
    let going = init();
    let said = |heard: overterm_terraform_run::Heard| heard.messages[0].said().into_owned();
    assert_eq!(said(block_on(going.next()).unwrap()), "Initializing the backend...");
    assert!(process(&desk, 0).is_running(), "it says so while it goes");
    desk.says("init.go", "");
    assert_eq!(said(block_on(going.next()).unwrap()), "done");
    assert_eq!(block_on(going.next()), None);
    assert!(matches!(block_on(going.ended()).unwrap().outcome, Outcome::Done(())));
    let call = desk.calls().pop().unwrap();
    assert_eq!(call.all("argument"), ["init", "-input=false", "-json", "-lockfile=readonly"]);
    assert!(!call.all("variable").contains(&"TF_WORKSPACE"), "there may be none yet");

    desk.says("init.exit", "1");
    desk.says(
        "init.then",
        "{\"type\":\"diagnostic\",\"diagnostic\":{\"severity\":\"error\",\"summary\":\"No such \
         bucket\",\"detail\":\"\"}}\n",
    );
    let failed = block_on(init().ended()).unwrap();
    assert!(matches!(&failed.outcome, Outcome::Failed(why) if why == "No such bucket"));
    // One from before there was `-json`.
    desk.says("init.then", "");
    desk.says("init.stderr", "\nflag provided but not defined: -json\nUsage: terraform init\n");
    let old = block_on(init().ended()).unwrap();
    assert!(matches!(&old.outcome, Outcome::Failed(why)
        if why == "flag provided but not defined: -json"));
}

/// By the session, for whoever looks later.
#[test]
fn an_init_is_kept_with_what_it_said() {
    let desk = Desk::new();
    let root = desk.root("envs/dev", S3);
    let session = Session::default();
    let terraform = desk.find(&desk.runs_of(&["bin"], &session), "envs/dev");
    let place = || Place {
        checkout: desk.checkout(),
        root: "envs/dev".to_owned(),
        workspace: "default".to_owned(),
    };
    let files = ["dev.s3.tfbackend".to_owned()];
    let init = || block_on(session.init(&terraform, &root, place(), &files, free()));
    desk.says(
        "init.stdout",
        format!("{{\"@message\":\"Installing acme/acme\\u202e token={SECRET}{SECRET}\",\"type\":\"log\"}}\n"),
    );
    desk.says("init.then", "");
    let first = init().unwrap();
    desk.waits("init");
    let second = init().unwrap();
    assert!(second.now().behind.is_some() && second.stopper().is_none(), "one at a time");
    desk.says("init.go", "");
    let now = first.wait(Duration::from_secs(30));
    assert_eq!(now.end.unwrap().how, How::Passed);
    let said = format!("{:?}", now.log);
    assert!(said.contains("Installing acme/acme\\\\u{202E}") && !said.contains(SECRET), "{said}");
    assert_eq!(desk.calls()[0].all("argument").last(), Some(&"-backend-config=dev.s3.tfbackend"));
    assert_eq!(second.wait(Duration::from_secs(30)).end.unwrap().how, How::Passed);
    assert!(session.last_init(&place()).unwrap().is_over());

    let odd = block_on(session.init(&terraform, &root, place(), &["key=a.hcl".to_owned()], free()));
    assert!(matches!(odd, Err(Refused::File(_))));
    assert_eq!(desk.calls().len(), 2);
}

/// What was agreed to before it waited may be another by its turn.
#[test]
fn an_init_is_looked_at_once_more_when_it_is_its_turn() {
    let desk = Desk::new();
    let root = desk.root("envs/dev", S3);
    let session = Session::default();
    let terraform = desk.find(&desk.runs_of(&["bin"], &session), "envs/dev");
    let place = Place {
        checkout: desk.checkout(),
        root: "envs/dev".to_owned(),
        workspace: "default".to_owned(),
    };
    desk.says("init.then", "");
    let init = |look| block_on(session.init(&terraform, &root, place.clone(), &[], look)).unwrap();
    let first = init(free());
    desk.waits("init");
    let (tell, told) = std::sync::mpsc::channel();
    let second = init(Box::new(move || {
        tell.send(()).unwrap();
        Err("it is another: init again".to_owned())
    }));
    assert!(told.try_recv().is_err(), "not before its turn");
    desk.says("init.go", "");
    assert_eq!(first.wait(Duration::from_secs(30)).end.unwrap().how, How::Passed);
    let how = second.wait(Duration::from_secs(30)).end.unwrap().how;
    assert_eq!(how, How::Failed("it is another: init again".to_owned()));
    assert_eq!(desk.calls().len(), 1);
    // And it is the next one's turn.
    assert_eq!(init(free()).wait(Duration::from_secs(30)).end.unwrap().how, How::Passed);
}

/// A new worktree's: nobody is asked, so it has nothing of the person's.
#[test]
fn an_init_without_its_backend_has_no_credential() {
    let desk = Desk::new();
    let root = desk.root("envs/dev", S3);
    let session = Session::default();
    let terraform = desk.find(&desk.runs_of(&["bin"], &session), "envs/dev");
    let place = Place {
        checkout: desk.checkout(),
        root: "envs/dev".to_owned(),
        workspace: "default".to_owned(),
    };
    desk.says("init.then", "");
    let first = block_on(session.prepare(&terraform, &root, place.clone(), free())).unwrap();
    desk.waits("init");
    // The person's own is another, and waits for it.
    let own = block_on(session.init(&terraform, &root, place.clone(), &[], free())).unwrap();
    assert!(!first.has_backend() && own.has_backend());
    assert_eq!(session.setting_up().len(), 2, "neither is forgotten");
    assert!(session.last_init(&place).unwrap().has_backend());
    desk.says("init.go", "");
    for run in [&first, &own] {
        assert_eq!(run.wait(Duration::from_secs(30)).end.unwrap().how, How::Passed);
    }
    let calls = desk.calls();
    let line = "init -input=false -json -lockfile=readonly -backend=false";
    assert_eq!(calls[0].all("argument").join(" "), line);
    let names = calls[0].all("variable");
    assert!(names.contains(&"GIT_ALLOW_PROTOCOL") && names.contains(&"TF_CLI_CONFIG_FILE"));
    assert!(!names.contains(&"AWS_SECRET_ACCESS_KEY") && !names.contains(&"TF_WORKSPACE"));
    assert_ne!(Path::new(calls[0].one("HOME")), desk.home());
    assert!(calls[1].all("variable").contains(&"AWS_SECRET_ACCESS_KEY"), "this one is theirs");

    let hcp = desk.root("envs/hcp", "terraform {\n  cloud {}\n}\n");
    let hcp = block_on(session.prepare(&terraform, &hcp, place, free()));
    assert!(matches!(hcp, Err(Refused::RunsElsewhere)));
}

#[test]
fn who_has_the_lock_is_told() {
    let desk = Desk::new();
    desk.says("plan.exit", "1");
    desk.says(
        "plan.stdout",
        r#"{"type":"diagnostic","diagnostic":{"severity":"error","summary":"Error acquiring the state lock","detail":"Lock Info:\n  ID:        1b2c\n  Who:       ci@globex\n"}}"#,
    );
    let ended = block_on(plan(&desk).ended()).unwrap();
    assert_eq!(ended.told.lock.unwrap().who.as_deref(), Some("ci@globex"));
}

#[test]
fn two_folders_with_one_state_go_one_after_the_other() {
    let desk = Desk::new();
    let elsewhere = S3.replace("net", "dns");
    let roots = [("envs/dev", S3), ("other/dev", S3), ("envs/dns", &*elsewhere)];
    let roots = roots.map(|(folder, config)| (folder, desk.root(folder, config)));
    let runs = desk.runs(&["bin"]);
    desk.says("plan.then", "");
    let [first, mut second, third] = roots
        .each_ref()
        .map(|(folder, root)| line_up(&desk, &desk.find(&runs, folder), root).unwrap());
    let first = block_on(first);
    let running = process(&desk, 0);
    // Another state's doesn't wait.
    let third = block_on(third);
    process(&desk, 1);
    assert!(is_ready(&mut second).is_none());
    let who = Who { does: Does::Plan, folder: desk.checkout().join("envs/dev") };
    assert_eq!(second.behind(), Some(who));

    // Nobody waits for it any more, and the state isn't free before it is gone.
    drop(first);
    let second = block_on(second);
    assert!(!running.is_running());
    desk.says("plan.go", "");
    for going in [second, third] {
        assert!(!block_on(going.ended()).unwrap().was_cut_off);
    }
    let folder = desk.calls()[2].one("folder").to_owned();
    assert!(folder.contains("other"), "{folder}");
}

#[test]
fn inits_with_one_cache_go_one_after_the_other() {
    let desk = Desk::new();
    let dns = S3.replace("net", "dns");
    let roots = [("envs/dev", S3), ("envs/dns", &*dns)];
    let roots = roots.map(|(folder, config)| (folder, desk.root(folder, config)));
    fs::create_dir_all(desk.checkout().join("providers")).unwrap();
    // From each root another path, and one folder.
    let environment = desk.environment(&["bin"]).with("TF_PLUGIN_CACHE_DIR", "../../providers");
    let runs = Runs::new(&desk.platform, &desk.processes, &environment, &Session::default());
    let [net, dns] = roots.each_ref().map(|(folder, _)| desk.find(&runs, folder));
    let first = block_on(net.init(&roots[0].1, &[])).unwrap();
    let mut second = block_on(dns.init(&roots[1].1, &[])).unwrap();
    let plan = line_up(&desk, &net, &roots[0].1).unwrap();
    assert!(is_ready(&mut second).is_none());
    let who = Who { does: Does::Init, folder: desk.checkout().join("envs/dev") };
    assert_eq!((second.behind().as_ref(), plan.behind().as_ref()), (Some(&who), Some(&who)));
    block_on(block_on(first).ended()).unwrap();
    assert_eq!(second.behind(), None);
    // A plan only uses what is there.
    block_on(block_on(plan).ended()).unwrap();
    block_on(block_on(second).ended()).unwrap();
    assert_eq!(desk.calls()[0].one("TF_PLUGIN_CACHE_DIR"), "../../providers");

    let without = desk.runs(&["bin"]);
    let [net, dns] = roots.each_ref().map(|(folder, _)| desk.find(&without, folder));
    let first = block_on(net.init(&roots[0].1, &[])).unwrap();
    assert!(
        is_ready(&mut block_on(dns.init(&roots[1].1, &[])).unwrap()).is_some(),
        "none is shared"
    );
    drop(first);
}

#[test]
fn one_that_waits_no_longer_is_never_started() {
    let desk = Desk::new();
    let root = desk.root("envs/dev", S3);
    let terraform = desk.terraform();
    let waiting = line_up(&desk, &terraform, &root).unwrap();
    let mut next = line_up(&desk, &terraform, &root).unwrap();
    assert!(is_ready(&mut next).is_none());
    drop(waiting);
    let going = is_ready(&mut next).expect("its turn");
    block_on(going.ended()).unwrap();
    assert_eq!(desk.calls().len(), 1);
}

#[test]
fn a_run_that_is_stopped_ends_and_says_so() {
    let desk = Desk::new();
    desk.says("plan.hangs", "");
    let going = plan(&desk);
    let running = process(&desk, 0);
    going.stop();
    let ended = block_on(going.ended()).unwrap();
    assert!(matches!(ended.outcome, Outcome::Stopped));
    assert!(!running.is_running());
}

/// The second interrupt would make terraform leave without giving its lock back.
#[cfg(unix)]
#[test]
fn it_is_interrupted_once_and_may_still_have_its_plan() {
    let desk = Desk::new();
    let script = |exit: &str| {
        let bin = desk.bin();
        desk.does(
            "plan",
            &format!(
                "trap 'echo x >> asked' INT; echo ready; wait_for asked; /bin/sleep 0.3; \
                 echo plan > 'the plan'; exit {exit}"
            ),
        );
        let going = plan(&desk);
        block_on(going.next()).unwrap();
        for _ in 0..3 {
            going.stop();
            std::thread::sleep(Duration::from_millis(50));
        }
        let ended = block_on(going.ended()).unwrap();
        assert_eq!(fs::read_to_string(bin.join("asked")).unwrap(), "x\n");
        fs::remove_file(bin.join("asked")).unwrap();
        assert!(!ended.was_cut_off);
        ended.outcome
    };
    assert!(matches!(script("1"), Outcome::Stopped));
    assert!(matches!(script("2"), Outcome::Done(_)), "it was done before it heard");
}

#[cfg(unix)]
#[test]
fn one_that_is_killed_was_cut_off() {
    let desk = Desk::new();
    desk.says("plan.sh", "kill -9 $$");
    let ended = block_on(plan(&desk).ended()).unwrap();
    assert!(ended.was_cut_off && ended.left_behind.unwrap().contains("may still be locked"));
    let Outcome::Failed(why) = ended.outcome else { panic!() };
    assert_eq!(why, "terraform plan failed (ended by signal 9)");
}

/// Windows asks nobody without a program of the app's own, which these tests have none of.
#[test]
fn the_app_ends() {
    let desk = Desk::new();
    desk.says("plan.then", "");
    let going = plan(&desk);
    let running = process(&desk, 0);
    desk.processes.shutdown(Duration::from_millis(500));
    let ended = block_on(going.ended()).unwrap();
    match cfg!(windows) {
        true => assert!(matches!(ended.outcome, Outcome::LetGo), "{ended:?}"),
        false => assert!(matches!(ended.outcome, Outcome::Stopped), "{ended:?}"),
    }
    let error = block_on(plan(&desk).ended()).unwrap_err();
    assert!(matches!(error, Error::Start(_)), "{error}");
    desk.says("plan.go", "");
    eventually("it ends", || !running.is_running());
}

/// Killed, it would leave the lock in the person's name.
#[cfg(unix)]
#[test]
fn a_plan_that_takes_its_time_goes_on_without_the_app() {
    let desk = Desk::new();
    let terraform = desk.terraform();
    let runs = desk.runs(&["bin"]);
    let (root, file) = (desk.root("envs/dev", S3), runs.plan_file().unwrap());
    let written = file.path().to_owned();
    // What goes wrong is said to nobody: the shell would end at that.
    let script = format!(
        "trap 'echo x >> asked' INT; echo ready; wait_for go; \
         {{ echo {SECRET} > '{}'; }} 2> /dev/null; echo x > done",
        written.display()
    );
    desk.does("plan", &script);
    let going =
        block_on(async { terraform.plan(&root, &Ask::default(), file).await.unwrap().await });
    block_on(going.next()).unwrap();
    let running = process(&desk, 0);
    let stopper = going.stopper();
    desk.processes.shutdown(Duration::from_millis(300));
    let ended = block_on(going.ended()).unwrap();
    assert!(matches!(ended.outcome, Outcome::LetGo), "{ended:?}");
    assert!(!ended.was_cut_off);
    let left = ended.left_behind.unwrap();
    assert!(left.contains("still runs") && left.contains("may yet give"), "{left}");
    assert_eq!((stopper.ending(), stopper.cut_off()), (None, Some(Pressed::LetGo)));
    assert!(running.is_running());

    // Its plan has no place to go to any more.
    desk.says("go", "");
    eventually("it ends", || !running.is_running());
    let bin = desk.bin();
    assert_eq!(fs::read_to_string(bin.join("asked")).unwrap(), "x\n");
    assert!(bin.join("done").exists() && !written.parent().unwrap().exists());
}

/// An init has no lock, and what it has downloaded can be downloaded again.
#[cfg(unix)]
#[test]
fn an_init_ends_with_the_app() {
    let desk = Desk::new();
    desk.does("init", "trap '' INT; echo ready; wait_for go");
    let root = desk.root("envs/dev", S3);
    let terraform = desk.terraform();
    let going = block_on(async { terraform.init(&root, &[]).await.unwrap().await });
    block_on(going.next()).unwrap();
    let running = process(&desk, 0);
    desk.processes.shutdown(Duration::from_millis(100));
    let ended = block_on(going.ended()).unwrap();
    assert!(matches!(ended.outcome, Outcome::Stopped) && !running.is_running(), "{ended:?}");
    assert!(ended.was_cut_off && ended.left_behind.unwrap().contains("Init again"));
}

#[cfg(unix)]
#[test]
fn a_plan_is_cut_off_only_by_a_person_who_has_stopped_it() {
    let desk = Desk::new();
    let twice = "trap 'echo x >> asked; [ -e once ] && exit 1; echo x > once' INT; \
                 echo ready; wait_for go";
    desk.does("plan", twice);
    let going = plan(&desk);
    block_on(going.next()).unwrap();
    let stopper = going.stopper();
    assert_eq!(stopper.cut_off(), None, "nobody has stopped it");
    going.stop();
    going.stop();
    let ending = stopper.ending().unwrap();
    assert!(ending.if_cut_off().contains("locked in your name"), "{}", ending.if_cut_off());
    eventually("it heard", || desk.bin().join("once").exists());
    assert_eq!(stopper.cut_off(), Some(Pressed::Heard));
    let ended = block_on(going.ended()).unwrap();
    assert!(matches!(ended.outcome, Outcome::Stopped), "{ended:?}");
    // By its exit code it ended by itself.
    assert!(ended.was_cut_off && ended.left_behind.unwrap().contains("may still be locked"));
    assert_eq!(stopper.cut_off(), Some(Pressed::Over));
    assert_eq!(fs::read_to_string(desk.bin().join("asked")).unwrap(), "x\nx\n");
}

#[test]
fn a_root_that_is_not_ours_to_run_is_refused() {
    let desk = Desk::new();
    let refused = |config: &str| {
        let root = desk.root("envs/dev", config);
        line_up(&desk, &desk.terraform(), &root).unwrap_err()
    };
    for block in ["cloud", "backend \"remote\""] {
        let config = format!("terraform {{\n  {block} {{\n    organization = \"acme\"\n  }}\n}}\n");
        assert!(matches!(refused(&config), Refused::RunsElsewhere), "{block}");
    }
    fs::create_dir_all(desk.folder().join(".terraform")).unwrap();
    let written = r#"{"version":3,"backend":{"type":"s3","config":{"bucket":"acme","key":"old"}}}"#;
    fs::write(desk.folder().join(".terraform/terraform.tfstate"), written).unwrap();
    assert!(matches!(refused(S3), Refused::BackendChanged));
    assert!(desk.calls().is_empty());
}

/// Terraform doesn't read a `.tofu` file: whatever stands only there would be destroyed.
#[test]
fn a_root_of_tofus_is_planned_by_tofu_alone() {
    let desk = Desk::new();
    desk.root("envs/dev", S3);
    desk.has("envs/dev/disk.tofu", "resource \"acme_disk\" \"live\" {}\n");
    let root = desk.read("envs/dev");
    let terraform = desk.terraform();
    let planned = line_up(&desk, &terraform, &root).unwrap_err();
    let fetched = block_on(terraform.init(&root, &[])).unwrap_err();
    for refused in [planned, fetched] {
        assert!(matches!(refused, Refused::IsTofus(_)), "{refused:?}");
        let said = refused.to_string();
        assert!(said.contains("it has .tofu files") && said.contains("run tofu"), "{said}");
    }
    assert!(desk.calls().is_empty());

    let program = desk.program("bin", "tofu");
    let asked = Asked { setting: Some(&program), is_pinned: false };
    let tofu = block_on(desk.runs(&["bin"]).find(&desk.folder(), asked)).unwrap();
    block_on(block_on(line_up(&desk, &tofu, &root).unwrap()).ended()).unwrap();
    assert_eq!(desk.calls().len(), 1);
}

/// Terraform would make the workspace, and plan everything anew in it.
#[test]
fn a_workspace_that_is_gone_is_not_made_again() {
    let desk = Desk::new();
    let selected = |name: &str, config: &str| {
        desk.root("envs/dev", config);
        fs::create_dir_all(desk.folder().join(".terraform")).unwrap();
        fs::write(desk.folder().join(".terraform/environment"), name).unwrap();
        let root = desk.read("envs/dev");
        line_up(&desk, &desk.terraform(), &root)
    };
    desk.says("workspace-list.stdout", "  default\n* acme-live\n\n");
    assert!(matches!(selected("gone", S3), Err(Refused::NoWorkspace(name)) if name == "gone"));
    assert!(matches!(selected("a b", S3), Err(Refused::OddWorkspace)));
    assert_eq!(desk.calls().len(), 1);

    block_on(block_on(selected("acme-live", S3).unwrap()).ended()).unwrap();
    let calls = desk.calls();
    assert_eq!(calls[1].all("argument"), ["workspace", "list"]);
    assert!(!calls[1].all("variable").contains(&"TF_WORKSPACE"));
    assert_eq!(calls[2].one("TF_WORKSPACE"), "acme-live");

    desk.says("workspace-list.exit", "1");
    desk.says("workspace-list.stderr", "Error: Backend initialization required, please run init\n");
    let refused = selected("acme-live", S3).unwrap_err();
    assert!(matches!(refused, Refused::Unlisted(_)));
    assert!(refused.to_string().contains("Backend initialization required"), "{refused}");

    // A local one's are folders, and nobody need be asked.
    fs::create_dir_all(desk.folder().join("terraform.tfstate.d/acme-live")).unwrap();
    let calls = desk.calls().len();
    block_on(block_on(selected("acme-live", "").unwrap()).ended()).unwrap();
    assert_eq!(desk.calls().len(), calls + 1);
}
