//! The tools over pages of the test's own: what each asks of the browser,
//! what it asks the person, and what the agent reads.

use std::sync::{Arc, Mutex};

use overterm_bridge::{Call, Reply as Person, ToolError, Trial};
use overterm_browser::links::SearchEngine;
use serde_json::{Value, json};

use super::*;
use crate::agents::NetworkReading;
use overterm_browser::actions::Outcome;

#[derive(Default)]
struct Pages {
    list: Vec<PageNow>,
    active: Option<usize>,
    asked: Vec<Ask>,
    /// How many calls hold the guard.
    holds: i32,
    /// Where pressing e2 sends the page, then where each followed page
    /// sends it next: stopped while held.
    sends: Vec<(String, String)>,
    stopped: Option<Stopped>,
    /// The page's text, as its snapshot reads it.
    text: String,
    cookies: Vec<overterm_webview::Cookie>,
    dialog: Option<overterm_webview::Dialog>,
    console: String,
    network: Option<NetworkReading>,
    /// The person holds the tab's browser.
    taken_over: bool,
    /// The Agent tab's rows: what, and how it ended.
    rows: Vec<(String, Outcome)>,
    calls: i32,
}

impl Pages {
    /// The page sends itself on: stopped where held, else gone there.
    fn send(&mut self) {
        if self.sends.is_empty() {
            return;
        }
        let (address, method) = self.sends.remove(0);
        if self.holds > 0 {
            self.stopped = Some(Stopped { address, method, page: 0 });
        } else if let Some(at) = self.active {
            self.list[at] = titled(&address);
        }
    }
}

/// A browser in memory: a load lands at once, a page is titled by its path.
#[derive(Default, Clone)]
struct Fake(Arc<Mutex<Pages>>);

impl Fake {
    fn asked(&self) -> Vec<Ask> {
        self.0.lock().unwrap().asked.clone()
    }
}

fn titled(address: &str) -> PageNow {
    let title = address.rsplit('/').find(|it| !it.is_empty()).unwrap_or_default().to_owned();
    PageNow { title, address: address.to_owned(), is_loading: false, ask_first: false }
}

