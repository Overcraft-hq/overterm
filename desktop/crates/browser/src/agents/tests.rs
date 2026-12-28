//! The tools over pages of the test's own: what each asks of the browser,
//! what it asks the person, and what the agent reads.

use std::sync::{Arc, Mutex};

use overterm_bridge::{Call, Reply as Person, ToolError, Trial};
use overterm_browser::links::SearchEngine;
use serde_json::json;

use super::*;

#[derive(Default)]
struct Pages {
    list: Vec<PageNow>,
    active: Option<usize>,
    asked: Vec<Ask>,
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
    PageNow { title, address: address.to_owned(), is_loading: false }
}

impl Browse for Fake {
    fn ask(&self, _: &Call, ask: Ask) -> Result<Reply, ToolError> {
        let mut pages = self.0.lock().unwrap();
        if !matches!(ask, Ask::Page | Ask::Pages) {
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
            Ask::Run(script) if script.contains("const selector = 'a[href]") => {
                let page = current.unwrap_or_default();
                let elements = [
                    json!({"ref": "e1", "role": "button", "name": "Save", "value": "", "states": []}),
                ];
                Reply::Value(
                    json!({"title": page.title, "url": page.address, "text": "Hello", "elements": elements})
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

fn hosts() -> Vec<String> {
    agent_hosts::DEFAULTS.iter().map(|it| (*it).to_owned()).collect()
}

/// The tools, over `fake`, with a person who answers `answers`.
fn trial(
    fake: &Fake,
    answers: impl Fn(&overterm_bridge::Request) -> Person + Send + Sync + 'static,
) -> Trial {
    let wishes = || AgentWishes { is_on: true, hosts: hosts(), engine: SearchEngine::DuckDuckGo };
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
    assert_eq!(fake.asked()[0], Ask::Load("http://localhost:3000/shop".into()));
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
