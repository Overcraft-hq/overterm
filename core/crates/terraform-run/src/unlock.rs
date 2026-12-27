//! A lock that its holder left behind, taken away. For a person's press, and no agent's.

use std::ffi::OsString;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use jiff::ZonedDateTime;
use overterm_masking::MASK;
use overterm_platform::process::{Command, Exit, Finished, Keep, Run, Signal, Stopped};
use overterm_terraform::apply::{Question, Unfit, typed};
use overterm_terraform::backend::{Backend, Identity};
use overterm_terraform::disk::{Checkout, Root, root_at};
use overterm_terraform::lock::Lock;
use overterm_terraform::marked::Judged;
use overterm_terraform::running::{Process, Running};
use overterm_terraform::said::escaped;

use crate::environment::Purpose;
use crate::log::{By, Went, What};
use crate::long::{is_hcp, real};
use crate::run::{Error, Refused, Terraform, failed};
use crate::session::Place as OfRoot;
use crate::turns::{Does, Place, Shared, Who};

/// Takes the lock and gives it back, for an address that nobody has. It starts no
/// provider, and would change nothing if there were one.
const PROBE: [&str; 7] = [
    "state",
    "rm",
    "-dry-run",
    "-lock=true",
    "-lock-timeout=0s",
    "-no-color",
    "terraform_data.overterm_lock_probe",
];

/// Before the lock's ID.
const UNLOCK: [&str; 3] = ["force-unlock", "-force", "-no-color"];

/// How long each of the two has, and then to end when it is asked to. One that is killed
/// may leave a lock of its own.
const TIME: Duration = Duration::from_secs(120);
const GRACE: Duration = Duration::from_secs(60);

/// Looks which terraforms run now, those in Overterm's own terminals too
/// (`overterm-activity` does). `None` where that can't be known. It is asked anew each
/// time that it matters.
pub type Look<'l> = &'l (dyn Fn() -> Option<Running> + Send + Sync);

/// What the person's marks say of the root, asked anew each time that it matters.
type Marks<'m> = &'m (dyn Fn() -> Judged + Send + Sync);

/// A lock that still holds the state, as a moment ago: what the person is asked about.
#[derive(Debug)]
pub struct Held {
    terraform: Terraform,
    checkout: Checkout,
    lock: Lock,
    backend: Backend,
    workspace: String,
    identity: Option<Identity>,
    /// Its root from the top of its checkout, as a person calls it.
    name: String,
    judged: Judged,
    unsure: Vec<Process>,
    of_others: Vec<u32>,
}

impl Terraform {
    /// Whether `lock`, by which a plan of `root` here was refused, still holds its state
    /// and may be taken away. `root` is what this folder of `checkout`'s says now. Nothing
    /// is changed.
    ///
    /// Only for a lock that terraform itself has named: a `.lock.info` file is none.
    pub async fn held(
        &self,
        checkout: &Checkout,
        root: &Root,
        lock: &Lock,
        judged: Marks<'_>,
        look: Look<'_>,
    ) -> Result<Held, NotUnlocked> {
        let (held, _) = self.look_at(checkout, root, lock, judged, look).await?;
        Ok(held)
    }

