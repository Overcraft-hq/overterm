//! A plan and an init: they wait for their turn, say how far they are, and end. A test
//! ([`crate::test`]) does the last two.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::task::{Context, Poll};

use overterm_platform::process::{
    Command, Environment, Exit, Finished, Insist, ProcessError, Runner, Running, Stopped,
};
use overterm_terraform::backend::Backend;
use overterm_terraform::disk::Root;
use overterm_terraform::hidden::Hidden;

use crate::ask::{self, Ask};
use crate::basis::{Basis, Ground};
use crate::ending::{Early, Ending, Holds, Stopper, left_behind};
use crate::environment::Purpose;
use crate::heard::{Board, Ears, Heard, Told};
use crate::run::{Error, Refused, Terraform, first_error};
use crate::turns::{Does, Place, Shared, Who};

/// Where a plan is written: a file that isn't there yet, in a folder of this user's
/// alone.
///
/// What it is on each system is the platform's. Here is only when it is taken: after an
/// exit code that says there is a plan, for a plan that failed may have written one too.
/// Let go of without that, it takes away what is there.
pub trait Out {
    /// The plan, out of everybody else's reach.
    type Plan;

    fn path(&self) -> &Path;

    /// Takes the plan out of the file. Whoever reads it reads by position: where the
    /// last one left off is one place for all on macOS, and each one's own on Linux.
    fn take(self) -> io::Result<Self::Plan>;
}

/// What a run is for, and what it leaves.
pub trait Work: sealed::Sealed + Unpin {
    type Done;

    #[doc(hidden)]
    const DOES: Does;

    /// It has its turn, and terraform isn't started yet.
    #[doc(hidden)]
    fn begins(&mut self) {}

    /// `None` where the exit code says that it failed.
    #[doc(hidden)]
    fn done(self, exit: Exit, told: &Told) -> Option<io::Result<Self::Done>>;
}

pub(crate) mod sealed {
    pub trait Sealed {}
    impl Sealed for super::Init {}
    impl<O> Sealed for super::Plan<O> {}
}

/// It leaves the providers, the modules and what it writes down in `.terraform`.
#[derive(Debug)]
pub struct Init(());

#[derive(Debug)]
pub struct Plan<O> {
    out: O,
    ground: Ground,
    before: Option<Basis>,
}

#[derive(Clone, Debug)]
pub struct Planned<P> {
    pub plan: P,
    pub has_changes: bool,
    /// What it was made with; `None` where that changed meanwhile. It can be read all the
    /// same, and isn't applied.
    pub basis: Option<Basis>,
}

impl Work for Init {
    type Done = ();
    const DOES: Does = Does::Init;

    fn done(self, exit: Exit, _: &Told) -> Option<io::Result<()>> {
        exit.succeeded().then_some(Ok(()))
    }
}

impl<O: Out + Unpin> Work for Plan<O> {
    type Done = Planned<O::Plan>;
    const DOES: Does = Does::Plan;

    fn begins(&mut self) {
        self.before = Some(self.ground.now());
    }

    fn done(self, exit: Exit, _: &Told) -> Option<io::Result<Self::Done>> {
        let has_changes = match exit {
            Exit::Code(0) => false,
            Exit::Code(2) => true,
            _ => return None,
        };
        let now = self.ground.now();
        let basis = self.before.filter(|before| before.differs(&now).is_none());
        Some(self.out.take().map(|plan| Planned { plan, has_changes, basis }))
    }
}

impl Terraform {
    /// Downloads what `root` needs, by its lock file, which is left as it is. `root` is
    /// what this folder says now. `settings` are files with its backend's, from the folder.
    pub async fn init(&self, root: &Root, settings: &[String]) -> Result<Waiting<Init>, Refused> {
        self.line_up(root, Init(()), ask::init(settings)?, Purpose::Reaching).await
    }

    /// The same without its backend and without anything of the person's: enough for a
    /// validate, and nobody is asked. The caller has seen that there is nothing in it to ask
    /// about ([`Fetches::is_new_beside`](overterm_terraform::fetch::Fetches::is_new_beside)).
    pub async fn prepare(&self, root: &Root) -> Result<Waiting<Init>, Refused> {
        self.runs().scratch.make().map_err(Refused::Scratch)?;
        let arguments = ask::PREPARE.map(std::ffi::OsString::from).into();
        self.line_up(root, Init(()), arguments, Purpose::Fetching).await
    }

    /// Plans `root`, which is what this folder says now, into `out`.
    pub async fn plan<O: Out + Unpin>(
        &self,
        root: &Root,
        ask: &Ask,
        out: O,
    ) -> Result<Waiting<Plan<O>>, Refused> {
        let arguments = ask.arguments(out.path())?;
        self.line_up(
            root,
            Plan { out, ground: self.ground(), before: None },
            arguments,
            Purpose::Reaching,
        )
        .await
    }

