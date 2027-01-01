//! Agents' `ui_open_review` (Swift's `AgentShowMCP`, MCP-G13), behind `agents.openInFront`: a
//! review of the calling pane's own checkout — its branch against its base, what isn't
//! committed, a range, or a pull request.
//!
//! **Never the keyboard.** Swift opens a review as an unshown tab when the person is looking
//! at the pane's tab, and offers it as a card everywhere else. This window has no review
//! tabs — a review is one page over the tabs — so what the agent asks for is always offered:
//! a card over its pane in Overterm's words, the tab marked where it isn't in sight. Its
//! Open brings the pane's tab and the review; nothing is read or shown before that, and the
//! review the person had stays until then. One offer a pane: a newer one takes its place.
//!
//! **Where.** Only the pane's checkout as the app knows it; refs checked as a command line
//! takes nothing but a ref, then by git as commits. At most six a minute from a pane.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use futures::channel::mpsc::UnboundedSender;
use overterm_bridge::{Answer, Call, Feature, Kind, Question, Tool, ToolError};
use overterm_git::review::Source;
use serde_json::{Value, json};

use crate::load::Loader;

pub const NAME: &str = "ui_open_review";

const OFF: &str = "Opening files and reviews for the person is off — Settings ▸ Agents.";

pub const INSTRUCTIONS: &str = "Showing the person something (Overterm): ui_open_review offers them a review of your checkout — your branch against its base, the uncommitted changes, a range, or a pull request. Use it when you point at a change instead of pasting it. It never takes their keyboard: it waits as a card over your pane until they open it. At most six a minute.";

const DESCRIPTION: &str = "Offers the person a review of your checkout, as a card over your pane they open when they choose — never taking their keyboard. kind: branch (default: your branch against its base, with uncommitted changes), uncommitted, range (base, head — HEAD by default), pull_request (number).";

/// The kinds a call may ask for.
pub const KINDS: [&str; 4] = ["branch", "uncommitted", "range", "pull_request"];

/// A review a person said yes to, for the app to open in the pane's window.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Opening {
    pub pane: String,
    /// The checkout, its links followed, as it was when the agent asked: opened there alone.
    pub root: PathBuf,
    pub source: Source,
}

/// The checkout a pane's tab works in; none for a pane no window has, or one in none.
pub type Checkout = Arc<dyn Fn(&str) -> Option<PathBuf> + Send + Sync>;

/// What a call asks for, checked — refs still to be found by git.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    Branch,
    Uncommitted,
    Range { base: String, head: String },
    PullRequest(i64),
}

impl Ask {
    pub fn of(arguments: &Value) -> Result<Self, String> {
        let text =
            |name: &str| arguments.get(name).and_then(Value::as_str).filter(|it| !it.is_empty());
        match text("kind").unwrap_or("branch") {
            "branch" => Ok(Self::Branch),
            "uncommitted" => Ok(Self::Uncommitted),
            "range" => {
                let head = text("head").unwrap_or("HEAD");
                match text("base") {
                    Some(base) if is_ref(base) && is_ref(head) => {
                        Ok(Self::Range { base: base.to_owned(), head: head.to_owned() })
                    }
                    _ => Err("A range review needs “base” (and “head”, HEAD by default): branch \
                              names, tags or commits."
                        .into()),
                }
            }
            "pull_request" => match arguments.get("number").and_then(Value::as_i64) {
                Some(number) if (1..=100_000_000).contains(&number) => {
                    Ok(Self::PullRequest(number))
                }
                _ => Err("A pull request review needs its “number”.".into()),
            },
            _ => Err(format!("ui_open_review's kind is one of: {}.", KINDS.join(", "))),
        }
    }
}

/// A ref as git takes one on a command line and nothing else: a branch, a tag, a commit,
/// `HEAD~2` — never an option, a pathspec or a range.
pub fn is_ref(text: &str) -> bool {
    let allowed = |it: char| it.is_ascii_alphanumeric() || "._/-~^@+".contains(it);
    (1..=200).contains(&text.chars().count())
        && !text.starts_with('-')
        && !text.contains("..")
        && !text.ends_with(".lock")
        && !text.ends_with('/')
        && text.chars().all(allowed)
}

/// At most [`Rate::LIMIT`] a pane in any [`Rate::WINDOW`].
#[derive(Default)]
pub struct Rate(HashMap<String, Vec<Instant>>);

impl Rate {
    pub const LIMIT: usize = 6;
    pub const WINDOW: Duration = Duration::from_secs(60);

