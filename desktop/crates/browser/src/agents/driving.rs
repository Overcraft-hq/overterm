//! Every agent call drives its tab's browser (Swift's `BrowserDrivingCall`
//! and `BrowserAgentActions`' recording): begun before the tool runs —
//! refused while the person holds the page — ended after with its row for
//! the Agent tab; the element it acts on read first for that row and, where
//! it clicks or types, ringed for a moment.

use std::sync::PoisonError;

use overterm_bridge::{Answer, Call, Question, ToolError, Why};
use overterm_browser::access;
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
        let answer = match self.first_call(name, call, &asker) {
            Ok(()) => {
                let target = self.mark(name, call);
                let answer = body();
                (answer, target)
            }
            Err(error) => (Err(error), None),
        };
        let (answer, target) = answer;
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

    /// A page that asks at an agent's first call: the person allows it — its
    /// tab's agents see it from then on — or locks it.
    fn first_call(&self, name: &str, call: &Call, asker: &str) -> Result<(), ToolError> {
        if driving::allows_while_taken_over(name) {
            return Ok(());
        }
        let Ok(Some(page)) = self.page(call) else { return Ok(()) };
        if !page.ask_first {
            return Ok(());
        }
        let mut question = Question::new(access::ASK_TITLE, access::ask_detail(asker), "Allow");
        question.choices = vec!["Lock".to_owned()];
        match call.ask(question) {
            Ok(yes) if yes.choice() == Some(0) => {
                self.ask(call, Ask::Access(false))?;
                Err(ToolError::refused(access::LOCKED_AT_ASK))
            }
            Ok(_) => {
                self.ask(call, Ask::Access(true))?;
                Ok(())
            }
            Err(no) if no.why == Why::Declined => Err(ToolError::refused(
                "The person didn't let the agent use this page: nothing was read or done.",
            )),
            Err(_) => Err(ToolError::refused("Nobody answered: nothing was read or done.")),
        }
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
