//! The lines of `plan -json`, `apply -json`, `init -json`, `test -json` and `query
//! -json`, one [`Message`] each: what is said while it goes.
//!
//! What a change does and how many there are is the plan's to say ([`crate::plan`]):
//! a stream leaves out what doesn't change. An object's ID, an output's value and
//! what a provider lists are left where they stand. A provisioner's output is what
//! some program prints, so a plan's sensitive values are looked for in every line,
//! each line of a longer one by itself.

mod test_run;

use std::borrow::Cow;

use serde_json::value::RawValue;

pub use self::test_run::{Status, Tally, TestMessage};
use crate::diagnostic::{Diagnostic, Severity};
use crate::hidden::Hidden;
use crate::json::Json;
use crate::read::Reader;
use crate::value::Value;

/// Terraform's own lines are far shorter. Of a longer one nothing is kept.
const LONGEST_LINE: usize = 1 << 20;
/// How much is kept of a text and of a name.
const LONGEST: usize = 16 * 1024;
const LONGEST_NAME: usize = 1024;

/// In place of an error's words that aren't shown.
pub const HELD_BACK: &str = "(not shown: it may have a secret in it)";

/// Terraform couldn't write the state where it belongs, and wrote it to `errored.tfstate`
/// in the folder it ran in. So it says it (internal/backend/local/backend_apply.go of
/// 1.17.3, and OpenTofu's of 1.10.0 alike).
pub const UNSAVED: &str = "Failed to persist state to backend";
/// Nor that file: then the state stands in what it has said, and nowhere else.
pub const UNSAVED_IN_A_FILE: &str = "Failed to create local state file";
/// Nor even that.
pub const LOST: &str = "Failed to serialize state";

/// Summaries of terraform's own, by its source. They are the same each time.
const OWN: [&str; 8] = [
    "Error saving current state",
    "Failed to save state",
    LOST,
    UNSAVED,
    UNSAVED_IN_A_FILE,
    "Provider development overrides are in effect",
    "Saved plan does not match the given state",
    "Saved plan is stale",
];

/// How far a thing that takes a while has come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Start,
    Progress,
    Complete,
    Errored,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Message {
    /// The first line: whose stream it is.
    Version {
        is_tofu: bool,
        version: String,
    },
    /// The first line of one that this doesn't read, with the number it has.
    UnknownFormat(String),
    PlannedChange {
        address: String,
        action: String,
    },
    /// Changed outside of Terraform.
    Drift {
        address: String,
        action: String,
    },
    Refresh {
        address: String,
        is_done: bool,
    },
    /// A replacement is two of these, `delete` and `create`, in either order.
    Apply {
        address: String,
        action: String,
        step: Step,
        seconds: Option<usize>,
    },
    /// A provisioner, with what it prints.
    Provision {
        address: String,
        provisioner: String,
        step: Step,
        output: Option<String>,
    },
    Summary(Counts),
    Diagnostic(Diagnostic),
    Test(TestMessage),
    /// A `list` block is asked for what there is.
    ListStart {
        list: String,
        kind: String,
    },
    /// One that it found, by what the provider knows it by. The block that Terraform
    /// makes for it isn't read here.
    ListFound {
        list: String,
        kind: String,
        name: String,
        identity: Value,
    },
    ListComplete {
        list: String,
        kind: String,
        total: usize,
    },
    /// Any other, in Terraform's words.
    Other {
        kind: String,
        level: String,
        text: String,
    },
    /// No JSON: a program that crashed.
    Raw(String),
    /// Too long, or broken off: what it says can't be told from what must not be
    /// shown, so none of it is here but how many bytes it has.
    Unread(usize),
}

/// What the command says it did, or would do.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Counts {
    /// `plan`, `apply`, `destroy`.
    pub operation: String,
    pub import: usize,
    pub add: usize,
    pub change: usize,
    pub remove: usize,
}

/// Reads the lines of one run.
pub struct Lines {
    hidden: Hidden,
}

impl Lines {
    /// `hidden` is of the plan that is applied; of a plan being made there is none yet.
    pub fn new(hidden: &Hidden) -> Self {
        Self { hidden: hidden.by_line() }
    }

    pub fn read(&self, line: &[u8]) -> Message {
        let line = line.trim_ascii();
        if line.len() > LONGEST_LINE {
            return Message::Unread(line.len());
        }
        let reader = Reader::new(&self.hidden);
        if !line.starts_with(b"{") {
            return Message::Raw(reader.cut(&String::from_utf8_lossy(line), LONGEST));
        }
        let raw: Result<&RawValue, _> = serde_json::from_slice(line);
        match raw.ok().and_then(|raw| Json::read(raw).ok()) {
            Some(json) => Read { json: &json, reader: &reader }.message(),
            None => Message::Unread(line.len()),
        }
    }
}

