//! A second agent, proposed by the first (`task_start`), behind `agents.startTasks`: a
//! branch and what to do on it, on a card that opens New Task filled in, where the person
//! presses Create. It starts nothing, and hands the caller nothing but the branch, the
//! folder and the person's answer: no way to read, type into or stop the other agent.
//!
//! **Who asks** is the pane's key, never an argument. An agent that was started so is given
//! none of it ([`TaskHost::is_an_agents`]), so there are no chains. One proposal waits a
//! pane, from the card to the sheet's end, and a No holds ([`Holds`]).
//!
//! **What changed meanwhile.** The card may wait for ten minutes. What it said is read
//! again at its yes, and a proposal that isn't what it was then opens nothing.

use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use overterm_activity::agent::Agent;
use overterm_bridge::{Answer, Bridge, Call, Feature, Kind, Plan, Question, Tool, ToolError, Why};
use overterm_git::program::{Git, GitError};
use overterm_git::worktree;
use overterm_platform::process::Cancel;
use overterm_tasks::fields::Location;
use overterm_tasks::making::resolves;
use overterm_tasks::proposal::{
    self, BUTTON, DECLINED, Holds, LONGEST, MOST_OPEN, Made, NO_AGENT, NO_CHAINS, NOT_NOW, OFF,
    Proposal, Proposed, TOO_MANY, TOOL, WAITING,
};
use serde_json::{Value, json};

const INSTRUCTIONS: &str = "A second agent (Overterm): when part of the work is a task of its own, task_start proposes it — a branch and what the agent there should do — on a card for the person, who opens New Task filled in, changes what they like and presses Create. It starts nothing by itself and gives you no way to reach that agent. Propose only what the person asked for or plainly wants done separately, one at a time; after a No, go on without it.";

const DESCRIPTION: &str = "Proposes a second agent on its own worktree and branch of your repository. A card shows the person your text; Open New Task… fills in Overterm's New Task sheet, and only their Create starts it. Waits until they create it or say no (up to 10 minutes on the card, and 10 in the sheet), then returns the branch, the worktree's folder and what they changed. You can't choose its permissions, arguments, setup or isolation, and can't reach that agent afterwards. One proposal at a time; a declined one isn't asked again.";

/// The agent of a pane, as it is when it calls.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Caller {
    pub agent: Agent,
    /// Its process, and when that began.
    pub process: (u32, u64),
    /// Its tab's title, on one line and every character in sight.
    pub tab: String,
    /// Whether it runs in its own sandbox.
    pub is_isolated: bool,
}

/// What only the app knows, and does. It is called on a thread of the bridge's.
pub trait TaskHost: Send + Sync + 'static {
    /// None: no window has the pane, or no agent runs in it.
    fn caller(&self, pane: &str) -> Option<Caller>;
    /// Whether an agent's proposal made this pane, or the worktree that it is in. It is
    /// asked at every list of tools and answers at once.
    fn is_an_agents(&self, pane: &str) -> bool;
    /// The checkout that the pane works in.
    fn checkout(&self, pane: &str) -> Option<PathBuf>;
    /// How many tasks that were proposed from the pane or the checkout are open.
    fn open_tasks(&self, pane: &str, checkout: &Path) -> usize;
    /// Where new worktrees go.
    fn location(&self) -> Location;
    /// New Task's own agent, none where that is a shell.
    fn preferred(&self) -> Option<Agent>;
    /// Whether the person's shell finds its program. One that isn't known to be missing is
    /// taken to be there.
    fn is_found(&self, agent: Agent) -> bool;
    /// Opens New Task filled in, in the pane's window; `opening` hears how it ended.
    fn opens(&self, opening: Opening);
    /// Whether the pane's proposals are held until the person allows them again.
    fn holds(&self, pane: &str, is_held: bool);

    fn now(&self) -> Instant {
        Instant::now()
    }

    /// How long the sheet is waited for.
    fn waits(&self) -> Duration {
        Bridge::WAITS
    }
}

