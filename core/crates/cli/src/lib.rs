//! The `overterm` command (Swift's `OvertermCLI`): this pane's Overterm tools
//! from a shell or a script. Every command is a JSON-RPC message to the
//! pane's own MCP bridge (`tools/list`, `tools/call`), so each call passes the
//! same checks an agent's does, and says it is the command's (`params._meta`).
//! Its words, its output and its exit codes are the Swift command's
//! (`Tests/Answers/cli/runs.jsonl`): it speaks to the Swift app's bridge as it
//! is.

pub mod arguments;
pub mod bridge;
pub mod http;
pub mod text;

use serde_json::{Map, Value};

use crate::arguments::{Command, parse};
use crate::bridge::{Bridge, Client, Failure, Transport};

/// What a run printed, and its exit status.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outcome {
    pub out: String,
    pub err: String,
    pub code: i32,
}

impl Outcome {
    fn out(text: impl Into<String>) -> Outcome {
        Outcome { out: text.into(), ..Outcome::default() }
    }

    fn err(text: impl Into<String>, code: i32) -> Outcome {
        Outcome { err: text.into(), code, ..Outcome::default() }
    }

    /// The token, should anything carry it, taken out of what is printed.
    fn redacting(mut self, secret: &str) -> Outcome {
        if !secret.is_empty() {
            self.out = self.out.replace(secret, "…");
            self.err = self.err.replace(secret, "…");
        }
        self
    }
}

/// One run: `words` after the program's name, the pane's `environment`, and
/// standard input, read only when a call's arguments come from it.
pub fn run(
    words: &[String],
    environment: &dyn Fn(&str) -> Option<String>,
    transport: &dyn Transport,
    stdin: &dyn Fn() -> Vec<u8>,
) -> Outcome {
    let command = match parse(words) {
        Ok(command) => command,
        Err(error) => return Outcome::err(format!("overterm: {}\n", error.0), 2),
    };
    if command == Command::Usage {
        return Outcome::out(format!("{}\n", text::USAGE));
    }
    let bridge = match Bridge::from_environment(environment) {
        Ok(bridge) => bridge,
        Err(failure) => return Outcome::err(format!("{}\n", failure.message), failure.code),
    };
    let client = Client { bridge: &bridge, transport };
    let outcome = match perform(&command, &client, stdin) {
        Ok(outcome) => outcome,
        Err(failure) => Outcome::err(format!("{}\n", failure.message), failure.code),
    };
    outcome.redacting(&bridge.token)
}

fn perform(
    command: &Command,
    client: &Client<'_>,
    stdin: &dyn Fn() -> Vec<u8>,
) -> Result<Outcome, Failure> {
    match command {
        Command::Usage => Ok(Outcome::out(format!("{}\n", text::USAGE))),
        Command::Tools { json } => {
            let tools = list(client)?;
            let shown = if *json { text::json(&Value::Array(tools)) } else { text::tools(&tools) };
            Ok(Outcome::out(format!("{shown}\n")))
        }
        Command::ToolHelp(name) => {
            let tools = list(client)?;
            let tool = tools
                .iter()
                .find(|tool| tool.get("name").and_then(Value::as_str) == Some(name))
                .ok_or_else(|| not_listed(name))?;
            Ok(Outcome::out(format!("{}\n", text::help(tool))))
        }
        Command::Call(call) => {
            let mut object = call.object.clone();
            if call.object_from_stdin {
                object = Some(String::from_utf8_lossy(&stdin()).into_owned());
            }
            // The schema types key=value: read only when a pair needs it.
            let mut properties: Option<Map<String, Value>> = None;
            if call.pairs.iter().any(|pair| !pair.raw) {
                let tools = list(client)?;
                let tool = tools
                    .iter()
                    .find(|tool| tool.get("name").and_then(Value::as_str) == Some(&call.tool))
                    .ok_or_else(|| not_listed(&call.tool))?;
                let found = tool
                    .get("inputSchema")
                    .and_then(|it| it.get("properties"))
                    .and_then(Value::as_object)
                    .cloned();
                properties = Some(found.unwrap_or_default());
            }
            let arguments =
                arguments::arguments(object.as_deref(), &call.pairs, properties.as_ref())
                    .map_err(|error| Failure::new(format!("overterm: {}", error.0), 2))?;
            let mut params = Map::new();
            params.insert("name".into(), Value::String(call.tool.clone()));
            params.insert("arguments".into(), Value::Object(arguments));
            let result = client.send("tools/call", params)?;
            let (shown, is_error) = text::result(&result);
            if call.json {
                return Ok(Outcome {
                    out: format!("{}\n", text::json(&Value::Object(result))),
                    err: String::new(),
                    code: i32::from(is_error),
                });
            }
            let line = if shown.ends_with('\n') || shown.is_empty() {
                shown
            } else {
                format!("{shown}\n")
            };
            Ok(if is_error { Outcome::err(line, 1) } else { Outcome::out(line) })
        }
    }
}

fn list(client: &Client<'_>) -> Result<Vec<Value>, Failure> {
    let result = client.send("tools/list", Map::new())?;
    // A list with anything but objects in it is none, as Swift's cast has it.
    Ok(match result.get("tools").and_then(Value::as_array) {
        Some(tools) if tools.iter().all(Value::is_object) => tools.clone(),
        _ => Vec::new(),
    })
}

fn not_listed(name: &str) -> Failure {
    Failure::new(
        format!("overterm: this pane has no tool “{name}” — overterm tools lists the ones it has."),
        2,
    )
}
