//! Codex's edits: a patch that it hands to `apply_patch`, or to a shell that does, and what
//! came back from it (`codex-rs/apply-patch` in <https://github.com/openai/codex>).

use std::collections::HashMap;
use std::sync::LazyLock;

use jiff::Timestamp;
use memchr::memmem;
use regex::Regex;
use serde::Deserialize;
use serde_json::Value;

use super::{Hunk, Made, Source, Turn};
use crate::codex::Line;
use crate::doing::codex::is_a_note;
use crate::json::{self, or_default};
use crate::place;

const BEGIN: &str = "*** Begin Patch";
const END: &str = "*** End Patch";

/// A line without one of these says nothing of an edit or of why, but for what came back
/// from one.
const WORDS: [&[u8]; 4] =
    [br#""turn_context""#, br#""user_message""#, br#""agent_message""#, br#""message""#];

pub(super) struct Log {
    pub made: Vec<Made>,
    /// What a patch's paths are seen from.
    folder: String,
    /// The edits that nothing is known of yet, by their calls.
    calls: HashMap<String, Vec<Made>>,
    turn: Turn,
    /// What was typed is written down as such. In the oldest rollouts it stands only
    /// among all else that the model was told.
    says_what_was_typed: bool,
}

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
    #[serde(default)]
    output: Value,
    #[serde(default)]
    success: Value,
    #[serde(default)]
    changes: Value,
}

impl Log {
    pub fn new(folder: &str) -> Self {
        Self {
            made: Vec::new(),
            folder: folder.to_owned(),
            calls: HashMap::new(),
            turn: Turn::default(),
            says_what_was_typed: false,
        }
    }

    pub fn take(&mut self, line: &[u8]) {
        let has = |word: &[u8]| memmem::find(line, word).is_some();
        let is_wanted = WORDS.iter().any(|word| has(word))
            || has(BEGIN.as_bytes())
            || self.calls.keys().any(|call| has(call.as_bytes()));
        if !is_wanted {
            return;
        }
        let Some(line) = json::object::<Line<Payload>>(line) else { return };
        let at = line.at();
        let Line { kind, payload, .. } = line;
        let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
        let id = text(&payload.call_id);
        match (kind.as_str(), payload.kind.as_str()) {
            ("turn_context", _) => {
                if let Some(folder) = payload.cwd.as_str().filter(|it| place::is_whole(it)) {
                    self.folder = folder.to_owned();
                }
            }
            ("event_msg", "user_message") => {
                self.says_what_was_typed = true;
                self.asked(text(&payload.message));
            }
            ("event_msg", "agent_message") => self.turn.is(Source::Said, text(&payload.message)),
            ("event_msg", "patch_apply_end") => {
                let changes = payload.changes.as_object();
                let diffs = changes.into_iter().flatten().filter_map(|(file, change)| {
                    let hunks = hunks(change["unified_diff"].as_str()?);
                    Some((place::joined(&self.folder, file), hunks))
                });
                let diffs = diffs.collect();
                self.answered(&id, payload.success == true, at, &diffs);
            }
            ("response_item", "message") if payload.role == "assistant" => {
                self.turn.is(Source::Said, words(&payload.content));
            }
            ("response_item", "message") if payload.role == "user" => {
                if !self.says_what_was_typed {
                    self.asked(words(&payload.content));
                }
            }
            ("response_item", "custom_tool_call" | "function_call") => {
                let given = payload.input.as_str().or(payload.arguments.as_str());
                let is_its_own = payload.name == "apply_patch";
                if let Some(call) = Call::of(is_its_own, given.unwrap_or_default()) {
                    self.called(id, &call, at);
                }
            }
            ("response_item", "local_shell_call") => {
                if let Some(call) = Call::typed(&payload.action, "working_directory") {
                    self.called(id, &call, at);
                }
            }
            ("response_item", "custom_tool_call_output" | "function_call_output") => {
                // It says so only when every file was changed.
                let is_done =
                    words(&payload.output).contains("Success. Updated the following files");
                self.answered(&id, is_done, at, &HashMap::new());
            }
            _ => {}
        }
    }

    fn asked(&mut self, text: String) {
        if !is_a_note(&text) {
            self.turn.is(Source::Asked, text);
        }
    }

