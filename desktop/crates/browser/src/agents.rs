//! What an agent in a terminal tab does with that tab's pages (Swift's
//! `BrowserMCP`, its first tools): open one, read it, click and type in it,
//! go back, reload, and the tab's pages listed, opened, chosen and closed.
//!
//! A tool runs on a thread of the bridge's. What it needs of a page it asks
//! the interface's thread for ([`Ask`]), through whatever the app gives it
//! ([`Browse`]): the app finds the pane's tab and hands the question to the
//! window's column ([`serve`]). Every host off `browser.agentHosts` is asked
//! once a run before the agent opens, reads or acts on a page there
//! (`overterm_browser::agent_hosts::Gate`), and every tool that acts asks as
//! its tool (`Plan::act`): Allow, for the session, always, or Deny.
//!
//! Not yet: holding the page's own navigation to other hosts while a call
//! runs (a page an agent's click sent elsewhere isn't read without asking,
//! but it went there), the driving band, and the other tools (screenshot,
//! console, network, evaluate, wait, scroll, press, select, dialogs,
//! cookies, storage): they aren't listed.

use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use futures::channel::mpsc::UnboundedSender;
use futures::channel::oneshot;
use overterm_bridge::{Act, Answer, Call, Feature, Plan, Question, Tool, ToolError};
use overterm_browser::agent::{self, describe};
use overterm_browser::agent_hosts::{self, Gate, Verdict};
use overterm_browser::links::{SearchEngine, url_from_typed};
use overterm_browser::tools::{Definition, Does, definitions};
use overterm_browser::url::Url;
use serde_json::{Map, Value, json};

/// The tools given, of the 24 Swift's agents have.
pub const GIVEN: [&str; 11] = [
    "browser_navigate",
    "browser_snapshot",
    "browser_click",
    "browser_type",
    "browser_back",
    "browser_reload",
    "browser_tabs",
    "browser_tab_new",
    "browser_tab_select",
    "browser_tab_close",
    "browser_hover",
];

/// How long a load is waited for: Swift's.
const LOAD: Duration = Duration::from_secs(20);
/// After an action, a page may navigate or draw again.
const SETTLE: Duration = Duration::from_millis(250);
const SETTLED_LOAD: Duration = Duration::from_secs(10);
const POLL: Duration = Duration::from_millis(100);

/// What a tool asks of the interface's thread, about the pane's tab.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// The page that shows: where it is, and whether it loads.
    Page,
    /// The page that shows goes to the address; a new one where there is none.
    Load(String),
    Back,
    Reload,
    /// A script in the agents' world of the page that shows; its answer.
    Run(String),
    /// The tab's pages.
    Pages,
    /// A page after the one that shows, at the address or new.
    Open(Option<String>),
    Select(usize),
    Close(usize),
}

/// A page, as an agent is told of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PageNow {
    pub title: String,
    pub address: String,
    pub is_loading: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    Page(Option<PageNow>),
    Value(String),
    /// The pages, and which shows.
    Pages(Vec<PageNow>, Option<usize>),
    Done,
}

/// One question on its way to the interface's thread.
pub struct Asked {
    /// The pane's name, as the bridge has it.
    pub pane: String,
    pub ask: Ask,
    pub answer: oneshot::Sender<Result<Reply, String>>,
}

/// How a tool reaches the pages of its pane's tab.
pub trait Browse: Send + Sync + 'static {
    fn ask(&self, call: &Call, ask: Ask) -> Result<Reply, ToolError>;
}

/// The app's way: a question sent, its answer waited for on the tool's thread.
struct Sent(UnboundedSender<Asked>);

impl Browse for Sent {
    fn ask(&self, call: &Call, ask: Ask) -> Result<Reply, ToolError> {
        let (answer, answered) = oneshot::channel();
        let asked = Asked { pane: call.pane().to_owned(), ask, answer };
        self.0.unbounded_send(asked).map_err(|_| ToolError::refused("Overterm is quitting."))?;
        match call.wait(answered)? {
            Ok(Ok(reply)) => Ok(reply),
            Ok(Err(why)) => Err(ToolError::refused(why)),
            Err(_) => Err(ToolError::refused("The browser went away.")),
        }
    }
}

/// What the person set, read at every call.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentWishes {
    /// `browser.enabled` and `browser.agentControl`.
    pub is_on: bool,
    /// `browser.agentHosts`.
    pub hosts: Vec<String>,
    pub engine: SearchEngine,
}

const OFF: &str = "The browser isn't on for agents: Settings ▸ Browser ▸ Agents can use the browser (browser.agentControl).";

/// The browser's tools for the bridge, answered over `asks`.
pub fn feature(
    asks: UnboundedSender<Asked>,
    wishes: impl Fn() -> AgentWishes + Send + Sync + 'static,
) -> Feature {
    feature_over(Arc::new(Sent(asks)), Arc::new(wishes))
}

