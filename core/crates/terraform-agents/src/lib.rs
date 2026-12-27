//! What an agent may ask of Terraform: tools for [`overterm_bridge`], over what
//! `overterm-terraform` reads and `overterm-terraform-run` runs.
//!
//! - **Nothing here changes infrastructure or a state**, but tests with real providers,
//!   which a person agrees to each time. There is no tool that applies, destroys, unlocks
//!   or runs `init`.
//! - **Production is the person's** ([`Mark`]): an agent neither plans nor tests there. It
//!   is what the person has marked, and never what something is called.
//! - **An agent gives no flag.** It names a root, a file or an address, and each is looked
//!   for where it may be.
//! - **A plan runs the code**, outside whatever keeps the agent in and with the person's
//!   credentials. So it is asked about the first time for a root, and again once it runs or
//!   reaches more than what was agreed to.
//! - **Providers are started for an agent without a credential**, and only those that a
//!   lock file names which is the one that was committed. Where it isn't the base
//!   branch's, a person is asked once for what stands in it.
//! - **Where a root is production an agent is started without Terraform's writes**
//!   ([`Guards`]), and where nobody has read yet whether one is.
//! - **All text comes from what is masked for agents**
//!   ([`ForAgent`](overterm_terraform::agent::ForAgent)), and the bridge masks it once more.

mod base;
mod guard;
mod lines;
mod look;
mod places;
mod plan;
mod providers;
mod state;
mod test;

use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

pub use guard::{Found, Guards};
use overterm_bridge::{Answer, Call, Feature, Tool, ToolError};
use overterm_git::program::Git;
use overterm_platform::process::{Environment, Processes};
use overterm_platform::{Folder, Platform};
pub use overterm_terraform::marked::{About, Files, Mark};
use overterm_terraform::said::{cut, escaped};
use overterm_terraform_run::Runs;
use overterm_terraform_run::session::Session;
use serde_json::{Value, json};

/// What only the app knows. It is asked at every call.
pub trait Host: Send + Sync + 'static {
    /// The top folder of the checkout that the agent of `pane` works in.
    fn checkout(&self, pane: &str) -> Option<PathBuf>;

    /// What the person has said of a root, as [`Marked::mark`](overterm_terraform::marked)
    /// says it: with the states that are production added, for those only the app keeps.
    fn mark(&self, root: &About<'_>) -> Mark;

    /// What is known of all that the person has said, without asking for a root.
    fn marks(&self) -> Marks;

    /// The terraform that the person has set.
    fn program(&self) -> Option<PathBuf> {
        None
    }
}

/// What the person has said of roots, as a whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Marks {
    /// The app hasn't read it yet, or can't, or one of them is nothing that anybody can read
    /// (`Marked::misread`): a root may be marked. It is never the same as
    /// [`Nothing`](Self::Nothing).
    NotRead,
    /// Read, and no root is marked.
    Nothing,
    /// Another number each time that the person sets one or takes one away.
    These(u64),
}

/// What the tools work with. One for the app.
pub struct Agents {
    host: Arc<dyn Host>,
    runs: Runs,
    session: Session,
    git: Option<Git>,
    home: PathBuf,
    /// Whose credentials a plan has, as far as a variable says it.
    profile: Option<String>,
    agreed: Mutex<Vec<plan::Agreed>>,
    known: Mutex<HashSet<base::Known>>,
    /// The providers of a repository that a person has agreed to.
    carried: Mutex<HashSet<String>>,
    /// Where terraform has its own settings from, if a variable says so.
    settings: Option<PathBuf>,
}

impl Agents {
    /// `environment` is the person's login shell's, as `runs` has it. `session` is where the
    /// app's own plans are too.
    pub fn new(
        host: Arc<dyn Host>,
        platform: &Platform,
        processes: &Processes,
        environment: &Environment,
        runs: Runs,
        session: Session,
    ) -> Self {
        Self {
            host,
            runs,
            session,
            git: Git::new(processes, environment),
            home: platform.folders().path(Folder::Home).to_owned(),
            profile: profile(environment),
            agreed: Mutex::default(),
            known: Mutex::default(),
            carried: Mutex::default(),
            settings: overterm_terraform_run::environment::settings(environment),
        }
    }

    fn credentials(&self) -> String {
        credentials(self.profile.as_deref())
    }