/// Where the task would be made.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Place {
    /// The one that the caller works in.
    pub checkout: PathBuf,
    /// Its repository's main one.
    pub repository: PathBuf,
    /// Where a new branch starts.
    pub base: String,
    /// The branch is there, and is checked out as it is.
    pub is_there: bool,
}

/// How New Task ended.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Ended {
    Created(Made),
    Cancelled,
    /// It couldn't be opened, and why.
    Refused(String),
}

/// A proposal that the person opened.
pub struct Opening {
    pub pane: String,
    pub proposed: Proposed,
    pub place: Place,
    ends: Ends,
}

impl Opening {
    /// Takes it apart: what the sheet is opened with, and who hears of its end.
    pub fn into_parts(self) -> (String, Proposed, Place, Ends) {
        (self.pane, self.proposed, self.place, self.ends)
    }

    /// It isn't opened.
    pub fn refuse(self, why: impl Into<String>) {
        self.ends.say(Ended::Refused(why.into()));
    }
}

/// Hears how the sheet ended, once. Dropped without a word, the sheet went away: that is a
/// Cancel. The call may have been answered long before.
pub struct Ends(Option<Box<dyn FnOnce(Ended) + Send>>);

impl Ends {
    pub fn say(mut self, ended: Ended) {
        if let Some(tells) = self.0.take() {
            tells(ended);
        }
    }
}

impl Drop for Ends {
    fn drop(&mut self) {
        if let Some(tells) = self.0.take() {
            tells(Ended::Cancelled);
        }
    }
}

/// What is known of the proposals of this run.
#[derive(Default)]
struct Known {
    holds: Holds<(u32, u64)>,
    /// The panes with one on a card or in New Task.
    waiting: HashSet<String>,
}

/// The proposals: the tool's feature, and what the app tells it.
#[derive(Clone, Default)]
pub struct Proposals(Arc<Mutex<Known>>);

/// A pane's one proposal. Another may come once it is dropped.
struct Waits(Proposals, String);

impl Drop for Waits {
    fn drop(&mut self) {
        self.0.known().waiting.remove(&self.1);
    }
}

impl Proposals {
    fn known(&self) -> MutexGuard<'_, Known> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The person pressed Allow Again.
    pub fn allow_again(&self, pane: &str) {
        self.known().holds.allow_again(pane);
    }

    pub fn is_held(&self, pane: &str) -> bool {
        self.known().holds.is_held(pane)
    }

    /// The pane closed.
    pub fn forget(&self, pane: &str) {
        self.known().holds.forget(pane);
    }

    fn waits(&self, pane: &str) -> Option<Waits> {
        let is_first = self.known().waiting.insert(pane.to_owned());
        is_first.then(|| Waits(self.clone(), pane.to_owned()))
    }

    /// The tool. `on` is the setting `agents.startTasks`.
    pub fn feature(
        &self,
        host: Arc<dyn TaskHost>,
        git: Option<Git>,
        on: impl Fn() -> bool + Send + Sync + 'static,
    ) -> Feature {
        let (proposals, whose) = (self.clone(), host.clone());
        let tool = Tool::changes(TOOL, DESCRIPTION, schema(), move |call| {
            let answer = proposals.call(&host, git.as_ref(), call)?;
            // Nothing is left to do: what there was to ask was asked.
            Ok(Plan::only_reads(move |_| Ok(answer)))
        });
        Feature::new("Proposing a task", on, OFF)
            .withheld_from(move |pane| whose.is_an_agents(pane))
            .withheld_because(NO_CHAINS)
            .instructions(INSTRUCTIONS)
            .tool(tool)
    }

