//! A CronJob's runs: the Jobs it made, the newest first, and how each of them went.

use std::cmp::Reverse;

use serde_json::Value;

use crate::health::{Finding, failed_runs, link};
use crate::object::{count, each, name, text, time};
use crate::tree::{Reads, What};

/// Where a Job says when it was meant to run.
pub(crate) const SCHEDULED: &str = "batch.kubernetes.io/cronjob-scheduled-timestamp";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    Running,
    Succeeded,
    /// With its reason: `BackoffLimitExceeded`; empty where it gives none.
    Failed(String),
    /// The Job itself was suspended.
    Suspended,
}

/// One Job. Moments are milliseconds since 1970.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Run {
    pub name: String,
    pub scheduled: Option<i64>,
    pub created: Option<i64>,
    pub started: Option<i64>,
    /// When it was complete, or failed.
    pub finished: Option<i64>,
    pub outcome: Outcome,
    /// Its pods: active, succeeded, failed.
    pub pods: [i64; 3],
}

impl Run {
    pub(crate) fn of(job: &Value) -> Self {
        let status = &job["status"];
        let is = |kind: &str| {
            each(&status["conditions"]).find(|it| it["type"] == kind && it["status"] == "True")
        };
        let mut finished = time(&status["completionTime"]);
        let outcome = if let Some(failed) = is("Failed").or_else(|| is("FailureTarget")) {
            finished = finished.or_else(|| time(&failed["lastTransitionTime"]));
            Outcome::Failed(text(&failed["reason"]).unwrap_or("").into())
        } else if is("Complete").or_else(|| is("SuccessCriteriaMet")).is_some() {
            Outcome::Succeeded
        } else if job["spec"]["suspend"] == true {
            Outcome::Suspended
        } else {
            Outcome::Running
        };
        Self {
            name: name(job).into(),
            scheduled: time(&job["metadata"]["annotations"][SCHEDULED]),
            created: time(&job["metadata"]["creationTimestamp"]),
            started: time(&status["startTime"]),
            finished,
            outcome,
            pods: ["active", "succeeded", "failed"].map(|it| count(&status[it])),
        }
    }

    /// Where it stands among the others: when it was meant to run, else made, else begun.
    pub fn at(&self) -> Option<i64> {
        self.scheduled.or(self.created).or(self.started)
    }

    pub fn is_finished(&self) -> bool {
        matches!(self.outcome, Outcome::Succeeded | Outcome::Failed(_))
    }

    /// How long it ran in milliseconds, or runs by now.
    pub fn took(&self, now: i64) -> Option<i64> {
        Some((self.finished.unwrap_or(now) - self.started?).max(0))
    }
}

/// A CronJob's, as they were read last.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Runs {
    /// The newest first.
    pub all: Vec<Run>,
    /// Why there may be more, or none.
    pub notes: Vec<String>,
    /// Its newest failed.
    pub finding: Option<Finding>,
    /// How many that succeeded and that failed it keeps.
    pub kept: [i64; 2],
}

impl Runs {
    pub(crate) fn read(cron: &Value, reads: &Reads) -> Self {
        let jobs = reads.list(What::Jobs);
        let all = of(cron, jobs.into_iter().flat_map(|it| &it.items));
        // Of a list that was cut the newest may be missing.
        let is_whole = jobs.is_some_and(|it| !it.is_cut);
        let finding = is_whole.then(|| failed_runs(&link(cron), &all)).flatten();
        let keeps = |of: &str, usual| match &cron["spec"][of] {
            Value::Null => usual,
            it => count(it),
        };
        let kept = [keeps("successfulJobsHistoryLimit", 3), keeps("failedJobsHistoryLimit", 1)];
        Self { all, notes: reads.notes.clone(), finding, kept }
    }
}

/// Those of `jobs` that `cron` made, the newest first.
pub(crate) fn of<'a>(cron: &Value, jobs: impl IntoIterator<Item = &'a Value>) -> Vec<Run> {
    let its = |job: &&Value| crate::tree::reads::is_owned(job, cron);
    let mut runs: Vec<_> = jobs.into_iter().filter(its).map(Run::of).collect();
    sort(&mut runs);
    runs
}

/// The newest first.
pub(crate) fn sort(runs: &mut [Run]) {
    runs.sort_by_cached_key(|it| Reverse((it.at(), it.name.clone())));
}

/// How many of the newest that finished failed one after the other. One that still runs is
/// passed over.
pub fn failed_in_a_row(runs: &[Run]) -> usize {
    let finished = runs.iter().filter(|it| it.is_finished());
    finished.take_while(|it| matches!(it.outcome, Outcome::Failed(_))).count()
}
