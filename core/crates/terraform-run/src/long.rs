//! A plan and an init: they wait for their turn, say how far they are, and end. A test
//! ([`crate::test`]) does the last two.

use std::fmt;
use std::io;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::{Arc, OnceLock};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};

use overterm_platform::process::{
    Cancel, Command, Environment, Exit, Finished, Keep, ProcessError, Run, Runner, Running, Signal,
};
use overterm_terraform::backend::Backend;
use overterm_terraform::disk::Root;
use overterm_terraform::hidden::Hidden;

use crate::ask::{Ask, INIT};
use crate::environment::Purpose;
use crate::heard::{Board, Ears, Ending, Heard, Told};
use crate::run::{Error, Refused, Terraform, first_error};
use crate::turns::{Does, Place, Shared, Who};

/// How long a terraform has that was asked to end: as long as it lives. It waits for what
/// it is at, gives its lock back and takes away what a test made, which can take longer
/// than anybody would guess. Cut off, it leaves a lock, or things that cost money and that
/// no state knows. The platform wants a number, so a hundred years.
pub(crate) const NO_LIMIT: Duration = Duration::from_secs(100 * 365 * 24 * 60 * 60);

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
pub struct Plan<O>(O);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Planned<P> {
    pub plan: P,
    pub has_changes: bool,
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

    fn done(self, exit: Exit, _: &Told) -> Option<io::Result<Self::Done>> {
        let has_changes = match exit {
            Exit::Code(0) => false,
            Exit::Code(2) => true,
            _ => return None,
        };
        Some(self.0.take().map(|plan| Planned { plan, has_changes }))
    }
}

impl Terraform {
    /// Downloads what `root` needs, by its lock file, which is left as it is. `root` is
    /// what this folder says now.
    pub async fn init(&self, root: &Root) -> Result<Waiting<Init>, Refused> {
        self.line_up(root, Init(()), INIT.map(Into::into).into()).await
    }

    /// Plans `root`, which is what this folder says now, into `out`.
    pub async fn plan<O: Out + Unpin>(
        &self,
        root: &Root,
        ask: &Ask,
        out: O,
    ) -> Result<Waiting<Plan<O>>, Refused> {
        let arguments = ask.arguments(out.path())?;
        self.line_up(root, Plan(out), arguments).await
    }

    async fn line_up<W: Work>(
        &self,
        root: &Root,
        work: W,
        arguments: Vec<std::ffi::OsString>,
    ) -> Result<Waiting<W>, Refused> {
        let backend = root.backend();
        if backend.as_ref().is_some_and(is_hcp) {
            return Err(Refused::RunsElsewhere);
        }
        let workspace = self.workspace(root).await?;
        // Nobody may choose another while it waits. Before the first init there is none.
        let is_said = root.workspace.is_named() || W::DOES == Does::Plan;
        let environment =
            self.environment(Purpose::Reaching, is_said.then_some(workspace), self.folder());
        let is_init = W::DOES == Does::Init;
        let cache = is_init.then(|| cache(&environment, self.folder())).flatten();
        let command =
            Command::new(self.program(), environment).args(arguments).directory(self.folder());
        let run = Run::new(command)
            .timeout(None)
            .stopped_by(Signal::Interrupt, NO_LIMIT)
            .keep_stdout(Keep::First(0));
        let identity = backend.and_then(|it| it.identity(workspace, self.folder()));
        let own = (is_init || identity.is_none()).then(|| self.own());
        let shares = [identity.map(Shared::State), own, cache].into_iter().flatten().collect();
        let who = Who { does: W::DOES, folder: self.folder().to_owned() };
        let place = self.runs().turns.line_up(shares, who);
        let runner = self.runs().long.clone();
        Ok(Waiting(Some(Ready { runner, run, work, place })))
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
    pub(crate) run: Run,
    pub(crate) work: W,
    pub(crate) place: Place,
}

impl<W> Ready<W> {
    /// Once it has the turn.
    pub(crate) fn start(self) -> Going<W> {
        let Self { runner, run, work, place } = self;
        let board = Board::default();
        let mut ears = Ears::new(&board, &Hidden::default(), place);
        let running = runner.run(run.on_stdout(move |bytes| ears.hear(bytes)));
        let stopper = Stopper { cancel: running.canceller(), board, since: Arc::default() };
        Going { running, stopper: StopsWhenDropped(stopper), work }
    }
}

impl<W> Waiting<W> {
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

/// Asks a run to end and sees how far it is with that, for who doesn't have it: a button,
/// or a list of what still goes. It works after the run was dropped too. Clones are the
/// same one.
#[derive(Clone)]
pub struct Stopper {
    cancel: Cancel,
    board: Board,
    since: Arc<OnceLock<Instant>>,
}

impl Stopper {
    /// Asks terraform to end, once however often it is pressed: a second interrupt
    /// makes it leave its lock behind, and what a test made. It ends in its own time,
    /// however long that is.
    pub fn stop(&self) {
        self.since.get_or_init(Instant::now);
        self.cancel.cancel();
    }

    /// `None` before it was asked to, and when it has ended.
    pub fn ending(&self) -> Option<Ending> {
        self.board.ending(*self.since.get()?)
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
        self.stopper.0.board.next().await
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
        let Self { running, stopper, work } = self;
        let board = &stopper.0.board;
        while board.next().await.is_some() {}
        let told = board.told();
        match running.await {
            Ok(ended) => Ok(Ended::of(ended, work, told)),
            // Before it had begun.
            Err(ProcessError::Cancelled) => {
                Ok(Ended { outcome: Outcome::Stopped, told, was_cut_off: false })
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
    /// It didn't end by itself. A state it had locked may be so still, in the person's own
    /// name, and what a test had made may still be there.
    pub was_cut_off: bool,
}

/// The exit code says which, and nothing else does.
#[derive(Debug)]
pub enum Outcome<T> {
    Done(T),
    /// It went well, and the plan can't be had: it is too large, or gone.
    Lost(io::Error),
    /// As it was asked to. One that was done all the same is done.
    Stopped,
    /// With the first of its errors.
    Failed(String),
}

impl<T> Ended<T> {
    fn of<W: Work<Done = T>>(ended: Finished, work: W, told: Told) -> Self {
        let outcome = match work.done(ended.exit, &told) {
            Some(Ok(done)) => Outcome::Done(done),
            Some(Err(error)) => Outcome::Lost(error),
            None if ended.stopped.is_some() => Outcome::Stopped,
            None => Outcome::Failed(why::<W>(&ended, &told)),
        };
        // Terraform's own codes. A panic has another, and so has one that was killed.
        let has_ended = matches!(ended.exit, Exit::Code(0..=2)) && told.unfinished.is_empty();
        Self { outcome, told, was_cut_off: !has_ended }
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

impl fmt::Debug for Stopper {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        write!(out, "Stopper(ending: {:?})", self.ending())
    }
}

impl<W> fmt::Debug for Going<W> {
    fn fmt(&self, out: &mut fmt::Formatter) -> fmt::Result {
        write!(out, "Going({:?})", self.running)
    }
}
