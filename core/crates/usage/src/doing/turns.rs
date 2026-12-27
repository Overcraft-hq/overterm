//! A conversation read back: what the person asked, what the agent said, and one
//! line for each tool that it called. Never what a tool answered, a file that was
//! read or what the model thought.
//!
//! It begins at the end and goes up a page at a time, however long the log is.

use std::fs::File;
use std::io;
use std::ops::ControlFlow;
use std::path::Path;
use std::sync::atomic::AtomicBool;

use jiff::Timestamp;
use overterm_masking::excerpt;

use super::{Seen, line_of};
use crate::lines::{self, Ended, Sizes};
use crate::plain::plain;
use crate::spending::Agent;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Who {
    Person,
    Agent,
    /// Another agent asked it something.
    Another,
    /// What the agent called: `Bash: make test`.
    Tool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Turn {
    pub who: Who,
    /// As it may be shown, on as many lines as it had.
    pub text: String,
    /// `None`: the log doesn't say.
    pub at: Option<Timestamp>,
}

/// Some of a conversation, as it went.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Page {
    pub turns: Vec<Turn>,
    /// There is more above it: the page that ends here ([`page`]'s `before`).
    pub earlier: Option<u64>,
}

/// Turns on a page.
const TURNS: usize = 400;
/// So much of the log is read for a page that has something on it.
const ENOUGH: u64 = 4 << 20;
/// And for one that has nothing yet: a tool's answer may be as long.
const FARTHEST: u64 = 64 << 20;
/// Characters in a turn.
const LONGEST: usize = 6_000;
/// Lines that belong together stand no farther apart. A page doesn't end between
/// them ([`Seen::is_in_two`]).
const TOGETHER: usize = 8;

/// The last page of `agent`'s log, or the one before a place that another page
/// named. `None` when it was told to stop. It asks the disk: not for a thread that
/// draws.
pub fn page(
    agent: Agent,
    log: &Path,
    before: Option<u64>,
    cancel: &AtomicBool,
) -> io::Result<Option<Page>> {
    read(agent, log, before, cancel, Sizes::default(), (TURNS, ENOUGH))
}

fn read(
    agent: Agent,
    log: &Path,
    before: Option<u64>,
    cancel: &AtomicBool,
    sizes: Sizes,
    (most, enough): (usize, u64),
) -> io::Result<Option<Page>> {
    let mut file = File::open(log)?;
    let size = file.metadata()?.len();
    let end = lines::last_end(&mut file, 0..before.unwrap_or(size).min(size), sizes)?;
    let mut seen = Seen { turns: Some(Turns::default()), ..Seen::default() };
    let (mut top, mut more) = (end, 0);
    let ended = lines::backwards(&mut file, 0..end, sizes, cancel, &mut 0, |at, line| {
        line_of(agent)(&mut seen, line);
        top = at;
        let turns = seen.turns.as_ref().map_or(0, |turns| turns.newest_first.len());
        let read = end - at;
        if turns < most && (read < enough || turns == 0) && read < FARTHEST {
            return ControlFlow::Continue(());
        }
        more += 1;
        match seen.is_in_two(agent) && more <= TOGETHER {
            true => ControlFlow::Continue(()),
            false => ControlFlow::Break(()),
        }
    })?;
    if ended == Ended::Cancelled {
        return Ok(None);
    }
    let mut turns = seen.turns.unwrap_or_default().newest_first;
    turns.reverse();
    Ok(Some(Page { turns, earlier: (ended == Ended::Enough && top > 0).then_some(top) }))
}

impl Seen {
    /// Whether what was read last may only be half of it. Claude Code's own answer
    /// to a command says that nobody asked the agent for that, and Codex writes down
    /// twice what it says.
    fn is_in_two(&self, agent: Agent) -> bool {
        let last = self.turns.as_ref().and_then(|turns| turns.newest_first.last());
        match agent {
            Agent::Claude => self.is_command_its_own,
            Agent::Codex => last.is_some_and(|turn| turn.who == Who::Agent),
        }
    }
}

/// What the lines said, from the last one up.
#[derive(Debug, Clone, Default)]
pub(super) struct Turns {
    newest_first: Vec<Turn>,
    /// When the line was written that is being read.
    pub at: Option<Timestamp>,
}

impl Turns {
    pub fn add(&mut self, who: Who, text: &str) {
        let Some(text) = told(text, LONGEST) else { return };
        // Codex's second time.
        let last = self.newest_first.last();
        if who == Who::Agent && last.is_some_and(|it| it.who == who && it.text == text) {
            return;
        }
        self.newest_first.push(Turn { who, text, at: self.at });
    }
}

