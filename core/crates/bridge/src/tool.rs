//! What a feature gives an agent: a tool, what it does to the world, and its
//! call. What a tool does is said by how it is made, and with it whether a
//! person is asked: there is no way to make one that changes something and asks
//! nobody, but [`Tool::shows`], for a fixed few.

use std::fmt;
use std::sync::Arc;

use futures::future::{Either, select};
use overterm_net::Cancel;
use serde_json::{Map, Value, json};

use crate::approvals::{Kind, NoYes, Question, Yes};
use crate::calls::Running;
use crate::gate::Act;
use crate::mask;
use crate::stop::OnPress;

/// Why a call gets no answer of its tool's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ToolError {
    /// The call is wrong: something is missing, or of the wrong kind. The
    /// protocol's own error, which an agent's client may show.
    Arguments(String),
    /// What the tool decided: the person declined, a setting refused, nothing
    /// has that name. A result, whose words the agent reads.
    Refused(String),
}

impl ToolError {
    pub fn arguments(why: impl Into<String>) -> Self {
        Self::Arguments(why.into())
    }

    pub fn refused(why: impl Into<String>) -> Self {
        Self::Refused(why.into())
    }
}

/// What a tool answers. All text in it goes to the agent masked, whatever the
/// feature did before: there is one way out, and it masks.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Answer {
    parts: Vec<Part>,
    is_error: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum Part {
    Text(String),
    /// In base64, as the protocol has it.
    Image {
        data: String,
        kind: &'static str,
    },
}

impl Answer {
    pub fn text(text: impl Into<String>) -> Self {
        Self::default().and_text(text)
    }

    /// The tool ran, and failed: the agent reads why.
    pub fn error(text: impl Into<String>) -> Self {
        Self { is_error: true, ..Self::text(text) }
    }

    /// `data` in base64, of the kind `image/png`.
    pub fn image(data: String, kind: &'static str) -> Self {
        Self { parts: vec![Part::Image { data, kind }], is_error: false }
    }

    #[must_use]
    pub fn and_text(mut self, text: impl Into<String>) -> Self {
        self.parts.push(Part::Text(text.into()));
        self
    }

    /// As the agent gets it.
    pub(crate) fn told(self) -> Value {
        let part = |part| match part {
            Part::Text(text) => json!({"type": "text", "text": mask(&text)}),
            Part::Image { data, kind } => json!({"type": "image", "data": data, "mimeType": kind}),
        };
        let content: Vec<_> = self.parts.into_iter().map(part).collect();
        match self.is_error {
            true => json!({"content": content, "isError": true}),
            false => json!({"content": content}),
        }
    }
}

/// What a tool does to the world, as the protocol's annotations say it to an
/// agent. A hint to the agent; what holds is that a person is asked.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Does {
    /// Reads, inside the app and this computer.
    Reads,
    /// Reads what comes from outside: a page, a cloud, what people wrote.
    ReadsOutside,
    /// Changes what can be put back: a limit, a note added.
    Changes,
    /// Changes what may not come back: a container removed.
    Destroys,
    /// Acts outside: a page's own scripts, a request to any server.
    ActsOutside,
}

impl Does {
    fn hints(self) -> Value {
        let (reads, destroys, outside) = match self {
            Self::Reads => (true, false, false),
            Self::ReadsOutside => (true, false, true),
            Self::Changes => (false, false, false),
            Self::Destroys => (false, true, false),
            Self::ActsOutside => (false, true, true),
        };
        json!({"readOnlyHint": reads, "destructiveHint": destroys, "openWorldHint": outside})
    }
}

type Run = Box<dyn Fn(&Call) -> Result<Answer, ToolError> + Send + Sync>;
type Planned = Box<dyn Fn(&Call) -> Result<Plan, ToolError> + Send + Sync>;
type When = Box<dyn Fn() -> bool + Send + Sync>;

