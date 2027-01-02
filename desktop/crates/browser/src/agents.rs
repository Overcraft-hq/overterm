//! What an agent in a terminal tab does with that tab's pages (Swift's
//! `BrowserMCP`, its first tools): open one, read it, click and type in it,
//! go back, reload, scroll, press a key, choose in a list, wait for
//! something, and the tab's pages listed, opened, chosen and closed.
//!
//! A tool runs on a thread of the bridge's. What it needs of a page it asks
//! the interface's thread for ([`Ask`]), through whatever the app gives it
//! ([`Browse`]): the app finds the pane's tab and hands the question to the
//! window's column ([`serve`]). Every host off `browser.agentHosts` is asked
//! once a run before the agent opens, reads or acts on a page there
//! (`overterm_browser::agent_hosts::Gate`), and every tool that acts asks as
//! its tool (`Plan::act`): Allow, for the session, always, or Deny.
//!
//! While a call that may move the page runs, and a moment after
//! ([`agent_hosts::GUARD_TAIL`]), the page it acts on — and any it opens —
//! is held to the hosts the agent may use ([`Ask::Hold`]): a navigation of
//! the page's own to another host (a link, a form, a script, a redirect) is
//! stopped before its request leaves, then asked; allowed, a GET is
//! followed, anything else is the agent's to do again.
//!
//! A page's dialogs, cookies and stored values ([`data`]): a dialog the page
//! waits on is said by every tool its script can't run past, and answered
//! with `browser_dialog`; cookie values never reach an agent; stored values
//! are read only once asked for the origin, and every write is asked.
//!
//! A page's console and network log ([`logs`]): each page keeps its own,
//! in memory; an agent reads its tab's, credentials masked, a request's body
//! only once asked for its host.
//!
//! A screenshot ([`picture`]) has what looks secret boxed out unless
//! `browser.agentScreenshotMasking` is off; where the secret places can't
//! be read, no picture leaves.
//!
//! Every call drives its tab's browser ([`driving`]): a band says who and
//! what they did last, while it runs and a moment after; the person's Take
//! Over ends the calls in flight and holds the next ones until Give Back,
//! Stop ends those in flight. Each call is a row of the page's Agent tab,
//! and the element it acts on is ringed for a moment.

mod data;
mod driving;
mod logs;
mod picture;

use std::collections::HashMap;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use futures::channel::mpsc::UnboundedSender;
use futures::channel::oneshot;
use overterm_bridge::{Act, Answer, Call, Feature, Plan, Question, Tool, ToolError};
use overterm_browser::actions::Outcome;
use overterm_browser::agent::{self, describe};
use overterm_browser::agent_hosts::{self, Gate, Stopped, Verdict};
use overterm_browser::links::{SearchEngine, url_from_typed};
use overterm_browser::tools::{Definition, Does, definitions};
use overterm_browser::url::Url;
use serde_json::{Map, Value, json};

/// The tools given: all 24 of Swift's.
pub const GIVEN: [&str; 24] = [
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
    "browser_scroll",
    "browser_press",
    "browser_select",
    "browser_wait",
    "browser_evaluate",
    "browser_dialog",
    "browser_cookies",
    "browser_storage",
    "browser_storage_set",
    "browser_console",
    "browser_network",
    "browser_network_request",
    "browser_screenshot",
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
    /// A call that may move the page begins: the page that shows, and those
    /// opened until the hold ends, have their own navigations held to what
    /// this allows.
    Hold(Allows),
    /// One hold ends, after so long.
    Release(Duration),
    /// The navigation the guard stopped last in the page that shows, once.
    TakeStopped,
    /// A stopped GET, allowed now: loaded in the page it came from, still
    /// held as the page's own.
    Follow(Stopped),
    /// A script in the page's own world (`browser_evaluate`); its answer.
    Evaluate(String),
    /// Every cookie of the store of the page that shows, values and all.
    Cookies,
    /// The dialog the page that shows waits on, if one is open.
    Dialog,
    /// That dialog answered as its OK or Cancel would; a prompt's OK with the text.
    AnswerDialog(bool, Option<String>),
    /// The console of the page that shows as text: errors and warnings only,
    /// and the newest so many lines.
    Console(bool, usize),
    /// The network log of the page at this index of the tab's, or of the one
    /// that shows.
    Network(Option<usize>),
    /// A script in the world of a screenshot's mask, of the page that shows.
    Mask(String),
    /// What the page that shows shows, as a PNG.
    Picture,
    /// An agent's call begins on the tab's browser: the band says who.
    /// Refused while the person holds it.
    Begin(String),
    /// The page that shows, after the person's answer at an agent's first
    /// call on it: open to the tab's agents, or locked.
    Access(bool),
    /// A call ended: its row for the Agent tab, and whether it began.
    End {
        began: bool,
        asker: String,
        tool: String,
        action: String,
        outcome: Outcome,
    },
}

