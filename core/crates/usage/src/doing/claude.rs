//! A line of Claude Code's transcript.

use std::borrow::Cow;
use std::fmt;

use jiff::Timestamp;
use serde::Deserialize;
use serde::de::{Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::Value;

use super::{Context, Seen, Who, question, shown, tool};
use crate::claude::Usage;
use crate::json::{self, or_default};
use crate::moment::moment;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Line {
    #[serde(rename = "type", default, deserialize_with = "or_default")]
    pub kind: String,
    #[serde(default, deserialize_with = "or_default")]
    subtype: String,
    #[serde(default, deserialize_with = "or_default")]
    timestamp: String,
    /// Said by or to an agent that this one started: older versions wrote that
    /// down in between.
    #[serde(default, deserialize_with = "or_default")]
    pub is_sidechain: bool,
    /// Which of them.
    #[serde(default, deserialize_with = "or_default")]
    pub agent_id: String,
    /// Nobody typed it.
    #[serde(default, deserialize_with = "or_default")]
    is_meta: bool,
    #[serde(default, deserialize_with = "or_default")]
    is_compact_summary: bool,
    #[serde(default, deserialize_with = "or_default")]
    is_visible_in_transcript_only: bool,
    #[serde(default, deserialize_with = "or_default")]
    is_api_error_message: bool,
    #[serde(default, deserialize_with = "or_default")]
    origin: Origin,
    #[serde(default, deserialize_with = "or_default")]
    git_branch: String,
    #[serde(default, deserialize_with = "or_default")]
    pub cwd: String,
    #[serde(default, deserialize_with = "or_default")]
    pub ai_title: String,
    #[serde(default, deserialize_with = "or_default")]
    pub custom_title: String,
    /// What the first versions had for a title.
    #[serde(default, deserialize_with = "or_default")]
    pub summary: String,
    #[serde(default, deserialize_with = "or_default")]
    last_prompt: String,
    #[serde(default, deserialize_with = "or_default")]
    pub message: Message,
    #[serde(default, deserialize_with = "or_default")]
    attachment: Attachment,
}

/// What somebody asked of the agent with a line, or what Claude Code wrote in his name.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Asked {
    Nothing,
    Words(String, Who),
    /// `/release 2.1`. `/model` asks the agent for nothing, and only the next line says
    /// so.
    Command(String, Who),
    /// Claude Code's own answer to the command above it.
    CommandAnswered,
    /// It was stopped.
    Interrupted,
    /// What it had started is over, and it goes on without being asked.
    Told,
}

impl Line {
    pub(crate) fn at(&self) -> Option<Timestamp> {
        moment(&self.timestamp)
    }

    /// Of a line of the kind `user`, or an `attachment`.
    pub(crate) fn asked(&self) -> Asked {
        if self.kind == "attachment" {
            let Attachment { kind, command_mode, is_meta, prompt } = &self.attachment;
            let is_typed = kind == "queued_command" && command_mode == "prompt" && !is_meta;
            return if is_typed { asked(&prompt.text(), Who::Person) } else { Asked::Nothing };
        }
        if self.is_compact_summary || self.is_visible_in_transcript_only {
            return Asked::Nothing;
        }
        let text = self.message.content.text();
        match self.origin.kind.as_str() {
            "task-notification" => Asked::Told,
            // Another agent asked it, which is written like a note of its own.
            "coordinator" | "peer" => asked(&text, Who::Another),
            _ if self.is_meta => Asked::Nothing,
            _ => asked(&text, Who::Person),
        }
    }

    /// Claude Code talks to itself: not the agent's words. What went wrong is told
    /// like that too.
    pub(crate) fn is_its_own(&self) -> bool {
        self.message.model.starts_with('<')
    }

    pub(crate) fn is_an_error(&self) -> bool {
        self.is_api_error_message
    }
}

#[derive(Deserialize, Default)]
struct Origin {
    #[serde(default, deserialize_with = "or_default")]
    kind: String,
}

/// What was typed while it worked goes to it with the next tool's answer.
#[derive(Deserialize, Default)]
#[serde(rename_all = "camelCase")]
struct Attachment {
    #[serde(rename = "type", default, deserialize_with = "or_default")]
    kind: String,
    #[serde(default, deserialize_with = "or_default")]
    command_mode: String,
    #[serde(default, deserialize_with = "or_default")]
    is_meta: bool,
    #[serde(default)]
    prompt: Content,
}

#[derive(Deserialize, Default)]
pub(crate) struct Message {
    #[serde(default, deserialize_with = "or_default")]
    model: String,
    #[serde(default)]
    pub content: Content,
    #[serde(default, deserialize_with = "or_default")]
    usage: Usage,
}

#[derive(Default)]
pub(crate) enum Content {
    #[default]
    Nothing,
    Text(String),
    Parts(Vec<Part>),
}

impl Content {
    /// What was typed. With a picture that is one part of it.
    fn text(&self) -> Cow<'_, str> {
        match self {
            Self::Nothing => "".into(),
            Self::Text(text) => text.into(),
            Self::Parts(parts) => {
                let texts = parts.iter().filter(|part| part.kind == "text");
                texts.map(|part| part.text.as_str()).collect::<Vec<_>>().join("\n").into()
            }
        }
    }
}