    /// Everything that is looked at, before the question and again after it.
    async fn look_at(
        &self,
        checkout: &Checkout,
        root: &Root,
        lock: &Lock,
        judged: Marks<'_>,
        look: Look<'_>,
    ) -> Result<(Held, Arc<Place>), NotUnlocked> {
        let judged = judged();
        if judged.is_writable == Some(false) {
            return Err(NotUnlocked::PlanOnly);
        }
        let backend = root.backend().ok_or(NotUnlocked::Unread)?;
        if is_hcp(&backend) {
            return Err(NotUnlocked::Hcps);
        }
        if backend.kind == "local" {
            return Err(NotUnlocked::Systems);
        }
        if !is_id(&lock.id) {
            return Err(NotUnlocked::NoId);
        }
        let workspace = self.workspace(root).await?.to_owned();
        let identity = backend.identity(&workspace, self.folder());
        // An init in this folder may be giving it another backend.
        let shares = identity.clone().map(Shared::State).into_iter().chain([self.own()]);
        let who = Who { does: Does::Unlock, folder: self.folder().to_owned() };
        let place = Arc::new(self.runs().turns.line_up(shares.collect(), who));
        if let Some(who) = place.behind() {
            return Err(NotUnlocked::Ours(who));
        }

        let folder = real(self.folder().to_owned());
        let path = folder.strip_prefix(checkout.top()).map(PathBuf::from).unwrap_or_default();
        let parts: Vec<_> = path.iter().map(|part| part.to_string_lossy()).collect();
        let name = if parts.is_empty() { ".".to_owned() } else { parts.join("/") };
        let (its, of) = (backend.clone(), workspace.clone());
        let here = Here { backend: its, workspace: of, identity, folder, path };
        let mut unsure = Vec::new();
        let Running { own, of_others } = look().ok_or(NotUnlocked::Unseen)?;
        for other in own {
            match here.is_on(&other, &self.runs().places.home) {
                Some(true) => return Err(NotUnlocked::Theirs(Box::new(other))),
                Some(false) => {}
                None => unsure.push(other),
            }
        }

        let ended = self.run_whole(PROBE.map(Into::into).into(), &workspace, &place).await;
        let lock = still(lock, ended, self.time(TIME))?;
        let (terraform, checkout) = (self.clone(), checkout.clone());
        let identity = here.identity;
        let held = Held {
            terraform,
            checkout,
            lock,
            backend,
            workspace,
            identity,
            name,
            judged,
            unsure,
            of_others,
        };
        Ok((held, place))
    }

    /// To its end or its time, whoever still waits for it: it takes a lock, or takes one
    /// away. The state is nobody else's until it is gone.
    async fn run_whole(
        &self,
        arguments: Vec<OsString>,
        workspace: &str,
        place: &Arc<Place>,
    ) -> Result<Finished, Error> {
        let runs = self.runs();
        runs.scratch.make().map_err(Error::Scratch)?;
        let environment = self.environment(Purpose::Reaching, Some(workspace), self.folder());
        let command =
            Command::new(self.program(), environment).args(arguments).directory(self.folder());
        let place = Arc::clone(place);
        let run = Run::new(command)
            .timeout(Some(self.time(TIME)))
            .stopped_by(Signal::Interrupt, GRACE)
            .uncancellable()
            .keep_stdout(Keep::First(0))
            .on_stdout(move |_| _ = &place);
        runs.long.run(run).await.map_err(Error::Start)
    }
}

impl Held {
    /// As it was said a moment ago: who has it, and since when.
    pub fn lock(&self) -> &Lock {
        &self.lock
    }

    pub fn workspace(&self) -> &str {
        &self.workspace
    }

    /// Whether whichever lock is there goes, also one that was taken since: the http
    /// backend is told no ID.
    pub fn is_any(&self) -> bool {
        self.lock.is_http || self.backend.kind == "http"
    }

    /// Those that run on this computer and may hold it, for nobody can say which state
    /// they are on.
    pub fn unsure(&self) -> &[Process] {
        &self.unsure
    }

    /// Another user's terraforms on this computer, by their numbers. What they are on
    /// isn't looked at.
    pub fn of_others(&self) -> &[u32] {
        &self.of_others
    }

    /// What the person is told of them before they say yes: that it can't be known, which
    /// isn't that nobody has the lock. `None` where there are none.
    pub fn not_known(&self) -> Option<String> {
        let mut said = Vec::new();
        for other in &self.unsure {
            // Windows tells nobody where a program works.
            let what = match place(other) {
                Some(_) => "Which state it is on",
                None => "Where it works",
            };
            said.push(format!(
                "{} runs on this computer. {what} can't be known here, so it may be the one that \
                 has the lock.",
                name(other)
            ));
        }
        match self.of_others.len() {
            0 => {}
            1 => said.push(
                "A terraform of another user's runs on this computer. What it is on isn't looked \
                 at, so it may be the one that has the lock."
                    .to_owned(),
            ),
            more => said.push(format!(
                "{more} terraforms of other users' run on this computer. What they are on isn't \
                 looked at, so one of them may have the lock."
            )),
        }
        (!said.is_empty()).then(|| said.join(" "))
    }

