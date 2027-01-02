//! What an agent is told that is asked why something isn't well: the question, what is known
//! of it, and the rest in parts, each of which a person may leave out before it is sent.
//!
//! Nothing here is an object's own text. Every message in it lost its manifests, addresses'
//! passwords and what has the look of a credential when it was read, and an environment, a
//! container's arguments or a ConfigMap is never read at all.

use std::collections::HashMap;

use crate::about::{About, UNKNOWN};
use crate::app::{App, AppHealth, Counted, Member, MemberKey};
use crate::children::Child;
use crate::command;
use crate::events::{self, Event};
use crate::facts::{Fact, Facts, How};
use crate::health::{Finding, Health, Kind};
use crate::ladder::{State, age};
use crate::object::Role;
use crate::section::Of;
use crate::workload::Workload;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Brief {
    pub question: String,
    /// What it is about, as short as a chip.
    pub subject: String,
    /// What is always sent.
    pub text: String,
    pub parts: Vec<Part>,
}

/// What a person may leave out.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Part {
    pub title: &'static str,
    pub text: String,
}

/// How many images, and pods of one workload, are named.
const IMAGES: usize = 10;
const PODS: usize = 10;

/// Something of a list as a line of it.
fn item(text: impl std::fmt::Display) -> String {
    format!("- {text}")
}

fn unread(notes: &[String]) -> Option<String> {
    let is_any = !notes.is_empty();
    is_any.then(|| format!("Not in this brief, couldn't be read: {}.", notes.join("; ")))
}

impl Brief {
    fn part(&mut self, title: &'static str, lines: Vec<String>) {
        if !lines.is_empty() {
            self.parts.push(Part { title, text: lines.join("\n") });
        }
    }

    /// Of one of Argo CD's or Flux's objects. `place`: which cluster it is in, and what may
    /// be done there, in words. `notes`: what was looked for along its
    /// [chain](Facts::missing) and couldn't be read.
    ///
    /// The error says why there is nothing to ask: it is well.
    pub fn of_object(facts: &Facts, place: &str, notes: &[String]) -> Result<Self, String> {
        let object = facts.object;
        let verdict = facts.verdict();
        if !verdict.state.is_problem() {
            return Err(format!(
                "{} is {} ({}): Ask Why is for one that is Failed, Blocked or Stuck.",
                object.key, verdict.state, verdict.why
            ));
        }
        let what = format!("{} {}", object.key.role.tool(), object.key);
        let mut lines = vec![format!("Kubernetes {what}, in {place}.")];
        lines.push(format!("State: {}.", facts.sentence(&verdict)));
        let tags: Vec<_> = verdict.tags.iter().map(|tag| tag.said(facts.now)).collect();
        if !tags.is_empty() {
            lines.push(format!("Also: {}.", tags.join(", ")));
        }
        lines.extend(facts.sources().iter().map(|source| format!("Source: {source}")));
        lines.extend(facts.revisions().iter().chain(&facts.settings()).map(Fact::to_string));
        let error = object.last_error.iter().filter(|error| !verdict.why.contains(&***error));
        lines.extend(error.map(|error| format!("Last error: {error}")));
        if let Some((cause, how)) = facts.root_cause() {
            let error = cause.last_error.iter().filter(|error| !how.why.contains(&***error));
            let error: String = error.map(|error| format!(" — {error}")).collect();
            lines.push(format!(
                "Root cause, along its chain: {} is {}: {}{error}",
                cause.key, how.state, how.why
            ));
        }
        lines.extend(unread(notes));

        let mut brief = Self {
            question: match verdict.state {
                State::Blocked => format!("Why is {what} blocked, and what would unblock it?"),
                State::Stuck => format!("Why is {what} stuck?"),
                _ => {
                    let does = if object.key.role.is_source() { "fetch" } else { "deploy" };
                    format!("Why does {what} fail to {does}, and what should change?")
                }
            },
            subject: format!("{}/{} {}", object.key.role.kind(), object.key.name, verdict.state),
            text: lines.join("\n"),
            parts: Vec::new(),
        };
        brief.part("conditions", facts.conditions());
        if object.key.role == Role::Application {
            brief.of_application(facts);
        }
        let chain = facts.chain().into_iter().map(|link| {
            let named = format!("{}: {}", link.how, link.key);
            let Some(verdict) = link.verdict else {
                let is_read = !matches!(link.how, How::ManagedBy);
                return named + if is_read { " — not read" } else { "" };
            };
            let error = link.last_error.filter(|error| !verdict.why.contains(&**error));
            let error = error.map(|error| format!(" ({error})")).unwrap_or_default();
            format!("{named} — {}: {}{error}", verdict.state, verdict.why)
        });
        brief.part("chain", chain.collect());
        Ok(brief)
    }