    fn agreed(&self) -> MutexGuard<'_, Vec<plan::Agreed>> {
        self.agreed.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn known(&self) -> MutexGuard<'_, HashSet<base::Known>> {
        self.known.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn carried(&self) -> MutexGuard<'_, HashSet<String>> {
        self.carried.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The tools. `on` is the setting that gives them to agents.
    pub fn feature(self, on: impl Fn() -> bool + Send + Sync + 'static) -> Feature {
        let agents = Arc::new(self);
        let reads = |name, description, schema, answer: Asked| {
            let agents = agents.clone();
            Tool::reads(name, description, schema, move |call| {
                answer(&agents, call).map(|text| said(&text))
            })
        };
        let plans = |name, description, answer: Asked| {
            let agents = agents.clone();
            Tool::reads_outside(name, description, with(&[ROOT_FOLDER], &[]), move |call| {
                answer(&agents, call).map(|text| said(&text))
            })
        };
        let tests = agents.clone();
        let host = agents.host.clone();
        Feature::new("Terraform", on, OFF)
            .guarded_by("terraform.roots", move || host.marks() != Marks::NotRead)
            .instructions(INSTRUCTIONS)
            .tool(reads("tf_roots", ROOTS, with(&[], &[]), Agents::roots))
            .tool(reads("tf_fmt_check", FORMAT, with(&[ROOT_LIKE], &[]), Agents::format))
            .tool(reads("tf_validate", VALIDATE, with(&[ROOT_FOLDER], &[]), Agents::validate))
            .tool(reads(
                "tf_plan_summary",
                SUMMARY,
                with(&[PLAN_FILE, ROOT_OR_PATHS], &[]),
                Agents::summary,
            ))
            .tool(plans("tf_plan", PLAN, Agents::plan))
            .tool(plans("tf_drift", DRIFT, Agents::drift))
            .tool(reads("tf_run_status", STATUS, with(&[RUN_ID], &["id"]), Agents::status))
            .tool(reads(
                "tf_plan_resource",
                RESOURCE,
                with(&[ADDRESS, ROOT], &["address"]),
                Agents::resource,
            ))
            .tool(reads("tf_why", WHY, with(&[ROOT], &[]), Agents::why))
            .tool(reads("tf_plan_diff", COMPARE, with(&[ROOT, WORKTREE], &[]), Agents::compare))
            .tool(reads("tf_state_list", LIST, with(&[ROOT_FOLDER], &[]), Agents::addresses))
            .tool(reads(
                "tf_state_show",
                SHOW,
                with(&[STATE_ADDRESS, ROOT], &["address"]),
                Agents::object,
            ))
            .tool(reads("tf_outputs", OUTPUTS, with(&[ROOT], &[]), Agents::outputs))
            .tool(Tool::acts_outside("tf_test", TEST, with(&[TEST_FILE, ROOT], &[]), move |call| {
                test::planned(&tests, call)
            }))
    }
}

/// Whose credentials a run has, as far as a variable says it.
fn profile(environment: &Environment) -> Option<String> {
    let name = environment.get("AWS_PROFILE")?.to_string_lossy();
    (!name.is_empty()).then(|| name.into_owned())
}

/// The same for a question. The app isn't started by the person's shell, so what only that
/// sets is missing, and they would expect it.
fn credentials(profile: Option<&str>) -> String {
    match profile {
        Some(profile) => format!("AWS_PROFILE {}", escaped(profile)),
        None => "your default credentials (no AWS_PROFILE is set for Overterm; one that only \
                 your shell sets isn't used)"
            .to_owned(),
    }
}

type Asked = fn(&Agents, &Call) -> Result<String, ToolError>;

/// An answer isn't longer than an agent can take.
fn said(text: &str) -> Answer {
    const LONGEST: usize = 48 << 10;
    Answer::text(cut(text, LONGEST).into_owned())
}

type Argument = (&'static str, &'static str);

fn with(arguments: &[Argument], required: &[&str]) -> Value {
    let described = |(name, description): &Argument| {
        ((*name).to_owned(), json!({"type": "string", "description": description}))
    };
    let properties: serde_json::Map<_, _> = arguments.iter().map(described).collect();
    json!({"type": "object", "properties": properties, "required": required})
}

const ROOT: Argument =
    ("root", "The root, relative to the checkout. Optional when there is one root.");
const ROOT_FOLDER: Argument =
    ("root", "The root's folder, relative to the checkout. Optional when there is one root.");