    fn call(
        &self,
        host: &Arc<dyn TaskHost>,
        git: Option<&Git>,
        call: &Call,
    ) -> Result<Answer, ToolError> {
        let refused = ToolError::refused;
        let asked = Proposal::parse(call.arguments()).map_err(ToolError::arguments)?;
        let pane = call.pane();
        // From here on, before anything is waited for: two calls at once can't both ask.
        let waits = self.waits(pane).ok_or_else(|| refused(WAITING))?;
        let caller = host.caller(pane).ok_or_else(|| refused(NO_AGENT))?;
        let what = (&*asked.branch, &*asked.text);
        let held = self.known().holds.refusal(pane, &caller.process, what, host.now());
        if let Some(why) = held {
            return Err(refused(why));
        }
        let find = || {
            let none = || "Your pane works in no checkout Overterm knows.".to_owned();
            let checkout = host.checkout(pane).ok_or_else(none)?;
            let git = git.ok_or("Git wasn't found on this computer.")?;
            place(git, &asked, &checkout, host.location())
        };
        let place = find().map_err(ToolError::refused)?;
        let may = || {
            // Where the pane works was read anew: that may be a proposed task's now.
            if host.is_an_agents(pane) {
                return Err(ToolError::refused(NO_CHAINS));
            }
            match host.open_tasks(pane, &place.checkout) {
                open if open < MOST_OPEN => Ok(()),
                _ => Err(ToolError::refused(TOO_MANY)),
            }
        };
        may()?;
        let agent = proposal::starting(
            asked.agent,
            host.preferred(),
            (caller.agent, caller.is_isolated),
            |it| overterm_agents::isolation::offered(it).is_ok(),
            |it| host.is_found(it),
        )
        .map_err(ToolError::refused)?;

        match call.ask(question(&asked, &caller, &place, agent)) {
            Ok(_) => {}
            Err(no) if no.why == Why::Declined => {
                self.declined(host, pane, &caller, &asked);
                return Ok(Answer::text(DECLINED));
            }
            // A card that nobody answered, and a tab that was closed, are no No.
            Err(no) => return Err(no.into()),
        }

        let now = host.caller(pane);
        if now.is_none_or(|it| (it.process, it.is_isolated) != (caller.process, caller.is_isolated))
        {
            return Err(refused(
                "Another agent runs in your pane than when the card was shown: nothing was opened.",
            ));
        }
        let again = find().map_err(ToolError::refused)?;
        if again.checkout != place.checkout {
            return Err(refused(MOVED));
        }
        if again != place {
            return Err(refused(
                "Your repository changed while the card waited: nothing was opened. Ask again.",
            ));
        }
        may()?;

        let (tell, told) = mpsc::channel();
        let ends = {
            let (this, host, tell) = (self.clone(), host.clone(), tell.clone());
            let (pane, caller, asked) = (pane.to_owned(), caller.clone(), asked.clone());
            Ends(Some(Box::new(move |ended| {
                drop(waits);
                if ended == Ended::Cancelled {
                    this.declined(&host, &pane, &caller, &asked);
                }
                let _ = tell.send(Some(ended));
            })))
        };
        let proposed = Proposed {
            branch: asked.branch,
            base: place.base.clone(),
            agent,
            text: asked.text,
            by: caller.agent.product().to_owned(),
            tab: caller.tab,
            is_isolated: caller.is_isolated,
        };
        host.opens(Opening { pane: pane.to_owned(), proposed, place, ends });
        let _given_up = call.on_cancel(move || drop(tell.send(None)));
        match told.recv_timeout(host.waits()) {
            Ok(Some(Ended::Created(made))) => Ok(Answer::text(made.told())),
            Ok(Some(Ended::Cancelled)) => Ok(Answer::text(DECLINED)),
            Ok(Some(Ended::Refused(why))) => Err(refused(&why)),
            Ok(None) | Err(RecvTimeoutError::Disconnected) => {
                Err(refused("The call was given up."))
            }
            Err(RecvTimeoutError::Timeout) => {
                Ok(Answer::text(proposal::still_open(host.waits().as_secs() / 60)))
            }
        }
    }