pub(crate) enum Way {
    Answers(Run),
    Plans(Planned),
}

/// One tool. Its call runs on a thread of its own and may block; between two
/// steps it asks [`Call::cancel`] whether it is still wanted.
pub struct Tool {
    pub(crate) name: &'static str,
    description: &'static str,
    schema: Value,
    does: Does,
    /// It changes something and asks nobody: only a fixed few may.
    is_unasked: bool,
    pub(crate) way: Way,
    pub(crate) when: Option<(When, String)>,
}

impl Tool {
    /// Changes nothing, and reads inside the app and this computer. `schema` is
    /// the object of its arguments. It may still ask: [`Call::ask`].
    pub fn reads(
        name: &'static str,
        description: &'static str,
        schema: Value,
        run: impl Fn(&Call) -> Result<Answer, ToolError> + Send + Sync + 'static,
    ) -> Self {
        Self::new(name, description, schema, Does::Reads, Way::Answers(Box::new(run)))
    }

    /// Changes nothing, and reads what comes from outside.
    pub fn reads_outside(
        name: &'static str,
        description: &'static str,
        schema: Value,
        run: impl Fn(&Call) -> Result<Answer, ToolError> + Send + Sync + 'static,
    ) -> Self {
        Self::new(name, description, schema, Does::ReadsOutside, Way::Answers(Box::new(run)))
    }

    /// Changes what can be put back. `plan` reads the arguments, looks at what
    /// is there and says what it would ask ([`Plan`]); it changes nothing yet.
    pub fn changes(
        name: &'static str,
        description: &'static str,
        schema: Value,
        plan: impl Fn(&Call) -> Result<Plan, ToolError> + Send + Sync + 'static,
    ) -> Self {
        Self::new(name, description, schema, Does::Changes, Way::Plans(Box::new(plan)))
    }

    /// Changes what may not come back.
    pub fn destroys(
        name: &'static str,
        description: &'static str,
        schema: Value,
        plan: impl Fn(&Call) -> Result<Plan, ToolError> + Send + Sync + 'static,
    ) -> Self {
        Self::new(name, description, schema, Does::Destroys, Way::Plans(Box::new(plan)))
    }

    /// Acts outside the app and this computer.
    pub fn acts_outside(
        name: &'static str,
        description: &'static str,
        schema: Value,
        plan: impl Fn(&Call) -> Result<Plan, ToolError> + Send + Sync + 'static,
    ) -> Self {
        Self::new(name, description, schema, Does::ActsOutside, Way::Plans(Box::new(plan)))
    }

    /// Changes only what the app or its simulator shows, and asks nobody: the
    /// tab in front of the browser. It can be registered for the tools in
    /// [`UNASKED`] alone.
    pub fn shows(
        name: &'static str,
        description: &'static str,
        schema: Value,
        run: impl Fn(&Call) -> Result<Answer, ToolError> + Send + Sync + 'static,
    ) -> Self {
        let way = Way::Answers(Box::new(run));
        Self { is_unasked: true, ..Self::new(name, description, schema, Does::Changes, way) }
    }

    fn new(
        name: &'static str,
        description: &'static str,
        schema: Value,
        does: Does,
        way: Way,
    ) -> Self {
        Self { name, description, schema, does, is_unasked: false, way, when: None }
    }

    /// Listed only while `when` holds, which is asked often and answers at once.
    /// A call that comes all the same reads `otherwise`.
    #[must_use]
    pub fn when(
        self,
        when: impl Fn() -> bool + Send + Sync + 'static,
        otherwise: impl Into<String>,
    ) -> Self {
        Self { when: Some((Box::new(when), otherwise.into())), ..self }
    }

    /// As `tools/list` gives it. A feature's test holds it against Swift's
    /// (`Tests/Answers/bridge/tools.jsonl`).
    pub fn described(&self) -> Value {
        json!({
            "name": self.name, "description": self.description, "inputSchema": self.schema,
            "annotations": self.does.hints(),
        })
    }

