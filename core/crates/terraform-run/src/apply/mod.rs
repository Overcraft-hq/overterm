//! A plan applied. Nothing else that Overterm starts changes a cloud by itself, and nobody
//! but a person starts it: there is no tool for it.
//!
//! - **Only a plan that Overterm has made and shown**, by its content: the file has no name
//!   any more, and its bytes are compared as it is handed to terraform.
//! - **Everything is as it was when it was planned** ([`Moved`]): the program and its
//!   version, the folder, the workspace, the backend, the lock file, every variable. And it
//!   is a fresh one ([`Old`]).
//! - **All of that is looked at twice**, before the person is asked ([`Session::ready`]) and
//!   after they have said yes ([`Ready::apply`]). A yes is to the words that were shown:
//!   where they would be others by now, there is another question.
//! - **It never waits**: by the time it had its turn, the plan would be another one's.
//! - **It goes on without the app** ([`ApplyRun`]).

mod kept;
mod progress;
mod run;

use std::fmt;
use std::io;
use std::time::{Duration, SystemTime};

use overterm_platform::process::{Command, Environment, ProcessError, Stream};
use overterm_platform::sealed::SealedError;
use overterm_platform::this_boot;
use overterm_terraform::apply::{Beside, Mark, Place, Purpose, Question, Unfit, unfit};
use overterm_terraform::disk::{Checkout, Root};
use overterm_terraform::risks::Risk;
use overterm_terraform::said::escaped;
use overterm_terraform::version::Version;

use self::kept::{Kept, Marker};
pub use self::progress::{Progress, Row, State};
pub use self::run::{ApplyEnd, ApplyHow, ApplyNow, ApplyRun, Stop, Unsaid};
use crate::ask::{APPLY, Scope};
use crate::basis::Part;
use crate::environment;
use crate::long::real;
use crate::run::{Error, Refused, Terraform};
use crate::session::{PlanNow, PlanRun, Session, Shown};
use crate::turns::{Does, Place as Turn, Shared, Who};

/// What the root is now, each time anew.
#[derive(Clone, Copy, Debug)]
pub struct Now<'n> {
    pub checkout: &'n Checkout,
    /// What the plan's folder says.
    pub root: &'n Root,
    /// What the person has said of it.
    pub mark: Mark,
    /// Another worktree that has the state of this root, where this one has none.
    pub state_elsewhere: Option<&'n str>,
    /// How old a plan may be: terraform notices a state that was written since, and not
    /// what somebody has changed in the cloud.
    pub most_age: Duration,
}

impl Now<'_> {
    pub const MOST_AGE: Duration = Duration::from_secs(30 * 60);
}

/// What a person has said to the [`Question`].
#[derive(Clone, Copy, Debug, Default)]
pub struct Yes<'y> {
    /// Where it wants a name.
    pub typed: &'y str,
    /// To the sentence of its own.
    pub to_the_move: bool,
}

/// A plan that may be applied, once a person has said yes to its question.
pub struct Ready {
    session: Session,
    terraform: Terraform,
    plan: PlanRun,
    question: Question,
}

/// Why nothing was applied.
#[derive(Debug)]
pub enum NotApplied {
    Unfit(Unfit),
    /// The person has marked the root as production since it was planned.
    IsProductionNow,
    /// The plan isn't there: it isn't done, has failed, or was applied.
    NoPlan,
    Old(Old),
    Moved(Moved),
    /// Another run of Overterm's is at the state.
    Busy(Who),
    Refused(Refused),
    /// Which version the program is.
    Version(Error),
    /// Where it is written down couldn't be made.
    Kept(io::Error),
    File(SealedError),
    Start(ProcessError),
    /// Something else would be asked by now, and this is it.
    AskAgain(Box<Ready>),
    /// What was typed isn't the name.
    OtherName,
    NotAgreed,
}

/// Why a plan may be of something else than is there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Old {
    Age(Duration),
    /// A file of the root's or of its modules'.
    Files,
    /// By an apply of Overterm's, or another command that it saw.
    State,
}

/// What isn't as it was when it was planned.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Moved {
    Folder,
    Program,
    Version {
        made: Option<String>,
        now: String,
    },
    Workspace {
        made: String,
        now: String,
    },
    Backend,
    LockFile,
    /// By their names.
    Variables(Vec<String>),
    /// The lock file or the program changed while it was made.
    Meanwhile,
}

/// What one look has found.
struct Look {
    question: Question,
    environment: Environment,
    can_outlive: bool,
}