/// A line, or a part of one, and what must not be let through of it.
#[derive(Clone, Copy)]
struct Read<'r, 'j> {
    json: &'r Json<'j>,
    reader: &'r Reader<'r>,
}

impl Read<'_, '_> {
    fn at(self, name: &str) -> Self {
        Self { json: self.json.field(name).unwrap_or(&Json::Null), ..self }
    }

    fn text(self, name: &str, most: usize) -> Option<String> {
        self.json.field(name)?.text().map(|text| self.reader.cut(text, most))
    }

    /// A name, `?` where there is none.
    fn name(self, name: &str) -> String {
        self.text(name, LONGEST_NAME).unwrap_or_else(|| "?".to_owned())
    }

    fn count(self, name: &str) -> usize {
        self.json.field(name).and_then(Json::count).unwrap_or_default()
    }

    fn address(self) -> String {
        self.at("resource").name("addr")
    }

    fn message(self) -> Message {
        let kind = self.json.field("type").and_then(Json::text).unwrap_or_default();
        let is_test = kind == "diagnostic" && self.json.field("@testfile").is_some();
        if kind.starts_with("test_") || is_test {
            return Message::Test(TestMessage::of(kind, self));
        }
        let (change, hook) = (self.at("change"), self.at("hook"));
        let step = || match kind.rsplit('_').next() {
            Some("start") => Step::Start,
            Some("complete") => Step::Complete,
            Some("errored") => Step::Errored,
            _ => Step::Progress,
        };
        let list = self.at(kind);
        match kind {
            "version" => self.version(),
            "planned_change" => {
                Message::PlannedChange { address: change.address(), action: change.name("action") }
            }
            "resource_drift" => {
                Message::Drift { address: change.address(), action: change.name("action") }
            }
            "refresh_start" | "refresh_complete" => {
                Message::Refresh { address: hook.address(), is_done: kind == "refresh_complete" }
            }
            "apply_start" | "apply_progress" | "apply_complete" | "apply_errored" => {
                Message::Apply {
                    address: hook.address(),
                    action: hook.name("action"),
                    step: step(),
                    seconds: hook.json.field("elapsed_seconds").and_then(Json::count),
                }
            }
            "provision_start" | "provision_progress" | "provision_complete"
            | "provision_errored" => Message::Provision {
                address: hook.address(),
                provisioner: hook.name("provisioner"),
                step: step(),
                output: hook.text("output", LONGEST),
            },
            "change_summary" => {
                let changes = self.at("changes");
                Message::Summary(Counts {
                    operation: changes.name("operation"),
                    import: changes.count("import"),
                    add: changes.count("add"),
                    change: changes.count("change"),
                    remove: changes.count("remove"),
                })
            }
            "diagnostic" if self.json.field("diagnostic").is_some() => {
                Message::Diagnostic(self.diagnostic())
            }
            "list_start" => {
                Message::ListStart { list: list.name("address"), kind: list.name("resource_type") }
            }
            "list_resource_found" => Message::ListFound {
                list: list.name("address"),
                kind: list.name("resource_type"),
                name: list.name("display_name"),
                identity: list.reader.plain(list.at("identity").json),
            },
            "list_complete" => Message::ListComplete {
                list: list.name("address"),
                kind: list.name("resource_type"),
                total: list.count("total"),
            },
            _ => Message::Other {
                kind: self.reader.cut(kind, LONGEST_NAME),
                level: self.text("@level", LONGEST_NAME).unwrap_or_else(|| "info".to_owned()),
                text: self.text("@message", LONGEST).unwrap_or_default(),
            },
        }
    }

    /// A later `ui` 1.x only adds to what this reads.
    fn version(self) -> Message {
        let ui = self.name("ui");
        if ui.split('.').next() != Some("1") {
            return Message::UnknownFormat(ui);
        }
        let is_tofu = self.json.field("tofu").is_some();
        let version = self.name(if is_tofu { "tofu" } else { "terraform" });
        Message::Version { is_tofu, version }
    }

    fn diagnostic(self) -> Diagnostic {
        Diagnostic::of(self.at("diagnostic").json, self.reader)
    }
}

impl Message {
    /// What is left of it where nobody knows which values are secret, and whether that is
    /// all of it: what becomes of which address, and that there is an error and where. A
    /// program's output has values in it, an error's words may have too, some providers put
    /// a whole statement of SQL in the summary, and so may what this doesn't read. `None`:
    /// nothing is left.
    pub fn held_back(self) -> (Option<Self>, bool) {
        match self {
            Self::Provision { output: Some(_), .. } | Self::Other { .. } | Self::Raw(_) => {
                (None, false)
            }
            Self::Diagnostic(diagnostic) => {
                // Who holds a lock is in the detail, and it has no value of a plan's.
                if crate::lock::Lock::of(&diagnostic).is_some() {
                    return (Some(Self::Diagnostic(diagnostic)), true);
                }
                let is_terraforms = OWN.contains(&&*diagnostic.summary);
                let summary = if is_terraforms { &diagnostic.summary } else { HELD_BACK };
                let summary = summary.to_owned();
                let shown = Diagnostic { summary, detail: String::new(), code: None, ..diagnostic };
                (Some(Self::Diagnostic(shown)), false)
            }
            other => (Some(other), true),
        }
    }