/// `text` as it may be on a screen, its lines kept, `most` characters of it. `None`:
/// there is nothing to see in it.
pub(crate) fn told(text: &str, most: usize) -> Option<String> {
    let lines: Vec<String> =
        text.lines().map(|line| plain(&line.replace('\t', "    ")).into_owned()).collect();
    Some(excerpt(&lines.join("\n"), most)).filter(|text| !text.is_empty())
}

#[cfg(test)]
mod tests {
    use serde_json::{Value, json};

    use super::*;

    static NEVER: AtomicBool = AtomicBool::new(false);

    fn log(lines: &[Value]) -> tempfile::NamedTempFile {
        let file = tempfile::NamedTempFile::new().unwrap();
        let text: String = lines.iter().map(|line| format!("{line}\n")).collect();
        std::fs::write(file.path(), text).unwrap();
        file
    }

    /// The whole conversation, with pages of `most` turns or `enough` bytes.
    fn pages(agent: Agent, lines: &[Value], most: usize, enough: u64) -> Vec<Vec<Turn>> {
        let log = log(lines);
        let sizes = Sizes { step: 100, ..Sizes::default() };
        let (mut pages, mut before) = (Vec::new(), None);
        loop {
            let page = read(agent, log.path(), before, &NEVER, sizes, (most, enough));
            let page = page.unwrap().unwrap();
            pages.push(page.turns);
            assert!(before.is_none_or(|before| page.earlier.is_none_or(|it| it < before)));
            match page.earlier {
                Some(earlier) => before = Some(earlier),
                None => break,
            }
        }
        pages.reverse();
        pages
    }

    /// Said the same whatever the pages are.
    fn turns(agent: Agent, lines: &[Value]) -> Vec<(Who, String)> {
        let whole = pages(agent, lines, 400, 4 << 20);
        assert_eq!(whole.len(), 1);
        for (most, enough) in [(1, 4 << 20), (2, 4 << 20), (400, 1), (3, 700)] {
            let parts = pages(agent, lines, most, enough);
            assert_eq!(parts.concat(), whole[0], "pages of {most} turns or {enough} bytes");
        }
        whole.concat().into_iter().map(|turn| (turn.who, turn.text)).collect()
    }

    fn is(found: Vec<(Who, String)>, expected: &[(Who, &str)]) {
        let found: Vec<_> = found.iter().map(|(who, text)| (*who, text.as_str())).collect();
        assert_eq!(found, expected);
    }

    fn claude(kind: &str, content: Value) -> Value {
        let message = json!({"role": kind, "model": "claude-opus-5-6", "content": content});
        json!({"type": kind, "cwd": "/src/shop", "timestamp": "2026-12-27T10:00:00.5Z",
            "message": message})
    }

    fn with(mut line: Value, name: &str, value: Value) -> Value {
        line[name] = value;
        line
    }

    #[test]
    fn a_conversation_with_claude() {
        let command = |name: &str, given: &str| {
            let text = format!(
                "<command-name>{name}</command-name>\n<command-args>{given}</command-args>"
            );
            claude("user", json!(text))
        };
        let lines = [
            json!({"type": "ai-title", "aiTitle": "Fix the login"}),
            command("/model", "opus"),
            claude("user", json!("<local-command-stdout>Set the model</local-command-stdout>")),
            claude("user", json!("make the login test pass\n\n\tcargo test login")),
            claude("assistant", json!([{"type": "thinking", "thinking": "hm"}])),
            claude(
                "assistant",
                json!([{"type": "text", "text": "I look at it."},
                    {"type": "tool_use", "id": "1", "name": "Bash",
                        "input": {"command": "cargo test login\ncargo fmt"}}]),
            ),
            claude(
                "user",
                json!([{"type": "tool_result", "tool_use_id": "1", "content": "a long answer"}]),
            ),
            with(claude("user", json!("not typed")), "isMeta", json!(true)),
            with(claude("user", json!("what came before")), "isCompactSummary", json!(true)),
            with(claude("user", json!("an agent's own")), "isSidechain", json!(true)),
            with(claude("user", json!("how far are you?")), "origin", json!({"kind": "peer"})),
            claude(
                "assistant",
                json!([{"type": "tool_use", "id": "2", "name": "AskUserQuestion", "input":
                    {"questions": [{"question": "Which database?",
                        "options": [{"label": "Postgres"}, {"label": "SQLite"}]}]}}]),
            ),
            json!({"type": "attachment", "attachment": {"type": "queued_command",
                "commandMode": "prompt", "prompt": "and the docs"}}),
            command("/release", "2.1"),
            claude("assistant", json!("Done.")),
            json!({"type": "last-prompt", "lastPrompt": "and the docs"}),
        ];
        is(
            turns(Agent::Claude, &lines),
            &[
                (Who::Person, "make the login test pass\n\n    cargo test login"),
                (Who::Agent, "I look at it."),
                (Who::Tool, "Bash: cargo test login"),
                (Who::Another, "how far are you?"),
                (Who::Agent, "Which database?\n- Postgres\n- SQLite"),
                (Who::Person, "and the docs"),
                (Who::Person, "/release 2.1"),
                (Who::Agent, "Done."),
            ],
        );
        let whole = pages(Agent::Claude, &lines, 400, 4 << 20).concat();
        assert_eq!(whole[0].at, "2026-12-27T10:00:00.5Z".parse().ok());
        assert_eq!(whole[5].at, None);
    }