impl Session {
    /// Whether `plan` may be applied, and what the person is to be asked. `terraform` is that
    /// of the plan's folder, found anew.
    pub async fn ready(
        &self,
        terraform: &Terraform,
        plan: &PlanRun,
        now: &Now<'_>,
    ) -> Result<Ready, NotApplied> {
        // Its place in the line is given up again: the person may take their time.
        turn(terraform, plan)?;
        let (session, terraform, plan) = (self.clone(), terraform.clone(), plan.clone());
        let look = look(&session, &terraform, &plan, now).await?;
        Ok(Ready { session, terraform, plan, question: look.question })
    }
}

/// The state, for this alone until it is dropped. It isn't waited for.
fn turn(terraform: &Terraform, plan: &PlanRun) -> Result<Turn, NotApplied> {
    let who = Who { does: Does::Apply, folder: terraform.folder().to_owned() };
    let turn = terraform.runs().turns.line_up(vec![plan.0.before.state.clone()], who);
    match turn.behind() {
        Some(who) => Err(NotApplied::Busy(who)),
        None => Ok(turn),
    }
}

fn shown(plan: &PlanRun) -> Result<std::sync::Arc<Shown>, NotApplied> {
    match plan.now() {
        PlanNow::Planned(shown) if shown.is_there() => Ok(shown),
        _ => Err(NotApplied::NoPlan),
    }
}

fn purpose(scope: &Scope) -> Purpose {
    match scope {
        Scope::Destroy => Purpose::Destroy,
        Scope::Drift => Purpose::Drift,
        Scope::All | Scope::Only(_) | Scope::Replacing(_) => Purpose::Change,
    }
}

/// Everything but the plan's own bytes, which are looked at last.
async fn look(
    session: &Session,
    terraform: &Terraform,
    plan: &PlanRun,
    now: &Now<'_>,
) -> Result<Look, NotApplied> {
    let shown = shown(plan)?;
    let (before, made) = (&plan.0.before, &shown.made);
    let purpose = purpose(plan.scope());
    if let Some(unfit) = unfit(&shown.plan, purpose, now.mark, made.has_overrides) {
        return Err(NotApplied::Unfit(unfit));
    }
    if now.mark.is_production && !before.mark.is_production {
        return Err(NotApplied::IsProductionNow);
    }

    let moved = |what| Err(NotApplied::Moved(what));
    let Some(basis) = &made.basis else { return moved(Moved::Meanwhile) };
    if real(terraform.folder().to_owned()) != real(before.folder.clone()) {
        return moved(Moved::Folder);
    }
    if terraform.program() != before.program {
        return moved(Moved::Program);
    }
    if now.root.backend() != before.backend {
        return moved(Moved::Backend);
    }
    let workspace = terraform.workspace(now.root).await.map_err(NotApplied::Refused)?;
    if workspace != before.workspace {
        let made = before.workspace.clone();
        return moved(Moved::Workspace { made, now: workspace.to_owned() });
    }
    let purpose_of_it = environment::Purpose::Reaching;
    let environment = terraform.environment(purpose_of_it, Some(workspace), terraform.folder());
    let changed = before.changed(&environment);
    if !changed.is_empty() {
        return moved(Moved::Variables(changed));
    }
    let version = terraform.version().await.map_err(NotApplied::Version)?;
    let its = shown.plan.terraform_version.as_deref();
    if its.and_then(Version::parse).as_ref() != Some(&version) {
        return moved(Moved::Version { made: its.map(str::to_owned), now: version.to_string() });
    }
    match basis.differs(&terraform.ground().now()) {
        Some(Part::LockFile) => return moved(Moved::LockFile),
        Some(Part::Program) => return moved(Moved::Program),
        None => {}
    }

    let old = |why| Err(NotApplied::Old(why));
    // A clock that was set back says nothing of its age.
    match made.began.elapsed() {
        Ok(age) if age <= now.most_age => {}
        age => return old(Old::Age(age.unwrap_or_default())),
    }
    if now.checkout.last_written(terraform.folder()).is_none_or(|written| written > made.began) {
        return old(Old::Files);
    }
    if session.is_behind(plan, &shown) {
        return old(Old::State);
    }

    let can_outlive = terraform.runs().processes.can_outlive_the_app();
    let place = plan.place();
    let checkout = now.checkout.top().file_name().map(|name| name.to_string_lossy());
    let state = before.backend.as_ref().map(|backend| backend.summary(workspace));
    let place = Place {
        root: place.name(),
        checkout: checkout.as_deref().unwrap_or("?"),
        workspace,
        state: state.as_deref(),
        mark: now.mark,
        state_elsewhere: now.state_elsewhere,
    };
    let beside = Beside {
        risks: risks(now.checkout, terraform),
        account: account(&environment),
        command: line(terraform),
        notes: notes(can_outlive),
    };
    let question = Question::of(&shown.plan, purpose, &place, beside);
    Ok(Look { question, environment, can_outlive })
}