type Wishes = Arc<dyn Fn() -> AgentWishes + Send + Sync>;

/// The same over any way to the pages: the tests' own.
pub fn feature_over(browse: Arc<dyn Browse>, wishes: Wishes) -> Feature {
    let on = wishes.clone();
    let tools = Tools { browse, wishes, gate: Arc::new(Mutex::new(Gate::new())) };
    let mut feature = Feature::new("Browser", move || on().is_on, OFF)
        .instructions("The browser beside this tab: its pages, read and acted on.");
    for definition in definitions().into_iter().filter(|it| GIVEN.contains(&it.name)) {
        feature = feature.tool(tools.tool(definition));
    }
    feature
}

#[derive(Clone)]
struct Tools {
    browse: Arc<dyn Browse>,
    wishes: Wishes,
    gate: Arc<Mutex<Gate>>,
}

/// What a tool says it does, after "Let the agent" (Swift's `AgentToolGate.doing`).
fn doing(tool: &str) -> &'static str {
    match tool {
        "browser_navigate" => "open a page in the browser",
        "browser_click" => "click on the page",
        "browser_type" => "type into the page",
        "browser_back" => "go back on the page",
        "browser_reload" => "reload the page",
        "browser_tab_new" => "open a browser tab",
        "browser_hover" => "hover over the page",
        "browser_tab_close" => "close a browser tab",
        _ => "use the browser",
    }
}

/// A text from the agent as a question shows it: on one line, cut, a secret masked.
fn shown(text: &str, limit: usize) -> String {
    let line: String = overterm_masking::scrub(text)
        .chars()
        .map(|it| if it.is_control() { ' ' } else { it })
        .collect();
    let line = line.trim();
    match line.char_indices().nth(limit) {
        Some((at, _)) => format!("{}…", &line[..at]),
        None => line.to_owned(),
    }
}

fn text_of<'a>(call: &'a Call, name: &str) -> &'a str {
    call.text(name).unwrap_or_default()
}

/// What this call does, as its question says it.
fn what(tool: &str, call: &Call) -> String {
    let element = || {
        let it = text_of(call, "ref");
        if it.is_empty() { "(no ref)".to_owned() } else { shown(it, 24) }
    };
    match tool {
        "browser_navigate" => format!("navigate {}", shown(text_of(call, "url"), 120)),
        "browser_click" => format!("click {}", element()),
        "browser_type" => {
            let typed = text_of(call, "text");
            let typed = if typed.is_empty() {
                "“”".to_owned()
            } else {
                format!("“{}”", shown(typed, 120))
            };
            let submit = if call.flag("submit") { ", then Enter" } else { "" };
            format!("type into {}: {typed}{submit}", element())
        }
        "browser_back" => "go back".to_owned(),
        "browser_reload" => "reload".to_owned(),
        "browser_tab_new" => match text_of(call, "url") {
            "" => "open a tab".to_owned(),
            url => format!("open a tab: {}", shown(url, 120)),
        },
        "browser_tab_close" => {
            format!("close tab {}", call.whole("index").map_or("?".to_owned(), |it| it.to_string()))
        }
        "browser_hover" => format!("hover over {}", element()),
        _ => tool.to_owned(),
    }
}

impl Tools {
    fn tool(&self, definition: Definition) -> Tool {
        let Definition { name, description, schema, does } = definition;
        let this = self.clone();
        match does {
            Does::Reads | Does::ReadsOutside => {
                let run = move |call: &Call| this.read(name, call);
                if does == Does::Reads {
                    Tool::reads(name, description, schema, run)
                } else {
                    Tool::reads_outside(name, description, schema, run)
                }
            }
            Does::Shows => {
                Tool::shows(name, description, schema, move |call| this.read(name, call))
            }
            Does::Destroys | Does::ActsOutside => {
                let plan = move |call: &Call| {
                    let place = this.page(call)?.map(|it| agent_hosts_shown(&it.address));
                    let act = Act { doing: doing(name).to_owned(), what: what(name, call), place };
                    let this = this.clone();
                    Ok(Plan::act(act, move |call, _| this.act(name, call)))
                };
                if does == Does::Destroys {
                    Tool::destroys(name, description, schema, plan)
                } else {
                    Tool::acts_outside(name, description, schema, plan)
                }
            }
        }
    }

    fn ask(&self, call: &Call, ask: Ask) -> Result<Reply, ToolError> {
        self.browse.ask(call, ask)
    }

    fn page(&self, call: &Call) -> Result<Option<PageNow>, ToolError> {
        match self.ask(call, Ask::Page)? {
            Reply::Page(page) => Ok(page),
            _ => Err(ToolError::refused("The browser answered something else.")),
        }
    }

