//! `k8s_events`: what a cluster told of a namespace, or of one object.

use overterm_bridge::{Call, ToolError};
use overterm_kube_detail::events::{self as told, Event};
use overterm_kube_rows::kind::escaped;
use serde_json::{Value, json};

use crate::Agents;
use crate::place::{name, number, text};
use crate::text::{age, finished, said, short};

const USUAL: usize = 50;
const MOST: usize = 200;
/// A namespace's are read so many to a page and so many pages, before the newest of them
/// are picked: a server doesn't list them by their time.
const PAGE: usize = 500;
const PAGES: usize = 4;

impl Agents {
    pub(crate) fn events(&self, call: &Call) -> Result<String, ToolError> {
        const TOOL: &str = "k8s_events";
        let place = self.place(call)?;
        let most = number(call, "limit", USUAL, (1, MOST));
        let only_warnings = call.flag("warnings_only");
        let what = if only_warnings { "warnings" } else { "events" };
        if let Some(named) = text(call, "name") {
            let named = name(named, "an object's")?;
            let kind = self.kind(call, &place, TOOL, Some("pods"))?;
            let is_namespaced = kind.kind.namespaced;
            let namespace = is_namespaced.then(|| place.needs_namespace(TOOL)).transpose()?;
            let mut events = place.events_of(call, &kind.name, namespace, named, None)?;
            events.retain(|it| it.is_warning || !only_warnings);
            let about = format!("{}/{named}", kind.name.to_lowercase());
            let events: Vec<_> = events.into_iter().map(|it| (it, about.clone())).collect();
            let list = list(&events, most, place.now());
            let list = list.unwrap_or_else(|| format!("No {what} about {about}."));
            return Ok(finished(&format!("{}\n{list}", place.header(Some(&kind.kind)))));
        }

        let names: Vec<_> = place.scope.names().map(Some).collect();
        let names = if names.is_empty() { vec![None] } else { names };
        let (mut items, mut is_cut) = (Vec::new(), false);
        for namespace in names {
            let of = namespace.map(|it| format!("/namespaces/{}", escaped(it)));
            let only = if only_warnings { "&fieldSelector=type%3DWarning" } else { "" };
            let path = format!("/api/v1{}/events?limit={PAGE}{only}", of.unwrap_or_default());
            let mut next: Option<String> = None;
            for _ in 0..PAGES {
                let from = next.map(|it| format!("&continue={}", escaped(&it)));
                let page = place.items(call, format!("{path}{}", from.unwrap_or_default()))?;
                items.extend(page.0);
                next = page.1;
                if next.is_none() {
                    break;
                }
            }
            is_cut |= next.is_some();
        }
        let read = items.len();
        let is_across = place.namespace().is_none();
        let events = newest(items, |event, namespace| {
            let kind = event.kind.to_lowercase();
            let place = namespace.filter(|_| is_across).map(|it| format!("{it} "));
            let slash = if kind.is_empty() { "" } else { "/" };
            let name = if event.name.is_empty() { "?" } else { &event.name };
            format!("{}{kind}{slash}{name}", place.unwrap_or_default())
        });
        let of = match place.scope.is_all() {
            true => "any namespace".to_owned(),
            false => place.scope.to_string(),
        };
        let list = list(&events, most, place.now());
        let mut list = list.unwrap_or_else(|| format!("No {what} in {of}."));
        if is_cut {
            list = format!(
                "{list}\n… only the first {read} events in {of} were read (the server doesn't \
                 list them by time), so newer ones may be missing: narrow it with name (one \
                 object's events), warnings_only or a namespace."
            );
        }
        Ok(finished(&format!("{}\n{list}", place.header(None))))
    }
}

/// The newest first, each with what it is about.
fn newest(
    items: Vec<Value>,
    about: impl Fn(&Event, Option<&str>) -> String,
) -> Vec<(Event, String)> {
    // They are read a page at a time by who reads an object's, whose are never more.
    let mut events = Vec::with_capacity(items.len());
    for item in items {
        let namespace = said(&item["involvedObject"]["namespace"]).map(ToOwned::to_owned);
        let one = json!({ "items": [item] }).to_string();
        let read = told::read(one.as_bytes()).and_then(|it| it.0.into_iter().next());
        if let Some(event) = read {
            let about = about(&event, namespace.as_deref());
            events.push((event, about));
        }
    }
    events.sort_by_key(|it| std::cmp::Reverse(it.0.at()));
    events
}

/// `None` of none.
fn list(events: &[(Event, String)], most: usize, now: i64) -> Option<String> {
    if events.is_empty() {
        return None;
    }
    let mut lines = vec!["Events, newest first:".to_owned()];
    for (event, about) in events.iter().take(most) {
        let at = event.last.map(|at| format!("{} ago ", age(at, now))).unwrap_or_default();
        let kind = if event.is_warning { "Warning" } else { "Normal" };
        let times = if event.count > 1 { format!(" ×{}", event.count) } else { String::new() };
        let message = short(&event.message, 400);
        lines.push(format!("{at}{kind} {} {about}{times}: {message}", event.reason));
    }
    if events.len() > most {
        lines.push(format!("… {} older left out", events.len() - most));
    }
    Some(lines.join("\n"))
}
