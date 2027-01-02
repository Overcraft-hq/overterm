//! Plans: started for an agent once a person has agreed to what the code runs, and read.

use std::collections::BTreeSet;
use std::time::{Duration, SystemTime};

use overterm_bridge::{Call, Question, ToolError};
use overterm_terraform::agent::{self, ForAgent, MOST_LINES, Of};
use overterm_terraform::backend::Backend;
use overterm_terraform::config::Locked;
use overterm_terraform::diagnostic::Severity;
use overterm_terraform::drift::Drift;
use overterm_terraform::plan::Plan;
use overterm_terraform::risks::Risk;
use overterm_terraform::roots;
use overterm_terraform::said::escaped;
use overterm_terraform::used_by;
use overterm_terraform_run::session::{Failure, How, InitNow, LastLook, Place, PlanNow, PlanRun};
use overterm_terraform_run::{Ask, Old, Patience, Scope};

use crate::Agents;
use crate::base::Foreign;
use crate::look::diagnosed;
use crate::places::{At, Here, argument, name, not_ours};

/// What a person has said yes to: a plan of this root, on this state, that runs no more
/// than this. For as long as the app runs.
pub(crate) struct Agreed {
    place: Place,
    backend: Backend,
    risks: BTreeSet<Risk>,
}

/// How long what a person has read of a state answers an agent.
pub(crate) const STATE_IS_NEW: Duration = Duration::from_secs(15 * 60);

impl Agents {
    pub(crate) fn plan(&self, call: &Call) -> Result<String, ToolError> {
        self.start(call, Scope::All)
    }

    pub(crate) fn drift(&self, call: &Call) -> Result<String, ToolError> {
        self.start(call, Scope::Drift)
    }

    fn start(&self, call: &Call, scope: Scope) -> Result<String, ToolError> {
        /// An agent may write more while the person reads: then they are asked again, and
        /// not for ever.
        const QUESTIONS: usize = 3;
        let is_drift = scope == Scope::Drift;
        let tool = if is_drift { "tf_drift" } else { "tf_plan" };
        let here = self.here(call)?;
        let path = self.root(call, &here, tool)?.path;
        for _ in 0..=QUESTIONS {
            // As it is now, each time.
            let gone = || ToolError::refused(format!("{} can't be read.", name(&path)));
            let at = self.at(&here, &path).ok_or_else(gone)?;
            let backend = self.may_plan(&at, is_drift)?;
            let place = here.place(&at);
            if let Some(going) = self.going(&place) {
                return Ok(match *going.scope() == scope && going.place() == &place {
                    true => format!("{} is on its way already: {}", at.name(), ask_for(&going)),
                    false => format!(
                        "Another plan of {} is on its way ({}): wait for its end.",
                        at.name(),
                        going.id()
                    ),
                });
            }
            self.is_no_init_going(&here, &at)?;
            let risks = here.checkout.risks(&at.folder).ok_or_else(gone)?;
            let before = self.agreed_to(&place, &backend);
            let look = self.last_look(&here, &at, before.clone().unwrap_or_default());
            let foreign = self.foreign(call, &here, &at, true);
            if foreign.is_none() && before.as_ref().is_some_and(|it| risks.is_subset(it)) {
                return self.go(call, &here, &at, place, scope, look);
            }
            let starts = foreign.as_ref().map(Foreign::said);
            call.ask(self.question(&at, &risks, before.as_ref(), starts, is_drift))?;
            if let Some(foreign) = foreign {
                self.agree(&at, foreign);
            }
            let mut agreed = self.agreed();
            match agreed.iter_mut().find(|one| one.place == place && one.backend == backend) {
                Some(one) => one.risks.extend(risks),
                None => agreed.push(Agreed { place, backend, risks }),
            }
        }
        Err(ToolError::refused(format!(
            "The code of {} changes faster than a person can agree to it: nothing was run.",
            name(&path)
        )))
    }

    /// Never where a person has marked it, and not where nobody can say which state it is.
    fn may_plan(&self, at: &At, is_drift: bool) -> Result<Backend, ToolError> {
        let root = at.name();
        if let Some(why) = at.production() {
            let what = if is_drift { "check its drift" } else { "plan it" };
            return Err(ToolError::refused(format!(
                "{why}: an agent doesn't {what} — the person does, from Overterm's Terraform panel."
            )));
        }
        at.is_terraforms()?;
        at.root.backend().ok_or_else(|| {
            ToolError::refused(format!(
                "Not all of {root} could be read, so nobody can say which state it is on. Nothing \
                 was run."
            ))
        })
    }