    /// What only Argo CD keeps of one.
    fn of_application(&mut self, facts: &Facts) {
        let detail = facts.detail;
        let mut lines: Vec<_> = facts.operation().iter().map(Fact::to_string).collect();
        let more = |more: usize| (more > 0).then(|| item(format!("and {more} more")));
        if !detail.failed.first.is_empty() {
            lines.push("Resources that failed to sync:".into());
            lines.extend(detail.failed.first.iter().map(item));
            lines.extend(more(detail.failed.more));
        }
        self.part("operation", lines);
        let mut lines: Vec<_> = detail.unsynced.first.iter().map(item).collect();
        lines.extend(more(detail.unsynced.more));
        self.part("out of sync", lines);
        let mut lines: Vec<_> = detail
            .history
            .iter()
            .map(|entry| {
                let at = entry.at.map(|at| format!(", deployed {} ago", age(facts.now, at)));
                item(entry.shown() + &at.unwrap_or_default())
            })
            .collect();
        if !lines.is_empty() {
            lines.insert(0, "Newest first:".into());
        }
        self.part("history", lines);
    }

    /// Of an app that only marks tell of; [`Read`] is what was read for it.
    pub fn of_app(about: &About, read: &Read, place: &str, now: i64) -> Result<Self, String> {
        let app = about.app;
        let named = match about.is_probable() {
            true => format!("app {} (probably Argo CD's)", app.key),
            false => format!("Argo CD app {}", app.key),
        };
        let health = &app.health;
        if health.state == State::Ready {
            return Err(format!(
                "{named} is Ready ({}): Ask Why is for one that isn't.",
                health.why
            ));
        }
        let cause = match health.causes.first() {
            Some(cause) => format!(" — {}, {}", cause.why, cause.member.said(true)),
            None if health.why.is_empty() => String::new(),
            None => format!(" — {}", health.why),
        };
        let question = match health.health {
            Health::Degraded => format!("Why is {named} Degraded{cause}?"),
            Health::Progressing => format!("Why is {named} still Progressing{cause}?"),
            Health::Suspended => format!("Why is {named} Suspended{cause}?"),
            Health::Healthy => format!("Is anything wrong with {named}?"),
            Health::Missing | Health::Unknown => {
                format!("What is wrong with {named} (Unknown{cause})?")
            }
        };
        let mut brief = Self {
            question,
            subject: format!("{} {}", app.key, health.health),
            text: String::new(),
            parts: Vec::new(),
        };
        let mut lines = lead(about, &named, place);
        lines.push(how(health, read.of, now));
        if health.is_from_rows {
            lines.push(
                "Some of it is from rows alone: cells can hide a paused Deployment or a stuck \
                 rollout whose old pods still serve."
                    .into(),
            );
        }
        lines.extend(objects(app));
        let images = app.images();
        if !images.is_empty() {
            let more = images.len().saturating_sub(IMAGES);
            let more = if more > 0 { format!(" and {more} more") } else { String::new() };
            let first = &images[..images.len().min(IMAGES)];
            lines.push(format!("Images: {}{more}.", first.join(", ")));
        }
        for cause in &health.causes {
            let line = command::describe(&cause.member, read.context);
            lines.extend(line.map(|line| format!("Read {} with: {line}", cause.member.said(true))));
        }
        let of = Of::App(app.key.clone());
        let argocd = command::of(&of, read.context).filter(|_| !about.is_probable());
        lines.extend(argocd.map(|line| {
            format!(
                "Its Application, against your own Argo CD server (never this kubeconfig): {line}"
            )
        }));
        lines.extend(unread(read.notes));
        brief.text = lines.join("\n");

        let its = |member: &Member| read.objects.get(&member.key).copied();
        let conditions = app.members.iter().filter_map(|member| {
            Some(conditions(its(member)?, now))
                .filter(|lines| !lines.is_empty())
                .map(|lines| format!("{}:\n{}", member.key.said(true), lines.join("\n")))
        });
        brief.part("conditions", conditions.collect());
        let pods = app.members.iter().filter_map(|member| {
            let pods = read.pods.get(&member.key).filter(|pods| !pods.is_empty())?;
            let mut lines = vec![format!("Pods of {}:", member.key.said(true))];
            lines.extend(pods.iter().take(PODS).map(|pod| {
                let how = pod.finding.as_ref().map(found);
                format!("  {}: {}", pod.name, how.unwrap_or_else(|| "not said".into()))
            }));
            if pods.len() > PODS {
                lines.push(format!("  … {} more", pods.len() - PODS));
            }
            Some(lines.join("\n"))
        });
        brief.part("pods", pods.collect());
        let events = health
            .causes
            .iter()
            .filter_map(|cause| events::said(read.events.get(&cause.member)?, &cause.member, now));
        brief.part("events", events.collect());
        Ok(brief)
    }
}