impl Browse for Fake {
    fn ask(&self, _: &Call, ask: Ask) -> Result<Reply, ToolError> {
        let mut pages = self.0.lock().unwrap();
        let quiet = matches!(
            ask,
            Ask::Page
                | Ask::Pages
                | Ask::TakeStopped
                | Ask::Dialog
                | Ask::Cookies
                | Ask::Begin(_)
                | Ask::End { .. }
        );
        if !quiet {
            pages.asked.push(ask.clone());
        }
        let current = pages.active.and_then(|at| pages.list.get(at)).cloned();
        Ok(match ask {
            Ask::Page => Reply::Page(current),
            Ask::Pages => Reply::Pages(pages.list.clone(), pages.active),
            Ask::Load(address) => {
                match pages.active {
                    Some(at) => pages.list[at] = titled(&address),
                    None => {
                        pages.list.push(titled(&address));
                        pages.active = Some(0);
                    }
                }
                Reply::Done
            }
            Ask::Open(address) => {
                let at = pages.active.map_or(0, |it| it + 1);
                pages.list.insert(at, address.as_deref().map(titled).unwrap_or_default());
                pages.active = Some(at);
                Reply::Done
            }
            Ask::Select(at) => {
                pages.active = Some(at);
                Reply::Done
            }
            Ask::Close(at) => {
                pages.list.remove(at);
                pages.active = (!pages.list.is_empty()).then_some(0);
                Reply::Done
            }
            Ask::Back | Ask::Reload => Reply::Done,
            Ask::Access(open) => {
                if let Some(at) = pages.active {
                    pages.list[at].ask_first = false;
                }
                let _ = open;
                Reply::Done
            }
            Ask::Hold(allows) => {
                // What the guard allows is the gate's: this machine, not elsewhere.
                assert!((allows.0)("http://localhost:3000/"));
                assert!(!(allows.0)("https://unasked.test/"));
                pages.holds += 1;
                Reply::Done
            }
            Ask::Release(after) => {
                assert_eq!(after, agent_hosts::GUARD_TAIL);
                pages.holds -= 1;
                Reply::Done
            }
            Ask::TakeStopped => Reply::Stopped(pages.stopped.take()),
            Ask::Cookies => Reply::Cookies(pages.cookies.clone()),
            Ask::Begin(asker) => {
                assert!(!asker.is_empty());
                if pages.taken_over {
                    return Err(ToolError::refused(overterm_browser::driving::TAKEN_OVER_REFUSAL));
                }
                pages.calls += 1;
                Reply::Done
            }
            Ask::End { began, action, outcome, .. } => {
                pages.calls -= i32::from(began);
                pages.rows.push((action, outcome));
                Reply::Done
            }
            Ask::Run(script) if script.contains("data-overterm-agent-ring") && script.contains("const ref = \"e9\"") => {
                Reply::Value(json!({"missing": true}).to_string())
            }
            Ask::Run(script) if script.contains("data-overterm-agent-ring") => {
                let secret = script.contains("const ref = \"e5\"");
                let ring = script.contains("const ring = true;");
                Reply::Value(json!({"name": if secret { "Password" } else { "Save" }, "secret": secret, "ringed": ring}).to_string())
            }
            Ask::Console(only_errors, _) => Reply::Value(if only_errors {
                pages
                    .console
                    .lines()
                    .filter(|it| it.starts_with("[error]"))
                    .collect::<Vec<_>>()
                    .join("\n")
            } else {
                pages.console.clone()
            }),
            Ask::Mask(script) if script.contains("const state = { nodes") => Reply::Value(
                json!({
                    "vw": 20, "vh": 15, "sx": 0, "sy": 0, "unread": 1,
                    "fields": [
                        {"r": [1, 1, 5, 4], "type": "password", "ac": "", "name": "", "id": "", "label": "", "value": null},
                        {"r": [8, 1, 5, 4], "type": "text", "ac": "", "name": "q", "id": "", "label": "Search", "value": "shoes"},
                    ],
                    "texts": [{"k": 0, "t": "key ghp_abcdefghijklmnopqrstuvwxyz0123456789"}],
                })
                .to_string(),
            ),
            Ask::Mask(script) if script.starts_with("const ranges = [[0,4,44]];") => {
                Reply::Value(json!([[[10, 10, 3, 2]]]).to_string())
            }
            Ask::Mask(script) if script.contains("innerWidth, window.innerHeight, window.scrollX") => {
                Reply::Value(json!([20, 15, 0, 0]).to_string())
            }
            Ask::Mask(script) => panic!("an unknown mask script: {script}"),
            Ask::Picture => {
                let white = image::RgbaImage::from_pixel(40, 30, image::Rgba([255, 255, 255, 255]));
                let mut png = std::io::Cursor::new(Vec::new());
                white.write_to(&mut png, image::ImageFormat::Png).unwrap();
                Reply::Picture(png.into_inner())
            }
            Ask::Network(Some(at)) if at > 0 => Reply::Network(None),
            Ask::Network(_) => Reply::Network(pages.network.clone()),
            Ask::Dialog => Reply::Dialog(pages.dialog.clone()),
            Ask::AnswerDialog(..) => {
                if pages.dialog.take().is_none() {
                    return Err(ToolError::refused("No dialog is open on the page."));
                }
                Reply::Done
            }
            Ask::Evaluate(script) => {
                if script.contains("confirm(") {
                    pages.dialog = Some(confirm_dialog());
                    return Err(ToolError::refused(
                        "The page opened a dialog: its script waits on it.",
                    ));
                }
                Reply::Value(match script.as_str() {
                    "document.cookie" => "sid=abcdef123456; theme=dark".to_owned(),
                    "localStorage.token" => "tok-secret-1".to_owned(),
                    _ => "42".to_owned(),
                })
            }
            Ask::Run(script) if script.contains("valueLimit") => {
                let values = script.contains("const values = true;");
                let value = |it: &str| if values { json!(it) } else { Value::Null };
                Reply::Value(
                    json!({
                        "local": {"items": [["theme", value("dark"), 4], ["token", value("tok-secret-1"), 12]], "count": 2},
                        "session": {"items": [], "count": 0},
                    })
                    .to_string(),
                )
            }
            Ask::Run(script) if script.contains("s.removeItem") => Reply::Value("{}".into()),
            Ask::Run(script) if script.contains("const ref = \"e3\"") => {
                pages.dialog = Some(confirm_dialog());
                return Err(ToolError::refused(
                    "The page opened a dialog: its script waits on it.",
                ));
            }
            Ask::Follow(stopped) => {
                if let Some(at) = pages.active {
                    pages.list[at] = titled(&stopped.address);
                }
                pages.send();
                Reply::Done
            }
            Ask::Run(script) if script.contains("const ref = \"e2\"") => {
                pages.send();
                Reply::Value("ok".into())
            }
            Ask::Run(script) if script.contains("const selector = 'a[href]") => {
                let page = current.unwrap_or_default();
                let elements = [
                    json!({"ref": "e1", "role": "button", "name": "Save", "value": "", "states": []}),
                ];
                let text =
                    if pages.text.is_empty() { "Hello".to_owned() } else { pages.text.clone() };
                Reply::Value(
                    json!({"title": page.title, "url": page.address, "text": text, "elements": elements})
                        .to_string(),
                )
            }
            Ask::Run(script) if script.contains("const ref = \"e9\"") => {
                Reply::Value("missing".into())
            }
            Ask::Run(script) if script.contains("pageScroller") => {
                Reply::Value(json!({"x": 0, "y": 1999, "maxX": 0, "maxY": 2000}).to_string())
            }
            Ask::Run(script) if script.contains("const textField") => {
                Reply::Value(json!({"did": "submitted"}).to_string())
            }
            Ask::Run(script) if script.contains("notSelect") && script.contains("\"Huge\"") => {
                Reply::Value(json!({"unknown": ["Huge"], "options": ["S", "M"]}).to_string())
            }
            Ask::Run(script) if script.contains("notSelect") => {
                Reply::Value(json!({"chosen": ["M"]}).to_string())
            }
            Ask::Run(script) if script.contains("const said = text") => {
                let shown = script.contains("const text = \"Ready\"");
                Reply::Value(json!({"selector": false, "text": shown, "url": ""}).to_string())
            }
            Ask::Run(_) => Reply::Value("ok".into()),
        })
    }
}

