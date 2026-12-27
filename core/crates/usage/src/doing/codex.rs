//! A line of Codex's rollout.

use serde::Deserialize;
use serde_json::Value;

use super::{Context, Seen, Who, question, tool};
use crate::codex::{Line, Usage};
use crate::json::{self, Number, or_default};

/// What is in it depends on its kind, and one kind's text is another's object.
#[derive(Deserialize)]
struct Payload {
    #[serde(rename = "type", default, deserialize_with = "or_default")]
    kind: String,
    #[serde(default)]
    cwd: Value,
    #[serde(default)]
    message: Value,
    #[serde(default)]
    role: Value,
    #[serde(default)]
    content: Value,
    #[serde(default)]
    call_id: Value,
    #[serde(default)]
    name: Value,
    #[serde(default)]
    arguments: Value,
    #[serde(default)]
    input: Value,
    #[serde(default)]
    action: Value,
    #[serde(default, deserialize_with = "or_default")]
    info: Info,
}

#[derive(Deserialize, Default)]
struct Info {
    #[serde(default, deserialize_with = "or_default")]
    last_token_usage: Usage,
    #[serde(default)]
    model_context_window: Number,
}

pub(super) fn take(seen: &mut Seen, line: &[u8]) {
    let Some(line) = json::object::<Line<Payload>>(line) else { return };
    if let Some(turns) = &mut seen.turns {
        turns.at = line.at();
    }
    let Line { kind, payload, .. } = line;
    let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
    let id = text(&payload.call_id);
    match (kind.as_str(), payload.kind.as_str()) {
        ("session_meta" | "turn_context", _) => seen.ran_in(&text(&payload.cwd)),
        ("event_msg", "user_message") => {
            let message = text(&payload.message);
            if !is_a_note(&message) {
                seen.asked(&message, Who::Person);
            }
        }
        ("event_msg", "agent_message") => seen.said(&text(&payload.message)),
        ("event_msg", "task_complete" | "turn_complete" | "turn_aborted") => {
            seen.is_settled = true;
        }
        ("event_msg", "token_count") => {
            // After it made its memory shorter it guesses, and only the sum.
            let tokens = payload.info.last_token_usage.total_tokens.count();
            let window = payload.info.model_context_window.count();
            if tokens > 0 {
                seen.sent(Some(Context { tokens, window: (window > 0).then_some(window) }));
            }
        }
        // The words of an `agent_message`; older rollouts have only this one.
        ("response_item", "message") if payload.role == "assistant" => {
            let parts = payload.content.as_array().into_iter().flatten();
            let texts = parts.filter(|part| part["type"] == "output_text");
            let texts: Vec<&str> = texts.filter_map(|part| part["text"].as_str()).collect();
            seen.said(&texts.join("\n"));
        }
        ("response_item", "function_call") => {
            let name = payload.name.as_str().unwrap_or("tool");
            // An object in a text.
            let given = payload.arguments.as_str().and_then(|it| serde_json::from_str(it).ok());
            let given: Value = given.unwrap_or_default();
            let asks = || question(&given).filter(|_| name == "request_user_input");
            let what = asks().unwrap_or_else(|| tool(name, detail(&given).as_deref()));
            seen.called(&id, what);
        }
        ("response_item", "custom_tool_call") => {
            let name = payload.name.as_str().unwrap_or("tool");
            let input = payload.input.as_str().unwrap_or_default();
            seen.called(&id, tool(name, Some(patched(input).unwrap_or(input))));
        }
        ("response_item", "local_shell_call") => {
            seen.called(&id, tool("shell", command(&payload.action["command"]).as_deref()));
        }
        // The service searches: what it found is in what is said next.
        ("response_item", "web_search_call") => {
            seen.called("", tool("web_search", payload.action["query"].as_str()));
        }
        ("response_item", "function_call_output" | "custom_tool_call_output") => {
            seen.answered(&id);
        }
        _ => {}
    }
}

/// What Codex writes as the person when nobody typed it.
const NOTES: [&str; 6] = [
    "<environment_context>",
    "<user_instructions>",
    "<INSTRUCTIONS>",
    "# AGENTS.md",
    "<user_shell_command>",
    "<turn_aborted>",
];

pub(crate) fn is_a_note(text: &str) -> bool {
    let text = text.trim_start();
    NOTES.iter().any(|note| text.starts_with(note))
}

fn detail(given: &Value) -> Option<String> {
    let text = |name: &str| given[name].as_str().map(str::to_owned);
    command(&given["command"])
        .or_else(|| command(&given["cmd"]))
        .or_else(|| ["path", "query", "url"].into_iter().find_map(text))
}

/// A command as it would be typed: of a shell's own words only what it is to
/// run.
fn command(value: &Value) -> Option<String> {
    if let Some(line) = value.as_str() {
        return Some(line.to_owned());
    }
    let words: Vec<&str> = value.as_array()?.iter().filter_map(Value::as_str).collect();
    if let [shell, .., flag, script] = words[..] {
        let name = shell.rsplit(['/', '\\']).next().unwrap_or(shell).to_lowercase();
        let name = name.strip_suffix(".exe").unwrap_or(&name);
        let is_shell = ["sh", "bash", "zsh", "fish", "pwsh", "powershell", "cmd"].contains(&name);
        if is_shell && ["-c", "-lc", "-command", "/c"].contains(&flag.to_lowercase().as_str()) {
            return Some(script.to_owned());
        }
    }
    Some(words.join(" "))
}

/// The first file that a patch is for.
fn patched(patch: &str) -> Option<&str> {
    let heads = ["*** Update File: ", "*** Add File: ", "*** Delete File: "];
    patch.lines().find_map(|line| heads.iter().find_map(|head| line.strip_prefix(head)))
}