/// Of a tool's answer, which may be a picture, only whose it is.
#[derive(Deserialize)]
pub(crate) struct Part {
    #[serde(rename = "type", default, deserialize_with = "or_default")]
    pub kind: String,
    #[serde(default, deserialize_with = "or_default")]
    pub text: String,
    #[serde(default, deserialize_with = "or_default")]
    pub id: String,
    #[serde(default, deserialize_with = "or_default")]
    pub name: String,
    #[serde(default, deserialize_with = "or_default")]
    tool_use_id: String,
    #[serde(default)]
    pub input: Value,
}

impl<'de> Deserialize<'de> for Content {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        from.deserialize_any(AnyContent)
    }
}

struct AnyContent;

impl<'de> Visitor<'de> for AnyContent {
    type Value = Content;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("a text or a list")
    }

    fn visit_str<E>(self, text: &str) -> Result<Content, E> {
        Ok(Content::Text(text.to_owned()))
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Content, A::Error> {
        let mut parts = Vec::new();
        while let Some(part) = seq.next_element()? {
            parts.push(part);
        }
        Ok(Content::Parts(parts))
    }

    fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Content, A::Error> {
        while map.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {}
        Ok(Content::Nothing)
    }

    fn visit_unit<E>(self) -> Result<Content, E> {
        Ok(Content::Nothing)
    }
}

pub(super) fn take(seen: &mut Seen, line: &[u8]) {
    let Some(line) = json::object::<Line>(line) else { return };
    if line.is_sidechain {
        return;
    }
    if seen.branch.is_none() {
        seen.branch = shown(&line.git_branch, 160);
    }
    seen.ran_in(&line.cwd);
    if let Some(turns) = &mut seen.turns {
        turns.at = line.at();
    }
    match line.kind.as_str() {
        "custom-title" if seen.name.is_none() => seen.name = shown(&line.custom_title, 160),
        "ai-title" if seen.title.is_none() => seen.title = shown(&line.ai_title, 160),
        // It is written again when nothing was asked, so it ends no call.
        "last-prompt" if seen.request.is_none() => seen.request = shown(&line.last_prompt, 400),
        "system" if line.subtype == "compact_boundary" => seen.sent(None),
        "attachment" | "user" => user(seen, &line),
        "assistant" => assistant(seen, line),
        _ => {}
    }
}

fn user(seen: &mut Seen, line: &Line) {
    if let Content::Parts(parts) = &line.message.content {
        parts.iter().for_each(|part| seen.answered(&part.tool_use_id));
    }
    match line.asked() {
        Asked::Nothing => {}
        Asked::Words(text, by) => seen.asked(&text, by),
        Asked::Command(text, by) => {
            if !std::mem::take(&mut seen.is_command_its_own) {
                seen.asked(&text, by);
            }
        }
        Asked::CommandAnswered => seen.is_command_its_own = true,
        Asked::Interrupted | Asked::Told => seen.is_settled = true,
    }
}

/// What Claude Code writes as the person when nobody typed it.
const NOTES: [&str; 6] = [
    "<local-command-",
    "<bash-",
    "<system-reminder>",
    "<user-prompt-submit-hook>",
    "<user-memory-input>",
    "Caveat:",
];

fn asked(text: &str, by: Who) -> Asked {
    let text = text.trim();
    if text.starts_with("<local-command-std") {
        Asked::CommandAnswered
    } else if text.starts_with("<command-") {
        let name = between(text, "command-name").unwrap_or_default();
        let given = between(text, "command-args").unwrap_or_default();
        Asked::Command(format!("{name} {given}"), by)
    } else if text.starts_with("[Request interrupted") {
        Asked::Interrupted
    } else if text.starts_with("<task-notification>") {
        Asked::Told
    } else if text.is_empty() || NOTES.iter().any(|note| text.starts_with(note)) {
        Asked::Nothing
    } else {
        Asked::Words(text.to_owned(), by)
    }
}

/// What is in `<tag>…</tag>`.
fn between<'a>(text: &'a str, tag: &str) -> Option<&'a str> {
    let (_, after) = text.split_once(&format!("<{tag}>"))?;
    Some(after.split_once(&format!("</{tag}>"))?.0.trim())
}

fn assistant(seen: &mut Seen, line: Line) {
    // "<synthetic>", but for what went wrong.
    if line.is_its_own() && !line.is_an_error() {
        return;
    }
    let Message { content, usage, .. } = line.message;
    let sent = usage.tokens().sent();
    if sent > 0 {
        // Which window the model was asked for with isn't written down.
        seen.sent(Some(Context { tokens: sent, window: None }));
    }
    let parts = match content {
        Content::Nothing => return,
        Content::Text(text) => return seen.said(&text),
        Content::Parts(parts) => parts,
    };
    for part in parts.iter().rev() {
        match part.kind.as_str() {
            "text" => seen.said(&part.text),
            "tool_use" => {
                let asks = || question(&part.input).filter(|_| part.name == "AskUserQuestion");
                let what = asks().unwrap_or_else(|| tool(&part.name, detail(&part.input)));
                seen.called(&part.id, what);
            }
            _ => {}
        }
    }
}

/// The names of what its tools are given, by how much they say.
const DETAILS: [&str; 9] = [
    "command",
    "file_path",
    "notebook_path",
    "pattern",
    "description",
    "url",
    "query",
    "skill",
    "path",
];

fn detail(input: &Value) -> Option<&str> {
    DETAILS.iter().find_map(|name| input[*name].as_str())
}
