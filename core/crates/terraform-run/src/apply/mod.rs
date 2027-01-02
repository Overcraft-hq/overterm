//! A plan applied. Nothing else that Overterm starts changes a cloud by itself, and nobody
//! but a person starts it: there is no tool for it.
//!
//! - **Only a plan that Overterm has made and shown**, by its content: the file has no name
//!   any more, and its bytes are compared as it is handed to terraform.
//! - **Everything is as it was when it was planned** ([`Moved`]): the program and its
//!   version, the folder, the workspace, the backend, the lock file, what the repository brings
//!   of its providers, every variable. And it is a fresh one ([`Old`]).
//! - **All of that is looked at twice**, before the person is asked ([`Session::ready`]) and
//!   after they have said yes ([`Ready::apply`]). A yes is to the words that were shown:
//!   where they would be others by now, there is another question.
//! - **No two of Overterm's are at one state**, in whichever of its apps: they see each
//!   other's by what is written down ([`kept`]), for a backend may have no lock.
//! - **Nor any while the last state couldn't be saved** ([`Unsaved`]).
//! - **It never waits**: by the time it had its turn, the plan would be another one's.
//! - **It goes on without the app** ([`ApplyRun`]).

mod kept;
mod progress;
mod run;
mod unsaved;

use std::fmt;
use std::io;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use overterm_platform::process::{Command, Environment, Held, ProcessError, Stream};
use overterm_platform::sealed::SealedError;
use overterm_platform::{this_boot, this_machine};
use overterm_terraform::apply::{Beside, Place, Planned, Purpose, Question, Unfit, unfit};
use overterm_terraform::carried::Carried;
use overterm_terraform::disk::{Checkout, Root};
use overterm_terraform::marked::{Answer, Judged};
use overterm_terraform::risks::Risk;
use overterm_terraform::said::escaped;
use overterm_terraform::version::Version;

pub use self::kept::Unseen;
use self::kept::{Kept, Marker, Other, PROVIDERS, Same};
pub use self::progress::{Progress, Row, State};
pub(crate) use self::run::OnFound;
pub use self::run::{ApplyEnd, ApplyHow, ApplyNow, ApplyRun, Finding, Stop, Unsaid};
use self::unsaved::Lying;
pub use self::unsaved::Unsaved;
use crate::ask::{APPLY, Scope};
use crate::basis::Part;
use crate::environment;
use crate::long::real;
use crate::run::{Error, Refused, Terraform};
use crate::session::{PlanNow, PlanRun, Session, Shown};
use crate::turns::{Does, Place as Turn, Shared, Who};

/// What only the caller knows of the root. What is on the disk is read here, each time anew.
#[derive(Clone, Copy)]
pub struct Now<'n> {
    pub checkout: &'n Checkout,
    /// What the person has said of it by now ([`Marked::judge`]). It is asked last, right
    /// before terraform is let go: what is looked at before that can take a minute.
    ///
    /// [`Marked::judge`]: overterm_terraform::marked::Marked::judge
    pub judged: &'n (dyn Fn() -> Judged + Sync),
    /// What the repository brings by now of all that the plan started, agreed to or not. An
    /// apply starts the same.
    pub carried: &'n (dyn Fn() -> Option<Carried> + Sync),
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
    IsProductionNow(Answer),
    /// They have marked it otherwise at this very moment.
    MarkChanged,
    /// Terraform couldn't save this state before, or may not have, so it doesn't say what is
    /// there. With what to do about it.
    Unsaved(String),
    /// Another apply is at this state.
    Elsewhere(Box<Elsewhere>),
    /// Nobody can say whether there is one.
    Unseen(Unseen),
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

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Elsewhere {
    /// `envs/dev of acme`.
    pub place: String,
    /// This Overterm's own.
    pub is_ours: bool,
    /// The computer that it is on, where that is another one.
    pub machine: Option<String>,
    /// Or nobody can say whether it is at the same state: the settings of one of the two
    /// don't, and the roots have the same name.
    pub is_sure: bool,
    /// It has ended, on another computer, and its state isn't saved: what to do about that.
    pub unsaved: Option<String>,
    pub began: SystemTime,
    /// The file in which it is, for who has to delete it by hand.
    pub written_down: PathBuf,
    name: String,
}

