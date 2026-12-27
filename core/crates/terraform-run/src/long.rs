//! A plan and an init: they wait for their turn, say how far they are, and end.

use std::fmt;
use std::io;
use std::path::Path;
use std::pin::Pin;
use std::task::{Context, Poll};
use std::time::Duration;

use overterm_platform::process::{
    Cancel, Command, Environment, Exit, Finished, Keep, ProcessError, Run, Runner, Running, Signal,
};
use overterm_terraform::disk::Root;
use overterm_terraform::hidden::Hidden;

use crate::ask::{Ask, INIT};
use crate::environment::Purpose;
use crate::heard::{Board, Ears, Heard, Told};
use crate::run::{Error, Refused, Terraform, first_error};
use crate::turns::{Does, Place, Shared, Who};

/// How long a terraform has that was asked to end. It waits for what it is at, and
/// gives its lock back then: a lock that is left costs more than one that takes long.
const GRACE: Duration = Duration::from_secs(5 * 60);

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
    fn done(self, exit: Exit) -> Option<io::Result<Self::Done>>;
}

mod sealed {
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

    fn done(self, exit: Exit) -> Option<io::Result<()>> {
        exit.succeeded().then_some(Ok(()))
    }
}

impl<O: Out + Unpin> Work for Plan<O> {
    type Done = Planned<O::Plan>;
    const DOES: Does = Does::Plan;

    fn done(self, exit: Exit) -> Option<io::Result<Self::Done>> {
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
        if backend.as_ref().is_some_and(|it| matches!(&*it.kind, "cloud" | "remote")) {
            return Err(Refused::RunsElsewhere);
        }
        if root.has_changed_since_init() {
            return Err(Refused::BackendChanged);
        }
        let workspace = root.workspace.name().ok_or(Refused::OddWorkspace)?;
        let is_named = root.workspace.is_named();
        // Terraform makes one that isn't there, and then plans everything anew in it.
        if is_named && !root.local_workspaces.iter().any(|there| there == workspace) {
            let there = self.workspaces().await.map_err(Refused::Unlisted)?;
            if !there.iter().any(|there| there == workspace) {
                return Err(Refused::NoWorkspace(workspace.to_owned()));
            }
        }

        // Nobody may choose another while it waits. Before the first init there is none.
        let workspace_said = (is_named || W::DOES == Does::Plan).then_some(workspace);
        let purpose = Purpose::Reaching { workspace: workspace_said };
        let environment = self.environment(purpose, self.folder());
        let cache = (W::DOES == Does::Init).then(|| cache(&environment, self.folder())).flatten();
        let command =
            Command::new(self.program(), environment).args(arguments).directory(self.folder());
        let run = Run::new(command)
            .timeout(None)
            .stopped_by(Signal::Interrupt, GRACE)
            .keep_stdout(Keep::First(0));
        let identity = backend.and_then(|it| it.identity(workspace, self.folder()));
        let state =
            identity.map_or_else(|| Shared::Folder(self.folder().to_owned()), Shared::State);
        let shares = [Some(state), cache].into_iter().flatten().collect();
        let who = Who { does: W::DOES, folder: self.folder().to_owned() };
        let place = self.runs().turns.line_up(shares, who);
        let runner = self.runs().long.clone();
        Ok(Waiting(Some(Ready { runner, run, work, place })))
    }
}

/// The folder that inits leave the providers in for each other, by where it really is: it
/// isn't sure to stand two at a time. One that the person's CLI configuration names isn't
/// seen, for nobody opens that file.
fn cache(environment: &Environment, folder: &Path) -> Option<Shared> {
    let named = environment.get("TF_PLUGIN_CACHE_DIR").filter(|named| !named.is_empty())?;
    let cache = folder.join(named);
    Some(Shared::Cache(cache.canonicalize().unwrap_or(cache)))
}

/// A run that waits until no other is at its state, nor another init at its providers. Ready, it is started. Dropped, it
/// never is, and leaves the line.
#[must_use = "it starts when it is waited for"]
pub struct Waiting<W>(Option<Ready<W>>);

struct Ready<W> {
    runner: Runner,
    run: Run,
    work: W,
    place: Place,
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
        let Some(Ready { runner, run, work, place }) = self.0.take() else { return Poll::Pending };
        let board = Board::default();
        let mut ears = Ears::new(&board, &Hidden::default(), place);
        let running = runner.run(run.on_stdout(move |bytes| ears.hear(bytes)));
        Poll::Ready(Going { running, board, work })
    }
}

/// A run on its way. Dropped, it is asked to end, as by [`stop`](Self::stop), and the
/// state is free once it has.
#[must_use = "dropping it stops the run"]
pub struct Going<W> {
    running: Running,
    board: Board,
    work: W,
}

impl<W: Work> Going<W> {
    /// Waits for terraform to say something; `None` when it is over. All there is comes
    /// at once, so who draws it asks again when it has.
    pub async fn next(&self) -> Option<Heard> {
        self.board.next().await
    }

    /// Asks terraform to end, once however often it is pressed: a second interrupt
    /// makes it leave its lock behind. It ends in its own time.
    pub fn stop(&self) {
        self.stopper().cancel();
    }

    /// The same for somebody who doesn't have the run.
    pub fn stopper(&self) -> Cancel {
        self.running.canceller()
    }

    /// Waits for its end. It may take the plan out of its file, so not on the
    /// interface's thread.
    pub async fn ended(self) -> Result<Ended<W::Done>, Error> {
        let Self { running, board, work } = self;
        while board.next().await.is_some() {}
        let told = board.told();
        match running.await {
            Ok(ended) => Ok(Ended::of(ended, work, told)),
            // Before it had begun.
            Err(ProcessError::Cancelled) => {
                Ok(Ended { outcome: Outcome::Stopped, told, may_have_left_a_lock: false })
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
    /// It didn't end by itself: a state it had locked may be so still, in the person's
    /// own name.
    pub may_have_left_a_lock: bool,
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
        let outcome = match work.done(ended.exit) {
            Some(Ok(done)) => Outcome::Done(done),
            Some(Err(error)) => Outcome::Lost(error),
            None if ended.stopped.is_some() => Outcome::Stopped,
            None => Outcome::Failed(why::<W>(&ended, &told)),
        };
        // Terraform's own codes. A panic has another, and so has one that was killed.
        let may_have_left_a_lock = !matches!(ended.exit, Exit::Code(0..=2));
        Self { outcome, told, may_have_left_a_lock }
    }
}

fn why<W: Work>(ended: &Finished, told: &Told) -> String {
    if let Some(error) = told.errors().next() {
        return error.summary.clone();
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
