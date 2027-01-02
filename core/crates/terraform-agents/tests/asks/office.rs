//! An agent in a checkout, and a person who is asked.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use overterm_bridge::{Feature, Question, Reply, Trial};
use overterm_git::program::Git;
use overterm_platform::process::{Cancel, Environment};
use overterm_terraform::marked::{Marked, States};
use overterm_terraform_agents::{About, Agents, Guards, Host, Mark, Marks};
use overterm_terraform_run::Runs;
use overterm_terraform_run::session::{Place, Session};
use serde_json::{Value, json};

use crate::desk::Desk;

pub const S3: &str =
    "terraform {\n  backend \"s3\" {\n    bucket = \"acme\"\n    key = \"net.tfstate\"\n  }\n}\n";
pub const LOCK: &str =
    "provider \"registry.terraform.io/hashicorp/aws\" {\n  version = \"6.2.0\"\n}\n";

/// What only the app knows.
#[derive(Default)]
pub struct App {
    checkout: Mutex<Option<PathBuf>>,
    marks: Mutex<HashMap<String, Mark>>,
    /// Which of those hold in one workspace alone.
    workspaces: Mutex<HashMap<String, String>>,
    /// All of them, as the settings have them, in place of those.
    marked: Mutex<Option<Marked>>,
    /// The states that those have made production.
    states: Mutex<States>,
    changes: AtomicU64,
    has_not_read: AtomicBool,
    /// What happens while terraform is looked for, once.
    meanwhile: Mutex<Option<Box<dyn FnOnce() + Send>>>,
}

impl Host for App {
    fn checkout(&self, _pane: &str) -> Option<PathBuf> {
        self.checkout.lock().unwrap().clone()
    }

    fn mark(&self, root: &About<'_>) -> Mark {
        if let Some(marked) = &*self.marked.lock().unwrap() {
            let mut states = self.states.lock().unwrap();
            states.learn(marked, root);
            return marked.mark(&About { states: &states.under(marked), ..*root });
        }
        let mark = self.marks.lock().unwrap().get(root.root).copied().unwrap_or_default();
        let only = self.workspaces.lock().unwrap().get(root.root).cloned();
        let is_it = only.zip(root.workspace).is_none_or(|(only, workspace)| only == workspace);
        if is_it { mark } else { Mark::default() }
    }

    fn program(&self) -> Option<PathBuf> {
        let does = self.meanwhile.lock().unwrap().take();
        does.into_iter().for_each(|it| it());
        None
    }

    fn marks(&self) -> Marks {
        if self.has_not_read.load(Ordering::Relaxed) {
            return Marks::NotRead;
        }
        if self.marked.lock().unwrap().is_some() {
            return Marks::These(self.changes.load(Ordering::Relaxed));
        }
        let is_any = self.marks.lock().unwrap().values().any(|mark| *mark != Mark::default());
        if is_any { Marks::These(self.changes.load(Ordering::Relaxed)) } else { Marks::Nothing }
    }
}

type Answers = Box<dyn FnMut(&Question) -> Reply + Send>;

pub struct Office {
    pub desk: Desk,
    pub session: Session,
    app: Arc<App>,
    git: Git,
    asked: Arc<Mutex<Vec<Question>>>,
    person: Arc<Mutex<Answers>>,
    trial: Trial,
}

impl Office {
    /// A root `envs/dev` whose state is in S3, with a lock file that is `main`'s. The agent
    /// works on another branch.
    pub fn new() -> Self {
        let desk = Desk::new();
        desk.has("envs/dev/main.tf", S3);
        desk.has("envs/dev/.terraform.lock.hcl", LOCK);
        desk.has(".gitignore", ".terraform\n");
        let environment = environment(&desk);
        let git = Git::new(&desk.processes, &environment).expect("git is on this computer");
        let app = Arc::new(App::default());
        *app.checkout.lock().unwrap() = Some(desk.checkout());
        let session = Session::default();
        let asked = Arc::<Mutex<Vec<Question>>>::default();
        let person: Arc<Mutex<Answers>> =
            Arc::new(Mutex::new(Box::new(|_: &Question| Reply::Yes(String::new()))));
        let trial = {
            let (asked, person) = (asked.clone(), person.clone());
            Trial::new(vec![feature(&desk, &app, &session)], move |request| {
                asked.lock().unwrap().push(request.question.clone());
                (person.lock().unwrap())(&request.question)
            })
        };
        let office = Self { desk, session, app, git, asked, person, trial: trial.unwrap() };
        office.git(&["init", "-q", "-b", "main"]);
        office.commit();
        office.git(&["switch", "-q", "-c", "work"]);
        office
    }

    pub fn feature(&self) -> Feature {
        feature(&self.desk, &self.app, &self.session)
    }

    pub fn git(&self, arguments: &[&str]) -> String {
        let said = self.git.run(&self.desk.checkout(), arguments, &Cancel::new());
        said.unwrap_or_else(|why| panic!("git {arguments:?}: {why}")).text
    }