/// A page's network log, as a tool reads it.
#[derive(Clone, Debug, PartialEq)]
pub struct NetworkReading {
    pub log: overterm_browser::network::NetworkLog,
    /// Whether the page's requests are recorded at all.
    pub available: bool,
    /// Where the page is.
    pub address: String,
}

/// What a page's own navigation may go to while a call holds it, asked on
/// the interface's thread.
#[derive(Clone)]
pub struct Allows(pub Arc<dyn Fn(&str) -> bool + Send + Sync>);

impl std::fmt::Debug for Allows {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Allows")
    }
}

impl PartialEq for Allows {
    fn eq(&self, other: &Self) -> bool {
        Arc::ptr_eq(&self.0, &other.0)
    }
}

impl Eq for Allows {}

/// A page, as an agent is told of it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PageNow {
    /// Its first agent call asks the person first.
    pub ask_first: bool,
    pub title: String,
    pub address: String,
    pub is_loading: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Reply {
    Page(Option<PageNow>),
    Value(String),
    /// The pages, and which shows.
    Pages(Vec<PageNow>, Option<usize>),
    Stopped(Option<Stopped>),
    Cookies(Vec<overterm_webview::Cookie>),
    Dialog(Option<overterm_webview::Dialog>),
    Network(Option<NetworkReading>),
    Picture(Vec<u8>),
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
    /// `browser.agentScreenshotMasking`.
    pub mask_screenshots: bool,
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
    let tools = Tools {
        browse,
        wishes,
        gate: Arc::new(Mutex::new(Gate::new())),
        storage: Arc::new(Mutex::new(HashMap::new())),
        bodies: Arc::new(Mutex::new(HashMap::new())),
    };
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
    /// Each origin's answer this run about agents reading its stored values
    /// (Swift's `BrowserStorageGate`).
    storage: Arc<Mutex<HashMap<String, bool>>>,
    /// Each host's answer this run about agents reading the bodies of
    /// requests sent there (Swift's `BrowserBodyGate`).
    bodies: Arc<Mutex<HashMap<String, bool>>>,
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
        "browser_press" => "press a key on the page",
        "browser_scroll" => "scroll the page",
        "browser_select" => "choose in the page's list",
        "browser_evaluate" => "run JavaScript in the page",
        "browser_dialog" => "answer the page's dialog",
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
        "browser_scroll" if !text_of(call, "ref").is_empty() => format!("scroll to {}", element()),
        "browser_scroll" => {
            let mut place: Vec<String> = call
                .arguments()
                .iter()
                .filter(|(name, _)| *name != "ref")
                .map(|(name, value)| {
                    let value = value.as_str().map_or_else(|| value.to_string(), ToOwned::to_owned);
                    format!("{name} {}", shown(&value, 20))
                })
                .collect();
            place.sort();
            if place.is_empty() {
                "scroll".to_owned()
            } else {
                format!("scroll {}", place.join(", "))
            }
        }
        "browser_press" => {
            let key = shown(text_of(call, "key"), 30);
            match text_of(call, "ref") {
                "" => format!("press {key}"),
                _ => format!("press {key} in {}", element()),
            }
        }
        "browser_select" => {
            let values = select_values(call);
            let said: Vec<String> =
                values.iter().take(5).map(|it| format!("“{}”", shown(it, 40))).collect();
            format!("choose {} in {}", said.join(", "), element())
        }
        "browser_evaluate" => format!("evaluate {}", shown(text_of(call, "script"), 200)),
        // A prompt's answer may be a password: never shown.
        "browser_dialog" => match call.arguments().get("accept").and_then(Value::as_bool) {
            Some(true) => "answer the dialog with OK".to_owned(),
            Some(false) => "answer the dialog with Cancel".to_owned(),
            None => "read the dialog".to_owned(),
        },
        _ => tool.to_owned(),
    }
}