    fn agreed_to(&self, place: &Place, backend: &Backend) -> Option<BTreeSet<Risk>> {
        let agreed = self.agreed();
        let one = agreed.iter().find(|one| one.place == *place && one.backend == *backend)?;
        Some(one.risks.clone())
    }

    fn going(&self, place: &Place) -> Option<PlanRun> {
        self.session.plans(place).into_iter().find(|run| !run.is_over())
    }

    fn question(
        &self,
        at: &At,
        risks: &BTreeSet<Risk>,
        before: Option<&BTreeSet<Risk>>,
        starts: Option<String>,
        is_drift: bool,
    ) -> Question {
        const SAID: usize = 20;
        let root = at.name();
        let with = self.credentials();
        let mut detail = match is_drift {
            true => format!(
                "A drift check of {root} is a plan that only looks (-refresh-only). To accept what \
                 it finds stays yours."
            ),
            false => format!("A plan of {root} changes nothing. To apply it stays yours."),
        };
        detail.push_str(&format!(
            " It runs this root's code and its providers with {with}, outside whatever keeps the \
             agent in, and takes the state's lock."
        ));
        let list = |title: &str, risks: Vec<&Risk>| {
            let mut list = format!("\n\n{title}");
            for risk in risks.iter().take(SAID) {
                list.push_str(&format!("\n• {risk}"));
            }
            if let more @ 1.. = risks.len().saturating_sub(SAID) {
                list.push_str(&format!("\n• and {more} more"));
            }
            list
        };
        match before {
            None if risks.is_empty() => {}
            None => {
                detail.push_str(&list("What its code runs or reaches:", risks.iter().collect()))
            }
            Some(before) if risks.is_subset(before) => {
                detail.push_str("\n\nYou have agreed to a plan of it before.");
            }
            Some(before) => {
                let new = risks.difference(before).collect();
                let title = "You have agreed to a plan of it before. Its code runs or reaches more \
                             since:";
                detail.push_str(&list(title, new));
            }
        }
        if let Some(starts) = starts {
            detail.push_str(&format!("\n\n{starts}"));
        }
        let (title, button) = match is_drift {
            true => (format!("Let the agent check {root}'s drift?"), "Check Drift"),
            false => (format!("Let the agent plan {root}?"), "Plan"),
        };
        let mut question = Question::new(title, detail, button);
        question.scope = Some(at.title());
        question
    }

    fn go(
        &self,
        call: &Call,
        here: &Here,
        at: &At,
        place: Place,
        scope: Scope,
        look: LastLook,
    ) -> Result<String, ToolError> {
        let terraform = self.terraform(call, here, &at.path)?;
        let is_drift = scope == Scope::Drift;
        // Not a word of it is the agent's.
        let ask = Ask { scope, patience: Patience::None, ..Ask::default() };
        let plan = self.session.plan(&terraform, &at.root, place, at.mark, &ask, look);
        let started = call.wait(plan)?;
        let run = started.map_err(|why| ToolError::refused(format!("{}: {why}.", at.name())))?;
        let what = if is_drift { "Checking the drift of" } else { "Planning" };
        Ok(format!("{what} {} · workspace {}: {}", at.name(), at.workspace(), ask_for(&run)))
    }

    pub(crate) fn status(&self, call: &Call) -> Result<String, ToolError> {
        let id = call.needs_text("id")?.trim();
        let here = self.here(call)?;
        // Another checkout's is another agent's.
        let run = self.session.plan_called(id);
        match run.filter(|run| run.place().checkout == here.checkout.top()) {
            Some(run) => Ok(self.told(call, &here, &run)),
            None => Ok(format!("No run {} in this checkout.", escaped(id))),
        }
    }

