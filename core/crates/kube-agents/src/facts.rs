//! What the Kubernetes page works out: `k8s_health`, what is wrong in some namespaces, and
//! `k8s_tree`, what hangs on an object.

use std::sync::Arc;

use overterm_bridge::{Call, ToolError};
use overterm_kube_detail::detail::{Detail, State};
use overterm_kube_detail::health::report::{Checkup, Report};
use overterm_kube_detail::health::{Check, Finding, Severity};
use overterm_kube_detail::object;
use overterm_kube_detail::tab::Tab;
use overterm_kube_detail::tree::{Node, Root, Tree};

use crate::Agents;
use crate::place::{name, needs, number, text};
use crate::reads::Failed;
use crate::text::{finished, plural};

const USUAL: usize = 100;
const MOST: usize = 500;
/// So many lines of a tree are told.
const LINES: usize = 300;
/// So many of its nodes that are wrong are named above it.
const NAMED: usize = 10;

impl Agents {
    pub(crate) fn health(&self, call: &Call) -> Result<String, ToolError> {
        let place = self.place(call)?;
        let most = number(call, "limit", USUAL, (1, MOST));
        let code = text(call, "check").map(str::to_uppercase);
        let is_known = |code: &String| Check::ALL.iter().any(|it| it.code() == code);
        if code.as_ref().is_some_and(|it| !is_known(it)) {
            let codes = Check::ALL.map(Check::code).join(", ");
            return Err(ToolError::arguments(format!("“check” is a code: {codes}.")));
        }
        let discovery = self.discovery(call, &place)?;
        let checkup = Checkup::new(place.scope.clone(), &discovery);
        let client = place.client();
        let report = place.runs(call, client.checkup(checkup, || {}), |it| it.report().cloned())?;
        let source =
            "Read for this answer: the checks' lists, each bounded (no Secret or ConfigMap).";
        let mut lines = vec![place.header(None), source.into()];
        lines.extend(found(&report, most, call.flag("errors_only"), code.as_deref()));
        Ok(finished(&lines.join("\n")))
    }

    pub(crate) fn tree(&self, call: &Call) -> Result<String, ToolError> {
        const TOOL: &str = "k8s_tree";
        let place = self.place(call)?;
        let named = needs(call, TOOL, "name", "the object's name, from k8s_get")?;
        let named = name(named, "an object's")?;
        let kind = self.kind(call, &place, TOOL, None)?;
        let at = |namespace| object::Place::new(kind.kind.clone(), &kind.name, namespace, named);
        if !kind.kind.namespaced || Root::of(&at(Some("default"))).is_none() {
            return Err(ToolError::arguments(
                "k8s_tree is a pod's, a workload's (deployment, statefulset, daemonset, \
                 replicaset, job, cronjob), a Service's, an Ingress's or an HTTPRoute's.",
            ));
        }
        let at = at(Some(place.needs_namespace(TOOL)?));
        let discovery = self.discovery(call, &place)?;
        let detail = Detail::new(at, Some(Arc::clone(&discovery)), 0).once();
        let client = place.client();
        let (kept, runs) = client.detail(detail, || {});
        kept.with(|it, _| it.look(Tab::Overview, true));
        let now = place.now();
        let read = place.runs(call, (kept, runs), |it| match it.state() {
            State::Failed(why) => Some(Err(why.clone())),
            State::Gone => Some(Err("It is gone.".into())),
            State::Withheld => Some(Err("A Secret is never read for an agent.".into())),
            State::Loading | State::There => Some(Ok((it.tree()?.clone(), it.findings(now)))),
        })?;
        let (tree, findings) = read.map_err(Failed::Said)?;
        let source = "Read for this answer: the object, then the lists its tree needs in its \
                      namespace, bounded; Secrets, ConfigMaps, claims and accounts by name only.";
        let what = format!("{}/{named}", kind.name.to_lowercase());
        let mut lines = vec![place.header(Some(&kind.kind)), source.into()];
        lines.extend(drawn(&tree, &findings, &what));
        Ok(finished(&lines.join("\n")))
    }
}