    fn called(&mut self, id: String, call: &Call, at: Option<Timestamp>) {
        let folder = place::joined(&self.folder, &call.folder);
        let reason = self.turn.reason();
        let made = files(&call.patch).map(|(file, is_new)| Made {
            file: place::joined(&folder, file),
            at,
            hunks: Vec::new(),
            is_new,
            reason: reason.clone(),
        });
        self.calls.insert(id, made.collect());
    }

    fn answered(
        &mut self,
        id: &str,
        is_done: bool,
        at: Option<Timestamp>,
        diffs: &HashMap<String, Vec<Hunk>>,
    ) {
        let made = self.calls.remove(id).filter(|_| is_done);
        self.made.extend(made.into_iter().flatten().map(|made| Made {
            at: at.or(made.at),
            hunks: diffs.get(&made.file).cloned().unwrap_or_default(),
            ..made
        }));
    }
}

/// A patch, and the folder that it is applied in.
#[derive(Debug, PartialEq, Eq)]
struct Call {
    patch: String,
    /// Empty: the turn's.
    folder: String,
}

impl Call {
    /// What a tool was given: `apply_patch` the patch itself, a shell an object in a text.
    fn of(is_its_own: bool, given: &str) -> Option<Self> {
        if !given.contains(BEGIN) {
            return None;
        }
        match serde_json::from_str::<Value>(given).ok().filter(Value::is_object) {
            None => is_its_own.then(|| Self { patch: given.to_owned(), folder: String::new() }),
            Some(given) => match given["input"].as_str() {
                Some(patch) => Some(Self { patch: patch.to_owned(), folder: String::new() }),
                None => Self::typed(&given, "workdir"),
            },
        }
    }

    /// `["apply_patch", patch]`, or a shell and a script with the patch in it.
    fn typed(given: &Value, folder: &str) -> Option<Self> {
        let command = [&given["command"], &given["cmd"]].into_iter().find(|it| !it.is_null())?;
        let all = match command {
            Value::String(line) => vec![line.as_str()],
            words => words.as_array()?.iter().filter_map(Value::as_str).collect(),
        };
        let script = all.iter().copied().find(|word| word.contains(BEGIN))?;
        let (before, patch) = script.split_once(BEGIN)?;
        let is_applied = |text: &str| text.contains("apply_patch") || text.contains("applypatch");
        if !is_applied(before) && !(all[0] != script && is_applied(all[0])) {
            return None;
        }
        let patch = patch.split_once(END).map_or(patch, |(patch, _)| patch);
        let folder = from(given[folder].as_str().unwrap_or_default(), &moved(before));
        Some(Self { patch: patch.to_owned(), folder })
    }
}

/// Where a script goes before it applies a patch: `cd core && apply_patch …`. Empty: it
/// stays.
fn moved(before: &str) -> String {
    // Of the `&&` behind it only half, for the other begins what comes next.
    static CD: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?:^|[;&|\n])\s*cd\s+(?:"([^"]+)"|'([^']+)'|([^\s;&|]+))\s*&"#)
            .expect("a pattern")
    });
    let folders = CD.captures_iter(before);
    let folders = folders.filter_map(|cd| (1..=3).find_map(|place| cd.get(place)));
    folders.fold(String::new(), |at, folder| from(&at, folder.as_str()))
}

/// `folder` as it is meant in `at`, either of which may be empty.
fn from(at: &str, folder: &str) -> String {
    match at {
        _ if folder.is_empty() => at.to_owned(),
        "" => folder.to_owned(),
        _ if place::is_whole(folder) => folder.to_owned(),
        _ => format!("{at}/{folder}"),
    }
}

/// The files of a patch, a move's both ends, and which of them it makes.
fn files(patch: &str) -> impl Iterator<Item = (&str, bool)> {
    const HEADS: [(&str, bool); 4] = [
        ("*** Add File: ", true),
        ("*** Update File: ", false),
        ("*** Delete File: ", false),
        ("*** Move to: ", true),
    ];
    let of = |line: &'_ str| {
        HEADS.iter().find_map(|(head, is_new)| Some((line.strip_prefix(head)?.len(), *is_new)))
    };
    patch.lines().filter_map(move |line| {
        let (length, is_new) = of(line)?;
        Some((line[line.len() - length..].trim(), is_new)).filter(|(file, _)| !file.is_empty())
    })
}