const ROOT_LIKE: Argument = (
    "root",
    "The root's folder, relative to the checkout (envs/dev). Optional when there is one root.",
);
const ROOT_OR_PATHS: Argument = (
    "root",
    "The root, relative to the checkout. Optional when there is one root, or when path's folder is \
     it.",
);
const PLAN_FILE: Argument = (
    "path",
    "A plan file you saved, relative to the checkout (envs/dev/acme.tfplan). Without it: \
     Overterm's last plan of the root.",
);
const RUN_ID: Argument = ("id", "The run ID tf_plan returned.");
const ADDRESS: Argument = ("address", "The resource's address (module.net.aws_subnet.a[0]).");
const STATE_ADDRESS: Argument =
    ("address", "The object's address (module.net.aws_subnet.a[0]), as tf_state_list gives it.");
const WORKTREE: Argument = (
    "worktree",
    "Another worktree's folder name (main): compare with its last plan of this root instead.",
);
const TEST_FILE: Argument = (
    "file",
    "One test file, relative to the root (tests/acme.tftest.hcl). Optional: every test file.",
);

const OFF: &str = "Terraform is off in Overterm's settings (Settings ▸ Terraform).";
const INSTRUCTIONS: &str = include_str!("instructions.txt");

const ROOTS: &str = "The Terraform roots of your checkout: path, class (production, remote, local), workspace, backend, modules and who calls them.";
const FORMAT: &str = "Whether a root's .tf files pass terraform fmt, with the diff that would fix them. Writes nothing.";
const VALIDATE: &str = "terraform validate of a root, with no credential: its errors and warnings with file and line. Only where the root is initialised and its lock file unchanged from HEAD; it never runs init.";
const SUMMARY: &str = "A plan as a masked summary: Overterm's last plan of a root (no path), or a plan you saved (terraform plan -out=FILE inside the checkout). Counts, every destroy, replace and forget with its reason and what forces it, updates with the attribute paths that change, moves, imports, drift, outputs. Never a sensitive value.";
const PLAN: &str = "Starts Overterm's plan of a non-production root (terraform plan, no flags, -lock-timeout=0s): the person is asked the first time per root. Returns a run ID at once; a plan takes minutes — follow it with tf_run_status. Never applies.";
const DRIFT: &str = "Starts Overterm's drift check of a non-production root (terraform plan -refresh-only, -lock-timeout=0s): what the providers read now against the state — objects changed outside Terraform, outputs that changed. Asked as tf_plan is, the first time per root. Returns a run ID at once — follow it with tf_run_status. Never writes the state: accepting the drift is the person's.";
const STATUS: &str = "A run tf_plan or tf_drift started: running, failed (and why), or planned — then its masked summary.";
const RESOURCE: &str = "One resource of Overterm's last plan of a root: its masked attribute diff, what forces a replace and why, and what uses it — the resources and outputs reading it, what depends on it in a state read of the last 15 minutes, other roots reading this root's state.";
const WHY: &str = "The brief of a root's last failed plan or init, or of the lock that stopped it: diagnostics, the lock's holder, the log's last lines — masked.";
const COMPARE: &str = "What changed between two of Overterm's plans of a root and workspace, by address: changes that appeared or went, an action that changed (update → replace, riskier first), planned values that changed, outputs. Without “worktree”: this checkout's last plan against its previous one — what your last edit did. With it: against that worktree's last plan of the same root. Masked: a sensitive value is never given.";
const LIST: &str = "A root's state: the addresses of every object in it, grouped by module (terraform state list). Reads nothing sensitive.";
const SHOW: &str = "One object of a root's state, masked: its attributes as the state has them, every value Terraform marks sensitive — or that looks like a secret — masked. Not on production roots.";
const OUTPUTS: &str = "A root's outputs from its state: name, type and value — a sensitive output only said to be one, its value never given.";
const TEST: &str = "Runs terraform test in a root of your checkout and answers each run's status and each failure at its file and line. Test files whose every provider is mocked (mock_provider) run at once, without credentials; a test with a real provider creates real infrastructure, so the person is asked every time (never on production; on a remote root only where terraform.roots sets it writable).";

#[cfg(test)]
mod tests {
    use super::credentials;

    #[test]
    fn a_question_says_whose_credentials_a_run_has() {
        assert_eq!(credentials(Some("acme-dev")), "AWS_PROFILE acme-dev");
        assert!(credentials(None).contains("no AWS_PROFILE is set for Overterm"));
    }
}
