//! Every agent call drives its tab's browser (Swift's `BrowserDrivingCall`
//! and `BrowserAgentActions`' recording): begun before the tool runs —
//! refused while the person holds the page — ended after with its row for
//! the Agent tab; the element it acts on read first for that row and, where
//! it clicks or types, ringed for a moment.

use std::sync::PoisonError;

use overterm_bridge::{Answer, Call, ToolError};
use overterm_browser::actions::{self, Outcome, Target};
use overterm_browser::agent;
use overterm_browser::driving;
use overterm_browser::url::Url;
use serde_json::{Map, Value, json};

use super::{Ask, Reply, Tools};

/// The tools that act on an element by ref, and whether a ring is drawn.
fn ringed(tool: &str) -> Option<bool> {
    match tool {
        "browser_click" | "browser_type" | "browser_press" | "browser_select" => Some(true),
        "browser_hover" | "browser_scroll" => Some(false),
        _ => None,
    }
}

impl Tools {
    /// `body`, as a call that drives the tab's browser: the band while it
    /// runs, its row after.
    pub(super) fn driven(
        &self,
        name: &str,
        call: &Call,
        body: impl FnOnce() -> Result<Answer, ToolError>,
    ) -> Result<Answer, ToolError> {
        let asker = call.asker();
        let began = !driving::allows_while_taken_over(name);
        if began {
            self.ask(call, Ask::Begin(asker.clone()))?;
        }
        let target = self.mark(name, call);
        let answer = body();
        let action = actions::describe(name, call.arguments(), target.as_ref());
        let error = match &answer {
            Ok(_) => None,
            Err(ToolError::Arguments(why) | ToolError::Refused(why)) => Some(why.as_str()),
        };
        let outcome = Outcome::of(error);
        let end = Ask::End { began, asker, tool: name.to_owned(), action, outcome };
        let _ = self.ask(call, end);
        answer
    }

    /// The element the call acts on, read on a page the agent may use — its
    /// name, whether it holds a secret — and ringed where it clicks or types.
    fn mark(&self, name: &str, call: &Call) -> Option<Target> {
        let ring = ringed(name)?;
        let reference = call.text("ref").filter(|it| !it.is_empty())?.to_owned();
        let page = self.page(call).ok().flatten()?;
        let url = Url::parse(&page.address)?;
        let hosts = (self.wishes)().hosts;
        // Never a script on a host nobody allowed: the tool asks first.
        if !self.gate.lock().unwrap_or_else(PoisonError::into_inner).allows(&url, &hosts) {
            return None;
        }
        let mut arguments = Map::new();
        arguments.insert("ref".into(), json!(reference));
        arguments.insert("ring".into(), json!(ring));
        arguments.insert("duration".into(), json!(actions::RING_MS));
        let Ok(Reply::Value(raw)) =
            self.ask(call, Ask::Run(agent::script(actions::MARK_TARGET, &arguments)))
        else {
            return None;
        };
        let said: Map<String, Value> = serde_json::from_str(&raw).ok()?;
        if said.get("missing") == Some(&Value::Bool(true)) {
            return None;
        }
        Some(Target {
            reference,
            name: said.get("name").and_then(Value::as_str).unwrap_or_default().to_owned(),
            secret: said.get("secret").and_then(Value::as_bool).unwrap_or(false),
        })
    }
}