    async fn line_up<W: Work>(
        &self,
        root: &Root,
        work: W,
        arguments: Vec<std::ffi::OsString>,
        purpose: Purpose,
    ) -> Result<Waiting<W>, Refused> {
        let backend = root.backend();
        if backend.as_ref().is_some_and(is_hcp) {
            return Err(Refused::RunsElsewhere);
        }
        self.reads(root)?;
        let workspace = self.workspace(root).await?;
        // Nobody may choose another while it waits. Before the first init there is none.
        let is_said =
            purpose == Purpose::Reaching && (root.workspace.is_named() || W::DOES == Does::Plan);
        let environment = self.environment(purpose, is_said.then_some(workspace), self.folder());
        let is_init = W::DOES == Does::Init;
        let cache = is_init.then(|| cache(&environment, self.folder())).flatten();
        let command =
            Command::new(self.program(), environment).args(arguments).directory(self.folder());
        let identity = backend.and_then(|it| it.identity(workspace, self.folder()));
        let own = (is_init || identity.is_none()).then(|| self.own());
        let shares = [identity.map(Shared::State), own, cache].into_iter().flatten().collect();
        let who = Who { does: W::DOES, folder: self.folder().to_owned() };
        let place = self.runs().turns.line_up(shares, who);
        let runner = self.runs().long.clone();
        let holds = if is_init { Holds::Folder } else { Holds::Lock };
        Ok(Waiting(Some(Ready { runner, command, holds, work, place })))
    }

    pub(crate) fn ground(&self) -> Ground {
        let (program, folder) = (self.program().to_owned(), self.folder().to_owned());
        Ground { program, folder, home: self.runs().places.home.clone() }
    }

    /// What a plan and an apply of `root` have to themselves: its state, or the folder where
    /// nobody can say which that is.
    pub(crate) fn state_of(&self, root: &Root, workspace: &str) -> Shared {
        let identity = root.backend().and_then(|it| it.identity(workspace, self.folder()));
        identity.map_or_else(|| self.own(), Shared::State)
    }

    /// What `init` keeps in this folder.
    pub(crate) fn own(&self) -> Shared {
        Shared::Folder(real(self.folder().to_owned()))
    }
}

/// Whether the root is HCP Terraform's, or a Terraform Enterprise's.
pub(crate) fn is_hcp(backend: &Backend) -> bool {
    matches!(&*backend.kind, "cloud" | "remote")
}

/// Why no init of `root` is even asked about: it would be refused after the yes.
pub fn no_init(root: &Root) -> Option<Refused> {
    if root.backend().as_ref().is_some_and(is_hcp) {
        return Some(Refused::RunsElsewhere);
    }
    root.has_changed_since_init().then_some(Refused::BackendChanged)
}

/// The same of its tests.
pub fn no_test(root: &Root) -> Option<Refused> {
    root.backend().as_ref().is_some_and(is_hcp).then_some(Refused::TestsElsewhere)
}

/// Without links, where it is there.
pub(crate) fn real(path: PathBuf) -> PathBuf {
    path.canonicalize().unwrap_or(path)
}

/// The folder that inits leave the providers in for each other, by where it really is: it
/// isn't sure to stand two at a time. One that the person's CLI configuration names isn't
/// seen, for nobody opens that file.
fn cache(environment: &Environment, folder: &Path) -> Option<Shared> {
    let named = environment.get("TF_PLUGIN_CACHE_DIR").filter(|named| !named.is_empty())?;
    Some(Shared::Cache(real(folder.join(named))))
}

/// A run that waits until no other is at its state, nor another init at its providers.
/// Ready, it is started. Dropped, it never is, and leaves the line.
#[must_use = "it starts when it is waited for"]
pub struct Waiting<W>(Option<Ready<W>>);

pub(crate) struct Ready<W> {
    pub(crate) runner: Runner,
    pub(crate) command: Command,
    pub(crate) holds: Holds,
    pub(crate) work: W,
    pub(crate) place: Place,
}

impl<W: Work> Ready<W> {
    /// Once it has the turn.
    pub(crate) fn start(self) -> Going<W> {
        let Self { runner, command, holds, mut work, place } = self;
        work.begins();
        let insist = Insist::new();
        let run = holds.run(command, &insist);
        let board = Board::default();
        let mut ears = Ears::new(&board, &Hidden::default(), place);
        let running = runner.run(run.on_stdout(move |bytes| ears.hear(bytes)));
        let stopper = Stopper::new(running.canceller(), insist, board, holds);
        Going { running, stopper: StopsWhenDropped(stopper), work }
    }
}

impl<W> Waiting<W> {
    /// Waits for its turn, and starts nothing: awaited itself, it starts at once then.
    pub async fn turn(&self) {
        if let Some(ready) = &self.0 {
            ready.place.turn().await;
        }
    }

    /// Whose run it waits for, of Overterm's own. That one may change while it waits, as
    /// others before it go; asked again, it is the one of now.
    pub fn behind(&self) -> Option<Who> {
        self.0.as_ref()?.place.behind()
    }
}

impl<W: Work> Future for Waiting<W> {
    type Output = Going<W>;