    /// The agent's, to be used while the person is asked.
    pub fn git_of_its_own(&self) -> impl Fn(&[&str]) + Send + 'static {
        let (git, checkout) = (self.git.clone(), self.desk.checkout());
        move |arguments| _ = git.run(&checkout, arguments, &Cancel::new()).unwrap()
    }

    /// Everything there is.
    pub fn commit(&self) {
        self.git(&["add", "-A"]);
        let own = ["-c", "user.name=acme", "-c", "user.email=acme@globex.test"];
        let commit = ["commit", "-q", "--no-gpg-sign", "-m", "all"];
        self.git(&[&own[..], &commit].concat());
    }

    /// Whether the app has read what the person said.
    pub fn has_read_marks(&self, has_read: bool) {
        self.app.has_not_read.store(!has_read, Ordering::Relaxed);
    }

    /// Which states a mark has made production is known for one run of the app.
    pub fn starts_again(&self) {
        *self.app.states.lock().unwrap() = States::default();
    }

    /// Does this while terraform is looked for the next time.
    pub fn meanwhile(&self, does: impl FnOnce() + Send + 'static) {
        *self.app.meanwhile.lock().unwrap() = Some(Box::new(does));
    }

    /// To mark a root while the person is asked.
    pub fn marker(&self) -> impl Fn(&str, Mark) + Send + 'static {
        let app = self.app.clone();
        move |root, mark| {
            app.marks.lock().unwrap().insert(root.to_owned(), mark);
            app.changes.fetch_add(1, Ordering::Relaxed);
        }
    }

    pub fn mark(&self, root: &str, mark: Mark) {
        self.app.marks.lock().unwrap().insert(root.to_owned(), mark);
        self.app.changes.fetch_add(1, Ordering::Relaxed);
    }

    /// What was said of it holds in `workspace` alone.
    pub fn only_in(&self, root: &str, workspace: &str) {
        self.app.workspaces.lock().unwrap().insert(root.to_owned(), workspace.to_owned());
    }

    /// What the person has marked, as their settings say it.
    pub fn marked(&self, marked: Marked) {
        *self.app.marked.lock().unwrap() = Some(marked);
        self.app.changes.fetch_add(1, Ordering::Relaxed);
    }

    pub fn guards(&self) -> Guards {
        let environment = environment(&self.desk);
        Guards::new(self.app.clone(), &self.desk.platform, &self.desk.processes, &environment)
    }

    pub fn production(&self, root: &str) {
        self.mark(root, Mark { is_production: true, ..Mark::default() });
    }

    pub fn works_nowhere(&self) {
        *self.app.checkout.lock().unwrap() = None;
    }

    /// The agent goes to another checkout, `name` beside the first.
    pub fn works_in(&self, name: &str) {
        let folder = self.desk.checkout().with_file_name(name);
        *self.app.checkout.lock().unwrap() = Some(folder);
    }

    pub fn person(&self, answers: impl FnMut(&Question) -> Reply + Send + 'static) {
        *self.person.lock().unwrap() = Box::new(answers);
    }

    /// The questions since this was last asked.
    pub fn asked(&self) -> Vec<Question> {
        std::mem::take(&mut self.asked.lock().unwrap())
    }

    pub fn call(&self, tool: &str, arguments: Value) -> Result<String, String> {
        self.trial.call(tool, arguments)
    }

    /// What it says, of a call that has an answer.
    #[track_caller]
    pub fn says(&self, tool: &str, arguments: Value) -> String {
        self.call(tool, arguments).unwrap_or_else(|why| panic!("{tool}: {why}"))
    }

    /// Why there is no answer.
    #[track_caller]
    pub fn refuses(&self, tool: &str, arguments: Value) -> String {
        match self.call(tool, arguments) {
            Err(why) => why,
            Ok(said) => panic!("{tool} says {said}"),
        }
    }

    /// The lines that terraform was given.
    pub fn lines(&self) -> Vec<String> {
        self.desk.calls().iter().map(|call| call.all("argument").join(" ")).collect()
    }

    pub fn place(&self, root: &str) -> Place {
        let (checkout, workspace) = (self.desk.open().top().to_owned(), "default".to_owned());
        Place { checkout, root: root.to_owned(), workspace }
    }
}

fn feature(desk: &Desk, app: &Arc<App>, session: &Session) -> Feature {
    let environment = environment(desk);
    let runs = Runs::new(&desk.platform, &desk.processes, &environment, session);
    let (platform, processes) = (&desk.platform, &desk.processes);
    let agents = Agents::new(app.clone(), platform, processes, &environment, runs, session.clone());
    agents.feature(|| true)
}

/// Another file in each root for terraform's own settings, in none but where a test has it.
pub const SETTINGS: &str = "acme.tfrc";

/// The desk's, and the computer's own programs, of which git is one.
fn environment(desk: &Desk) -> Environment {
    let own = desk.platform.environment();
    let there = own.get("PATH").map(std::env::split_paths).into_iter().flatten();
    let path = std::iter::once(desk.bin()).chain(there);
    let path = std::env::join_paths(path).unwrap();
    let own = desk.environment(&["bin"]).with("PATH", path).with("AWS_PROFILE", "acme-dev");
    own.with("TF_CLI_CONFIG_FILE", SETTINGS)
}

pub fn dev() -> Value {
    json!({"root": "envs/dev"})
}

#[track_caller]
pub fn has(said: &str, parts: &[&str]) {
    for part in parts {
        assert!(said.contains(part), "{part}\nin\n{said}");
    }
}