    /// What the person reads, and types: the root's name, whether it is production or not.
    pub fn question(&self, now: &ZonedDateTime) -> Question {
        let Self { lock, judged, .. } = self;
        let (name, id) = (escaped(&self.name), escaped(&lock.id));
        let mut lines = vec![format!("In {}", escaped(&self.checkout.top().to_string_lossy()))];
        lines.extend(judged.words());
        lines.push(format!("{}.", lock.said(now)));
        let age = lock.age(now.timestamp()).map(|age| format!(", held for {age}"));
        lines.push(format!("Its ID is {id}{}", age.unwrap_or_default()));
        lines.push("It was looked at a moment ago, and still holds the state.".to_owned());
        lines.push(
            "If that run still goes on, it and the next one write the state at the same time, and \
             one of them is lost. Take away only what you know was left behind."
                .to_owned(),
        );
        lines.push(self.not_known().unwrap_or_else(|| {
            "None of your terraforms on this computer is on this state. One in a container, or on \
             another computer, isn't seen."
                .to_owned()
        }));
        if self.is_any() {
            lines.push(
                "This backend is told no ID: whichever lock is there by then goes, also one that \
                 was taken since."
                    .to_owned(),
            );
        }
        let tool = self.terraform.program().file_stem().unwrap_or_default().to_string_lossy();
        lines.push(format!("{} {} {id}", escaped(&tool), UNLOCK.join(" ")));
        let badge = judged.badge().map(|badge| format!("{badge} · ")).unwrap_or_default();
        let state = self.identity.as_ref().map(|state| format!(" · {state}"));
        let workspace = escaped(&self.workspace);
        Question {
            title: format!("Force the state of {name} unlocked?"),
            scope: format!("{badge}{name} · {workspace}{}", state.unwrap_or_default()),
            lines,
            typed: Some(self.typed()),
            moves: None,
            button: "Force Unlock",
            is_production: judged.mark().is_production,
            is_destructive: true,
        }
    }

    fn typed(&self) -> String {
        typed(&self.name, &self.workspace)
    }

    /// Takes the lock away, now that the person has read the [`question`](Self::question)
    /// and `typed` the name. Everything is looked at once more, `root` as this folder says it
    /// now. Begun, it isn't stopped by whoever waits no longer.
    pub async fn unlock(
        self,
        root: &Root,
        typed: &str,
        judged: Marks<'_>,
        look: Look<'_>,
    ) -> Result<(), NotUnlocked> {
        if typed.trim() != self.typed() {
            return Err(NotUnlocked::NotTyped(self.typed()));
        }
        let Self { terraform, checkout, lock, backend, workspace, name, unsure, .. } = self;
        if root.backend().as_ref() != Some(&backend) || root.workspace.name() != Some(&workspace) {
            return Err(NotUnlocked::Moved);
        }
        let (now, place) = terraform.look_at(&checkout, root, &lock, judged, look).await?;
        let is_told = |other: &Process| unsure.iter().any(|told| told.number == other.number);
        if let Some(other) = now.unsure.into_iter().find(|other| !is_told(other)) {
            return Err(NotUnlocked::Theirs(Box::new(other)));
        }
        let of = OfRoot {
            checkout: checkout.top().to_owned(),
            root: if name == "." { String::new() } else { name },
            workspace: workspace.clone(),
        };
        let log = &terraform.runs().log;
        let what = What::Unlock(lock.id.clone());
        let logged = log.begin(what, of, By::Person, SystemTime::now());
        let mut arguments: Vec<OsString> = UNLOCK.map(Into::into).into();
        arguments.push(lock.id.into());
        let ended = terraform.run_whole(arguments, &workspace, &place).await;
        let gone = went(ended);
        match &gone {
            Ok(()) => log.end(logged, Went::Well, "the lock is gone"),
            Err(why) => log.end(logged, Went::Badly, &why.to_string()),
        }
        gone
    }
}

fn went(ended: Result<Finished, Error>) -> Result<(), NotUnlocked> {
    let ended = ended.map_err(NotUnlocked::Failed)?;
    match ended.exit {
        Exit::Code(0) => Ok(()),
        Exit::Code(1) if ended.stopped.is_none() => {
            Err(NotUnlocked::Failed(failed("terraform force-unlock", &ended)))
        }
        _ => Err(NotUnlocked::Unknown),
    }
}