impl Elsewhere {
    /// What the person is asked who says that the other computer [is
    /// gone](Session::its_computer_is_gone): a Mac's backup, say, was restored to another
    /// one. `None` where it is on this one. Nothing is concluded from its age: an apply may
    /// take a day.
    pub fn if_it_is_gone(&self) -> Option<String> {
        let machine = escaped(self.machine.as_deref()?);
        let zone = jiff::tz::TimeZone::system();
        let began = jiff::Timestamp::try_from(self.began).ok()?.to_zoned_datetime(zone);
        Some(format!(
            "An apply of {} was begun on the computer {machine}, on {}. Is that computer gone, \
             or is it this one, restored from a backup? If terraform still runs there, two \
             applies would write one state.",
            escaped(&self.place),
            began.strftime("%Y-%m-%d at %H:%M")
        ))
    }
}

/// Why a plan may be of something else than is there.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Old {
    Age(Duration),
    /// A file of the root's or of its modules' has something else in it, came or went.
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
    /// What came with the repository of its providers, and of terraform's own settings.
    Carried,
    /// By their names.
    Variables(Vec<String>),
    /// The lock file, the program or the code changed while it was made.
    Meanwhile,
}

/// What one look has found.
struct Look {
    question: Question,
    environment: Environment,
    can_outlive: bool,
    judged: Judged,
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
        // What an app has left that is gone by now is ours to follow, and has the turn.
        let _ = self.find_again(terraform.runs());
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

/// Whether no other apply is at the state of `own`, nor one there that couldn't save it; and
/// what may be so. Those of this app have a turn, and count all the same: that is only known
/// here.
fn is_free(
    session: &Session,
    terraform: &Terraform,
    own: &Marker,
    except: Option<&Kept>,
) -> Result<Vec<String>, NotApplied> {
    session.applies().iter().for_each(ApplyRun::look_after);
    let except = except.map(Kept::name);
    let others = Kept::others(&terraform.runs().folders, except).map_err(NotApplied::Unseen)?;
    let mut unsure = Vec::new();
    if own.identity().is_none() {
        unsure.push(
            "The settings don't say where the state is. An apply of the same root in another \
             worktree may be at this one."
                .to_owned(),
        );
    }
    for other in &others {
        let same = other.marker.state_against(own);
        if same == Same::No {
            continue;
        }
        let place = place(&other.marker);
        let is_sure = same == Same::Yes;
        let way = other.unsaved.as_ref().map(|unsaved| unsaved.way(other.marker.belongs()));
        // One that hasn't saved its state on another computer is nobody's here who could say
        // that it is saved.
        if other.goes_on || is_sure && way.is_some() && other.machine.is_some() {
            return Err(NotApplied::Elsewhere(Box::new(Elsewhere {
                place,
                is_ours: other.is_ours,
                machine: other.machine.clone(),
                is_sure,
                unsaved: way,
                began: other.marker.began(),
                written_down: other.path.clone(),
                name: other.name.clone(),
            })));
        }
        let Some(way) = way else { continue };
        if is_sure {
            return Err(NotApplied::Unsaved(format!("{way} It was applied in {place}.")));
        }
        unsure.push(format!(
            "In {place}, a root of the same name, a state isn't saved. The settings don't say \
             whether it is this one."
        ));
    }
    // Whichever workspace's: this one may fail too, and terraform would write over it.
    if let Some(lying) = Lying::in_folder(terraform.folder()) {
        let names_it = |other: &&Other| other.unsaved.as_ref().is_some_and(|it| it.names(&lying));
        let said = match others.iter().find(names_it) {
            Some(Other { unsaved: Some(unsaved), marker, .. }) => unsaved.way(marker.belongs()),
            _ => lying.said(),
        };
        return Err(NotApplied::Unsaved(said));
    }
    Ok(unsure)
}

/// `envs/dev of acme`.
fn place(marker: &Marker) -> String {
    let checkout = marker.checkout.file_name().unwrap_or_default().to_string_lossy();
    match &*marker.root {
        "" => checkout.into_owned(),
        root => format!("{root} of {checkout}"),
    }
}

/// What is written down of it. Before it is held there is no launcher.
fn marker(
    terraform: &Terraform,
    plan: &PlanRun,
    is_production: bool,
    held: Option<&Held>,
) -> Marker {
    let before = &plan.0.before;
    let identity = match &before.state {
        Shared::State(identity) => Some(identity.clone()),
        Shared::Folder(_) | Shared::Cache(_) => None,
    };
    let place = plan.place();
    let machine = this_machine();
    let since_1970 = SystemTime::now().duration_since(SystemTime::UNIX_EPOCH);
    Marker {
        launcher: held.map(|held| held.id().to_string()).unwrap_or_default(),
        boot: this_boot(),
        machine: machine.as_ref().map(|this| this.id.clone()),
        machine_name: machine.map(|this| this.name).filter(|name| !name.is_empty()),
        checkout: place.checkout.clone(),
        root: place.root.clone(),
        workspace: before.workspace.clone(),
        folder: before.folder.clone(),
        backend: identity.as_ref().map(|it| it.backend.clone()),
        location: identity.map(|it| it.location),
        tool: terraform.tool(),
        is_production,
        began: since_1970.unwrap_or_default().as_secs(),
        outlives_the_app: held.is_none_or(Held::outlives_the_app),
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
    // What needn't be waited for refuses at once.
    settle(session, terraform, plan, now)?;
    // Two that may take a minute each: the backend is asked, and a program started. What was
    // read before them is old after them.
    let root = root(plan, now)?;
    let before = &plan.0.before;
    let workspace = terraform.workspace(&root).await.map_err(NotApplied::Refused)?;
    if workspace != before.workspace {
        let (made, now) = (before.workspace.clone(), workspace.to_owned());
        return Err(NotApplied::Moved(Moved::Workspace { made, now }));
    }
    let version = terraform.version().await.map_err(NotApplied::Version)?;
    let made = shown(plan)?.plan.terraform_version.clone();
    if made.as_deref().and_then(Version::parse).as_ref() != Some(&version) {
        return Err(NotApplied::Moved(Moved::Version { made, now: version.to_string() }));
    }
    settle(session, terraform, plan, now)
}

fn root(plan: &PlanRun, now: &Now<'_>) -> Result<Root, NotApplied> {
    let place = plan.place();
    if now.checkout.top() != place.checkout {
        return Err(NotApplied::Moved(Moved::Folder));
    }
    now.checkout.root(&place.root).ok_or(NotApplied::Moved(Moved::Folder))
}

/// All that this computer says by itself, read now.
fn settle(
    session: &Session,
    terraform: &Terraform,
    plan: &PlanRun,
    now: &Now<'_>,
) -> Result<Look, NotApplied> {
    let shown = shown(plan)?;
    let (before, made) = (&plan.0.before, &shown.made);
    let planned = Planned {
        plan: &shown.plan,
        purpose: purpose(plan.scope()),
        is_of_some: matches!(plan.scope(), Scope::Only(_)),
        has_overrides: made.has_overrides,
    };

    let moved = |what| Err(NotApplied::Moved(what));
    let Some(basis) = &made.basis else { return moved(Moved::Meanwhile) };
    if real(terraform.folder().to_owned()) != real(before.folder.clone()) {
        return moved(Moved::Folder);
    }
    if terraform.program() != before.program {
        return moved(Moved::Program);
    }
    let root = root(plan, now)?;
    if root.backend() != before.backend {
        return moved(Moved::Backend);
    }
    let workspace = root.workspace.name().ok_or(NotApplied::Refused(Refused::OddWorkspace))?;
    if workspace != before.workspace {
        let (made, now) = (before.workspace.clone(), workspace.to_owned());
        return moved(Moved::Workspace { made, now });
    }
    let reaching = environment::Purpose::Reaching;
    let environment = terraform.environment(reaching, Some(workspace), terraform.folder());
    let changed = before.changed(&environment);
    if !changed.is_empty() {
        return moved(Moved::Variables(changed));
    }
    let old = |why| Err(NotApplied::Old(why));
    match basis.differs(&terraform.ground().now()) {
        Some(Part::LockFile) => return moved(Moved::LockFile),
        Some(Part::Program) => return moved(Moved::Program),
        Some(Part::Files) => return old(Old::Files),
        None => {}
    }
    // A clock that was set back says nothing of its age.
    match made.began.elapsed() {
        Ok(age) if age <= now.most_age => {}
        age => return old(Old::Age(age.unwrap_or_default())),
    }
    if session.is_behind(plan, &shown) {
        return old(Old::State);
    }
    // Whoever's they are, and wherever.
    let own = marker(terraform, plan, false, None);
    let unsure = is_free(session, terraform, &own, None)?;

    let can_outlive = terraform.runs().processes.can_outlive_the_app();
    let risks = risks(now.checkout, terraform);
    // A plan's file names its providers, and nothing tells the programs in their place apart.
    if (now.carried)() != made.carried {
        return moved(Moved::Carried);
    }
    // The last: a person may have marked it while all that was read.
    let judged = (now.judged)();
    let mark = judged.mark();
    if let Some(unfit) = unfit(&planned, mark) {
        return Err(NotApplied::Unfit(unfit));
    }
    if mark.is_production && !before.mark.is_production {
        return Err(NotApplied::IsProductionNow(judged.answer));
    }
    let place = plan.place();
    let checkout = now.checkout.top().file_name().map(|name| name.to_string_lossy());
    let state = before.backend.as_ref().map(|backend| backend.summary(workspace));
    let place = Place {
        root: place.name(),
        checkout: checkout.as_deref().unwrap_or("?"),
        workspace,
        state: state.as_deref(),
        judged: &judged,
        state_elsewhere: now.state_elsewhere,
    };
    let beside = Beside {
        risks,
        account: account(&environment),
        command: line(terraform),
        notes: unsure.into_iter().chain(notes(can_outlive)).collect(),
    };
    let question = Question::of(&planned, &place, beside);
    Ok(Look { question, environment, can_outlive, judged })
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
    format!("{} {} (this plan)", escaped(&terraform.tool()), APPLY.join(" "))
}

fn notes(can_outlive: bool) -> Vec<String> {
    let mut notes = vec![match can_outlive {
        true => "It runs by itself: quitting Overterm doesn't stop it, and Stop does.".to_owned(),
        false => "Here it ends with Overterm: whatever has started Overterm lets no program \
                  outlive it. Quitting would cut the apply off in the middle."
            .to_owned(),
    }];
    notes.push(
        "Where somebody else has the state's lock it waits ten seconds for it, and then changes \
         nothing."
            .to_owned(),
    );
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
        let _ = self.session.find_again(self.terraform.runs());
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
        self.session.all().followed.insert(kept.name().to_owned());
        let started = self.start_in(&kept, look, turn, now);
        if started.is_err() {
            kept.remove();
            self.session.all().followed.remove(kept.name());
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
        let runs = self.terraform.runs();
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
        let held = runs.processes.hold_launched(command, &kept.outcome(), PROVIDERS);
        let held = held.map_err(NotApplied::Start)?;
        if look.can_outlive && !held.outlives_the_app() {
            // The person was told that it does.
            return Err(NotApplied::Start(ProcessError::Refused("it would end with Overterm")));
        }
        let is_production = look.judged.mark().is_production;
        let marker = marker(&self.terraform, &self.plan, is_production, Some(&held));
        kept.write(&marker).map_err(NotApplied::Kept)?;
        // Of two apps that come here at once each sees the other's by now.
        is_free(&self.session, &self.terraform, &marker, Some(kept))?;
        if (now.judged)() != look.judged {
            return Err(NotApplied::MarkChanged);
        }
        let run = ApplyRun::begin(&self.session, runs, kept, marker, &shown, held, turn)?;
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
            Self::IsProductionNow(answer) => write!(
                out,
                "since it was planned this root counts as production ({answer}): plan it again"
            ),
            Self::MarkChanged => {
                out.write_str("since you were asked what is known of this root's marks has changed")
            }
            Self::Unsaved(way) => out.write_str(way),
            Self::Elsewhere(elsewhere) => write!(out, "{elsewhere}"),
            Self::Unseen(Unseen::Folder(error)) => {
                write!(out, "nobody can say which other applies there are: {error}")
            }
            Self::Unseen(Unseen::Marker(path)) => write!(
                out,
                "there is another apply, and what was written down of it can't be read, so it \
                 may be at this state: {}. Delete that file once you are sure that it has ended",
                escaped(&path.display().to_string())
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

impl fmt::Display for Elsewhere {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        let Self { place, is_ours, machine, is_sure, written_down, .. } = self;
        let who = if *is_ours { "Overterm" } else { "another Overterm" };
        match &self.unsaved {
            Some(way) => write!(out, "{way} It was applied in {}", escaped(place))?,
            None if *is_sure => {
                write!(out, "{who} is applying at this state, in {}", escaped(place))?;
            }
            // Another worktree's, or a root of another project with the same name.
            None => write!(
                out,
                "the settings don't say whether it is at this state: {who} is applying a root \
                 of the same name, in {}",
                escaped(place)
            )?,
        }
        match machine {
            Some(machine) => write!(
                out,
                " on the computer {}, by what was last seen of that: look there. If that \
                 computer is gone, say so. It is written down in {}",
                escaped(machine),
                escaped(&written_down.display().to_string())
            ),
            None => out.write_str(": wait for its end"),
        }
    }
}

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
            Self::Carried => out.write_str(
                "what the repository brings of its providers has changed since the plan",
            ),
            Self::Variables(names) => {
                let named: Vec<_> = names.iter().take(NAMED).map(|name| escaped(name)).collect();
                write!(out, "the environment has changed since the plan ({}", named.join(", "))?;
                match names.len().saturating_sub(NAMED) {
                    0 => out.write_str(")"),
                    more => write!(out, " and {more} more)"),
                }
            }
            Self::Meanwhile => {
                out.write_str("the code, the lock file or terraform changed while it was planned")
            }
        }
    }
}