    pub(crate) fn takes(&self, argument: &str) -> bool {
        self.schema["properties"].get(argument).is_some()
    }

    /// What is wrong with it, if anything is.
    pub(crate) fn problem(&self) -> Option<&'static str> {
        let in_word = |c: char| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_';
        if !(1..=64).contains(&self.name.len()) || !self.name.chars().all(in_word) {
            return Some("its name is no word of small letters, digits and underscores");
        }
        if self.is_unasked && !UNASKED.contains(&self.name) {
            return Some("it changes something and asks nobody");
        }
        if self.schema["type"] != "object" || !self.schema["properties"].is_object() {
            return Some("its schema is no object with properties");
        }
        let mut required = self.schema["required"].as_array().into_iter().flatten();
        let is_described = |name: &Value| name.as_str().is_some_and(|name| self.takes(name));
        (!required.all(is_described)).then_some("its schema requires what it doesn't describe")
    }
}

impl fmt::Debug for Tool {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Tool({}, {:?})", self.name, self.does)
    }
}

/// The tools that change something and ask nobody, all of it only what the app
/// or its simulator shows. One more is a decision, not a convenience.
pub const UNASKED: [&str; 6] = [
    "browser_tab_select",
    "set_status",
    "sim_appearance",
    "sim_launch",
    "ui_open_file",
    "ui_open_review",
];

/// What a call of a tool that changes something is about to do. It is made
/// before anything has changed; the bridge asks, and runs the rest only after a
/// yes.
pub struct Plan {
    pub(crate) asks: Asks,
    pub(crate) run: Do,
    pub(crate) otherwise: Option<Otherwise>,
}

type Do = Box<dyn FnOnce(&Call, Option<Yes>) -> Result<Answer, ToolError>>;
type Otherwise = Box<dyn FnOnce(&NoYes)>;

pub(crate) enum Asks {
    Nothing,
    A(Box<Question>),
    /// The tool's own question, which a person may answer once for all of its
    /// calls.
    AsATool(Act),
}

impl Plan {
    /// Asks `question`, and at a yes runs `run`. What a feature writes with may
    /// take the [`Yes`]: nobody but the bridge can make one.
    pub fn ask(
        question: Question,
        run: impl FnOnce(&Call, &Yes) -> Result<Answer, ToolError> + 'static,
    ) -> Self {
        Self::with_a_yes(Asks::A(Box::new(question)), run)
    }

    /// The same with the question of the tool itself: Allow, Allow for This
    /// Session, Always Allow or Deny. It isn't asked where one of the middle two
    /// was given before. Those are offered only to the tools that the setting
    /// `agents.alwaysAllowedTools` takes.
    pub fn act(
        act: Act,
        run: impl FnOnce(&Call, &Yes) -> Result<Answer, ToolError> + 'static,
    ) -> Self {
        Self::with_a_yes(Asks::AsATool(act), run)
    }

    /// This call changes nothing, though its tool may: a SELECT, a GET, a test
    /// whose providers are all mocked. Nobody is asked, so be sure of it.
    pub fn only_reads(run: impl FnOnce(&Call) -> Result<Answer, ToolError> + 'static) -> Self {
        Self { asks: Asks::Nothing, run: Box::new(|call, _| run(call)), otherwise: None }
    }

    /// Where there is no yes, `otherwise` hears why.
    #[must_use]
    pub fn otherwise(self, otherwise: impl FnOnce(&NoYes) + 'static) -> Self {
        Self { otherwise: Some(Box::new(otherwise)), ..self }
    }

    fn with_a_yes(
        asks: Asks,
        run: impl FnOnce(&Call, &Yes) -> Result<Answer, ToolError> + 'static,
    ) -> Self {
        let run = |call: &Call, yes: Option<Yes>| match yes {
            Some(yes) => run(call, &yes),
            // The bridge has one for every plan that asks.
            None => Err(ToolError::refused("Nobody was asked: nothing was done.")),
        };
        Self { asks, run: Box::new(run), otherwise: None }
    }
}

