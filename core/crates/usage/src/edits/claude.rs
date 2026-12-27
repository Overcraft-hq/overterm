//! Claude Code's edits: a line of its transcript calls a tool, and a later one has what
//! became of it.

use std::collections::HashMap;
use std::fmt;

use memchr::memmem;
use serde::Deserialize;
use serde::de::value::MapAccessDeserializer;
use serde::de::{Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde_json::Value;

use super::{Hunk, Made, Source, Turn};
use crate::doing::claude::{Asked, Content, Line};
use crate::json::{self, Number, or_default};
use crate::moment::moment;
use crate::place;

/// The tools that change a file, and what each calls it.
const TOOLS: [(&str, &str); 4] = [
    ("Edit", "file_path"),
    ("Write", "file_path"),
    ("MultiEdit", "file_path"),
    ("NotebookEdit", "notebook_path"),
];

/// A line without one of these says nothing of an edit or of why. In a text a quote has a
/// `\` before it.
const WORDS: [&[u8]; 10] = [
    br#""text""#,
    br#""user""#,
    br#""Edit""#,
    br#""Write""#,
    br#""MultiEdit""#,
    br#""NotebookEdit""#,
    br#""queued_command""#,
    br#""ai-title""#,
    br#""custom-title""#,
    br#""summary""#,
];

#[derive(Default)]
pub(super) struct Log {
    pub made: Vec<Made>,
    /// The edits that nothing is known of yet, by their calls.
    calls: HashMap<String, Made>,
    /// Each speaker's: older versions wrote down in between what an agent did that this
    /// one started.
    turns: HashMap<String, Turn>,
    /// The person's own name for it.
    name: Option<String>,
    title: Option<String>,
    /// What the first versions had for a title.
    summary: Option<String>,
}

impl Log {
    pub fn title(&self) -> Option<&str> {
        [&self.name, &self.title, &self.summary].into_iter().find_map(Option::as_deref)
    }

    pub fn take(&mut self, line: &[u8]) {
        let has = |word: &[u8]| memmem::find(line, word).is_some();
        // Most of a transcript is what the tools answered, megabytes of it.
        if has(br#""tool_use_id""#) {
            if self.calls.keys().any(|call| has(call.as_bytes()))
                && let Some(answer) = json::object::<Answer>(line)
            {
                self.answered(answer);
            }
            return;
        }
        if !WORDS.iter().any(|word| has(word)) {
            return;
        }
        let Some(line) = json::object::<Line>(line) else { return };
        match line.kind.as_str() {
            "custom-title" => keep(&mut self.name, line.custom_title),
            "ai-title" => keep(&mut self.title, line.ai_title),
            "summary" => keep(&mut self.summary, line.summary),
            "assistant" => self.assistant(line),
            "user" | "attachment" => {
                let turn = self.turns.entry(speaker(&line)).or_default();
                match line.asked() {
                    Asked::Words(text, _) => turn.is(Source::Asked, text),
                    // Something else begins, and nobody said what in words.
                    Asked::Command(..) | Asked::Told => *turn = Turn::default(),
                    Asked::Nothing | Asked::CommandAnswered | Asked::Interrupted => {}
                }
            }
            _ => {}
        }
    }

    fn assistant(&mut self, line: Line) {
        if line.is_its_own() || line.is_an_error() {
            return;
        }
        let (at, turn) = (line.at(), self.turns.entry(speaker(&line)).or_default());
        let parts = match line.message.content {
            Content::Nothing => return,
            Content::Text(text) => return turn.is(Source::Said, text),
            Content::Parts(parts) => parts,
        };
        for part in parts {
            match part.kind.as_str() {
                "text" => turn.is(Source::Said, part.text),
                "tool_use" => {
                    let named = TOOLS.iter().find(|(tool, _)| *tool == part.name);
                    let Some(file) = named.and_then(|(_, name)| part.input[*name].as_str()) else {
                        continue;
                    };
                    let file = place::joined(&line.cwd, file);
                    let reason = turn.reason();
                    let made = Made { file, at, hunks: Vec::new(), is_new: false, reason };
                    self.calls.insert(part.id, made);
                }
                _ => {}
            }
        }
    }

    fn answered(&mut self, answer: Answer) {
        let at = moment(&answer.timestamp);
        for part in &answer.message.content {
            let Some(call) = self.calls.remove(&part.tool_use_id) else { continue };
            let refused = |text: &str| text.starts_with("<tool_use_error>");
            if part.is_error == true || part.content.as_str().is_some_and(refused) {
                continue;
            }
            let (hunks, is_new) = match &answer.tool_use_result {
                Became::Nothing => continue,
                Became::Unsaid => (Vec::new(), false),
                Became::Changed(it) => (it.hunks(), it.kind == "create"),
            };
            self.made.push(Made { at: at.or(call.at), hunks, is_new, ..call });
        }
    }
}

fn keep(title: &mut Option<String>, text: String) {
    if !text.trim().is_empty() {
        *title = Some(text);
    }
}

fn speaker(line: &Line) -> String {
    match line.agent_id.as_str() {
        "" if line.is_sidechain => "another".to_owned(),
        agent => agent.to_owned(),
    }
}

/// A line with what tools answered.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Answer {
    #[serde(default, deserialize_with = "or_default")]
    timestamp: String,
    message: Message,
    #[serde(default)]
    tool_use_result: Became,
}