fn found(report: &Report, most: usize, only_errors: bool, code: Option<&str>) -> Vec<String> {
    let mut lines =
        vec![format!("{} ({} checked).", report.said(), plural(report.checked, "object"))];
    let is_shown = |it: &&Finding| {
        (!only_errors || it.check.severity() == Severity::Error)
            && code.is_none_or(|code| it.check.code() == code)
    };
    let shown: Vec<_> = report.findings.iter().filter(is_shown).collect();
    if shown.is_empty() && !report.findings.is_empty() {
        lines.push(format!("None of them is {}.", code.unwrap_or("an error")));
    }
    for finding in shown.iter().take(most) {
        let place = finding.about.namespace.as_ref().map(|it| format!(" in {it}"));
        let is_error = finding.check.severity() == Severity::Error;
        lines.push(format!(
            "- {} {} {}{}: {} ({})",
            finding.check.code(),
            if is_error { "problem" } else { "warning" },
            finding.object(),
            place.unwrap_or_default(),
            finding.sentence,
            finding.check.title()
        ));
    }
    if shown.len() > most {
        lines.push(format!("… {} more left out (limit).", shown.len() - most));
    }
    let quiet = |it: &Check| !report.findings.iter().any(|finding| finding.check == *it);
    let quiet: Vec<_> = Check::ALL.into_iter().filter(quiet).collect();
    let (passed, unread): (Vec<_>, Vec<_>) =
        quiet.into_iter().partition(|it| report.ran.contains(it));
    if !passed.is_empty() {
        let passed: Vec<_> =
            passed.iter().map(|it| format!("{} {}", it.code(), it.title())).collect();
        lines.push(format!("Passed, over lists read whole: {}.", passed.join("; ")));
    }
    if !unread.is_empty() {
        let unread: Vec<_> = unread.iter().map(|it| it.code()).collect();
        let unread = unread.join(", ");
        lines.push(format!("Not checked (a list not served, refused or cut short): {unread}."));
    }
    lines.extend(report.notes.iter().cloned());
    lines
}

fn drawn(tree: &Tree, findings: &[Finding], what: &str) -> Vec<String> {
    let nodes = tree.lines();
    let wrong: Vec<_> =
        nodes.iter().filter(|it| it.1.health.is_problem()).map(|it| node(it.1)).collect();
    let mut lines = vec![match wrong.len() {
        0 => format!("The tree of {what}: nothing red."),
        count => {
            let named = wrong[..count.min(NAMED)].join("; ");
            format!("The tree of {what}: {count} red — {named}.")
        }
    }];
    for (depth, node) in nodes.iter().take(LINES) {
        lines.push(format!("{}- {}", "  ".repeat(*depth), line(node)));
    }
    if nodes.len() > LINES {
        lines.push(format!("… {} more nodes left out.", nodes.len() - LINES));
    }
    let finding =
        |it: &Finding| format!("Finding {} {}: {}", it.check.code(), it.object(), it.sentence);
    lines.extend(findings.iter().map(finding));
    lines.extend(tree.notes.iter().cloned());
    lines
}

/// `secret/web-db (uses: env DB_PASSWORD) — not found [Missing]`.
fn line(of: &Node) -> String {
    let mut line = node(of);
    let how: Vec<_> = [of.relation.word(), of.how.as_deref().unwrap_or("")]
        .into_iter()
        .filter(|it| !it.is_empty())
        .collect();
    if !how.is_empty() {
        line = format!("{line} ({})", how.join(": "));
    }
    if let Some(status) = of.status.as_ref().filter(|it| !it.is_empty()) {
        line = format!("{line} — {status}");
    }
    format!("{line} [{}]", of.health.word())
}

/// `deployment/web`, `container app`.
fn node(of: &Node) -> String {
    let between = if of.link.is_some() { "/" } else { " " };
    format!("{}{between}{}", of.kind.to_lowercase(), of.name)
}
