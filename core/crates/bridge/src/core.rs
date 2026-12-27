//! What a message of an agent is answered with, whatever carried it.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::time::Duration;

use serde_json::{Map, Value, json};

use crate::aliases;
use crate::approvals::Approvals;
use crate::bridge::Host;
use crate::calls::{Calls, Running};
use crate::feature::{Found, Registry, Whom, fingerprint};
use crate::gate::Gate;
use crate::log::Log;
use crate::panes::Panes;
use crate::protocol::{self, INVALID_PARAMS, Message, NO_METHOD, failure, reply};
use crate::stop::Stop;
use crate::tool::{Asks, Call, Tool, ToolError, Way};

/// The server's name. It carried only the browser's tools once; people's rules
/// know them by it (`mcp__overterm-browser__…`).
pub(crate) const NAME: &str = "overterm-browser";

pub(crate) struct Core {
    pub(crate) host: Arc<dyn Host>,
    pub(crate) registry: Registry,
    pub(crate) panes: Panes,
    pub(crate) approvals: Arc<Approvals>,
    pub(crate) gate: Gate,
    pub(crate) calls: Calls,
    pub(crate) log: Log,
    version: String,
}

/// What goes back.
#[derive(Debug, Default)]
pub(crate) struct Said {
    /// `None`: there is nothing to say.
    pub(crate) body: Option<Value>,
    /// The session that `initialize` began.
    pub(crate) session: Option<String>,
}

impl From<Value> for Said {
    fn from(body: Value) -> Self {
        Self { body: Some(body), session: None }
    }
}

impl Core {
    pub(crate) fn new(
        registry: Registry,
        host: Arc<dyn Host>,
        version: String,
        waits: Duration,
    ) -> Self {
        Self {
            registry,
            panes: Panes::default(),
            approvals: Arc::new(Approvals::new(host.clone(), waits)),
            gate: Gate::new(host.clone()),
            calls: Calls::default(),
            log: Log::default(),
            host,
            version,
        }
    }

    /// Answers `message` of `pane`'s agent, on this thread, which a call may
    /// keep for long. `session` is one the pane has.
    pub(crate) fn answer(
        self: &Arc<Self>,
        pane: &str,
        session: Option<&str>,
        message: Message,
        stop: &Stop,
    ) -> Said {
        let (id, method, params) = match message {
            Message::Tells { method, params } => {
                if method == "notifications/cancelled"
                    && let Some(id) = params.get("requestId")
                {
                    self.calls.give_up(pane, session, id);
                }
                return Said::default();
            }
            Message::Asks { id, method, params } => (id, method, params),
        };
        match method.as_str() {
            "initialize" => self.initialize(pane, &id, &params),
            "ping" => reply(&id, json!({})).into(),
            "tools/list" => self.list(pane, session, &id, is_by_command(&params)).into(),
            "tools/call" => self.call(pane, session, &id, params, stop).into(),
            other => {
                let other: String = other.chars().take(100).collect();
                failure(&id, NO_METHOD, &format!("Method not found: {other}")).into()
            }
        }
    }