    #[test]
    fn a_conversation_with_codex() {
        let line = |kind: &str, payload: Value| json!({"timestamp": "2026-12-27T10:00:00Z", "type": kind, "payload": payload});
        let event =
            |kind: &str, text: &str| line("event_msg", json!({"type": kind, "message": text}));
        let said = |text: &str| {
            let content = json!([{"type": "output_text", "text": text}]);
            line(
                "response_item",
                json!({"type": "message", "role": "assistant", "content": content}),
            )
        };
        let lines = [
            line("session_meta", json!({"id": "s", "cwd": "/src/shop"})),
            event("user_message", "<environment_context>…</environment_context>"),
            event("user_message", "make it green"),
            // Written down twice, whichever comes first.
            said("I look at it."),
            event("agent_message", "I look at it."),
            line(
                "response_item",
                json!({"type": "function_call", "call_id": "1", "name": "shell",
                    "arguments": "{\"command\": [\"bash\", \"-lc\", \"make test\"]}"}),
            ),
            line("response_item", json!({"type": "function_call_output", "call_id": "1"})),
            line(
                "response_item",
                json!({"type": "web_search_call", "action": {"query": "a flaky test"}}),
            ),
            event("agent_message", "It is green."),
            line("event_msg", json!({"type": "token_count", "info": null})),
            said("It is green."),
            event("user_message", "thanks"),
            // Older ones have only this.
            said("You are welcome."),
        ];
        is(
            turns(Agent::Codex, &lines),
            &[
                (Who::Person, "make it green"),
                (Who::Agent, "I look at it."),
                (Who::Tool, "shell: make test"),
                (Who::Tool, "web_search: a flaky test"),
                (Who::Agent, "It is green."),
                (Who::Person, "thanks"),
                (Who::Agent, "You are welcome."),
            ],
        );
    }

    #[test]
    fn what_is_shown_has_no_secret_and_nothing_unseen_in_it() {
        let text = "the key is\nAPI_KEY=hunter2hunter2\nand exe.\u{202e}gpj\u{7}";
        let long = "ş".repeat(LONGEST + 5);
        let lines = [claude("user", json!(text)), claude("assistant", json!(long))];
        let found = turns(Agent::Claude, &lines);
        assert!(!found[0].1.contains("hunter2"), "{}", found[0].1);
        assert!(found[0].1.ends_with("\nand exe.gpj"), "{}", found[0].1);
        assert_eq!(found[1].1.chars().count(), LONGEST);
        assert!(found[1].1.ends_with('…'));
    }

    #[test]
    fn a_page_without_a_word_goes_on_to_where_there_is_one() {
        let result = |n: usize| {
            let content =
                json!([{"type": "tool_result", "tool_use_id": "1", "content": "x".repeat(n)}]);
            claude("user", content)
        };
        let mut lines = vec![claude("user", json!("read them all"))];
        lines.extend((0..50).map(|_| result(300)));
        let found = pages(Agent::Claude, &lines, 400, 1000);
        assert_eq!(found.len(), 1, "one that is empty is no page");
        assert_eq!(found[0].len(), 1);
    }

    #[test]
    fn it_stops_when_it_is_told_to_and_a_log_that_grew_shorter_is_read_from_its_end() {
        let log = log(&[claude("user", json!("one")), claude("user", json!("two"))]);
        let cancelled = AtomicBool::new(true);
        assert_eq!(page(Agent::Claude, log.path(), None, &cancelled).unwrap(), None);
        let found = page(Agent::Claude, log.path(), Some(1 << 40), &NEVER).unwrap().unwrap();
        assert_eq!((found.turns.len(), found.earlier), (2, None));
        // In the middle of a line: that line isn't there.
        let size = log.as_file().metadata().unwrap().len();
        let found = page(Agent::Claude, log.path(), Some(size - 3), &NEVER).unwrap().unwrap();
        assert_eq!(found.turns.len(), 1);
        assert!(page(Agent::Claude, Path::new("/nowhere/log.jsonl"), None, &NEVER).is_err());
    }
}