    /// Whether `pane` may show one more now; counted when it may.
    pub fn take(&mut self, pane: &str, now: Instant) -> bool {
        let times = self.0.entry(pane.to_owned()).or_default();
        times.retain(|it| now.saturating_duration_since(*it) < Self::WINDOW);
        if times.len() >= Self::LIMIT {
            return false;
        }
        times.push(now);
        true
    }

    pub fn refused() -> String {
        format!(
            "Too many things shown: at most {} a minute from one pane. Say it in your answer \
             instead, or wait a moment.",
            Self::LIMIT
        )
    }
}

/// The card's words: Overterm's, from what was checked.
pub fn question(source: &Source, root: &Path) -> Question {
    let folder = root.file_name().map(|it| it.to_string_lossy().into_owned()).unwrap_or_default();
    let detail = format!("{} — {}, in {folder}", source.title(), source.subtitle());
    let mut question = Question::new("An agent wants to show you a review", detail, "Open Review");
    question.cancel = "Not Now".into();
    question.kind = Kind::Show;
    question
}

pub const OFFERED: &str = "Overterm offered it to the person as a card over your pane, your tab marked where they aren't looking at it. Nothing else to do — they open it when they choose.";

struct Tools {
    loader: Option<Loader>,
    opens: UnboundedSender<Opening>,
    checkout: Checkout,
    rate: Mutex<Rate>,
}

/// The tool. `on`: `agents.openInFront`.
pub fn agent_feature(
    loader: Option<Loader>,
    opens: UnboundedSender<Opening>,
    checkout: Checkout,
    on: impl Fn() -> bool + Send + Sync + 'static,
) -> Feature {
    let tools = Arc::new(Tools { loader, opens, checkout, rate: Mutex::default() });
    let schema = json!({
        "type": "object",
        "properties": {
            "kind": {"type": "string", "enum": KINDS},
            "base": {"type": "string", "description": "range: the branch, tag or commit to compare with."},
            "head": {"type": "string", "description": "range: what is reviewed; HEAD by default."},
            "number": {"type": "integer", "minimum": 1, "description": "pull_request: its number."},
        },
        "required": [],
    });
    let tool = Tool::shows(NAME, DESCRIPTION, schema, move |call| tools.call(call));
    Feature::new("Opening files and reviews for you", on, OFF).instructions(INSTRUCTIONS).tool(tool)
}

impl Tools {
    fn call(&self, call: &Call) -> Result<Answer, ToolError> {
        let refused = |why: &str| ToolError::refused(why);
        let ask = Ask::of(&call_arguments(call)).map_err(ToolError::refused)?;
        let Some(root) = (self.checkout)(call.pane()) else {
            return Err(refused(
                "Your pane works in no checkout Overterm knows: there is nothing of yours to open.",
            ));
        };
        let root = std::fs::canonicalize(&root).unwrap_or(root);
        let Some(loader) = self.loader.clone() else {
            return Err(refused("There is no git on this computer’s PATH."));
        };
        let source = match ask {
            Ask::Branch => match call.wait(loader.branch_source(&root))? {
                source @ Source::Branch { .. } => source,
                _ => {
                    return Err(refused(
                        "Your checkout's branch has no base to compare with (on the base \
                         branch, or no commits): ask for kind uncommitted, or a range.",
                    ));
                }
            },
            Ask::Uncommitted => Source::Uncommitted { branch: call.wait(loader.branch(&root))? },
            Ask::Range { base, head } => {
                for name in [&base, &head] {
                    if !call.wait(loader.is_commit(&root, name))? {
                        return Err(ToolError::refused(format!(
                            "“{name}” names no commit in your checkout."
                        )));
                    }
                }
                Source::Range { base, head }
            }
            Ask::PullRequest(number) => Source::PullRequest(number),
        };
        let may = self
            .rate
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .take(call.pane(), Instant::now());
        if !may {
            return Err(ToolError::refused(Rate::refused()));
        }
        let opening = Opening { pane: call.pane().to_owned(), root: root.clone(), source };
        let opens = self.opens.clone();
        let asked = question(&opening.source, &root);
        call.offer(asked, move |_| {
            let _ = opens.unbounded_send(opening);
        })?;
        Ok(Answer::text(OFFERED))
    }
}

fn call_arguments(call: &Call) -> Value {
    let mut arguments = serde_json::Map::new();
    for name in ["kind", "base", "head"] {
        if let Some(text) = call.text(name) {
            arguments.insert(name.to_owned(), Value::String(text.to_owned()));
        }
    }
    if let Some(number) = call.whole("number") {
        arguments.insert("number".to_owned(), json!(number));
    }
    Value::Object(arguments)
}