fn confirm_dialog() -> overterm_webview::Dialog {
    overterm_webview::Dialog {
        kind: overterm_webview::DialogKind::Confirm,
        message: "Delete it?".into(),
        default_text: None,
        host: "localhost".into(),
    }
}

fn hosts() -> Vec<String> {
    agent_hosts::DEFAULTS.iter().map(|it| (*it).to_owned()).collect()
}

/// The tools, over `fake`, with a person who answers `answers`.
fn trial(
    fake: &Fake,
    answers: impl Fn(&overterm_bridge::Request) -> Person + Send + Sync + 'static,
) -> Trial {
    let wishes = || AgentWishes {
        is_on: true,
        hosts: hosts(),
        engine: SearchEngine::DuckDuckGo,
        mask_screenshots: true,
    };
    let feature = feature_over(Arc::new(fake.clone()), Arc::new(wishes));
    Trial::new(vec![feature], answers).unwrap()
}

#[test]
fn an_agent_opens_a_page_on_this_machine_and_reads_it() {
    let fake = Fake::default();
    let asked = Arc::new(Mutex::new(Vec::new()));
    let titles = asked.clone();
    let trial = trial(&fake, move |request| {
        titles.lock().unwrap().push(request.question.title.clone());
        Person::Yes(String::new())
    });
    assert_eq!(
        trial.call("browser_snapshot", json!({})),
        Ok("No page open: browser_navigate opens one.".into())
    );
    let read = trial.call("browser_navigate", json!({"url": "localhost:3000/shop"})).unwrap();
    assert_eq!(
        read,
        "Page: shop\nURL: http://localhost:3000/shop\n\nControls (use the ref):\n- [e1] button “Save”\n\nText:\nHello"
    );
    assert_eq!(fake.asked()[1], Ask::Load("http://localhost:3000/shop".into()));
    // Asked as its tool, never about the host: this machine's is on the list.
    assert_eq!(*asked.lock().unwrap(), ["Let the agent open a page in the browser?"]);

    let clicked = trial.call("browser_click", json!({"ref": "e1"})).unwrap();
    assert!(clicked.starts_with("Page: shop"), "{clicked}");
    let missing = trial.call("browser_click", json!({"ref": "e9"}));
    assert!(missing.as_ref().is_err_and(|it| it.contains("No element e9")), "{missing:?}");
    let typed = trial.call("browser_type", json!({"ref": "e1", "text": "Ada", "submit": true}));
    assert!(typed.is_ok());
    let typing = fake.asked().into_iter().rev().find_map(|it| match it {
        Ask::Run(script) if script.contains("const text = ") => Some(script),
        _ => None,
    });
    let script = typing.expect("the typing script");
    assert!(
        script.contains("const text = \"Ada\";") && script.contains("const submit = true;"),
        "{script}"
    );
}

#[test]
fn another_host_is_asked_once_a_run_and_a_no_opens_nothing() {
    let fake = Fake::default();
    let hosts_asked = Arc::new(Mutex::new(0));
    let count = hosts_asked.clone();
    let trial = trial(&fake, move |request| {
        if request.question.title.contains("example.test") {
            *count.lock().unwrap() += 1;
            return Person::No;
        }
        Person::Yes(String::new())
    });
    let refused = trial.call("browser_navigate", json!({"url": "https://example.test/a?token=x"}));
    assert!(
        refused.as_ref().is_err_and(|it| it.contains("didn't allow example.test")),
        "{refused:?}"
    );
    assert!(fake.asked().is_empty(), "nothing was loaded");
    // Declined this run: refused without asking again.
    let again = trial.call("browser_navigate", json!({"url": "https://example.test/b"}));
    assert!(again.is_err());
    assert_eq!(*hosts_asked.lock().unwrap(), 1);
}