    /// Whether the agent may use `url`'s host: on the list, allowed this run,
    /// or the person says so now.
    fn allowed(&self, call: &Call, url: &Url, doing: &str) -> Result<(), ToolError> {
        let hosts = (self.wishes)().hosts;
        loop {
            let verdict =
                self.gate.lock().unwrap_or_else(PoisonError::into_inner).check(url, &hosts, doing);
            match verdict {
                Verdict::Go => return Ok(()),
                Verdict::Refused(said) => return Err(ToolError::refused(said)),
                Verdict::Ask { host, question } => {
                    let mut asked = Question::new(question.title, question.detail, question.button);
                    asked.cancel = question.cancel;
                    let allowed = match call.ask(asked) {
                        Ok(_) => Some(true),
                        Err(no) if no.why == overterm_bridge::Why::Declined => Some(false),
                        Err(_) => None,
                    };
                    let mut gate = self.gate.lock().unwrap_or_else(PoisonError::into_inner);
                    return match gate.answered(&host, allowed) {
                        Some(Verdict::Go) => Ok(()),
                        Some(Verdict::Refused(said)) => Err(ToolError::refused(said)),
                        _ => Err(ToolError::refused(
                            "Nobody answered: nothing was opened, read or done.",
                        )),
                    };
                }
                Verdict::Wait { .. } => {
                    if call.cancel().is_cancelled() {
                        return Err(ToolError::refused("The call was given up."));
                    }
                    std::thread::sleep(POLL);
                }
            }
        }
    }

    /// The page that shows, its host allowed for `doing`.
    fn on_allowed_host(&self, call: &Call, doing: &str) -> Result<Option<PageNow>, ToolError> {
        let page = self.page(call)?;
        if let Some(url) = page.as_ref().and_then(|it| Url::parse(&it.address)) {
            self.allowed(call, &url, doing)?;
        }
        Ok(page)
    }

    fn snapshot(&self, call: &Call) -> Result<Answer, ToolError> {
        if self.on_allowed_host(call, "read the page")?.is_none() {
            return Ok(Answer::text("No page open: browser_navigate opens one."));
        }
        let Reply::Value(raw) =
            self.ask(call, Ask::Run(agent::script(agent::SNAPSHOT, &Map::new())))?
        else {
            return Err(ToolError::refused("The page didn't answer."));
        };
        let page: Map<String, Value> = serde_json::from_str(&raw)
            .map_err(|_| ToolError::refused("The page didn't answer."))?;
        Ok(Answer::text(describe(&page)))
    }

    /// Until the page that shows has loaded, or `most` has passed.
    fn loaded(&self, call: &Call, most: Duration) -> Result<bool, ToolError> {
        let start = Instant::now();
        loop {
            if !self.page(call)?.is_some_and(|it| it.is_loading) {
                return Ok(true);
            }
            if start.elapsed() > most || call.cancel().is_cancelled() {
                return Ok(false);
            }
            std::thread::sleep(POLL);
        }
    }

    /// After an action: what the page shows once it settled.
    fn settled(&self, call: &Call, ask: Ask) -> Result<Answer, ToolError> {
        let missing = match self.ask(call, ask)? {
            Reply::Value(said) => said == "missing",
            _ => false,
        };
        if missing {
            let element = text_of(call, "ref");
            return Err(ToolError::refused(format!(
                "No element {element} on the page: take a new browser_snapshot for its refs."
            )));
        }
        std::thread::sleep(SETTLE);
        self.loaded(call, SETTLED_LOAD)?;
        self.snapshot(call)
    }

    fn element_script(
        &self,
        call: &Call,
        body: &str,
        also: &[(&str, Value)],
    ) -> Result<Ask, ToolError> {
        let element = call.needs_text("ref")?;
        let mut arguments = Map::new();
        arguments.insert("ref".into(), json!(element));
        for (name, value) in also {
            arguments.insert((*name).to_owned(), value.clone());
        }
        Ok(Ask::Run(agent::script(body, &arguments)))
    }

    fn pages(&self, call: &Call) -> Result<String, ToolError> {
        let Reply::Pages(pages, active) = self.ask(call, Ask::Pages)? else {
            return Err(ToolError::refused("The browser answered something else."));
        };
        let gate = self.gate.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let hosts = (self.wishes)().hosts;
        Ok(pages_text(&pages, active, |address| match Url::parse(address) {
            Some(url) if gate.allows(&url, &hosts) => address.to_owned(),
            Some(url) => agent_hosts::shown(&url),
            None => address.to_owned(),
        }))
    }

    fn index(call: &Call, name: &str) -> Result<usize, ToolError> {
        let index = call
            .whole("index")
            .ok_or_else(|| ToolError::arguments(format!("{name} needs “index”.")))?;
        usize::try_from(index)
            .map_err(|_| ToolError::refused(format!("No tab {index}: browser_tabs lists them.")))
    }