    /// How a plan stands, and once it is made what is in it.
    fn told(&self, call: &Call, here: &Here, run: &PlanRun) -> String {
        let Place { root, workspace, .. } = run.place();
        let head = format!("Run {} ({})", run.id(), name(root));
        let shown = match run.now() {
            PlanNow::Waiting(None) => return format!("{head}: starting."),
            PlanNow::Waiting(Some(who)) => {
                return format!(
                    "{head}: waiting for Overterm's own {} of the same state.",
                    who.does
                );
            }
            PlanNow::Running(progress) => {
                return format!(
                    "{head}: running — refreshed {}, planned {}. Ask again shortly.",
                    progress.refreshed, progress.planned
                );
            }
            PlanNow::Stopped => return format!("{head}: stopped."),
            PlanNow::LetGo => return format!("{head}: Overterm quits, and its plan is lost."),
            PlanNow::Failed(failure) => return failed(&head, &failure),
            PlanNow::Planned(shown) => shown,
        };
        let plan = shown.plan.for_agent();
        let mut said = head;
        if *run.scope() == Scope::Drift {
            let drift = Drift::of(&plan);
            let found = drift.as_ref().map_or("it would change things".into(), ToString::to_string);
            said.push_str(&format!(": drift checked — {found}."));
            if drift.is_some_and(|drift| drift.is_any()) {
                said.push_str(
                    " Accepting it into the state is the person's (Accept into State, in \
                     Overterm); no tool does. Or change the code to match.",
                );
            }
        } else {
            said.push_str(if shown.has_changes { ": planned." } else { ": no changes." });
        }
        if let Some(stale) = self.stale(run) {
            said.push_str(&format!(" {stale}"));
        }
        let root = format!("{} · workspace {}", name(root), escaped(workspace));
        let causes = self.causes(call, here, run, &plan);
        let causes = causes.iter().map(|(address, why)| (&**address, &**why)).collect();
        let of = Of { root: &root, causes, ..Of::default() };
        format!("{said}\n\n{}", agent::plan(&plan, &of, MOST_LINES))
    }