#[test]
fn the_tabs_pages_listed_opened_chosen_and_closed() {
    let fake = Fake::default();
    let trial = trial(&fake, |_| Person::Yes(String::new()));
    assert_eq!(trial.call("browser_tabs", json!({})), Ok("No pages open.".into()));
    trial.call("browser_navigate", json!({"url": "localhost:3000/"})).unwrap();
    assert_eq!(
        trial.call("browser_tab_new", json!({})),
        Ok("  [0] localhost:3000 — http://localhost:3000/\n* [1] (untitled) — about:blank".into())
    );
    let chosen = trial.call("browser_tab_select", json!({"index": 0})).unwrap();
    assert!(chosen.starts_with("Page: localhost:3000"), "{chosen}");
    let none = trial.call("browser_tab_select", json!({"index": -1}));
    assert!(none.is_err());
    assert_eq!(
        trial.call("browser_tab_close", json!({"index": 1})),
        Ok("* [0] localhost:3000 — http://localhost:3000/".into())
    );
}

#[test]
fn an_address_off_the_list_is_listed_without_its_path_query() {
    let pages = [titled("https://example.test/a?token=x"), titled("http://localhost:3000/b")];
    let text = pages_text(&pages, Some(1), |it| match Url::parse(it) {
        Some(url) if url.host().as_deref() == Some("localhost") => it.to_owned(),
        Some(url) => agent_hosts::shown(&url),
        None => it.to_owned(),
    });
    assert_eq!(text, "  [0] a?token=x — https://example.test/a\n* [1] b — http://localhost:3000/b");
}

#[test]
fn only_the_tools_that_are_here_are_given() {
    let names: Vec<_> =
        definitions().into_iter().map(|it| it.name).filter(|it| GIVEN.contains(it)).collect();
    assert_eq!(names.len(), GIVEN.len());
}

#[test]
fn scrolling_pressing_choosing_and_waiting() {
    let fake = Fake::default();
    let trial = trial(&fake, |_| Person::Yes(String::new()));
    let none = trial.call("browser_scroll", json!({"direction": "down"}));
    assert!(none.is_err_and(|it| it.contains("No page open")), "nothing to scroll yet");
    trial.call("browser_navigate", json!({"url": "localhost:3000/"})).unwrap();

    let scrolled = trial.call("browser_scroll", json!({"direction": "down"})).unwrap();
    assert!(
        scrolled.starts_with("Scrolled to y=1999 of 2000 (the bottom).\n\nPage: "),
        "{scrolled}"
    );
    let wrong = trial.call("browser_scroll", json!({"direction": "sideways"}));
    assert_eq!(wrong, Err("browser_scroll's direction is up, down, left or right.".into()));

    let pressed = trial.call("browser_press", json!({"key": "Enter", "ref": "e1"})).unwrap();
    assert!(pressed.starts_with("Pressed Enter (submitted).\n\n"), "{pressed}");
    let not_a_key = trial.call("browser_press", json!({"key": "Hyper+a"}));
    assert!(not_a_key.is_err_and(|it| it.starts_with("Not a key: “Hyper+a”")));

    let chosen = trial.call("browser_select", json!({"ref": "e1", "values": ["M"]})).unwrap();
    assert!(chosen.starts_with("Chose “M”.\n\n"), "{chosen}");
    let unknown = trial.call("browser_select", json!({"ref": "e1", "value": "Huge"}));
    assert_eq!(
        unknown,
        Err("No option “Huge” in e1 (or it is disabled). Its options: “S”, “M”.".into())
    );

    let ready = trial.call("browser_wait", json!({"text": "Ready"})).unwrap();
    assert!(ready.starts_with("Page: "), "{ready}");
    let never = trial.call("browser_wait", json!({"selector": ".never", "timeout": 0.3}));
    assert_eq!(
        never,
        Err("Waited 0 s: selector “.never” not found. The page is as browser_snapshot shows it."
            .into())
    );
    let nothing = trial.call("browser_wait", json!({}));
    assert!(nothing.is_err_and(|it| it.contains("needs something to wait for")));
}

/// The fake's pages, sending the page on as `sends` says when e2 is pressed.
fn sending(fake: &Fake, sends: &[(&str, &str)]) {
    let mut pages = fake.0.lock().unwrap();
    pages.sends = sends.iter().map(|(a, m)| ((*a).to_owned(), (*m).to_owned())).collect();
}