/// What the probe says of `lock`: the same as it is now.
fn still(lock: &Lock, ended: Result<Finished, Error>, time: Duration) -> Result<Lock, NotUnlocked> {
    /// It locks before it looks: a state with nothing in it was locked, and given back.
    const NO_STATE: &str = "No state file was found!";
    const NAME: &str = "terraform state rm";
    let ended = ended.map_err(NotUnlocked::Unchecked)?;
    match ended.stopped {
        Some(Stopped::TimedOut) => {
            return Err(NotUnlocked::Unchecked(Error::TimedOut(NAME, time)));
        }
        Some(_) => return Err(NotUnlocked::Unchecked(Error::Stopped)),
        None => {}
    }
    if ended.exit.succeeded() {
        return Err(NotUnlocked::Released);
    }
    let said = String::from_utf8_lossy(&ended.stderr);
    match Lock::in_text(&said) {
        Some(now) if now.id == lock.id => Ok(now),
        Some(now) => Err(NotUnlocked::Another(Box::new(now))),
        None if ended.exit == Exit::Code(1) && said.trim_start().starts_with(NO_STATE) => {
            Err(NotUnlocked::Released)
        }
        None => Err(NotUnlocked::Unchecked(failed(NAME, &ended))),
    }
}

/// Whether terraform can be given it: no flag, and nothing of it masked.
fn is_id(id: &str) -> bool {
    (1..=256).contains(&id.len())
        && id.bytes().all(|byte| byte.is_ascii_graphic())
        && !id.starts_with('-')
        && !id.contains(MASK)
}

/// The root whose state is locked.
struct Here {
    backend: Backend,
    workspace: String,
    identity: Option<Identity>,
    folder: PathBuf,
    /// From the top of its checkout.
    path: PathBuf,
}

/// The folder that it is about, as far as anybody can say.
fn place(process: &Process) -> Option<PathBuf> {
    let folder = match (&process.folder, &process.command.folder) {
        (Some(folder), Some(inner)) => folder.join(inner),
        (Some(folder), None) => folder.clone(),
        (None, Some(inner)) => PathBuf::from(inner),
        (None, None) => return None,
    };
    folder.is_absolute().then(|| real(folder))
}

/// `terraform apply (process 4242)`.
fn name(process: &Process) -> String {
    let Process { number, command, .. } = process;
    let operation = command.operation.as_deref().map(|it| format!(" {}", escaped(it)));
    format!("{}{} (process {number})", escaped(&command.tool), operation.unwrap_or_default())
}

impl Here {
    /// Whether `other` may hold this state's lock, `None` where nobody can say.
    fn is_on(&self, other: &Process, home: &Path) -> Option<bool> {
        if !other.command.may_lock() {
            return Some(false);
        }
        let folder = place(other)?;
        // The same root in another worktree: its state is this one more often than not.
        let is_twin = !self.path.as_os_str().is_empty() && folder.ends_with(&self.path);
        let is_above = other.command.is_everywhere && self.folder.starts_with(&folder);
        if folder == self.folder || is_twin || is_above {
            return Some(true);
        }
        let selects = other.selects.as_ref();
        if selects.is_some_and(|it| it.data_dir.is_some()) {
            // What its init wrote down is elsewhere.
            return None;
        }
        let root = root_at(&folder, home)?;
        let backend = root.backend()?;
        if backend.kind != self.backend.kind {
            return Some(false);
        }
        let is_same = |workspace| {
            let its = backend.identity(workspace, &folder)?;
            Some(*self.identity.as_ref()? == its)
        };
        match selects.and_then(|it| it.workspace.as_deref()) {
            Some(named) => is_same(named),
            // The one that is selected there now needn't be the one that it began with.
            None => match is_same(root.workspace.name()?)? {
                false if is_same(&self.workspace)? => None,
                is_same => Some(is_same),
            },
        }
    }
}