/// That a provider runs is nothing new to who has planned with it.
fn risks(checkout: &Checkout, terraform: &Terraform) -> Vec<String> {
    let Some(risks) = checkout.risks(terraform.folder()) else {
        return vec!["the code couldn't be read".to_owned()];
    };
    let said = risks.iter().filter(|risk| !matches!(risk, Risk::Provider(_)));
    said.map(Risk::to_string).collect()
}

/// Whose credentials it has, as far as a variable says it that is no secret.
fn account(environment: &Environment) -> Option<String> {
    let named = |name: &str| {
        let value = environment.get(name)?.to_str().filter(|value| !value.is_empty())?;
        Some(format!("{name} {value}"))
    };
    let region = named("AWS_REGION").or_else(|| named("AWS_DEFAULT_REGION"));
    let named: Vec<String> = [named("AWS_PROFILE"), region].into_iter().flatten().collect();
    (!named.is_empty()).then(|| named.join(", "))
}

fn line(terraform: &Terraform) -> String {
    let program = terraform.program().file_stem().map(|name| name.to_string_lossy());
    format!("{} {} (this plan)", escaped(&program.unwrap_or_default()), APPLY.join(" "))
}

fn notes(can_outlive: bool) -> Vec<String> {
    let mut notes = vec![match can_outlive {
        true => "It runs by itself: quitting Overterm doesn't stop it, and Stop does.".to_owned(),
        false => "Here it ends with Overterm: whatever has started Overterm lets no program \
                  outlive it. Quitting would cut the apply off in the middle."
            .to_owned(),
    }];
    if cfg!(windows) {
        notes.push(
            "While it runs, the plan's file is on the disk, with every secret that is in it."
                .to_owned(),
        );
    }
    notes
}

impl Ready {
    pub fn question(&self) -> &Question {
        &self.question
    }

    /// Applies it, now that a person has said `yes`. Everything is looked at once more, and
    /// `now` is the root as it is by then.
    pub async fn apply(&self, now: &Now<'_>, yes: Yes<'_>) -> Result<ApplyRun, NotApplied> {
        if self.question.typed.as_deref().is_some_and(|name| name != yes.typed) {
            return Err(NotApplied::OtherName);
        }
        if self.question.moves.is_some() && !yes.to_the_move {
            return Err(NotApplied::NotAgreed);
        }
        let turn = turn(&self.terraform, &self.plan)?;
        let look = look(&self.session, &self.terraform, &self.plan, now).await?;
        if look.question != self.question {
            return Err(NotApplied::AskAgain(Box::new(self.with(look.question))));
        }
        self.start(look, turn, now)
    }

    fn with(&self, question: Question) -> Self {
        let (session, terraform) = (self.session.clone(), self.terraform.clone());
        Self { session, terraform, plan: self.plan.clone(), question }
    }

    fn start(&self, look: Look, turn: Turn, now: &Now<'_>) -> Result<ApplyRun, NotApplied> {
        let kept = Kept::make(&self.terraform.runs().folders).map_err(NotApplied::Kept)?;
        let started = self.start_in(&kept, look, turn, now);
        if started.is_err() {
            kept.remove();
        }
        started
    }

