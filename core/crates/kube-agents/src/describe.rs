//! `k8s_describe`: one object, as `kubectl describe` sums it up.

use overterm_bridge::{Call, ToolError};
use overterm_kube_detail::events as told;
use overterm_kube_detail::events::Event;
use overterm_kube_detail::object::selector;
use overterm_kube_detail::overview::{Item, Overview};
use overterm_kube_rows::ask::Listing;
use overterm_kube_rows::kind::Kind;
use overterm_kube_rows::table::Table;

use crate::Agents;
use crate::place::{Place, name, needs};
use crate::reads::{Read, is_map, is_secret, selectors, singular};
use crate::text::{Masker, age, finished, short};

/// So many of its events are told, and so many of its pods.
const EVENTS: usize = 15;
const PODS: usize = 30;

impl Agents {
    pub(crate) fn describe(&self, call: &Call) -> Result<String, ToolError> {
        const TOOL: &str = "k8s_describe";
        let place = self.place(call)?;
        let kind = self.kind(call, &place, TOOL, None)?;
        let named =
            name(needs(call, TOOL, "name", "the object's name, from k8s_get")?, "an object's")?;
        let is_namespaced = kind.kind.namespaced;
        let namespace = is_namespaced.then(|| place.needs_namespace(TOOL)).transpose()?;
        let mut lines = vec![place.header(Some(&kind.kind))];
        let is_shut = is_secret(&kind.kind) || is_map(&kind.kind);
        if let Some(namespace) = namespace.filter(|_| is_shut) {
            let (title, of) = (&kind.name, singular(&kind));
            let Some(row) = place.row(call, &kind.kind, namespace, named)? else {
                return Err(ToolError::refused(format!("No {of} {namespace}/{named}.")));
            };
            lines.push(kept_shut(title, namespace, &row));
            if let Ok(events) = place.events_of(call, title, Some(namespace), named, None) {
                let about = format!("{}/{named}", title.to_lowercase());
                lines.push(events_said(&events, &about, place.now()));
            }
            return Ok(finished(&lines.join("\n")));
        }

        let object = place.object(call, &kind, namespace, named)?;
        let overview = Overview::of(&object, place.now());
        let of = object.namespace().map(|it| format!("{it}/")).unwrap_or_default();
        lines.push(said(&overview, &format!("{} {of}{}", object.kind(), object.name())));

        let picks = overview.pods.as_ref().and_then(selector);
        if let (Some(picks), Some(namespace)) = (picks, namespace) {
            let listing = Listing::new(Kind::pods(), Some(namespace));
            let listing = listing.of(selectors(Some(&picks), None));
            // What it is said of stands without them.
            if let Ok(table) = place.rows(call, &listing, 500) {
                lines.push(pods(&table, &picks));
            }
        }
        let about = format!("{}/{}", object.kind().to_lowercase(), object.name());
        let events = place.events_of(call, object.kind(), object.namespace(), named, object.uid());
        lines.push(match events {
            Ok(events) => events_said(&events, &about, place.now()),
            Err(why) => format!("Its events couldn't be read: {why}"),
        });
        Ok(finished(&Masker::of(object.json()).mask(&lines.join("\n"))))
    }
}

impl Place {
    pub(crate) fn events_of(
        &self,
        call: &Call,
        kind: &str,
        namespace: Option<&str>,
        name: &str,
        uid: Option<&str>,
    ) -> Read<Vec<Event>> {
        let answer = self.get(call, told::about(kind, name, namespace, uid))?;
        Ok(told::read(&answer).map(|it| it.0).unwrap_or_default())
    }
}