    fn declined(&self, host: &Arc<dyn TaskHost>, pane: &str, caller: &Caller, asked: &Proposal) {
        let what = (&*asked.branch, &*asked.text);
        let is_held = self.known().holds.declined(pane, caller.process, what, host.now());
        if is_held {
            host.holds(pane, true);
        }
    }
}

/// Said also where the app finds it out.
pub const MOVED: &str = "Your pane moved to another checkout while the card waited: nothing was opened. Ask again from there.";

fn question(asked: &Proposal, caller: &Caller, place: &Place, agent: Agent) -> Question {
    let by = caller.agent.product();
    let from = (!place.is_there).then_some(&*place.base);
    let repository = place.repository.file_name().unwrap_or_default().to_string_lossy();
    let detail = proposal::detail(&asked.branch, from, &repository, agent);
    let mut question = Question::new(proposal::title(by, &asked.branch), detail, BUTTON);
    question.kind = Kind::Task;
    question.cancel = NOT_NOW.to_owned();
    question.words = Some(asked.text.clone());
    question
}

/// The caller's repository, and the branch and the base in it, as git says them.
pub fn place(
    git: &Git,
    asked: &Proposal,
    checkout: &Path,
    location: Location,
) -> Result<Place, String> {
    let ask = |folder: &Path, arguments: &[&str]| git.run(folder, arguments, &Cancel::new());
    let unread = || "Your checkout's repository couldn't be read.".to_owned();
    let listed = ask(checkout, &["worktree", "list", "--porcelain"]).map_err(|_| unread())?;
    let all = worktree::parse(&listed.text);
    let main = all.first().filter(|it| !it.bare && !listed.cut).ok_or_else(unread)?;
    // As the sheet has it: by this system's own separators.
    let repository: PathBuf = Path::new(&main.path).components().collect();
    let branch = &*asked.branch;
    match ask(&repository, &["check-ref-format", "--branch", branch]) {
        Ok(said) if said.text.trim() == branch => {}
        _ => return Err(format!("Git doesn't take {branch} as a branch name.")),
    }
    if let Some(taken) = all.iter().find(|it| it.branch.as_deref() == Some(branch)) {
        let path = &taken.path;
        return Err(format!("{branch} is already checked out in {path}: name a new branch."));
    }
    let folder = location.worktree(&repository, branch);
    if folder.symlink_metadata().is_ok() {
        return Err(format!(
            "{} already exists, where {branch}'s worktree would go: name another branch.",
            folder.display()
        ));
    }
    let named = format!("refs/heads/{branch}");
    let is_there = match ask(&repository, &["rev-parse", "--verify", "--quiet", &named]) {
        Ok(_) => true,
        // It says so by how it ends; anything else says nothing of the branch.
        Err(GitError::Failed { status: Some(1), .. }) => false,
        Err(_) => return Err(unread()),
    };
    if let Some(base) = asked.base.as_deref().filter(|it| !resolves(git, &repository, it)) {
        return Err(format!("No branch, tag or commit is called {base} in your repository."));
    }
    let own = || main.branch.clone().unwrap_or_else(|| "HEAD".to_owned());
    let base = asked.base.clone().unwrap_or_else(own);
    Ok(Place { checkout: checkout.to_owned(), repository, base, is_there })
}

fn schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "branch": {
                "type": "string",
                "description":
                    "The task's branch: a new name, or an existing branch to check out as it is.",
            },
            "task": {
                "type": "string",
                "maxLength": LONGEST,
                "description": "What that agent should do, complete in itself: it knows nothing of your conversation. The person reads all of it.",
            },
            "base": {
                "type": "string",
                "description": "Where a new branch starts: a branch, tag or commit by name, not HEAD. Default: New Task's own.",
            },
            "agent": {
                "type": "string",
                "enum": Agent::ALL.map(Agent::command),
                "description": "Which agent. Default: the person's own choice for New Task.",
            },
        },
        "required": ["branch", "task"],
    })
}