/// What was read for an app's brief.
#[derive(Clone, Copy, Debug)]
pub struct Read<'a> {
    /// The cluster's name, as `kubectl` takes it.
    pub context: &'a str,
    /// What the health is of, where that isn't the whole app:
    /// [`Of`](crate::checkout::marked::Of).
    pub of: Option<&'a str>,
    pub objects: &'a HashMap<MemberKey, &'a Workload>,
    /// The pods of those that aren't well.
    pub pods: &'a HashMap<MemberKey, Vec<&'a Child>>,
    /// What happened to the causes.
    pub events: &'a HashMap<MemberKey, Vec<Event>>,
    pub notes: &'a [String],
}

/// Which app it is, why its marks tell of it, and what isn't known for that.
fn lead(about: &About, named: &str, place: &str) -> Vec<String> {
    let mut lines = vec![match about.is_probable() {
        true => format!("Kubernetes {named}, in {place}."),
        false => format!(
            "Kubernetes {named}, read from the marks that Argo CD leaves on its objects, in \
             {place}."
        ),
    }];
    if let Some(installation) = &about.app.key.installation {
        lines.push(format!("Its marks carry installation id {installation}."));
    }
    lines.extend(about.lead());
    let small = |text: &str| text[..1].to_lowercase() + &text[1..];
    let unknown = UNKNOWN.map(small).join(", ");
    lines.push(format!("Not known here: {unknown}. That is {}.", about.place()));
    lines
}

fn how(health: &AppHealth, of: Option<&str>, now: i64) -> String {
    let mut line = format!(
        "Its health, by Argo CD's built-in rules held against its objects here (what somebody \
         configured in Argo CD besides isn't known): {} — {}",
        health.health, health.why
    );
    if health.health == Health::Unknown && health.state != State::Unknown {
        line += &format!(" (listed with {}: the worst that is known of it)", health.state);
    }
    line.extend(of.map(|of| format!("; {of}")));
    let since = health.since.filter(|_| health.health != Health::Healthy);
    line.extend(since.map(|since| format!("; for {} ({})", age(now, since.at), since.by)));
    line + "."
}

/// `Degraded — 1/3 updated (from its row)`.
fn found(finding: &Finding) -> String {
    let health = finding.health.map_or_else(|| "not read yet".into(), |health| health.to_string());
    let row = if finding.is_from_row { " (from its row)" } else { "" };
    format!("{health} — {}{row}", finding.why)
}

/// Each object, and how it counts.
fn objects(app: &App) -> Vec<String> {
    let mut lines = vec!["Its objects:".to_owned()];
    lines.extend(app.counted().map(|(member, counted)| {
        let how = match counted {
            Counted::As(finding) => match (&finding.detail, finding.health) {
                (Some(detail), health) if health != Some(Health::Healthy) => {
                    format!("{} — {detail}", found(finding))
                }
                _ => found(finding),
            },
            Counted::Unread => "not read yet".into(),
            Counted::ByItsRollout => "scaled by its Rollout".into(),
            Counted::Not if member.marks.is_health_ignored => {
                "ignore-healthcheck: not counted, as in Argo CD".into()
            }
            Counted::Not => "no rule for its health".into(),
        };
        item(format!("{}: {how}", member.key.said(true)))
    }));
    lines.extend(app.hooks.iter().map(|hook| {
        let how = hook.finding.as_ref().map_or_else(|| "not read".into(), found);
        item(format!("hook {}: {how} — not counted, as in Argo CD", hook.key.said(true)))
    }));
    lines
}

/// What an object says of itself, a line each.
fn conditions(object: &Workload, now: i64) -> Vec<String> {
    let mut lines = Vec::new();
    if !object.counts.is_empty() {
        let counts = object.counts.iter().map(|(what, count)| format!("{count} {what}"));
        lines.push(format!("  {}", counts.collect::<Vec<_>>().join(", ")));
    }
    if object.kind == Kind::CronJob {
        let at = |at: Option<i64>| at.map_or("never".into(), |at| format!("{} ago", age(now, at)));
        let (last, success) = (at(object.last_run), at(object.last_success));
        lines.push(format!("  last scheduled {last}, last succeeded {success}"));
    }
    lines.extend(object.conditions.iter().map(|condition| {
        let mut line = format!("  {} {}", condition.kind, condition.status);
        line.extend(condition.reason.as_ref().map(|reason| format!(" ({reason})")));
        line.extend(condition.message.as_ref().map(|message| format!(": {message}")));
        line.extend(condition.since.map(|since| format!(" — for {}", age(now, since))));
        line
    }));
    lines
}