    fn whom<'a>(&self, pane: &'a str) -> Whom<'a> {
        // One that isn't there any more gets the least.
        let in_container = self.panes.with(pane, |pane| pane.in_container).unwrap_or(true);
        Whom { pane, in_container }
    }

    fn instructions(&self, pane: &str) -> String {
        let said = self.registry.instructions(self.whom(pane));
        let told = self.host.told(pane).unwrap_or_default();
        [said, told].into_iter().filter(|it| !it.is_empty()).collect::<Vec<_>>().join(" ")
    }

    fn initialize(&self, pane: &str, id: &Value, params: &Map<String, Value>) -> Said {
        let asked = params.get("protocolVersion").and_then(Value::as_str);
        let result = json!({
            "protocolVersion": protocol::version(asked),
            "capabilities": {"tools": {"listChanged": true}},
            "serverInfo": {"name": NAME, "title": "Overterm", "version": self.version},
            "instructions": self.instructions(pane),
        });
        // Without random bytes there is no session, and the rest goes on: a
        // client may do without one.
        let session = self.panes.with(pane, |pane| pane.sessions.open()).and_then(Result::ok);
        Said { body: Some(reply(id, result)), session }
    }

    fn list(&self, pane: &str, session: Option<&str>, id: &Value, by_command: bool) -> Value {
        let tools = self.registry.list(self.whom(pane));
        let list = fingerprint(&tools);
        self.panes.with(pane, |pane| {
            if let Some(session) = session {
                pane.sessions.listed(session, list);
            }
            // The command reads it at every call: that says nothing of an agent.
            if !by_command {
                pane.listed = Some(list);
            }
        });
        reply(id, json!({"tools": tools}))
    }

    fn call(
        self: &Arc<Self>,
        pane: &str,
        session: Option<&str>,
        id: &Value,
        mut params: Map<String, Value>,
        stop: &Stop,
    ) -> Value {
        let by_command = is_by_command(&params);
        let Some(Value::String(name)) = params.remove("name") else {
            return failure(id, INVALID_PARAMS, "No tool name.");
        };
        let arguments = match params.remove("arguments") {
            None | Some(Value::Null) => Map::new(),
            Some(Value::Object(arguments)) => arguments,
            Some(_) => return failure(id, INVALID_PARAMS, "The arguments are no object."),
        };
        let tool = match self.registry.find(&name, self.whom(pane)) {
            Found::Tool(tool) => Ok(tool),
            Found::Says(why) => Err(ToolError::Refused(why)),
            Found::Nothing => {
                let name: String = name.chars().take(100).collect();
                Err(ToolError::Arguments(format!("Unknown tool: {name}")))
            }
        };
        let arguments = match tool {
            Ok(tool) => aliases::read(arguments, |argument| tool.takes(argument)),
            Err(_) => arguments,
        };
        let logged = self.log.begin(pane, &name, &arguments, by_command);
        self.host.calls_changed(pane);
        let said = tool.and_then(|tool| {
            let running =
                Running::new(self.clone(), (pane, session), id, by_command, stop.clone(), logged);
            let Some(entered) = self.calls.begin(running) else {
                return Err(ToolError::refused(
                    "Too many of your calls run at once: wait until some have ended.",
                ));
            };
            // Closed since the request came: nobody would hear a question.
            if self.panes.with(pane, |_| ()).is_none() {
                return Err(ToolError::refused(crate::approvals::CLOSED));
            }
            let call = Call { running: entered.call.clone(), tool: tool.name, arguments };
            run(tool, &call)
        });
        let (has_failed, said) = match said {
            Ok(answer) => {
                let told = answer.told();
                (told.get("isError").is_some(), reply(id, told))
            }
            Err(error) => (true, protocol::failed(id, &error)),
        };
        match stop.is_pressed() {
            true => self.log.given_up(pane, logged),
            false => self.log.end(pane, logged, has_failed, said.to_string().len()),
        }
        self.host.calls_changed(pane);
        said
    }

    /// Tells every session whose agent has another list than its pane is given
    /// now.
    pub(crate) fn tell_lists(&self) {
        for pane in self.panes.which(|pane| pane.sessions.has_a_stream()) {
            let list = fingerprint(&self.registry.list(self.whom(&pane)));
            self.panes.with(&pane, |pane| pane.sessions.tell(list));
        }
    }

    /// The panes with an agent whose list isn't the one it would get now.
    pub(crate) fn behind(&self) -> Vec<String> {
        let mut panes = self.panes.which(|pane| pane.listed.is_some());
        panes.retain(|pane| {
            let now = fingerprint(&self.registry.list(self.whom(pane)));
            self.panes.with(pane, |pane| pane.listed != Some(now)).unwrap_or(false)
        });
        panes
    }

    pub(crate) fn remove(&self, pane: &str) {
        self.panes.remove(pane);
        self.calls.give_up_all(Some(pane));
        self.approvals.closed(pane);
        self.approvals.back(pane);
        self.gate.forget(pane);
        self.log.forget(pane);
    }

    /// Ends all that goes on, and leaves the panes their keys.
    pub(crate) fn end_all(&self) {
        self.panes.end_sessions();
        self.calls.give_up_all(None);
        self.approvals.end_all();
    }
}

/// Where a call says that it came from the `overterm` command.
fn is_by_command(params: &Map<String, Value>) -> bool {
    params.get("_meta").is_some_and(|meta| meta["overterm/caller"] == "cli")
}

fn run(tool: &Tool, call: &Call) -> Result<crate::Answer, ToolError> {
    // A bug in one tool ends its call, not what waits for it.
    let ran = catch_unwind(AssertUnwindSafe(|| match &tool.way {
        Way::Answers(run) => run(call),
        Way::Plans(plan) => {
            let plan = plan(call)?;
            let asked = match plan.asks {
                Asks::Nothing => Ok(None),
                Asks::A(question) => call.ask(*question).map(Some),
                Asks::AsATool(act) => {
                    call.running.core.gate.ask(&call.running, tool.name, &act).map(Some)
                }
            };
            match asked {
                Ok(yes) => (plan.run)(call, yes),
                Err(no) => {
                    if let Some(otherwise) = plan.otherwise {
                        otherwise(&no);
                    }
                    Err(no.into())
                }
            }
        }
    }));
    ran.unwrap_or_else(|_| {
        Err(ToolError::refused(format!(
            "{} broke off inside Overterm. What it had done until then isn't known.",
            tool.name
        )))
    })
}