/// Why a lock is still there, or may be.
#[derive(Debug)]
pub enum NotUnlocked {
    /// Nothing runs in this root.
    Refused(Refused),
    /// By the person's mark: whoever only plans it writes nothing of its state.
    PlanOnly,
    /// The name that was to be typed is this one.
    NotTyped(String),
    /// HCP Terraform's own.
    Hcps,
    /// The local backend's.
    Systems,
    /// Files that weren't read may name another backend.
    Unread,
    NoId,
    /// Overterm's own run has the state's turn, and so the lock.
    Ours(Who),
    /// It may hold it.
    Theirs(Box<Process>),
    /// Nobody can say what runs here.
    Unseen,
    /// There is none any more.
    Released,
    /// This one holds the state now.
    Another(Box<Lock>),
    /// The root's backend or workspace is another than when it was asked about.
    Moved,
    /// It wasn't found out. A probe that didn't end by itself may have left a lock.
    Unchecked(Error),
    /// Terraform's answer.
    Failed(Error),
    /// It didn't end by itself: the lock is gone, or isn't.
    Unknown,
}

impl From<Refused> for NotUnlocked {
    fn from(refused: Refused) -> Self {
        Self::Refused(refused)
    }
}

impl fmt::Display for NotUnlocked {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Refused(refused) => write!(out, "{refused}"),
            Self::PlanOnly => write!(out, "{}", Unfit::PlanOnly),
            Self::NotTyped(name) => {
                write!(out, "the name that was typed isn't {}: nothing was unlocked", escaped(name))
            }
            Self::Hcps => out.write_str("the lock is HCP Terraform's: unlock the workspace there"),
            Self::Systems => out.write_str(
                "a local state's lock goes with the program that has it: a terraform still runs, \
                 and there is nothing to unlock",
            ),
            Self::Unread => out.write_str(
                "not all of this root could be read, so nobody can say where its state is",
            ),
            Self::NoId => out.write_str("terraform named no ID that the lock can be unlocked by"),
            Self::Ours(who) => write!(
                out,
                "Overterm's own terraform {} is on its way here and may have the lock: let it \
                 finish, or stop it",
                who.does
            ),
            Self::Theirs(other) => write!(
                out,
                "{} runs on this computer and may have the lock: let it finish, or stop it there",
                name(other)
            ),
            Self::Unseen => out.write_str(
                "what runs on this computer can't be told, and a terraform here may have the lock",
            ),
            Self::Released => out.write_str("the lock was given back: there is nothing to unlock"),
            Self::Another(lock) => write!(
                out,
                "the lock has changed hands: it is {}'s now, with the ID {}. Nothing was unlocked",
                escaped(lock.who.as_deref().unwrap_or("somebody else")),
                escaped(&lock.id)
            ),
            Self::Moved => out.write_str(
                "this root has another backend or workspace now than the one that was looked at",
            ),
            Self::Unchecked(error) => {
                write!(out, "whether the lock is still held can't be told: {error}")
            }
            Self::Failed(error) => write!(out, "the lock wasn't taken away: {error}"),
            Self::Unknown => out.write_str(
                "terraform didn't end by itself: the lock may be gone or still there. A plan will \
                 tell",
            ),
        }
    }
}

impl std::error::Error for NotUnlocked {}

#[cfg(test)]
mod tests {
    use super::*;

    /// These, and no third.
    #[test]
    fn the_two_lines_there_are() {
        assert_eq!(
            PROBE.join(" "),
            "state rm -dry-run -lock=true -lock-timeout=0s -no-color \
             terraform_data.overterm_lock_probe"
        );
        assert_eq!(UNLOCK.join(" "), "force-unlock -force -no-color");
    }

    #[test]
    fn an_id_is_one_word_and_no_flag() {
        let long = "a".repeat(256);
        for id in ["5b1d0c7e-acme-0000-0000-00000000beef", "1762601234567890", "a", &long] {
            assert!(is_id(id), "{id}");
        }
        let longer = "a".repeat(257);
        let masked = format!("5b1d{MASK}");
        for id in ["", "-force", "-lock=false", "a b", "a\n", "a\0", "\u{e4}", &longer, &masked] {
            assert!(!is_id(id), "{id:?}");
        }
    }
}