/// A Secret or a ConfigMap by its row: how many keys it has, and never which.
fn kept_shut(
    title: &str,
    namespace: &str,
    (columns, row): &(
        std::sync::Arc<overterm_kube_rows::table::Columns>,
        overterm_kube_rows::row::Row,
    ),
) -> String {
    let cell = |name: &str| columns.find(name).map(|at| row.cell(at).text);
    let mut said = format!("{title} {namespace}/{}: ", row.name());
    if title == "Secret" {
        said = format!("{said}type {}, ", cell("Type").unwrap_or("?"));
    }
    let keys = cell("Data").unwrap_or("?");
    said = format!("{said}{keys} {}", if keys == "1" { "key" } else { "keys" });
    if let Some(age) = cell("Age").filter(|it| !it.is_empty()) {
        said = format!("{said}, made {age} ago");
    }
    match title {
        "Secret" => {
            said + ". Its keys and values are never read for an agent; the user can Show it on \
                    the Kubernetes page."
        }
        _ => {
            said + ". What is in it isn't read for an agent; the user has it on the Kubernetes \
                    page."
        }
    }
}

fn said(overview: &Overview, title: &str) -> String {
    let mut lines = vec![title.to_owned()];
    lines.extend(overview.facts.iter().map(|it| item(it, "")));
    if let Some(rollout) = &overview.rollout
        && overview.facts.iter().all(|it| it.label != "Rollout")
    {
        lines.push(format!("Rollout: {}", rollout.words));
    }
    for section in overview.sections.iter().filter(|it| !it.items.is_empty()) {
        lines.push(format!("{}:", section.title));
        lines.extend(section.items.iter().map(|it| item(it, "  ")));
    }
    lines.join("\n")
}

fn item(item: &Item, indent: &str) -> String {
    let line = format!("{indent}{}: {}", item.label, item.value);
    match item.detail.as_deref().filter(|it| !it.is_empty()) {
        Some(detail) => format!("{line} — {}", detail.replace('\n', "; ")),
        None => line,
    }
}

/// The pods that a workload or a Service selects, a line each.
fn pods(table: &Table, picks: &str) -> String {
    let find = |name: &str| table.columns.find(name);
    let (Some(status), ready, restarts) = (find("Status"), find("Ready"), find("Restarts")) else {
        return format!("Pods it selects ({picks}): none.");
    };
    let mut rows: Vec<_> = table.rows.iter().collect();
    if rows.is_empty() {
        return format!("Pods it selects ({picks}): none.");
    }
    rows.sort_by(|a, b| a.id().cmp(&b.id()));
    let mut lines = vec![format!("Pods it selects ({picks}):")];
    for row in rows.iter().take(PODS) {
        let cell = |at: Option<usize>| at.map_or("", |at| row.cell(at).text.trim());
        let mut line = format!("  {}: {}", row.name(), cell(Some(status)));
        let ready = cell(ready)
            .split_once('/')
            .filter(|(a, b)| [a, b].iter().all(|it| it.trim().parse::<u32>().is_ok()));
        if let Some((ready, all)) = ready {
            line = format!("{line}, {}/{} ready", ready.trim(), all.trim());
        }
        // `5 (3m ago)`.
        let (count, last) = cell(restarts).split_once(' ').unwrap_or((cell(restarts), ""));
        if count.parse::<i64>().is_ok_and(|it| it > 0) {
            line = format!("{line}, {count} restarts");
            let last = last.trim().trim_start_matches('(').trim_end_matches(')');
            if !last.is_empty() {
                line = format!("{line} (last {last})");
            }
        }
        lines.push(line);
    }
    if rows.len() > PODS {
        lines.push(format!("  … {} more", rows.len() - PODS));
    }
    lines.join("\n")
}

/// What was told of an object.
pub(crate) fn events_said(events: &[Event], about: &str, now: i64) -> String {
    if events.is_empty() {
        return "No events.".into();
    }
    let mut lines = vec![format!("Events of {about}, newest first:")];
    for event in events.iter().take(EVENTS) {
        let kind = if event.is_warning { "Warning" } else { "Normal" };
        let mut line = format!("{kind} {}", event.reason);
        if event.count > 1 {
            line = format!("{line} ×{}", event.count);
        }
        if let Some(at) = event.at() {
            line = format!("{line} ({} ago)", age(at, now));
        }
        if !event.by.is_empty() {
            line = format!("{line} [{}]", event.by);
        }
        lines.push(format!("{line}: {}", short(&event.message, 400)));
    }
    if events.len() > EVENTS {
        lines.push(format!("… {} older left out", events.len() - EVENTS));
    }
    lines.join("\n")
}
