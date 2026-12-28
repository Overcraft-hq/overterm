//! A plan in the few lines that go into a pull request's comment.

use super::{ForAgent, LONG, MASKED};
use crate::cause::{Chains, said};
use crate::drift::Drift;
use crate::plan::Plan;
use crate::rows::{Row, Section, Shown, rows};
use crate::said::{cut, escaped};

/// Of what a summary is.
#[derive(Clone, Debug, Default)]
pub struct Titled<'a> {
    pub root: &'a str,
    pub workspace: &'a str,
    pub branch: Option<&'a str>,
    /// Planned for some addresses alone, and says nothing of the rest.
    pub is_part: bool,
    /// It only asks what has changed outside Terraform.
    pub is_drift_check: bool,
}

/// So many rows of a kind are written; the rest is counted.
const MOST: usize = 60;

/// How many of what, then what is destroyed, replaced, forgotten or invoked with why, and what
/// was changed outside Terraform. What is only created or updated is in the counts. Whoever
/// can read the comment reads this, so it is masked as for an agent.
pub fn summary(plan: &ForAgent<Plan>, chains: &Chains, of: &Titled) -> String {
    let named = |it: &str| if it.is_empty() { ".".into() } else { escaped(it).into_owned() };
    let mut title =
        format!("Terraform plan · {} · workspace {}", named(of.root), named(of.workspace));
    title.extend(of.branch.map(|it| format!(" · {}", escaped(it))));
    let mut out = vec![title];
    match Drift::of(plan).filter(|_| of.is_drift_check) {
        Some(drift) => out.push(drift.to_string()),
        None => {
            let counts = plan.counts();
            out.push(format!("{}   {}", counts.bar(), counts.sentence()));
        }
    }
    if plan.prior_state.is_none() {
        out.push("No prior state: everything in it is created anew.".into());
    }
    if plan.has_errored {
        out.push("The plan ended with an error.".into());
    }
    if of.is_part || !plan.is_complete {
        out.push("A part: not every change is in it.".into());
    }
    if !plan.not_understood.is_empty() {
        let parts = plan.not_understood.join(", ");
        out.push(format!("Overterm doesn't read all of it: {}.", escaped(&parts)));
    }
    let all = rows(plan, &Shown::default(), chains);
    let mut section = |title: Option<&str>, is_in: &dyn Fn(Section) -> bool| {
        let here: Vec<&Row> = all.iter().filter(|it| is_in(it.section)).collect();
        if here.is_empty() {
            return;
        }
        out.push(String::new());
        out.extend(title.map(Into::into));
        for row in here.iter().take(MOST) {
            let line = format!("{} {}  {}", row.sign(plan), row.address(plan), row.what(plan));
            out.push(cut(&line, LONG).into_owned());
            let why = row.change().map(|it| chains.get(it)).filter(|it| !it.is_empty());
            out.extend(why.map(|it| cut(&format!("    {}", said(it)), LONG).into_owned()));
        }
        if let more @ 1.. = here.len().saturating_sub(MOST) {
            out.push(format!("… {more} more"));
        }
    };
    section(None, &|it| matches!(it, Section::Risky | Section::Actions));
    section(Some("Changed outside Terraform:"), &|it| it == Section::Drift);
    out.extend([String::new(), MASKED.into()]);
    out.join("\n")
}