/// One call, as its tool sees it.
pub struct Call {
    pub(crate) running: Arc<Running>,
    pub(crate) tool: &'static str,
    pub(crate) arguments: Map<String, Value>,
}

impl Call {
    /// The pane whose agent calls.
    pub fn pane(&self) -> &str {
        &self.running.pane
    }

    /// Who asks, as a question names them: the agent and its tab.
    pub fn asker(&self) -> String {
        self.running.asker(self.tool).line
    }

    /// It came from the `overterm` command, not from an agent's own client.
    pub fn is_by_command(&self) -> bool {
        self.running.by_command
    }

    pub fn arguments(&self) -> &Map<String, Value> {
        &self.arguments
    }

    /// The text `name`, if it is given as one.
    pub fn text(&self, name: &str) -> Option<&str> {
        self.arguments.get(name)?.as_str()
    }

    /// The text `name`, or the error that says it is needed.
    pub fn needs_text(&self, name: &str) -> Result<&str, ToolError> {
        let missing = || ToolError::arguments(format!("{} needs “{name}”.", self.tool));
        self.text(name).filter(|text| !text.is_empty()).ok_or_else(missing)
    }

    /// The whole number `name`. Some clients make `20.0` of 20.
    pub fn whole(&self, name: &str) -> Option<i64> {
        let value = self.arguments.get(name)?;
        let rounded = || value.as_f64().filter(|it| it.fract() == 0.0 && it.abs() < 9e15);
        value.as_i64().or_else(|| rounded().map(|it| it as i64))
    }

    pub fn flag(&self, name: &str) -> bool {
        self.arguments.get(name).and_then(Value::as_bool).unwrap_or(false)
    }

    /// Pressed when the agent gives the call up, its pane closes or the app
    /// quits: for `overterm-net`'s requests, which take one, and to be looked at
    /// between two steps.
    pub fn cancel(&self) -> &Cancel {
        self.running.stop.cancel()
    }

    /// Calls `hook` when that comes, to end a program; at once where it has. Not
    /// any more once the answer is dropped.
    pub fn on_cancel(&self, hook: impl FnOnce() + Send + 'static) -> OnPress {
        self.running.stop.on_press(hook)
    }

    /// Waits on this thread for `future`, or until the call is given up.
    pub fn wait<T>(&self, future: impl Future<Output = T>) -> Result<T, ToolError> {
        let given_up = std::pin::pin!(self.running.stop.pressed());
        let future = std::pin::pin!(future);
        match futures::executor::block_on(select(given_up, future)) {
            Either::Left(_) => Err(ToolError::refused("The call was given up.")),
            Either::Right((answer, _)) => Ok(answer),
        }
    }

    /// Asks the person, and waits for the answer: for what a tool that only
    /// reads shows no agent without a yes, or for a second question.
    pub fn ask(&self, question: Question) -> Result<Yes, NoYes> {
        self.running.ask(self.tool, question)
    }

    /// Asks the person and doesn't wait: at a yes `then` is done, on the thread
    /// that answers. A newer one of the same kind takes its place.
    pub fn offer(
        &self,
        question: Question,
        then: impl FnOnce(&Yes) + Send + 'static,
    ) -> Result<(), NoYes> {
        let asker = self.running.asker(self.tool);
        self.running.core.approvals.offer(asker, question, Box::new(then))
    }

    /// How many of this pane's questions wait that are of `kind`.
    pub fn waiting(&self, kind: Kind) -> usize {
        self.running.waiting(kind)
    }
}

impl fmt::Debug for Call {
    /// Without its arguments: they may hold a secret.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Call({} of pane {})", self.tool, self.running.pane)
    }
}