/// The words of a message or of what a tool answered: a text, a list of them, or an
/// object with one in it, which may stand in a text itself.
fn words(value: &Value) -> String {
    match value {
        Value::String(text) => match serde_json::from_str::<Value>(text) {
            Ok(inner) if inner["output"].is_string() => words(&inner["output"]),
            _ => text.clone(),
        },
        Value::Array(parts) => {
            let texts = parts.iter().filter_map(|part| part["text"].as_str());
            texts.collect::<Vec<_>>().join("\n")
        }
        Value::Object(inner) => {
            let text = [inner.get("output"), inner.get("content")].into_iter().flatten().next();
            text.map(words).unwrap_or_default()
        }
        _ => String::new(),
    }
}

/// The places in a patch that has them: `@@ -3,2 +3,4 @@`.
fn hunks(diff: &str) -> Vec<Hunk> {
    let side = |text: &str| {
        let (start, lines) = text.split_once(',').unwrap_or((text, "1"));
        Some((start.parse().ok()?, lines.parse().ok()?))
    };
    let heads = diff.lines().filter_map(|line| line.strip_prefix("@@ -"));
    let hunks = heads.filter_map(|head| {
        let (old, new) = head.split_once(" +")?;
        let (old_start, old_lines) = side(old)?;
        let (new_start, new_lines) = side(new.split(' ').next()?)?;
        Some(Hunk { old_start, old_lines, new_start, new_lines })
    });
    hunks.collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn the_patch_of_a_call_and_where_it_is_applied() {
        let patch = "*** Begin Patch\n*** Update File: a\n*** End Patch";
        let call = |is_its_own, given: Value| {
            let given = given.as_str().map_or_else(|| given.to_string(), str::to_owned);
            Call::of(is_its_own, &given).map(|call| {
                (
                    files(&call.patch).map(|(file, _)| file.to_owned()).collect::<Vec<_>>(),
                    call.folder,
                )
            })
        };
        let is = |folder: &str| Some((vec!["a".to_owned()], folder.to_owned()));
        assert_eq!(call(true, json!(patch)), is(""));
        assert_eq!(call(true, json!({"input": patch})), is(""));
        assert_eq!(call(false, json!(patch)), None, "another tool's words");
        let command = |script: String, folder: &str| json!({"command": ["bash", "-lc", script], "workdir": folder});
        let script = |before: &str| format!("{before}apply_patch <<'EOF'\n{patch}\nEOF");
        assert_eq!(call(false, command(script(""), "/src")), is("/src"));
        assert_eq!(call(false, command(script("cd core && "), "/src")), is("/src/core"));
        assert_eq!(call(false, command(script("cd core && "), "")), is("core"));
        assert_eq!(call(false, command(script("set -e; cd '/a b' && "), "/src")), is("/a b"));
        assert_eq!(call(false, command(script("cd x && cd \"a b\" && "), "")), is("x/a b"));
        assert_eq!(call(false, json!({"command": ["apply_patch", patch]})), is(""));
        assert_eq!(call(false, json!({"cmd": script("")})), is(""));
        assert_eq!(call(false, command(format!("cat <<'EOF'\n{patch}\nEOF"), "/src")), None);
        assert_eq!(call(false, json!({"command": ["cat", "notes.md"]})), None);
    }

    #[test]
    fn the_places_in_a_patch() {
        let hunk = |old_start, old_lines, new_start, new_lines| Hunk {
            old_start,
            old_lines,
            new_start,
            new_lines,
        };
        let diff =
            "@@ -3,2 +3,4 @@ fn main() {\n-x\n+y\n@@ -9 +11 @@\n@@ -20,3 +0,0 @@\n@@ -x +y @@";
        assert_eq!(hunks(diff), [hunk(3, 2, 3, 4), hunk(9, 1, 11, 1), hunk(20, 3, 0, 0)]);
        assert_eq!(hunks("what went wrong"), []);
    }

    #[test]
    fn what_a_tool_answered_is_found_in_every_shape() {
        let said = "Success. Updated the following files:\nM a";
        for value in [
            json!(said),
            json!({"output": said, "metadata": {"exit_code": 0}}),
            json!(json!({"output": said, "metadata": {"exit_code": 0}}).to_string()),
            json!([{"type": "input_text", "text": said}]),
            json!({"content": [{"type": "input_text", "text": said}], "success": true}),
        ] {
            assert_eq!(words(&value), said, "{value}");
        }
        assert_eq!(words(&json!(null)), "");
    }
}