    fn stale(&self, run: &PlanRun) -> Option<&'static str> {
        Some(match self.session.old(run)? {
            Old::State => "Stale: its state was written since it was begun. Plan again.",
            _ => "Stale: its files have changed since it was begun. Plan again.",
        })
    }

    pub(crate) fn summary(&self, call: &Call) -> Result<String, ToolError> {
        let here = self.here(call)?;
        if let Some(path) = argument(call, "path") {
            return self.saved(call, &here, path);
        }
        let at = self.root(call, &here, "tf_plan_summary")?;
        match self.session.plans(&here.place(&at)).first() {
            Some(run) => Ok(self.told(call, &here, run)),
            None => Ok(format!(
                "Overterm hasn't planned {} this session. tf_plan starts one (non-production \
                 roots), or pass “path” for a plan you saved.",
                at.name()
            )),
        }
    }

    /// A plan that the agent has made itself.
    fn saved(&self, call: &Call, here: &Here, path: &str) -> Result<String, ToolError> {
        let file = here.checkout.open_file(path).map_err(|why| not_ours(path, why))?;
        let shown = escaped(path).into_owned();
        let root = match argument(call, "root") {
            Some(_) => here.named(call, "tf_plan_summary", false)?,
            None => {
                let parts: Vec<&str> =
                    path.split('/').filter(|part| !matches!(*part, "" | ".")).collect();
                let folder = parts[..parts.len().saturating_sub(1)].join("/");
                let roots: BTreeSet<&str> = here.roots().map(|root| &*root.path).collect();
                let nearest = roots::nearest(&folder, &roots).map(str::to_owned);
                nearest.ok_or_else(|| {
                    ToolError::refused(format!(
                        "No Terraform root above {shown}: name it with “root”."
                    ))
                })?
            }
        };
        let gone = || ToolError::refused(format!("{} can't be read.", name(&root)));
        let at = self.at(here, &root).ok_or_else(gone)?;
        let terraform = self.terraform(call, here, &root)?;
        if let Some(why) = self.may_start(call, here, &at)? {
            return Ok(format!(
                "{shown}: not read — {} {why}, and reading a plan starts its providers. Ask the \
                 person to run terraform init there; no tool runs it.",
                at.name()
            ));
        }
        match call.wait(terraform.show_for_agent(file))? {
            Ok(plan) => {
                let title = at.title();
                let of = Of { root: &title, file: Some(path), ..Of::default() };
                Ok(agent::plan(&plan, &of, MOST_LINES))
            }
            Err(why) => Ok(format!("{shown}: {why}.")),
        }
    }

    /// The last plan of a root that can be read.
    fn last(&self, here: &Here, at: &At) -> Option<(PlanRun, ForAgent<Plan>)> {
        let runs = self.session.plans(&here.place(at));
        runs.into_iter().find_map(|run| {
            let plan = readable(&run)?;
            Some((run, plan))
        })
    }

    pub(crate) fn resource(&self, call: &Call) -> Result<String, ToolError> {
        let address = call.needs_text("address")?.trim();
        let here = self.here(call)?;
        let at = self.root(call, &here, "tf_plan_resource")?;
        let Some((run, plan)) = self.last(&here, &at) else {
            return Ok(format!(
                "No plan of {} in Overterm this session: tf_plan starts one.",
                at.name()
            ));
        };
        let Some(mut said) = agent::change(&plan, address) else {
            let addresses = plan.changes.iter().chain(&plan.drift).map(|change| &*change.address);
            let near: Vec<_> = agent::near(addresses, address).map(escaped).collect();
            let near = if near.is_empty() {
                String::new()
            } else {
                format!(" Close: {}", near.join(", "))
            };
            return Ok(format!("{} isn't in the plan of {}.{near}", escaped(address), at.name()));
        };
        if let Some(why) = self.causes(call, &here, &run, &plan).get(address) {
            said.push_str(&format!("\nWhy: {}", escaped(why)));
        }
        if let Some(stale) = self.stale(&run) {
            said.push_str(&format!("\n{stale}"));
        }
        let readers = readers(&here, &at);
        if !readers.is_empty() {
            said.push_str(&format!("\nThis root's state is read by: {}", readers.join(", ")));
        }
        let read = self.session.state(run.place(), STATE_IS_NEW);
        if let Some((contents, age)) = read
            && let Some(state) = &contents.state
        {
            let mut all = plan.changes.iter().chain(&plan.drift);
            let change = all.find(|change| change.address == address);
            let all = change.map(|change| used_by::in_state(state, change)).unwrap_or_default();
            let all: Vec<_> = all.into_iter().take(50).collect();
            let age = age_said(age);
            said.push_str(&match all.is_empty() {
                true => format!("\nIn the state read {age}, nothing depends on it."),
                false => format!("\nIn the state read {age}, on it depend: {}", all.join(", ")),
            });
        }
        Ok(said)
    }

    pub(crate) fn compare(&self, call: &Call) -> Result<String, ToolError> {
        let here = self.here(call)?;
        let at = self.root(call, &here, "tf_plan_diff")?;
        let root = at.name();
        let Some((run, newer)) = self.last(&here, &at) else {
            return Ok(format!(
                "No finished plan of {root} in this checkout this session: tf_plan starts one."
            ));
        };
        let of_same = |other: &PlanRun| {
            other.place().workspace == run.place().workspace
                && other.scope() == run.scope()
                && other.id() != run.id()
        };
        let first = |place: &Place| {
            let plans = self.session.plans(place).into_iter().filter(of_same);
            plans.into_iter().find_map(|other| Some((readable(&other)?, other)))
        };
        let other = match argument(call, "worktree") {
            None => first(run.place()),
            Some(named) => {
                // Only of this repository: another's plans are none of this agent's business.
                let trees = self.worktrees(call, &here);
                let folder = |top: &std::path::Path| {
                    top.file_name().unwrap_or_default().to_string_lossy().into_owned()
                };
                let planned = trees.iter().filter_map(|tree| {
                    let checkout = tree.top().to_owned();
                    let place = Place { checkout, ..run.place().clone() };
                    Some((folder(tree.top()), first(&place)?))
                });
                let mut planned: Vec<_> = planned.collect();
                let Some(found) = planned.iter().position(|(name, _)| name == named) else {
                    let names: Vec<_> = planned.iter().map(|(name, _)| escaped(name)).collect();
                    let others = match names.is_empty() {
                        true => "No other worktree has one.".to_owned(),
                        false => format!("Worktrees with one: {}.", names.join(", ")),
                    };
                    return Ok(format!(
                        "No plan of {root} in a worktree named {} this session. {others}",
                        escaped(named)
                    ));
                };
                Some(planned.swap_remove(found).1)
            }
        };
        let Some((older, other)) = other else {
            return Ok(format!(
                "Only one plan of {root} in this checkout this session: plan again after an edit, \
                 or pass “worktree”."
            ));
        };
        let called = |run: &PlanRun| {
            let folder = run.place().checkout.file_name().unwrap_or_default().to_string_lossy();
            let age = SystemTime::now().duration_since(run.began()).unwrap_or_default();
            format!("{} in {folder}, {}", run.id(), age_said(age))
        };
        let mut both = [(other, older), (run, newer)];
        both.sort_by_key(|(run, _)| run.began());
        let [(first, older), (second, newer)] = &both;
        Ok(format!(
            "Two plans of {root}, the older first: {}",
            agent::comparison((&called(first), older), (&called(second), newer), MOST_LINES)
        ))
    }

    pub(crate) fn why(&self, call: &Call) -> Result<String, ToolError> {
        let here = self.here(call)?;
        let at = self.root(call, &here, "tf_why")?;
        let place = here.place(&at);
        let runs = self.session.plans(&place);
        let failure = runs.iter().find_map(|run| match run.now() {
            PlanNow::Failed(failure) => Some((run, failure)),
            _ => None,
        });
        // The one that failed last.
        let init = self
            .session
            .last_init(&place)
            .filter(|init| failure.as_ref().is_none_or(|(plan, _)| plan.began() < init.began()));
        if let Some(said) = init.and_then(|init| not_set_up(&at, &init.now())) {
            return Ok(said);
        }
        let Some((run, failure)) = failure else {
            return Ok(format!(
                "No failed plan or init of {} this session, and no lock that stopped one.",
                at.name()
            ));
        };
        let mut lines = vec![format!("{} · run {}: {}", at.title(), run.id(), failure.why)];
        lines.extend(failure.left_behind.clone());
        if let Some(lock) = &failure.told.lock {
            let part = |name: &str, value: &Option<String>| {
                value.as_deref().map(|value| format!("{name} {}", escaped(value)))
            };
            let mut held = vec![format!("ID {}", escaped(&lock.id))];
            held.extend(part("by", &lock.who));
            held.extend(lock.operation_said().map(|operation| format!("for {operation}")));
            held.extend(lock.created.map(|created| format!("since {created}")));
            lines.push(format!("The state's lock is held: {}.", held.join(", ")));
            lines.push("Don't force-unlock: the person decides.".to_owned());
        }
        if failure.told.asks_for_init() {
            lines.push("The root needs init: ask the person to run it.".to_owned());
        }
        lines.extend(locked(&at));
        lines.extend(failure.told.diagnostics.iter().map(diagnosed));
        if failure.told.more > 0 {
            lines.push(format!("… and {} more", failure.told.more));
        }
        Ok(lines.join("\n"))
    }
}