    fn poll(mut self: Pin<&mut Self>, context: &mut Context) -> Poll<Going<W>> {
        let ready = self.0.as_ref().expect("nobody waits for one that is started");
        if Pin::new(&mut ready.place.turn()).poll(context).is_pending() {
            return Poll::Pending;
        }
        self.0.take().map_or(Poll::Pending, |ready| Poll::Ready(ready.start()))
    }
}

struct StopsWhenDropped(Stopper);

impl Drop for StopsWhenDropped {
    fn drop(&mut self) {
        self.0.stop();
    }
}

/// A run on its way. Dropped, it is asked to end, as by [`stop`](Self::stop), and the
/// state is free once it has.
#[must_use = "dropping it stops the run"]
pub struct Going<W> {
    running: Running,
    stopper: StopsWhenDropped,
    work: W,
}

impl<W: Work> Going<W> {
    /// Waits for terraform to say something; `None` when it is over. All there is comes
    /// at once, so who draws it asks again when it has.
    pub async fn next(&self) -> Option<Heard> {
        self.stopper.0.board().next().await
    }

    /// [`Stopper::stop`].
    pub fn stop(&self) {
        self.stopper.0.stop();
    }

    /// [`Stopper::ending`].
    pub fn ending(&self) -> Option<Ending> {
        self.stopper.0.ending()
    }

    pub fn stopper(&self) -> Stopper {
        self.stopper.0.clone()
    }

    /// Waits for its end. It may take the plan out of its file, so not on the
    /// interface's thread.
    pub async fn ended(self) -> Result<Ended<W::Done>, Error> {
        let Self { running, stopper: StopsWhenDropped(ref stopper), work } = self;
        let board = stopper.board();
        while board.next().await.is_some() {}
        let told = board.told();
        match running.await {
            Ok(ended) => Ok(Ended::of(ended, work, told, stopper)),
            // Before it had begun.
            Err(ProcessError::Cancelled) => {
                let outcome = Outcome::Stopped;
                Ok(Ended { outcome, told, was_cut_off: false, left_behind: None })
            }
            Err(error) => Err(Error::Start(error)),
        }
    }
}

/// How a run ended, and what it told until then.
#[derive(Debug)]
pub struct Ended<T> {
    pub outcome: Outcome<T>,
    pub told: Told,
    /// It didn't end by itself, or a person cut it off.
    pub was_cut_off: bool,
    /// What that leaves, in words for the person: a lock in their own name, what a test
    /// had made. Also of one that was let go.
    pub left_behind: Option<String>,
}

/// The exit code says which, and nothing else does.
#[derive(Debug)]
pub enum Outcome<T> {
    Done(T),
    /// It went well, and the plan can't be had: it is too large, or gone.
    Lost(io::Error),
    /// As it was asked to. One that was done all the same is done.
    Stopped,
    /// The app quits, and it runs still: it was asked to end, and does so in its own time.
    /// Its plan is nobody's.
    LetGo,
    /// With the first of its errors.
    Failed(String),
}

impl<T> Ended<T> {
    fn of<W: Work<Done = T>>(ended: Finished, work: W, told: Told, stopper: &Stopper) -> Self {
        let is_let_go = ended.stopped == Some(Stopped::LetGo);
        let outcome = match work.done(ended.exit, &told) {
            _ if is_let_go => Outcome::LetGo,
            Some(Ok(done)) => Outcome::Done(done),
            Some(Err(error)) => Outcome::Lost(error),
            None if ended.stopped.is_some() => Outcome::Stopped,
            None => Outcome::Failed(why::<W>(&ended, &told)),
        };
        // Terraform's own codes. A panic has another, and so has one that was killed.
        let has_ended = matches!(ended.exit, Exit::Code(0..=2)) && told.unfinished.is_empty();
        // It came too late for one that was done.
        let is_cut_off =
            stopper.is_cut_off() && !matches!(outcome, Outcome::Done(_) | Outcome::Lost(_));
        let was_cut_off = is_cut_off || !(has_ended || is_let_go);
        let early = match was_cut_off {
            true => Some(Early::CutOff),
            false => is_let_go.then_some(Early::LetGo),
        };
        let left_behind = early.and_then(|early| left_behind(early, stopper.holds(), &told));
        Self { outcome, told, was_cut_off, left_behind }
    }
}

fn why<W: Work>(ended: &Finished, told: &Told) -> String {
    if let Some(error) = told.errors().next() {
        return error.summary.clone();
    }
    if let Some(tally) = &told.tests {
        return tally.said();
    }
    // One that doesn't know `-json` says so there.
    let (_, said) = first_error(&String::from_utf8_lossy(&ended.stderr));
    said.unwrap_or_else(|| format!("terraform {} failed ({})", W::DOES, ended.exit))
}

impl<W> fmt::Debug for Waiting<W> {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        write!(out, "Waiting(behind: {:?})", self.behind())
    }
}

impl<W> fmt::Debug for Going<W> {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        write!(out, "Going({:?})", self.running)
    }
}