fn follows(fake: &Fake) -> Vec<String> {
    let asked = fake.asked().into_iter();
    asked.filter_map(|it| if let Ask::Follow(it) = it { Some(it.address) } else { None }).collect()
}

#[test]
fn a_page_an_agent_sends_to_another_host_is_stopped_then_asked() {
    let fake = Fake::default();
    let titles = Arc::new(Mutex::new(Vec::new()));
    let seen = titles.clone();
    let trial = trial(&fake, move |request| {
        seen.lock().unwrap().push(request.question.title.clone());
        if request.question.title.contains("declined.test") {
            return Person::No;
        }
        Person::Yes(String::new())
    });
    trial.call("browser_navigate", json!({"url": "localhost:3000/"})).unwrap();
    assert_eq!(fake.0.lock().unwrap().holds, 0, "the navigate held and let go");

    // Allowed: the GET it stopped is followed, and the agent reads that page.
    sending(&fake, &[("https://elsewhere.test/a?t=1", "GET")]);
    let read = trial.call("browser_click", json!({"ref": "e2"})).unwrap();
    assert!(read.starts_with("Page: a?t=1\nURL: https://elsewhere.test/a?t=1"), "{read}");
    assert_eq!(follows(&fake), ["https://elsewhere.test/a?t=1"]);
    let asked = titles.lock().unwrap().clone();
    assert!(asked.contains(&"Let the agent's browser use elsewhere.test?".to_owned()), "{asked:?}");
    assert_eq!(fake.0.lock().unwrap().holds, 0);

    // A form's POST: nothing was sent, so the agent does it again.
    sending(&fake, &[("https://posted.test/form", "post")]);
    trial.call("browser_navigate", json!({"url": "localhost:3000/"})).unwrap();
    let posted = trial.call("browser_click", json!({"ref": "e2"})).unwrap();
    assert_eq!(
        posted,
        "The page tried to POST to posted.test, which wasn't allowed yet: it was stopped before anything was sent. The person has allowed posted.test now — do the same again."
    );
    assert_eq!(follows(&fake).len(), 1, "a POST is never followed");

    // Declined: refused, nothing followed, the guard let go all the same.
    sending(&fake, &[("https://declined.test/", "GET")]);
    let refused = trial.call("browser_click", json!({"ref": "e2"}));
    assert!(refused.is_err_and(|it| it.contains("didn't allow declined.test")));
    assert_eq!(follows(&fake).len(), 1);
    assert_eq!(fake.0.lock().unwrap().holds, 0);

    // A page that keeps sending itself on: three followed, then stopped.
    sending(
        &fake,
        &[
            ("http://localhost:3000/1", "GET"),
            ("http://localhost:3000/2", "GET"),
            ("http://localhost:3000/3", "GET"),
            ("http://localhost:3000/4", "GET"),
        ],
    );
    let kept = trial.call("browser_click", json!({"ref": "e2"})).unwrap();
    assert_eq!(kept, "The page kept sending itself to other hosts: stopped after three.");
    assert_eq!(follows(&fake).len(), 4);
}

#[test]
fn a_page_sent_on_between_calls_isnt_held() {
    let fake = Fake::default();
    let trial = trial(&fake, |_| Person::Yes(String::new()));
    trial.call("browser_navigate", json!({"url": "localhost:3000/"})).unwrap();
    let held: Vec<_> = fake
        .asked()
        .into_iter()
        .filter(|it| matches!(it, Ask::Hold(_) | Ask::Release(_)))
        .collect();
    assert_eq!(held.len(), 2, "{held:?}");
    // Only reads: nothing held.
    trial.call("browser_snapshot", json!({})).unwrap();
    trial.call("browser_tabs", json!({})).unwrap();
    let after: Vec<_> = fake
        .asked()
        .into_iter()
        .filter(|it| matches!(it, Ask::Hold(_) | Ask::Release(_)))
        .collect();
    assert_eq!(after.len(), 2);
}