/// Which providers the lock file has.
fn locked(at: &At) -> Option<String> {
    const MOST: usize = 20;
    let all = at.root.locked.as_deref().filter(|all| !all.is_empty())?;
    let one = |it: &Locked| {
        let version = it.version.as_deref().unwrap_or("of no version");
        escaped(&format!("{} {version}", it.provider)).into_owned()
    };
    let named: Vec<_> = all.iter().take(MOST).map(one).collect();
    Some(format!("Providers in the lock file: {}.", named.join(", ")))
}

/// Why an init failed, with the last that it wrote. `None` where it didn't.
fn not_set_up(at: &At, init: &InitNow) -> Option<String> {
    /// So many lines.
    const LAST: usize = 60;
    let end = init.end.as_ref()?;
    let How::Failed(why) = &end.how else { return None };
    let mut lines = vec![format!("{} · init: {}", at.title(), escaped(why))];
    lines.extend(end.left_behind.as_deref().map(|it| escaped(it).into_owned()));
    lines.extend(locked(at));
    lines.extend(init.diagnostics.iter().map(diagnosed));
    if !init.log.is_empty() {
        lines.push("The last lines it wrote:".to_owned());
        let before = init.log.len().saturating_sub(LAST);
        lines.extend(init.log.iter().skip(before).map(|line| format!("  {}", escaped(line))));
    }
    lines.push("Ask the person to run init: no tool does.".to_owned());
    Some(lines.join("\n"))
}

/// The other roots of the checkout that read this one's state.
fn readers(here: &Here, at: &At) -> Vec<String> {
    let others = here.roots().map(|other| &*other.path);
    let reads = used_by::in_roots(&here.checkout, (&at.path, &at.root), others);
    reads.iter().map(|other| name(other)).collect()
}

fn readable(run: &PlanRun) -> Option<ForAgent<Plan>> {
    match run.now() {
        PlanNow::Planned(shown) => Some(shown.plan.for_agent()),
        _ => None,
    }
}

fn ask_for(run: &PlanRun) -> String {
    let id = run.id();
    format!("run {id}. It can take minutes: ask tf_run_status with id {id}.")
}

fn failed(head: &str, failure: &Failure) -> String {
    let mut said = format!("{head}: failed — {}.", failure.why);
    if let Some(left) = &failure.left_behind {
        said.push_str(&format!(" {left}"));
    }
    if failure.told.lock.is_some() {
        said.push_str(
            " The state's lock is held; tf_why says by whom. Don't force-unlock: the person \
             decides.",
        );
    }
    let errors = failure.told.diagnostics.iter().filter(|one| one.severity == Severity::Error);
    for error in errors.take(8) {
        said.push_str(&format!("\n{}", diagnosed(error)));
    }
    said
}

/// "just now", "12 min ago", "3 h ago".
pub(crate) fn age_said(age: Duration) -> String {
    match age.as_secs() {
        0..60 => "just now".to_owned(),
        seconds @ 60..7_200 => format!("{} min ago", seconds / 60),
        seconds => format!("{} h ago", seconds / 3_600),
    }
}