    /// The line that a log has for it.
    pub fn said(&self) -> Cow<'_, str> {
        let said = match self {
            Self::Other { text, .. } | Self::Raw(text) => return text.into(),
            Self::Version { is_tofu, version } => {
                format!("{} {version}", if *is_tofu { "OpenTofu" } else { "Terraform" })
            }
            Self::UnknownFormat(ui) => format!(
                "This Terraform's output is a version Overterm doesn't read (ui {ui}): run it in a \
                 terminal."
            ),
            Self::PlannedChange { address, action } => format!("{address}: plan to {action}"),
            Self::Drift { address, action } => {
                format!("{address}: changed outside Terraform ({action})")
            }
            Self::Refresh { address, is_done: true } => format!("{address}: refresh complete"),
            Self::Refresh { address, is_done: false } => format!("{address}: refreshing state…"),
            Self::Apply { address, action, step, seconds } => {
                let after = seconds.map(|seconds| format!(" after {seconds}s")).unwrap_or_default();
                match step {
                    Step::Start => format!("{address}: {}…", going(action)),
                    Step::Progress => {
                        let elapsed = seconds.map(|seconds| format!(" [{seconds}s elapsed]"));
                        let going = going(action).to_lowercase();
                        format!("{address}: still {going}…{}", elapsed.unwrap_or_default())
                    }
                    Step::Complete => format!("{address}: {}{after}", done(action)),
                    Step::Errored => format!("{address}: {action} failed{after}"),
                }
            }
            Self::Provision { address, provisioner, step, output } => match step {
                Step::Start => format!("{address}: provisioning with '{provisioner}'…"),
                Step::Progress => {
                    format!("{address} ({provisioner}): {}", output.as_deref().unwrap_or_default())
                }
                Step::Complete => format!("{address}: {provisioner} done"),
                Step::Errored => format!("{address}: {provisioner} failed"),
            },
            Self::Summary(counts) => counts.said(),
            Self::Diagnostic(diagnostic) => diagnosed(diagnostic),
            Self::Test(message) => message.said(),
            Self::ListStart { list, .. } => format!("{list}: listing…"),
            Self::ListFound { list, kind, name, .. } => format!("{list}: found {kind} {name}"),
            Self::ListComplete { list, total, .. } => format!("{list}: {total} found"),
            Self::Unread(bytes) => format!("(a line of {bytes} bytes that Overterm can't read)"),
        };
        said.into()
    }
}

impl Counts {
    fn said(&self) -> String {
        let Self { operation, import, add, change, remove } = self;
        let imported = |what: &str| match import {
            0 => String::new(),
            import => format!("{import} {what}, "),
        };
        let did = match &**operation {
            "apply" => "Apply",
            "destroy" => "Destroy",
            _ => {
                let import = imported("to import");
                return format!(
                    "Plan: {import}{add} to add, {change} to change, {remove} to destroy."
                );
            }
        };
        let import = imported("imported");
        format!("{did}: {import}{add} added, {change} changed, {remove} destroyed.")
    }
}

fn diagnosed(diagnostic: &Diagnostic) -> String {
    let severity = match diagnostic.severity {
        Severity::Error => "Error",
        Severity::Warning => "Warning",
    };
    match diagnostic.detail.is_empty() {
        true => format!("{severity}: {}", diagnostic.summary),
        false => format!("{severity}: {} — {}", diagnostic.summary, diagnostic.detail),
    }
}

/// "Creating", as Terraform says that it is at an action.
fn going(action: &str) -> Cow<'_, str> {
    match action {
        "create" => "Creating".into(),
        "update" => "Modifying".into(),
        "delete" => "Destroying".into(),
        "read" => "Reading".into(),
        "noop" => "Checking".into(),
        _ => capitalized(action).into(),
    }
}

/// "Creation complete".
fn done(action: &str) -> Cow<'_, str> {
    match action {
        "create" => "Creation complete".into(),
        "update" => "Modifications complete".into(),
        "delete" => "Destruction complete".into(),
        "read" => "Read complete".into(),
        _ => format!("{} complete", capitalized(action)).into(),
    }
}

fn capitalized(word: &str) -> String {
    let mut letters = word.chars();
    letters.next().map(|first| first.to_uppercase().chain(letters).collect()).unwrap_or_default()
}