/// The titles of what the person was asked, and a person who says no to
/// what `no` names.
fn asking(
    no: &'static str,
) -> (Arc<Mutex<Vec<String>>>, impl Fn(&overterm_bridge::Request) -> Person + Send + Sync + 'static)
{
    let titles = Arc::new(Mutex::new(Vec::new()));
    let seen = titles.clone();
    let person = move |request: &overterm_bridge::Request| {
        let title = request.question.title.clone();
        seen.lock().unwrap().push(title.clone());
        if !no.is_empty() && title.contains(no) { Person::No } else { Person::Yes(String::new()) }
    };
    (titles, person)
}

#[test]
fn cookies_are_listed_without_their_values_and_never_read() {
    let fake = Fake::default();
    let trial = trial(&fake, |_| Person::Yes(String::new()));
    trial.call("browser_navigate", json!({"url": "localhost:3000/"})).unwrap();
    let cookie = |name: &str, value: &str, domain: &str, http_only| overterm_webview::Cookie {
        name: name.into(),
        value: value.into(),
        domain: domain.into(),
        path: "/".into(),
        secure: false,
        http_only,
        same_site: None,
        expires: None,
    };
    {
        let mut pages = fake.0.lock().unwrap();
        pages.cookies = vec![
            cookie("sid", "abcdef123456", "localhost", true),
            cookie("theme", "darkmode", "localhost", false),
            cookie("other", "elsewhere-value", "else.test", false),
        ];
        pages.text = "Your session is abcdef123456".into();
    }
    assert_eq!(
        trial.call("browser_cookies", json!({})),
        Ok("Cookies sent to http://localhost:3000/: 1, and 1 HttpOnly not listed. Values are never shown.\n- theme — localhost/ · session\nHttpOnly cookies are the server's: no tool reads them.".into())
    );
    let read = trial.call("browser_snapshot", json!({})).unwrap();
    assert!(read.ends_with("Your session is ••••••"), "{read}");
}

#[test]
fn stored_values_are_asked_once_and_every_write_each_time() {
    let fake = Fake::default();
    let (titles, person) = asking("remove");
    let trial = trial(&fake, person);
    trial.call("browser_navigate", json!({"url": "localhost:3000/"})).unwrap();
    titles.lock().unwrap().clear();

    let keys = trial.call("browser_storage", json!({})).unwrap();
    assert!(keys.starts_with("Storage of http://localhost:3000 — keys only"), "{keys}");
    assert!(titles.lock().unwrap().is_empty(), "keys aren't asked");
    let values = trial.call("browser_storage", json!({"values": true, "kind": "local"})).unwrap();
    assert_eq!(
        values,
        "Storage of http://localhost:3000.\n\nlocalStorage: 2 keys\n- theme (4 characters): dark\n- token (12 characters): ••••••"
    );
    trial.call("browser_storage", json!({"values": true})).unwrap();
    assert_eq!(
        *titles.lock().unwrap(),
        ["Let the agent read this site's stored values?"],
        "asked once"
    );

    let set = trial
        .call("browser_storage_set", json!({"kind": "local", "key": "theme", "value": "light"}));
    assert_eq!(set, Ok("Set “theme” in localStorage on http://localhost:3000.".into()));
    let removed =
        trial.call("browser_storage_set", json!({"kind": "session", "key": "x", "remove": true}));
    assert_eq!(
        removed,
        Err("The person didn't allow changing “x” in sessionStorage on http://localhost:3000: nothing was changed.".into())
    );
    let wrong =
        trial.call("browser_storage_set", json!({"kind": "cookie", "key": "x", "value": "1"}));
    assert!(wrong.is_err_and(|it| it.contains("needs “kind”")));
    let titles = titles.lock().unwrap().clone();
    assert_eq!(
        &titles[1..],
        ["Let the agent change a stored value?", "Let the agent remove a stored key?"]
    );
}

#[test]
fn an_evaluate_is_asked_and_what_it_returns_is_masked() {
    let fake = Fake::default();
    let (titles, person) = asking("");
    let trial = trial(&fake, person);
    trial.call("browser_navigate", json!({"url": "localhost:3000/"})).unwrap();
    fake.0.lock().unwrap().cookies = vec![overterm_webview::Cookie {
        name: "sid".into(),
        value: "abcdef123456".into(),
        domain: "localhost".into(),
        path: "/".into(),
        secure: false,
        http_only: true,
        same_site: None,
        expires: None,
    }];
    titles.lock().unwrap().clear();
    assert_eq!(trial.call("browser_evaluate", json!({"script": "6*7"})), Ok("42".into()));
    assert_eq!(*titles.lock().unwrap(), ["Let the agent run JavaScript in the page?"]);
    // Names cookies: asked as reading the origin's values; a cookie's value never comes back.
    let cookie = trial.call("browser_evaluate", json!({"script": "document.cookie"})).unwrap();
    assert!(
        cookie.starts_with("sid=••••••; theme=dark\n\n(1 cookie or stored value masked"),
        "{cookie}"
    );
    assert!(
        titles
            .lock()
            .unwrap()
            .contains(&"Let the agent read this site's stored values?".to_owned())
    );
    // Allowed for the origin: a stored value shows, unless its key looks secret.
    let token = trial.call("browser_evaluate", json!({"script": "localStorage.token"})).unwrap();
    assert!(token.starts_with("••••••\n\n(1 cookie"), "{token}");
}

#[test]
fn a_dialog_pauses_the_page_and_is_answered() {
    let fake = Fake::default();
    let trial = trial(&fake, |_| Person::Yes(String::new()));
    trial.call("browser_navigate", json!({"url": "localhost:3000/"})).unwrap();
    assert_eq!(
        trial.call("browser_dialog", json!({"accept": true})),
        Ok("No dialog is open on the page.".into())
    );

    // A click that opens one: the agent reads it, not a failure.
    let clicked = trial.call("browser_click", json!({"ref": "e3"})).unwrap();
    assert_eq!(
        clicked,
        "The page (localhost) asks to confirm: “Delete it?”. Answer it with browser_dialog accept: true (OK) or false (Cancel)."
    );
    let paused = trial.call("browser_snapshot", json!({})).unwrap();
    assert!(paused.starts_with("The page is paused on a dialog. The page (localhost)"), "{paused}");
    let said = trial.call("browser_dialog", json!({})).unwrap();
    assert!(said.starts_with("The page (localhost) asks to confirm"), "{said}");
    let answered = trial.call("browser_dialog", json!({"accept": true})).unwrap();
    assert!(answered.starts_with("Answered the confirm with OK.\n\nPage: "), "{answered}");
    assert!(fake.asked().contains(&Ask::AnswerDialog(true, None)));

    // An evaluate that opens one says it too.
    let evaluated =
        trial.call("browser_evaluate", json!({"script": "confirm('Delete it?')"})).unwrap();
    assert!(evaluated.contains("asks to confirm"), "{evaluated}");
}

#[test]
fn the_console_and_the_network_log_and_a_bodys_question() {
    use overterm_browser::network::{Event, Header, Kind, NetworkLog};

    let fake = Fake::default();
    let (titles, person) = asking("");
    let trial = trial(&fake, person);
    assert_eq!(trial.call("browser_console", json!({})), Ok("(nothing logged)".into()));
    assert_eq!(
        trial.call("browser_network", json!({})),
        Ok("No page open: nothing has been requested.".into())
    );
    trial.call("browser_navigate", json!({"url": "localhost:3000/"})).unwrap();
    let mut log = NetworkLog::default();
    log.apply(
        Event::Sent {
            load_id: 1,
            url: "http://localhost:3000/login".into(),
            method: "POST".into(),
            kind: Kind::Fetch,
            main_frame: false,
            headers: vec![
                Header::new("Authorization", "Bearer abc"),
                Header::new("Content-Type", "application/json"),
            ],
            body: Some(br#"{"user":"ada","password":"hunter2"}"#.to_vec()),
            body_size: 35,
            from_cache: false,
            at: 100.0,
        },
        false,
    );
    {
        let mut pages = fake.0.lock().unwrap();
        pages.console = "[log] ready\n[error] boom".into();
        pages.network =
            Some(NetworkReading { log, available: true, address: "http://localhost:3000/".into() });
    }
    assert_eq!(
        trial.call("browser_console", json!({"errors_only": true})),
        Ok("[error] boom".into())
    );
    let list = trial.call("browser_network", json!({})).unwrap();
    assert!(list.ends_with("#1 POST pending fetch pending http://localhost:3000/login"), "{list}");
    let detail = trial.call("browser_network", json!({"id": 1})).unwrap();
    assert!(detail.contains("  Authorization: ••••••"), "{detail}");
    assert!(
        trial
            .call("browser_network", json!({"id": 9}))
            .is_err_and(|it| it.contains("No request #9"))
    );
    assert!(
        trial.call("browser_network", json!({"tab": 3})).is_err_and(|it| it.contains("No tab 3"))
    );

    titles.lock().unwrap().clear();
    let headers_only =
        trial.call("browser_network_request", json!({"id": 1, "body": false})).unwrap();
    assert!(headers_only.contains("Request body: 35 bytes (not included)"), "{headers_only}");
    assert!(titles.lock().unwrap().is_empty(), "headers aren't asked");
    let body = trial.call("browser_network_request", json!({"id": 1})).unwrap();
    assert!(body.contains(r#"{"password":"••••••","user":"ada"}"#), "{body}");
    trial.call("browser_network_request", json!({"id": 1})).unwrap();
    assert_eq!(
        *titles.lock().unwrap(),
        ["Let the agent read request bodies sent to localhost:3000?"],
        "asked once a host"
    );
}

#[test]
fn a_screenshot_has_its_secrets_boxed_out() {
    use base64::Engine as _;

    let fake = Fake::default();
    let trial = trial(&fake, |_| Person::Yes(String::new()));
    assert!(
        trial.call("browser_screenshot", json!({})).is_err_and(|it| it.contains("No page open"))
    );
    trial.call("browser_navigate", json!({"url": "localhost:3000/"})).unwrap();
    let said = trial.answer("browser_screenshot", json!({}));
    let parts = said["result"]["content"].as_array().unwrap();
    assert_eq!(parts[0]["mimeType"], "image/png");
    assert_eq!(
        parts[1]["text"],
        "2 regions hidden; 1 embedded frame from another site could not be read — password and secret fields, token-shaped text and this tab's secret env values; masking may miss some."
    );
    let png = base64::engine::general_purpose::STANDARD
        .decode(parts[0]["data"].as_str().unwrap())
        .unwrap();
    let picture = image::load_from_memory(&png).unwrap().to_rgba8();
    let boxed = |x, y| picture.get_pixel(x, y).0 == overterm_browser::screenshot::BOX;
    // The password field at (1, 1, 5, 4), twice the size and padded.
    assert!(boxed(0, 0) && boxed(13, 11));
    assert!(boxed(15, 0) && !boxed(16, 0) && !boxed(20, 4), "the search field shows");
    // The token's text at (10, 10, 3, 2).
    assert!(boxed(17, 17) && boxed(29, 27));
    assert!(!boxed(39, 29));
}

#[test]
fn each_call_is_a_row_and_a_held_page_refuses_the_next() {
    let fake = Fake::default();
    let trial = trial(&fake, |_| Person::Yes(String::new()));
    trial.call("browser_navigate", json!({"url": "localhost:3000/"})).unwrap();
    trial.call("browser_click", json!({"ref": "e1"})).unwrap();
    trial.call("browser_type", json!({"ref": "e5", "text": "hunter2"})).unwrap();
    let _ = trial.call("browser_click", json!({"ref": "e9"}));
    let rows = fake.0.lock().unwrap().rows.clone();
    assert_eq!(rows[0], ("navigate localhost:3000/".to_owned(), Outcome::Done));
    assert_eq!(rows[1], ("click e1 “Save”".to_owned(), Outcome::Done));
    assert_eq!(rows[2], ("type into e5 “Password”: ‹hidden›".to_owned(), Outcome::Done));
    assert!(
        matches!(&rows[3], (action, Outcome::Failed(why)) if action == "click e9" && why.contains("No element e9")),
        "{rows:?}"
    );
    assert_eq!(fake.0.lock().unwrap().calls, 0, "every call ended");
    let ringed = fake
        .asked()
        .into_iter()
        .filter(|it| matches!(it, Ask::Run(script) if script.contains("const ring = true;")))
        .count();
    assert_eq!(ringed, 3, "a ring over each element clicked or typed into");

    fake.0.lock().unwrap().taken_over = true;
    let held = trial.call("browser_snapshot", json!({}));
    assert_eq!(held, Err(overterm_browser::driving::TAKEN_OVER_REFUSAL.into()));
    assert!(trial.call("browser_tabs", json!({})).is_ok(), "listing still runs");
}

#[test]
fn a_page_that_asks_first_is_allowed_or_locked() {
    let fake = Fake::default();
    let (titles, person) = asking("");
    let trial = trial(&fake, person);
    trial.call("browser_navigate", json!({"url": "localhost:3000/"})).unwrap();
    fake.0.lock().unwrap().list[0].ask_first = true;
    titles.lock().unwrap().clear();
    trial.call("browser_snapshot", json!({})).unwrap();
    assert_eq!(*titles.lock().unwrap(), [overterm_browser::access::ASK_TITLE]);
    assert!(fake.asked().contains(&Ask::Access(true)));
    trial.call("browser_snapshot", json!({})).unwrap();
    assert_eq!(titles.lock().unwrap().len(), 1, "asked once");

    // Locked at the question: refused, the page locked.
    let fake = Fake::default();
    let trial = super::tests::trial(&fake, |request| {
        if request.question.title == overterm_browser::access::ASK_TITLE {
            Person::Choice(0)
        } else {
            Person::Yes(String::new())
        }
    });
    trial.call("browser_navigate", json!({"url": "localhost:3000/"})).unwrap();
    fake.0.lock().unwrap().list[0].ask_first = true;
    let refused = trial.call("browser_snapshot", json!({}));
    assert_eq!(refused, Err(overterm_browser::access::LOCKED_AT_ASK.into()));
    assert!(fake.asked().contains(&Ask::Access(false)));
}
