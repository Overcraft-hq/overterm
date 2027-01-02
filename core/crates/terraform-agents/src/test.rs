//! `terraform test`. One that only looks at the code runs at once, without a credential. One
//! that makes real things is asked about each time, and never runs on production.

use std::collections::BTreeSet;
use std::sync::Arc;
use std::time::{Duration, Instant};

use overterm_bridge::{Answer, Call, Plan, Question, ToolError};
use overterm_terraform::said::escaped;
use overterm_terraform::stream::Status;
use overterm_terraform::testing::Reach;
use overterm_terraform_run::Report;
use overterm_terraform_run::session::{How, TestRun};

use crate::base::Foreign;
use crate::places::{At, Here, argument, not_ours};
use crate::{Agents, providers, said};

/// How long a call waits for the end. The test goes on after that, and the next call has it.
const PATIENCE: Duration = Duration::from_secs(240);

/// What a call would do: nothing is run yet.
pub(crate) fn planned(agents: &Arc<Agents>, call: &Call) -> Result<Plan, ToolError> {
    let here = agents.here(call)?;
    let at = agents.root(call, &here, "tf_test")?;
    at.is_terraforms()?;
    if let Some(going) = agents.session.last_test(&here.place(&at)).filter(|run| !run.is_over()) {
        return Ok(Plan::only_reads(move |call| Ok(said(&told(call, &going)))));
    }
    agents.is_no_init_going(&here, &at)?;
    let only = argument(call, "file").map(str::to_owned);
    let tests = here.checkout.tests(&at.folder, only.as_deref());
    let Some(tests) = tests.filter(|tests| !tests.files.is_empty()) else {
        let what = only.map_or("tests".to_owned(), |file| format!("test file {}", escaped(&file)));
        return Err(ToolError::refused(format!(
            "{} has no {what}: name one relative to the root, ending .tftest.hcl.",
            at.name()
        )));
    };
    if let Some(file) = &only {
        let path = if at.path.is_empty() { file.clone() } else { format!("{}/{file}", at.path) };
        here.checkout.open_file(&path).map_err(|why| not_ours(file, why))?;
    }
    let reaches = tests.reaches();
    // They start whether they are mocked or not, to ask them what they know.
    let starts = !providers::has_none(&at.root);
    let why = match reaches.is_empty() {
        _ if !starts => None,
        true => agents.may_start(call, &here, &at)?,
        // One question for both, below.
        false => agents.withheld(call, &here, &at),
    };
    if let Some(why) = why {
        return Err(needs_init(&at, &why));
    }
    let foreign = if starts { agents.foreign(call, &here, &at, !reaches.is_empty()) } else { None };
    let files: Vec<_> = tests.files.iter().map(|file| escaped(&file.path)).collect();
    let files = files.join(", ");
    let question = match reaches.is_empty() {
        true => None,
        false => Some(question(&at, &reaches, &files, foreign.as_ref(), &agents.credentials())?),
    };
    let agents = agents.clone();
    let run = move |call: &Call| {
        if let Some(foreign) = foreign {
            agents.agree(&at, foreign);
        }
        run(&agents, call, &here, &at.path, only.as_deref(), &reaches)
    };
    Ok(match question {
        None => Plan::only_reads(run),
        Some(question) => Plan::ask(question, move |call, _| run(call)),
    })
}

fn needs_init(at: &At, why: &str) -> ToolError {
    ToolError::refused(format!(
        "{} needs init: {why}. Ask the person to run terraform init there — no tool runs it.",
        at.name()
    ))
}

const ONLY_WRITABLE: &str = "A test with real providers creates real infrastructure: an agent's \
                             runs on a remote root only where its terraform.roots entry sets \
                             writable to true, and on no root where it sets it to false";

fn may_write(at: &At) -> bool {
    let is_local = at.root.backend().is_some_and(|backend| backend.kind == "local");
    at.mark.is_writable.unwrap_or(is_local)
}

/// A test that makes real things: whether it may be asked for, and how.
fn question(
    at: &At,
    reaches: &BTreeSet<Reach>,
    files: &str,
    foreign: Option<&Foreign>,
    credentials: &str,
) -> Result<Question, ToolError> {
    const SAID: usize = 20;
    let root = at.name();
    let why = reaches.iter().next().map(ToString::to_string).unwrap_or_default();
    if let Some(production) = at.production() {
        return Err(ToolError::refused(format!(
            "{production}: an agent's test with real providers isn't run there ({why})."
        )));
    }
    if !may_write(at) {
        return Err(ToolError::refused(format!("{ONLY_WRITABLE} ({why}).")));
    }
    let mut detail = format!(
        "terraform test then creates real infrastructure with {credentials}, and runs what its \
         code runs on this computer. It takes away what it has made, unless that fails. When \
         Overterm quits it goes on without it.\n\nWhat the tests do besides looking at the code:"
    );
    for reach in reaches.iter().take(SAID) {
        detail.push_str(&format!("\n• {reach}"));
    }
    if let more @ 1.. = reaches.len().saturating_sub(SAID) {
        detail.push_str(&format!("\n• and {more} more"));
    }
    if let Some(foreign) = foreign {
        detail.push_str(&format!("\n\n{}", foreign.said()));
    }
    detail.push_str(&format!("\n\nFiles: {files}"));
    let title = format!("Run {root}'s tests with real providers?");
    let mut question = Question::new(title, detail, "Run Tests");
    question.scope = Some(at.title());
    question.critical = true;
    Ok(question)
}