    /// The tools that only read, or only show another page.
    fn read(&self, name: &str, call: &Call) -> Result<Answer, ToolError> {
        match name {
            "browser_snapshot" => self.snapshot(call),
            "browser_tabs" => Ok(Answer::text(self.pages(call)?)),
            "browser_tab_select" => {
                let index = Self::index(call, name)?;
                self.ask(call, Ask::Select(index))?;
                self.snapshot(call)
            }
            _ => Err(ToolError::refused(format!("Unknown tool: {name}"))),
        }
    }

    /// The tools that act, once the person said yes.
    fn act(&self, name: &str, call: &Call) -> Result<Answer, ToolError> {
        match name {
            "browser_navigate" => {
                let typed = call.needs_text("url")?;
                let engine = (self.wishes)().engine;
                let url = url_from_typed(typed, engine)
                    .ok_or_else(|| ToolError::arguments(format!("Not a URL: {typed}")))?;
                self.allowed(call, &url, "open a page")?;
                self.ask(call, Ask::Load(url.as_str().to_owned()))?;
                std::thread::sleep(SETTLE);
                if !self.loaded(call, LOAD)? {
                    return Err(ToolError::refused(format!(
                        "The page didn't load within {} s.",
                        LOAD.as_secs()
                    )));
                }
                self.snapshot(call)
            }
            "browser_click" => {
                self.needs_page(call, "click on the page")?;
                let ask = self.element_script(call, agent::CLICK, &[])?;
                self.settled(call, ask)
            }
            "browser_type" => {
                let text = call
                    .text("text")
                    .ok_or_else(|| ToolError::arguments("browser_type needs “text”."))?;
                let submit = call.flag("submit");
                let doing =
                    if submit { "type into the page and submit it" } else { "type into the page" };
                self.needs_page(call, doing)?;
                let also = [("text", json!(text)), ("submit", json!(submit))];
                let ask = self.element_script(call, agent::TYPE, &also)?;
                self.settled(call, ask)
            }
            "browser_hover" => {
                self.needs_page(call, "move the pointer over the page")?;
                let ask = self.element_script(call, agent::HOVER, &[])?;
                self.settled(call, ask)
            }
            "browser_back" => {
                self.needs_page(call, "go back on the page")?;
                self.settled(call, Ask::Back)
            }
            "browser_reload" => {
                self.needs_page(call, "reload the page")?;
                self.settled(call, Ask::Reload)
            }
            "browser_tab_new" => {
                let engine = (self.wishes)().engine;
                let url = call
                    .text("url")
                    .filter(|it| !it.is_empty())
                    .and_then(|it| url_from_typed(it, engine));
                if let Some(url) = &url {
                    self.allowed(call, url, "open a page")?;
                }
                self.ask(call, Ask::Open(url.as_ref().map(|it| it.as_str().to_owned())))?;
                if url.is_none() {
                    return Ok(Answer::text(self.pages(call)?));
                }
                std::thread::sleep(SETTLE);
                self.loaded(call, LOAD)?;
                self.snapshot(call)
            }
            "browser_tab_close" => {
                let index = Self::index(call, name)?;
                if let Reply::Pages(pages, _) = self.ask(call, Ask::Pages)?
                    && let Some(url) = pages.get(index).and_then(|it| Url::parse(&it.address))
                {
                    self.allowed(call, &url, "close a page")?;
                }
                self.ask(call, Ask::Close(index))?;
                Ok(Answer::text(self.pages(call)?))
            }
            _ => Err(ToolError::refused(format!("Unknown tool: {name}"))),
        }
    }

    fn needs_page(&self, call: &Call, doing: &str) -> Result<(), ToolError> {
        match self.on_allowed_host(call, doing)? {
            Some(_) => Ok(()),
            None => Err(ToolError::refused("No page open: browser_navigate opens one.")),
        }
    }
}

/// What a question shows of an address: never its query or credentials.
fn agent_hosts_shown(address: &str) -> String {
    Url::parse(address).map_or_else(|| shown(address, 120), |it| agent_hosts::shown(&it))
}

/// The tab's pages as `browser_tabs` lists them (Swift's `tabsDescription`).
pub fn pages_text(
    pages: &[PageNow],
    active: Option<usize>,
    shown: impl Fn(&str) -> String,
) -> String {
    if pages.is_empty() {
        return "No pages open.".to_owned();
    }
    let lines = pages.iter().enumerate().map(|(at, page)| {
        let mark = if Some(at) == active { "*" } else { " " };
        let title = if page.title.is_empty() { "(untitled)" } else { &page.title };
        let address =
            if page.address.is_empty() { "about:blank".to_owned() } else { shown(&page.address) };
        format!("{mark} [{at}] {title} — {address}")
    });
    lines.collect::<Vec<_>>().join("\n")
}

#[cfg(test)]
mod tests;