    fn start_in(
        &self,
        kept: &Kept,
        look: Look,
        turn: Turn,
        now: &Now<'_>,
    ) -> Result<ApplyRun, NotApplied> {
        let (runs, before) = (self.terraform.runs(), &self.plan.0.before);
        let shown = shown(&self.plan)?;
        // Nobody else applies it meanwhile.
        let mut sealed = shown.sealed.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let plan = sealed.as_ref().ok_or(NotApplied::NoPlan)?;
        // The person's eyes were on what has these bytes.
        let lent = plan.plan().lend(kept.streams()).map_err(NotApplied::File)?;
        let stream = |path| kept.create(path).map(Stream::File).map_err(NotApplied::Kept);
        let command = Command::new(self.terraform.program(), look.environment)
            .args(APPLY)
            .arg(lent.name())
            .directory(self.terraform.folder())
            .stdout(stream(&kept.out())?)
            .stderr(stream(&kept.errors())?)
            .reading(lent);
        let held = runs.processes.hold_launched(command, &kept.outcome());
        let held = held.map_err(NotApplied::Start)?;
        if look.can_outlive && !held.outlives_the_app() {
            // The person was told that it does.
            return Err(NotApplied::Start(ProcessError::Refused("it would end with Overterm")));
        }
        let identity = match &before.state {
            Shared::State(identity) => Some(identity.clone()),
            Shared::Folder(_) | Shared::Cache(_) => None,
        };
        let place = self.plan.place();
        let since_1970 = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
        let marker = Marker {
            launcher: held.id().to_string(),
            boot: this_boot(),
            checkout: place.checkout.clone(),
            root: place.root.clone(),
            workspace: before.workspace.clone(),
            folder: before.folder.clone(),
            backend: identity.as_ref().map(|it| it.backend.clone()),
            location: identity.map(|it| it.location),
            is_production: now.mark.is_production,
            began: since_1970.unwrap_or_default().as_secs(),
            outlives_the_app: held.outlives_the_app(),
        };
        kept.write(&marker).map_err(NotApplied::Kept)?;
        let run = ApplyRun::begin(&self.session, runs, kept, &marker, &shown, held, turn)?;
        *sealed = None;
        Ok(run)
    }
}

impl fmt::Debug for Ready {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        write!(out, "Ready({:?}, {:?})", self.plan, self.question.title)
    }
}

impl fmt::Display for NotApplied {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Unfit(unfit) => write!(out, "{unfit}"),
            Self::IsProductionNow => out.write_str(
                "you have marked this root as production since it was planned: plan it again",
            ),
            Self::NoPlan => out.write_str("there is no plan any more: plan again"),
            Self::Old(old) => write!(out, "{old}: plan again"),
            Self::Moved(moved) => write!(out, "{moved}: plan again"),
            Self::Busy(who) => write!(out, "terraform {} is on its way at this state", who.does),
            Self::Refused(refused) => write!(out, "{refused}"),
            Self::Version(error) => write!(out, "which terraform this is can't be known: {error}"),
            Self::Kept(error) => {
                write!(out, "it can't be written down, so nobody could find it again: {error}")
            }
            Self::File(SealedError::Changed) => {
                out.write_str("the plan's file isn't what was shown: plan again")
            }
            Self::File(error) => write!(out, "the plan's file can't be read: {error}"),
            Self::Start(error) => write!(out, "{error}"),
            Self::AskAgain(_) => out.write_str("something has changed since you were asked"),
            Self::OtherName => out.write_str("that isn't the root's name"),
            Self::NotAgreed => out.write_str("nobody has agreed to move the state"),
        }
    }
}

impl std::error::Error for NotApplied {}

impl fmt::Display for Old {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Age(age) => write!(out, "the plan is {} min old", age.as_secs() / 60),
            Self::Files => out.write_str("the code has changed since the plan"),
            Self::State => out.write_str("the state was written since the plan"),
        }
    }
}

impl fmt::Display for Moved {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        /// So many variables are named.
        const NAMED: usize = 8;
        match self {
            Self::Folder => out.write_str("the plan is of another folder"),
            Self::Program => out.write_str("terraform isn't the program that made the plan"),
            Self::Version { made: Some(made), now } => {
                write!(out, "terraform {} made the plan, and here is {now} now", escaped(made))
            }
            Self::Version { made: None, .. } => {
                out.write_str("the plan doesn't say which terraform made it")
            }
            Self::Workspace { made, now } => write!(
                out,
                "the plan is of the workspace {}, and {} is selected now",
                escaped(made),
                escaped(now)
            ),
            Self::Backend => out.write_str("the backend has changed since the plan"),
            Self::LockFile => {
                out.write_str("the lock file has changed since the plan, and with it the providers")
            }
            Self::Variables(names) => {
                let named: Vec<_> = names.iter().take(NAMED).map(|name| escaped(name)).collect();
                write!(out, "the environment has changed since the plan ({}", named.join(", "))?;
                match names.len().saturating_sub(NAMED) {
                    0 => out.write_str(")"),
                    more => write!(out, " and {more} more)"),
                }
            }
            Self::Meanwhile => {
                out.write_str("the lock file or terraform changed while it was planned")
            }
        }
    }
}