impl Tools {
    fn tool(&self, definition: Definition) -> Tool {
        let Definition { name, description, schema, does } = definition;
        let this = self.clone();
        match does {
            Does::Reads | Does::ReadsOutside => {
                let run = move |call: &Call| this.driven(name, call, || this.read(name, call));
                if does == Does::Reads {
                    Tool::reads(name, description, schema, run)
                } else {
                    Tool::reads_outside(name, description, schema, run)
                }
            }
            Does::Shows => Tool::shows(name, description, schema, move |call| {
                this.driven(name, call, || this.read(name, call))
            }),
            Does::ActsOutside if name == "browser_storage_set" => {
                Tool::acts_outside(name, description, schema, move |call| {
                    this.plan_storage_set(call)
                })
            }
            Does::ActsOutside if name == "browser_dialog" => {
                Tool::acts_outside(name, description, schema, move |call| this.plan_dialog(call))
            }
            Does::Destroys | Does::ActsOutside => {
                let plan = move |call: &Call| {
                    // A locked page showing says nothing of itself.
                    let page = this.page(call).ok().flatten();
                    let place = page.map(|it| agent_hosts_shown(&it.address));
                    let act = Act { doing: doing(name).to_owned(), what: what(name, call), place };
                    let this = this.clone();
                    Ok(Plan::act(act, move |call, _| {
                        this.driven(name, call, || this.act(name, call))
                    }))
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
        self.snapshot_text(call).map(Answer::text)
    }

    fn snapshot_text(&self, call: &Call) -> Result<String, ToolError> {
        if self.on_allowed_host(call, "read the page")?.is_none() {
            return Ok("No page open: browser_navigate opens one.".to_owned());
        }
        let Reply::Value(raw) =
            self.ask(call, Ask::Run(agent::script(agent::SNAPSHOT, &Map::new())))?
        else {
            return Err(ToolError::refused("The page didn't answer."));
        };
        let page: Map<String, Value> = serde_json::from_str(&raw)
            .map_err(|_| ToolError::refused("The page didn't answer."))?;
        // A cookie's value the page shows (a debug panel, a token printed)
        // never reaches the agent.
        Ok(self.without_cookie_values(call, &describe(&page)))
    }

    /// A script's answer that is a JSON object.
    fn object(&self, call: &Call, ask: Ask) -> Result<Map<String, Value>, ToolError> {
        let Reply::Value(raw) = self.ask(call, ask)? else {
            return Err(ToolError::refused("The page didn't answer."));
        };
        serde_json::from_str(&raw).map_err(|_| ToolError::refused("The page didn't answer."))
    }

    /// What the page shows once `action` settled it, its answer's `line`
    /// over it — or what the guard says instead, where it stopped the page.
    fn after<T>(
        &self,
        call: &Call,
        action: impl FnOnce() -> Result<T, ToolError>,
        line: impl FnOnce(T) -> Option<String>,
    ) -> Result<Answer, ToolError> {
        let value = match self.settling(call, action)? {
            Ok(value) => value,
            Err(said) => return Ok(Answer::text(said)),
        };
        let text = self.snapshot_text(call)?;
        Ok(Answer::text(match line(value) {
            Some(line) => format!("{line}\n\n{text}"),
            None => text,
        }))
    }

    /// `action`, then a moment for the page to navigate or draw again, all
    /// with the page held — or the dialog it opened, which pauses its script.
    fn settling<T>(
        &self,
        call: &Call,
        action: impl FnOnce() -> Result<T, ToolError>,
    ) -> Result<Result<T, String>, ToolError> {
        self.holding(call, || {
            let value = match action() {
                Ok(value) => value,
                Err(error) => {
                    return match self.dialog_open(call)? {
                        Some(dialog) => Ok(Err(dialog.described())),
                        None => Err(error),
                    };
                }
            };
            if let Some(dialog) = self.dialog_open(call)? {
                return Ok(Err(dialog.described()));
            }
            std::thread::sleep(SETTLE);
            self.loaded(call, SETTLED_LOAD)?;
            Ok(match self.dialog_open(call)? {
                Some(dialog) => Err(dialog.described()),
                None => Ok(value),
            })
        })
    }

    /// What the page's own navigation may go to: a host on the list, or one
    /// allowed this run. An address that can't be read goes nowhere.
    fn allows(&self) -> Allows {
        let gate = self.gate.clone();
        let hosts = (self.wishes)().hosts;
        Allows(Arc::new(move |address: &str| {
            Url::parse(address).is_some_and(|url| {
                gate.lock().unwrap_or_else(PoisonError::into_inner).allows(&url, &hosts)
            })
        }))
    }

    /// `body` with the page's own navigations held to the hosts (Swift's
    /// `holding`): one the agent's step sets off to another host is stopped,
    /// then asked; allowed, a GET is loaded, anything else is the agent's to
    /// do again. `Err` is what the agent reads instead of the page.
    fn holding<T>(
        &self,
        call: &Call,
        body: impl FnOnce() -> Result<Result<T, String>, ToolError>,
    ) -> Result<Result<T, String>, ToolError> {
        self.ask(call, Ask::Hold(self.allows()))?;
        let held = self.held(call, body);
        // Held a moment past the call: a page that sends itself elsewhere
        // just after (a handler that awaits first) is stopped too.
        let _ = self.ask(call, Ask::Release(agent_hosts::GUARD_TAIL));
        held
    }

    fn held<T>(
        &self,
        call: &Call,
        body: impl FnOnce() -> Result<Result<T, String>, ToolError>,
    ) -> Result<Result<T, String>, ToolError> {
        let value = match body()? {
            Ok(value) => value,
            Err(said) => return Ok(Err(said)),
        };
        // Stopped, asked, followed — still held, so where it goes from there
        // (a redirect to a third host) is stopped and asked too.
        for _ in 0..3 {
            let Some(stopped) = self.take_stopped(call)? else { return Ok(Ok(value)) };
            let Some(url) = Url::parse(&stopped.address) else {
                return Ok(Err(
                    "The page tried to go to an address that can't be read: it was stopped."
                        .to_owned(),
                ));
            };
            self.allowed(call, &url, "follow the page where its step sent it")?;
            let method = stopped.method.to_uppercase();
            if method != "GET" {
                let host = agent_hosts::host_of(&url).unwrap_or_default();
                return Ok(Err(agent_hosts::repeat_after_allowing(&host, &method)));
            }
            self.ask(call, Ask::Follow(stopped))?;
            std::thread::sleep(SETTLE);
            self.loaded(call, LOAD)?;
        }
        Ok(match self.take_stopped(call)? {
            None => Ok(value),
            Some(_) => {
                Err("The page kept sending itself to other hosts: stopped after three.".to_owned())
            }
        })
    }

    fn take_stopped(&self, call: &Call) -> Result<Option<Stopped>, ToolError> {
        match self.ask(call, Ask::TakeStopped)? {
            Reply::Stopped(stopped) => Ok(stopped),
            _ => Ok(None),
        }
    }

    fn no_element(element: &str) -> ToolError {
        ToolError::refused(format!(
            "No element {element} on the page: take a new browser_snapshot for its refs."
        ))
    }

    /// `browser_wait`: the page looked at until what was asked holds, or the time is over.
    fn wait(&self, call: &Call) -> Result<Answer, ToolError> {
        let given = |name: &str| call.text(name).filter(|it| !it.is_empty()).map(ToOwned::to_owned);
        let (selector, text, url) = (given("selector"), given("text"), given("url"));
        let (load, idle, gone) = (call.flag("load"), call.flag("network_idle"), call.flag("gone"));
        if selector.is_none() && text.is_none() && url.is_none() && !load && !idle {
            return Err(ToolError::arguments(
                "browser_wait needs something to wait for: selector, text, url, load or network_idle.",
            ));
        }
        let timeout = agent::wait_timeout(call.arguments().get("timeout"));
        self.needs_page(call, "wait on the page")?;
        let most = Duration::from_secs_f64(timeout);
        let start = Instant::now();
        if load && !self.loaded(call, most)? {
            return Err(ToolError::refused(format!(
                "The page didn't finish loading within {} s.",
                timeout as i64
            )));
        }
        loop {
            let mut met = true;
            if selector.is_some() || text.is_some() {
                let mut arguments = Map::new();
                arguments.insert("selector".into(), json!(selector.clone().unwrap_or_default()));
                arguments.insert("text".into(), json!(text.clone().unwrap_or_default()));
                let last = match self
                    .object(call, Ask::Run(agent::script(agent::PROBE, &arguments)))
                {
                    Ok(probe) => {
                        if let Some(bad) = probe.get("bad").and_then(Value::as_str) {
                            return Err(ToolError::arguments(format!(
                                "Not a valid CSS selector: {bad}"
                            )));
                        }
                        let is =
                            |name: &str| probe.get(name).and_then(Value::as_bool).unwrap_or(false);
                        (is("selector"), is("text"))
                    }
                    // A page between two loads answers nothing: looked at again.
                    Err(_) => (false, false),
                };
                if selector.is_some() {
                    met &= last.0 != gone;
                }
                if text.is_some() {
                    met &= last.1 != gone;
                }
            }
            if let Some(url) = &url {
                met &= self.page(call)?.is_some_and(|it| it.address.contains(url.as_str()));
            }
            if met {
                break;
            }
            if start.elapsed() >= most || call.cancel().is_cancelled() {
                let state = if gone { "still there" } else { "not found" };
                let mut missing = Vec::new();
                if let Some(selector) = &selector {
                    missing.push(format!("selector “{selector}” {state}"));
                }
                if let Some(text) = &text {
                    missing.push(format!("text “{text}” {state}"));
                }
                if let Some(url) = &url {
                    missing.push(format!("the address doesn't contain “{url}”"));
                }
                return Err(ToolError::refused(format!(
                    "Waited {} s: {}. The page is as browser_snapshot shows it.",
                    timeout as i64,
                    missing.join("; ")
                )));
            }
            std::thread::sleep(Duration::from_millis(200));
        }
        let text = self.snapshot_text(call)?;
        Ok(Answer::text(if idle {
            format!("The network log isn't kept here yet, so idle couldn't be checked.\n\n{text}")
        } else {
            text
        }))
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
        let action = || {
            let missing = matches!(self.ask(call, ask)?, Reply::Value(said) if said == "missing");
            if missing { Err(Self::no_element(text_of(call, "ref"))) } else { Ok(()) }
        };
        self.after(call, action, |()| None)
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
        let kept = matches!(
            self.ask(call, Ask::Page),
            Err(ToolError::Refused(why)) if why == overterm_browser::access::KEPT_REFUSAL
        );
        let gate = self.gate.lock().unwrap_or_else(PoisonError::into_inner).clone();
        let hosts = (self.wishes)().hosts;
        let list = pages_text(&pages, active, |address| match Url::parse(address) {
            Some(url) if gate.allows(&url, &hosts) => address.to_owned(),
            Some(url) => agent_hosts::shown(&url),
            None => address.to_owned(),
        });
        Ok(if kept {
            format!("{}\n{list}", overterm_browser::access::KEPT_TABS_NOTE)
        } else {
            list
        })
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
        if let Some(said) = self.paused(name, call)? {
            return Ok(Answer::text(said));
        }
        match name {
            "browser_snapshot" => self.snapshot(call),
            "browser_wait" => self.wait(call),
            "browser_tabs" => Ok(Answer::text(self.pages(call)?)),
            "browser_cookies" => self.cookies(call),
            "browser_console" => self.console(call),
            "browser_network" => self.network(call),
            "browser_network_request" => self.network_request(call),
            "browser_screenshot" => self.screenshot(call),
            "browser_storage" => self.storage(call),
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
        if let Some(said) = self.paused(name, call)? {
            return Ok(Answer::text(said));
        }
        match name {
            "browser_evaluate" => self.evaluate(call),
            "browser_navigate" => {
                let typed = call.needs_text("url")?;
                let engine = (self.wishes)().engine;
                let url = url_from_typed(typed, engine)
                    .ok_or_else(|| ToolError::arguments(format!("Not a URL: {typed}")))?;
                self.allowed(call, &url, "open a page")?;
                let went = self.holding(call, || {
                    self.ask(call, Ask::Load(url.as_str().to_owned()))?;
                    std::thread::sleep(SETTLE);
                    if !self.loaded(call, LOAD)? {
                        return Err(ToolError::refused(format!(
                            "The page didn't load within {} s.",
                            LOAD.as_secs()
                        )));
                    }
                    Ok(Ok(()))
                })?;
                if let Err(said) = went {
                    return Ok(Answer::text(said));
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
            "browser_scroll" => {
                let checked =
                    agent::scroll_arguments(call.arguments()).map_err(ToolError::arguments)?;
                self.needs_page(call, "scroll the page")?;
                let scroll = || {
                    let place =
                        self.object(call, Ask::Run(agent::script(agent::SCROLL, &checked)))?;
                    if place.get("missing") == Some(&Value::Bool(true)) {
                        return Err(Self::no_element(text_of(call, "ref")));
                    }
                    let number =
                        |name: &str| place.get(name).and_then(Value::as_f64).unwrap_or(0.0);
                    Ok(agent::ScrollPlace {
                        x: number("x"),
                        y: number("y"),
                        max_x: number("maxX"),
                        max_y: number("maxY"),
                    })
                };
                self.after(call, scroll, |place| Some(place.described()))
            }
            "browser_press" => {
                let typed = call.needs_text("key")?;
                let key = agent::key(typed).ok_or_else(|| {
                    ToolError::arguments(format!(
                        "Not a key: “{typed}”. Give one key as KeyboardEvent.key names it — Enter, Escape, Tab, ArrowDown, a — with + for modifiers (Control+a)."
                    ))
                })?;
                let element = call.text("ref").unwrap_or_default();
                self.needs_page(call, "press a key in the page")?;
                let mut arguments = key.arguments();
                arguments.insert("ref".into(), json!(element));
                let press = || {
                    let said =
                        self.object(call, Ask::Run(agent::script(agent::PRESS_KEY, &arguments)))?;
                    if said.get("missing") == Some(&Value::Bool(true)) {
                        return Err(Self::no_element(element));
                    }
                    let did = said.get("did").and_then(Value::as_str).unwrap_or_default();
                    Ok(if did.is_empty() { String::new() } else { format!(" ({did})") })
                };
                self.after(call, press, |did| Some(format!("Pressed {typed}{did}.")))
            }
            "browser_select" => {
                let element = call.needs_text("ref")?.to_owned();
                let values = select_values(call);
                if values.is_empty() {
                    return Err(ToolError::arguments(
                        "browser_select needs “values”: the options' values or labels.",
                    ));
                }
                self.needs_page(call, "choose an option on the page")?;
                let mut arguments = Map::new();
                arguments.insert("ref".into(), json!(element));
                arguments.insert("values".into(), json!(values));
                let choose = || {
                    let said =
                        self.object(call, Ask::Run(agent::script(agent::SELECT, &arguments)))?;
                    select_refusal(&element, &said)?;
                    let chosen: Vec<String> = said
                        .get("chosen")
                        .and_then(Value::as_array)
                        .map(|it| {
                            it.iter()
                                .filter_map(Value::as_str)
                                .map(|it| format!("“{it}”"))
                                .collect()
                        })
                        .unwrap_or_default();
                    Ok(chosen)
                };
                self.after(call, choose, |chosen| Some(format!("Chose {}.", chosen.join(", "))))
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
                let opened = self.holding(call, || {
                    self.ask(call, Ask::Open(url.as_ref().map(|it| it.as_str().to_owned())))?;
                    if url.is_some() {
                        std::thread::sleep(SETTLE);
                        self.loaded(call, LOAD)?;
                    }
                    Ok(Ok(()))
                })?;
                if let Err(said) = opened {
                    return Ok(Answer::text(said));
                }
                if url.is_none() {
                    return Ok(Answer::text(self.pages(call)?));
                }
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

/// `browser_select`'s values: the list, or the one.
fn select_values(call: &Call) -> Vec<String> {
    match call.arguments().get("values").and_then(Value::as_array) {
        Some(all) => all.iter().filter_map(Value::as_str).map(ToOwned::to_owned).collect(),
        None => call.text("value").map(|it| vec![it.to_owned()]).unwrap_or_default(),
    }
}

/// Why the select script chose nothing, as Swift's `select` says it.
fn select_refusal(element: &str, said: &Map<String, Value>) -> Result<(), ToolError> {
    let is = |name: &str| said.get(name) == Some(&Value::Bool(true));
    if is("missing") {
        return Err(Tools::no_element(element));
    }
    if let Some(role) = said.get("notSelect").and_then(Value::as_str) {
        return Err(ToolError::refused(format!(
            "{element} is a {role}, not a <select>: click it to open it, then click the option."
        )));
    }
    if is("disabled") {
        return Err(ToolError::refused(format!("{element} is disabled.")));
    }
    if is("single") {
        return Err(ToolError::refused(format!("{element} takes one option, not several.")));
    }
    if let Some(unknown) = said.get("unknown").and_then(Value::as_array) {
        let quoted = |it: &Value| it.as_str().map(|it| format!("“{it}”"));
        let unknown: Vec<String> = unknown.iter().filter_map(quoted).collect();
        let options: Vec<String> = said
            .get("options")
            .and_then(Value::as_array)
            .map(|it| it.iter().filter_map(quoted).collect())
            .unwrap_or_default();
        return Err(ToolError::refused(format!(
            "No option {} in {element} (or it is disabled). Its options: {}.",
            unknown.join(", "),
            options.join(", ")
        )));
    }
    Ok(())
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