fn run(
    agents: &Agents,
    call: &Call,
    here: &Here,
    path: &str,
    only: Option<&str>,
    agreed: &BTreeSet<Reach>,
) -> Result<Answer, ToolError> {
    // First: it may take long to find, and all that is looked at here is so right before the
    // test starts.
    let terraform = agents.terraform(call, here, path)?;
    // As it is by now: a person may have marked it while they were asked.
    let gone = || ToolError::refused("The root can't be read any more: nothing was run.");
    let at = agents.at(here, path).ok_or_else(gone)?;
    if let Some(why) = at.production().filter(|_| !agreed.is_empty()) {
        return Err(ToolError::refused(format!("{why}: nothing was run.")));
    }
    if !agreed.is_empty() && !may_write(&at) {
        return Err(ToolError::refused(format!("{ONLY_WRITABLE}: nothing was run.")));
    }
    if !providers::has_none(&at.root) {
        if let Some(why) = agents.withheld(call, here, &at) {
            return Err(needs_init(&at, &why));
        }
        if agents.foreign(call, here, &at, !agreed.is_empty()).is_some() {
            return Err(ToolError::refused(format!(
                "What starts in {} has changed since the person was asked: nothing was run.",
                at.name()
            )));
        }
    }
    let started =
        agents.session.test(&terraform, &at.root, &here.checkout, here.place(&at), only, agreed);
    let refused = |why| ToolError::refused(format!("{}: not run — {why}.", at.name()));
    let test = call.wait(started)?.map_err(refused)?;
    Ok(said(&told(call, &test)))
}

/// How it ended, or how far it is when nobody waits any longer.
fn told(call: &Call, test: &TestRun) -> String {
    const LOOK: Duration = Duration::from_millis(200);
    let until = Instant::now() + PATIENCE;
    let mut now = test.now();
    while now.end.is_none() && Instant::now() < until && !call.cancel().is_cancelled() {
        now = test.wait(LOOK);
    }
    let root = crate::places::name(&test.place().root);
    let Some(end) = now.end else {
        let (done, all) = (now.report.done(), now.report.runs.len());
        return format!(
            "The test of {root} is still running ({done} of {all} runs done). Call tf_test again \
             for its result."
        );
    };
    let head = match end.how {
        How::Passed => format!("{root}: passed."),
        How::Failed(why) => format!("{root}: failed — {why}"),
        How::Stopped => format!("The test of {root} was stopped."),
        How::LetGo => format!("Overterm quits, and the test of {root} goes on without it."),
    };
    let mocked =
        if test.is_mocked() { " Every provider is mocked: nothing real was made." } else { "" };
    let left = end.left_behind.map(|left| format!("\n{left}")).unwrap_or_default();
    format!("{head}{mocked}{left}\n{}", report(&now.report))
}

fn report(report: &Report) -> String {
    const RUNS: usize = 300;
    let mut lines: Vec<String> = report.tally.iter().map(|tally| tally.said()).collect();
    for run in report.runs.iter().take(RUNS) {
        let status = match run.status {
            None | Some(Status::Pending) => "not run",
            Some(Status::Pass) => "pass",
            Some(Status::Fail) => "fail",
            Some(Status::Error) => "error",
            Some(Status::Skip) => "skipped",
        };
        lines.push(format!("{status}  {} · {}", escaped(&run.file), escaped(&run.name)));
    }
    if let more @ 1.. = report.runs.len().saturating_sub(RUNS) {
        lines.push(format!("… and {more} more runs"));
    }
    for wrong in &report.diagnostics {
        let run = wrong.run.as_deref().map(|run| format!("run {}: ", escaped(run)));
        let said = crate::look::diagnosed(&wrong.diagnostic);
        lines.push(format!("{}{said}", run.unwrap_or_default()));
    }
    if report.more > 0 {
        lines.push(format!("… and {} more that was wrong", report.more));
    }
    if !report.left.is_empty() {
        let left: Vec<_> = report.left.iter().take(50).map(|one| escaped(one)).collect();
        lines.push(format!("Left behind, for the person to remove: {}", left.join(", ")));
    }
    lines.join("\n")
}