#[derive(Deserialize)]
struct Message {
    content: Vec<Part>,
}

#[derive(Deserialize)]
struct Part {
    #[serde(default, deserialize_with = "or_default")]
    tool_use_id: String,
    #[serde(default)]
    is_error: Value,
    #[serde(default)]
    content: Value,
}

/// What became of a call.
#[derive(Default)]
enum Became {
    /// It says only that it is done: what an agent did that Claude Code started.
    #[default]
    Unsaid,
    /// A text: what went wrong.
    Nothing,
    Changed(Changed),
}

/// The whole file is there with it, which nobody needs.
#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Changed {
    #[serde(rename = "type", default, deserialize_with = "or_default")]
    kind: String,
    #[serde(default, deserialize_with = "or_default")]
    structured_patch: Vec<Lines>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Lines {
    #[serde(default)]
    old_start: Number,
    #[serde(default)]
    old_lines: Number,
    #[serde(default)]
    new_start: Number,
    #[serde(default)]
    new_lines: Number,
}

impl Changed {
    fn hunks(&self) -> Vec<Hunk> {
        let count = |number: Number| u32::try_from(number.count()).unwrap_or(u32::MAX);
        let hunks = self.structured_patch.iter().map(|lines| Hunk {
            old_start: count(lines.old_start),
            old_lines: count(lines.old_lines),
            new_start: count(lines.new_start),
            new_lines: count(lines.new_lines),
        });
        hunks.collect()
    }
}

impl<'de> Deserialize<'de> for Became {
    fn deserialize<D: Deserializer<'de>>(from: D) -> Result<Self, D::Error> {
        from.deserialize_any(AnyBecame)
    }
}

struct AnyBecame;

impl<'de> Visitor<'de> for AnyBecame {
    type Value = Became;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("what a tool did")
    }

    fn visit_str<E>(self, _: &str) -> Result<Became, E> {
        Ok(Became::Nothing)
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Became, A::Error> {
        Changed::deserialize(MapAccessDeserializer::new(map)).map(Became::Changed)
    }

    fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Became, A::Error> {
        while seq.next_element::<IgnoredAny>()?.is_some() {}
        Ok(Became::Unsaid)
    }

    fn visit_unit<E>(self) -> Result<Became, E> {
        Ok(Became::Unsaid)
    }

    fn visit_bool<E>(self, _: bool) -> Result<Became, E> {
        Ok(Became::Unsaid)
    }
}
