//! A look at one row without opening it: why it fails as its object says it, a pod's last
//! lines and the newest events. Each is asked for once, and nothing is followed.
//!
//! - **A Secret's object is never asked for**, nor a ConfigMap's: only a pod's or a
//!   Deployment's, whose trouble is known here.

use std::time::Duration;

use overterm_kube_rows::ask::Ask;
use overterm_kube_rows::manifest;
use overterm_kube_rows::wire::{Heard, Now, Request, Step};
use overterm_logs::line::Level;
use serde_json::Value;

use crate::JSON;
use crate::events::{self, Event};
use crate::log::{self, Key};
use crate::object::{Object, Place, count, each, text, whole};

/// So many of a log's lines, of the events and of the reasons.
const LINES: usize = 15;
const EVENTS: usize = 5;
const REASONS: usize = 6;
/// So many characters of a line.
const LONG: usize = 400;

/// Who goes down the list doesn't ask about each row that they pass.
pub const PAUSE: Duration = Duration::from_millis(150);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Line {
    pub words: String,
    pub is_bad: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Part<T> {
    /// There is none of such a kind.
    #[default]
    None,
    Reading,
    There(T),
    /// Why there is nothing.
    Said(String),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Job {
    Object,
    Events,
    Log,
}

#[derive(Debug)]
pub struct Quick {
    pub place: Place,
    pub reasons: Part<Vec<Line>>,
    /// `web, last lines`.
    pub log_title: Option<String>,
    pub log: Part<Vec<Line>>,
    pub events: Part<Vec<Event>>,
    wait: Duration,
    due: Option<Duration>,
    wants: Vec<(Job, Ask)>,
    out: Vec<(Request, Job)>,
    last: Request,
}

impl Quick {
    /// Asks once `wait` is over.
    pub fn new(place: Place, wait: Duration) -> Self {
        let mut wants = Vec::new();
        let (mut reasons, mut log) = (Part::None, Part::None);
        if place.is_pod() || place.is("apps", "deployments") {
            wants.push((Job::Object, Ask { path: place.path(), accept: JSON }));
            reasons = Part::Reading;
        }
        if place.is_pod() {
            log = Part::Reading;
        }
        let namespace = place.namespace.as_deref();
        wants.push((Job::Events, events::about(&place.title, &place.name, namespace, None)));
        Self {
            place,
            reasons,
            log_title: None,
            log,
            events: Part::Reading,
            wait,
            due: None,
            wants,
            out: Vec::new(),
            last: Request::default(),
        }
    }

    pub fn next(&mut self, now: Now) -> Option<Step> {
        let due = *self.due.get_or_insert(now.since + self.wait);
        if now.since < due {
            return None;
        }
        let (job, ask) = self.wants.pop()?;
        self.last = self.last.after();
        self.out.push((self.last, job));
        Some(Step::Ask { request: self.last, ask, streams: false })
    }

    pub fn wakes(&self) -> Option<Duration> {
        self.due.filter(|_| !self.wants.is_empty())
    }

    pub fn heard(&mut self, request: Request, heard: Heard, _: Now) {
        let Some(at) = self.out.iter().position(|it| it.0 == request) else { return };
        let job = self.out.swap_remove(at).1;
        let answer = log::answered(heard).map_err(|why| why.message);
        match job {
            Job::Object => {
                let read = |it| Object::read(it).map_err(|_| "The answer is no object.".into());
                match answer.and_then(read) {
                    Ok(object) => self.is(object.json()),
                    Err(why) => {
                        if self.log == Part::Reading {
                            self.log = Part::Said(why.clone());
                        }
                        self.reasons = Part::Said(why);
                    }
                }
            }
            Job::Events => {
                let read = |it| events::read(it).ok_or("The answer is no list.".into());
                self.events = match answer.and_then(read) {
                    Ok((mut events, _)) => {
                        events.truncate(EVENTS);
                        Part::There(events)
                    }
                    Err(why) => Part::Said(why),
                };
            }
            Job::Log => {
                self.log = match answer.map(last_lines) {
                    Ok(lines) if lines.is_empty() => Part::Said("Its log is empty.".into()),
                    Ok(lines) => Part::There(lines),
                    Err(why) => Part::Said(why),
                }
            }
        }
    }

    fn is(&mut self, object: &Value) {
        self.reasons = Part::There(reasons(object));
        let Some(namespace) = self.place.namespace.as_deref().filter(|_| self.place.is_pod())
        else {
            return;
        };
        match whose_log(object) {
            Ok((container, is_previous)) => {
                let when = if is_previous { "before its last restart" } else { "last lines" };
                self.log_title = Some(format!("{container}, {when}"));
                let key = Key { pod: self.place.name.clone(), container };
                self.wants.push((Job::Log, log::last(namespace, &key, is_previous, LINES)));
            }
            Err(why) => self.log = Part::Said(why),
        }
    }
}

/// On one line, and with an end.
pub fn short(words: &str) -> String {
    let words: Vec<_> = words.split_whitespace().collect();
    let words = words.join(" ");
    match words.char_indices().nth(LONG) {
        Some((end, _)) => format!("{} …", &words[..end]),
        None => words,
    }
}

fn last_lines(answer: &[u8]) -> Vec<Line> {
    let all = log::lines(answer, None);
    let line = |it: &overterm_logs::line::LogLine| Line {
        words: short(&it.message),
        is_bad: it.level.is_some_and(|it| it >= Level::Error),
    };
    all[all.len().saturating_sub(LINES)..].iter().map(line).collect()
}

/// `: message`, without a manifest that it may quote.
fn told(of: &Value) -> String {
    let message = text(&of["message"]).map(manifest::without);
    message.map(|it| format!(": {it}")).unwrap_or_default()
}

/// Why it fails, by its containers and its conditions; nothing of one that runs.
pub(crate) fn reasons(object: &Value) -> Vec<Line> {
    let mut all: Vec<Line> = Vec::new();
    let mut say = |words: String, is_bad| {
        let line = Line { words: short(&words), is_bad };
        if !all.contains(&line) {
            all.push(line);
        }
    };
    let status = &object["status"];
    for (key, role) in [("initContainerStatuses", "init "), ("containerStatuses", "")] {
        for it in each(&status[key]) {
            let name = format!("{role}{}", text(&it["name"]).unwrap_or("?"));
            let (state, restarts) = (&it["state"], count(&it["restartCount"]));
            let (waiting, over) = (&state["waiting"], &state["terminated"]);
            if waiting.is_object() {
                let reason = text(&waiting["reason"]).unwrap_or("waiting");
                say(format!("{name}: waiting — {reason}{}", told(waiting)), true);
            } else if over.is_object() {
                if count(&over["exitCode"]) == 0 && over["reason"] != "OOMKilled" {
                    continue;
                }
                say(format!("{name}: {}", ended(over)), true);
            } else if state["running"].is_object() && it["ready"] == false && role.is_empty() {
                say(format!("{name}: running, not ready"), false);
            }
            let last = &it["lastState"]["terminated"];
            if restarts > 0 && last.is_object() {
                say(format!("{name}: restarted {restarts}×, last {}", ended(last)), true);
            }
        }
    }
    for it in each(&status["conditions"]) {
        let kind = text(&it["type"]).unwrap_or("?");
        let reason = text(&it["reason"]).map(|it| format!(" ({it})")).unwrap_or_default();
        // A pod's Ready is its containers', which were said.
        if it["status"] == "False" && ["PodScheduled", "Progressing", "Available"].contains(&kind) {
            say(format!("{kind} false{reason}{}", told(it)), true);
        } else if it["status"] == "True" && kind == "ReplicaFailure" {
            say(format!("{kind}{reason}{}", told(it)), true);
        }
    }
    if all.is_empty()
        && let Some(reason) = text(&status["reason"])
    {
        all.push(Line { words: short(&format!("{reason}{}", told(status))), is_bad: true });
    }
    all.truncate(REASONS);
    all
}

/// `Error, exit 1 (…): message`.
fn ended(it: &Value) -> String {
    let reason = text(&it["reason"]).unwrap_or("terminated");
    let code = whole(&it["exitCode"]).map(|code| {
        let means = means(code, reason).map(|it| format!(" ({it})")).unwrap_or_default();
        format!(", exit {code}{means}")
    });
    format!("{reason}{}{}", code.unwrap_or_default(), told(it))
}

fn means(code: i64, reason: &str) -> Option<String> {
    let known = match code {
        1 => "a general error: its log says why",
        2 => "a usage error: the program refused its arguments",
        126 => "the command couldn't be run: not executable, or a permission",
        127 => "a command wasn't found",
        137 if reason == "OOMKilled" => "SIGKILL: the container went over its memory limit",
        137 => "SIGKILL, and not for its memory limit: something killed it",
        139 => "SIGSEGV: it crashed",
        143 => "SIGTERM: it was asked to stop",
        129..=159 => return Some(format!("killed by signal {}", code - 128)),
        255 => "an exit status out of range",
        _ => return None,
    };
    Some(known.into())
}

/// The container in trouble, and whether the log is that of the instance before; else the
/// first that started. Or why there is none.
fn whose_log(pod: &Value) -> Result<(String, bool), String> {
    let status = &pod["status"];
    let own = || each(&status["containerStatuses"]);
    let named = |it: &Value| text(&it["name"]).map(ToOwned::to_owned);
    let ended = |it: &Value| it["state"]["terminated"].is_object();
    let is_up = |it: &Value| it["state"]["running"].is_object() && it["ready"] == true;
    let mut trouble: Vec<_> = each(&status["initContainerStatuses"])
        .chain(own())
        .filter_map(|it| {
            let has_restarted = count(&it["restartCount"]) > 0;
            let has_failed = ended(it) && count(&it["state"]["terminated"]["exitCode"]) != 0;
            // One that restarted and runs well is asked after the others.
            let found = (named(it)?, has_restarted);
            (has_restarted || has_failed).then(|| (is_up(it) || ended(it) && !has_failed, found))
        })
        .collect();
    trouble.sort_by_key(|it| it.0);
    if let Some((_, found)) = trouble.into_iter().next() {
        return Ok(found);
    }
    let started = own().find(|it| it["state"]["running"].is_object() || ended(it));
    if let Some(name) = started.and_then(named) {
        return Ok((name, false));
    }
    Err(match own().next() {
        Some(it) => {
            let name = text(&it["name"]).unwrap_or("its container");
            let why = text(&it["state"]["waiting"]["reason"]).map(|it| format!(" ({it})"));
            format!("No log yet: {name} is waiting{}.", why.unwrap_or_default())
        }
        None => "No log yet: no container has started.".into(),
    })
}

#[cfg(test)]
mod tests;
