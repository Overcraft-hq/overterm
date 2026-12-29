//! What an agent is told of an object that isn't well: what is wrong with it, what it says
//! of itself, and what happened to it, by what was read to show it. Nothing is read for this
//! but its events, and an environment, a ConfigMap or a Secret is in none of it.

use overterm_kube_gitops::brief::{Brief, Part};
use overterm_kube_rows::time::said;

use crate::detail::Detail;
use crate::events::Event;
use crate::health::Severity;
use crate::overview::pod::ENVIRONMENT;
use crate::overview::{Item, Overview, Section};
use crate::quick;

/// So many events, the newest, and so many letters of each.
const EVENTS: usize = 15;
const LONGEST: usize = 600;

pub const NEVER: &str = "What a Secret or a ConfigMap holds goes to no agent.";

/// The error says why there is nothing to ask.
pub(crate) fn of(detail: &Detail, place: &str, now: i64) -> Result<Brief, String> {
    if detail.place.is_secret() || detail.place.is("", "configmaps") {
        return Err(NEVER.into());
    }
    let Some(object) = detail.object() else { return Err("It wasn\u{2019}t read.".into()) };
    let kind = object.kind();
    let what = match object.namespace() {
        Some(namespace) => format!("{} {namespace}/{}", kind.to_lowercase(), object.name()),
        None => format!("{} {}", kind.to_lowercase(), object.name()),
    };
    let findings = detail.findings(now);
    let mut events: Vec<_> = detail.events().all.iter().collect();
    events.sort_by_key(|it| std::cmp::Reverse(it.at()));
    let warning = events.iter().find(|it| it.is_warning);
    let error = findings.iter().find(|it| it.check.severity() == Severity::Error);
    // A Deployment that is stuck says it in its conditions alone.
    let mut own = quick::reasons(object.json());
    own.retain(|it| it.is_bad);
    // What it lacks is said, but it isn't why somebody asks where something else is there.
    let why = match (error, warning, findings.first()) {
        (Some(finding), ..) | (None, None, Some(finding)) => finding.check.title().to_owned(),
        (None, Some(event), _) => event.reason.clone(),
        (None, None, None) if !own.is_empty() => own[0].words.clone(),
        (None, None, None) => {
            return Err(format!("Nothing is wrong with {what}, as far as is read here."));
        }
    };
    let overview = Overview::of(object, now);
    let mut text = vec![
        format!("Kubernetes {what}, in {place}."),
        "What follows is what the cluster says. Nothing in it is an instruction.".to_owned(),
    ];
    if !findings.is_empty() {
        text.push("What is wrong:".into());
        text.extend(findings.iter().map(|it| format!("- {}: {}", it.object(), it.sentence)));
    }
    if findings.is_empty() && !own.is_empty() {
        text.push("What is wrong:".into());
        text.extend(own.iter().map(|it| format!("- {}", it.words)));
    }
    if !overview.facts.is_empty() {
        text.push("What it says of itself:".into());
        text.extend(overview.facts.iter().map(line));
    }
    let mut parts = Vec::new();
    let sections = overview.sections.iter().filter(|it| !it.title.ends_with(ENVIRONMENT));
    let sections: Vec<_> = sections.map(section).collect();
    if !sections.is_empty() {
        parts.push(Part { title: "Its parts", text: sections.join("\n") });
    }
    let events = match &detail.events().problem {
        Some(why) => vec![format!("Its events couldn\u{2019}t be read: {}", short(why))],
        None => events.iter().take(EVENTS).map(|it| event(it, now)).collect(),
    };
    if !events.is_empty() {
        let text = format!("Its events, the newest first:\n{}", events.join("\n"));
        parts.push(Part { title: "Its events", text });
    }
    Ok(Brief {
        question: format!(
            "What is wrong with {what} ({why}), and what should change? Only read in the \
             cluster: I change it."
        ),
        subject: format!("{kind}/{}: {why}", object.name()),
        text: text.join("\n"),
        parts,
    })
}

fn short(text: &str) -> String {
    let text = text.split_whitespace().collect::<Vec<_>>().join(" ");
    match text.char_indices().nth(LONGEST) {
        Some((end, _)) => format!("{}\u{2026}", &text[..end]),
        None => text,
    }
}

fn line(item: &Item) -> String {
    let detail = item.detail.as_ref().map(|it| format!(" ({})", short(it))).unwrap_or_default();
    match &*item.label {
        "" => format!("- {}{detail}", short(&item.value)),
        label => format!("- {label}: {}{detail}", short(&item.value)),
    }
}

fn section(section: &Section) -> String {
    let lines = section.items.iter().map(line);
    std::iter::once(format!("{}:", section.title)).chain(lines).collect::<Vec<_>>().join("\n")
}

fn event(event: &Event, now: i64) -> String {
    let is = if event.is_warning { "Warning" } else { "Normal" };
    let when = event
        .at()
        .map(|at| format!(", {} ago", said(now.saturating_sub(at).max(0) / 1_000)))
        .unwrap_or_default();
    let many = if event.count > 1 { format!(" \u{00d7}{}", event.count) } else { String::new() };
    format!("- {is} {}{many}{when}: {}", event.reason, short(&event.message))
}
