//! The scenarios (`overterm-e2e`) in a real window: the app started as it
//! always is, its windows on a screen (on Linux, a virtual one), a scenario
//! driving it from a thread of its own through the app's own paths — never the
//! system's input. Built only with the `e2e` feature, never in what ships.
//!
//! `OVERTERM_E2E_ONE=<area::name>` asks for one: before the app starts, its
//! [`Scenario::given`](overterm_e2e::Scenario::given) makes the isolated run's
//! folder and starts its fakes in this process; the app is then started in
//! that folder, handed what it hands, and opens its first window by its own
//! start (`open`). The scenario runs once that window is there, says its
//! checks (`E2E PASS …`, `E2E DONE <failures>`) and quits the app. A fresh
//! process a scenario: `tests/window.rs` starts this program once for each.
//!
//! What the system would ask in a dialog of its own is asked in the window
//! instead (`set_prompt_builder`), so a scenario reads it and answers it
//! (`prompt.<label>`) as the test window's.

use std::io::Write as _;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use futures::StreamExt as _;
use futures::channel::mpsc::{UnboundedSender, unbounded};
use gpui::{
    AnyWindowHandle, App, Context, EventEmitter, FocusHandle, Focusable, Global, IntoElement,
    Keystroke, PromptButton, PromptLevel, PromptResponse, Render, Window, WindowHandle, div,
    prelude::*,
};
use overterm_ask::Pressed;
use overterm_e2e::{Drive, Given, Node, Scenario, View, areas, runner};
use overterm_platform::Platform;
use overterm_window::Workspace;

/// What asks for one scenario.
pub const ASKED: &str = "OVERTERM_E2E_ONE";

/// The empty folder its isolated run is in, made by whoever started this
/// program and removed by them once it has gone: the app writes its last
/// files as it quits, after the scenario.
pub const ROOT: &str = "OVERTERM_E2E_ROOT";

/// How long the app may take over one thing a scenario asks of it.
const ANSWERS_WITHIN: Duration = Duration::from_secs(60);

/// How long the window may take to settle after something is done to it.
const CATCHES_UP_WITHIN: Duration = Duration::from_secs(2);

/// How long the first window may take to come.
const OPENS_WITHIN: Duration = Duration::from_secs(60);

/// The scenario asked for, its ground made: before anything of the app.
pub struct Asked {
    scenario: Scenario,
    given: Given,
}

// It goes to the scenario's thread, its fakes with it.
const _: fn() = || {
    fn sent<T: Send>() {}
    sent::<Asked>();
};

impl Asked {
    /// The run the app is to be: in the scenario's folder, handed its fakes.
    pub fn platform(&self, app: overterm_platform::App) -> std::io::Result<Platform> {
        Platform::isolated_handed(app, self.given.root(), &self.given.handed())
    }
}

/// The scenario `OVERTERM_E2E_ONE` names, with what it needs set up; None when
/// none is asked. A name that is no scenario, or a ground that can't be made,
/// is said as the scenario's failure and ends the program.
pub fn asked() -> Option<Asked> {
    let name = std::env::var(ASKED).ok()?;
    let fail = |why: String| -> ! {
        println!("E2E FAIL {name}: what it needs is set up — {why}");
        println!("E2E DONE 1");
        std::process::exit(1);
    };
    let all = areas::all();
    let Some(scenario) = all.into_iter().find(|it| it.full_name() == name) else {
        fail("no scenario has that name".to_owned())
    };
    let given = match std::env::var_os(ROOT) {
        Some(root) => Given::lent(std::path::Path::new(&root)),
        // Started by hand: a folder of its own, which stays (it is said).
        None => tempfile::Builder::new()
            .prefix("ot-e2e-")
            .tempdir()
            .map_err(|error| error.to_string())
            .and_then(|it| {
                let root = it.keep();
                eprintln!("overterm: the scenario's run is in {}", root.display());
                Given::lent(&root)
            }),
    };
    match given.and_then(|given| runner::prepare(&scenario, given)) {
        Ok(given) => Some(Asked { scenario, given }),
        Err(why) => fail(why),
    }
}

/// Once the app's first window is there, runs the scenario on a thread of its
/// own, then quits.
pub fn start(asked: Asked, platform: Platform, cx: &mut App) {
    cx.set_prompt_builder(prompt);
    cx.set_global(Prompts::default());
    let (jobs, mut todo) = unbounded::<Job>();
    cx.spawn(async move |cx| {
        while let Some(job) = todo.next().await {
            cx.update(job);
        }
    })
    .detach();
    std::thread::spawn(move || {
        let Asked { scenario, given } = asked;
        let mut drive = Real { jobs: jobs.clone(), platform, front: None, known: Vec::new() };
        let opened = drive.wait_for_a_window();
        let report = opened.map(|()| {
            let mut out = std::io::stdout();
            runner::run_one(&scenario, &given, &mut drive, &mut out)
        });
        drop(drive);
        finish(&jobs, &scenario, report);
    });
}

/// Says how it went, and quits the app.
fn finish(jobs: &UnboundedSender<Job>, scenario: &Scenario, failures: Result<usize, String>) {
    let failures = failures.unwrap_or_else(|why| {
        println!("E2E FAIL {}: its window opens — {why}", scenario.full_name());
        1
    });
    println!("E2E DONE {failures}");
    let _ = std::io::stdout().flush();
    let _ = jobs.unbounded_send(Box::new(|cx: &mut App| cx.quit()));
}

/// Something for the app's thread to do.
type Job = Box<dyn FnOnce(&mut App) + Send>;

/// The app, as a scenario on its own thread drives it: everything asked on
/// the app's thread, and waited for.
struct Real {
    jobs: UnboundedSender<Job>,
    platform: Platform,
    /// The window things are done in: the one in front.
    front: Option<WindowHandle<Workspace>>,
    /// The windows there were at the last look.
    known: Vec<WindowHandle<Workspace>>,
}

impl Real {
    /// `does` on the app's thread, its answer back here.
    fn ask<R: Send + 'static>(
        &self,
        does: impl FnOnce(&mut App) -> R + Send + 'static,
    ) -> Result<R, String> {
        let (answer, answered) = mpsc::channel();
        let job: Job = Box::new(move |cx| {
            let _ = answer.send(does(cx));
        });
        self.jobs.unbounded_send(job).map_err(|_| "the app has quit".to_owned())?;
        answered.recv_timeout(ANSWERS_WITHIN).map_err(|_| "the app didn't answer".to_owned())
    }

    fn wait_for_a_window(&mut self) -> Result<(), String> {
        let deadline = Instant::now() + OPENS_WITHIN;
        while Instant::now() < deadline {
            self.follow_front()?;
            if self.front.is_some() {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        Err("no window came".to_owned())
    }

    /// The front one: a window that came, as the system puts a new window in
    /// front; else the one the system says is active; else, when it went, the
    /// last.
    fn follow_front(&mut self) -> Result<(), String> {
        let (windows, active) = self.ask(|cx| {
            let windows = overterm_window::windows(cx);
            let active = cx.active_window();
            let active = active
                .and_then(|it| windows.iter().copied().find(|w| AnyWindowHandle::from(*w) == it));
            (windows, active)
        })?;
        let came = windows.iter().copied().rfind(|it| !self.known.contains(it));
        let gone = self.front.is_none_or(|it| !windows.contains(&it));
        let front = came.or(active).or_else(|| gone.then(|| windows.last().copied()).flatten());
        if let Some(front) = front {
            self.front = Some(front);
        } else if gone {
            self.front = None;
        }
        self.known = windows;
        Ok(())
    }

    /// `does` on the window in front.
    fn on_front<R: Send + 'static>(
        &mut self,
        does: impl FnOnce(&mut Workspace, &mut Window, &mut Context<Workspace>) -> R + Send + 'static,
    ) -> Result<R, String> {
        self.follow_front()?;
        let front = self.front.ok_or("no window")?;
        let done = self.ask(move |cx| front.update(cx, does).map_err(|_| "no window".to_owned()));
        done.and_then(|it| it)
    }

    /// One key to the window in front, as typed; not waited for.
    fn keystroke(&mut self, keystroke: &str) -> Result<(), String> {
        self.follow_front()?;
        let front = AnyWindowHandle::from(self.front.ok_or("no window")?);
        let keystroke = keystroke.to_owned();
        // Not inside the window's own update: what the key does may update it.
        let done = self.ask(move |cx| {
            let os = cx.platform_info().os;
            let keystroke =
                Keystroke::parse_with_os(&keystroke, os).map_err(|it| it.to_string())?;
            cx.update_window(front, |_, window, cx| window.dispatch_keystroke(keystroke, cx))
                .map(|_| ())
                .map_err(|_| "no window".to_owned())
        });
        done.and_then(|it| it)
    }

    /// The app has done what it was handed so far, and drawn it: as the test
    /// window's `run_until_parked`, by the window read again until it stays the
    /// same a while (what was asked can go through a task, a frame, a timer).
    fn caught_up(&mut self) {
        let deadline = Instant::now() + CATCHES_UP_WITHIN;
        let mut last = None;
        let mut same = 0;
        while Instant::now() < deadline {
            let _ = self.ask(|cx| cx.refresh_windows());
            std::thread::sleep(Duration::from_millis(20));
            let now = self.view().to_string();
            same = if last.as_ref() == Some(&now) { same + 1 } else { 0 };
            if same >= 2 {
                return;
            }
            last = Some(now);
        }
    }
}

impl Drive for Real {
    fn view(&mut self) -> View {
        if self.follow_front().is_err() {
            return View::default();
        }
        let (front, known) = (self.front, self.known.clone());
        let read = self.ask(move |cx| {
            let mut windows: Vec<_> =
                known.iter().copied().filter(|it| Some(*it) == front).collect();
            windows.extend(known.iter().copied().filter(|it| Some(*it) != front));
            let mut roots = Vec::new();
            for (at, handle) in windows.into_iter().enumerate() {
                let read = handle.update(cx, |it, window, cx| it.describe(window, cx));
                let Ok(mut view) = read else { continue };
                for root in &mut view.roots {
                    root.id = format!("window.{at}");
                    if at == 0 {
                        root.states.push("front".into());
                    }
                }
                roots.extend(view.roots);
            }
            // What an agent asks, over its pane in the tab in front: as the test window's.
            for (words, answers) in front.map(|it| cards(it, cx)).unwrap_or_default() {
                let mut card = Node::new("card").id("card").text(&words);
                for (at, answer) in answers.iter().enumerate() {
                    card = card.child(Node::new("button").id(&format!("card.{at}")).text(answer));
                }
                if let Some(first) = roots.first_mut() {
                    first.children.push(card);
                }
            }
            if let Some(prompt) = cx.global::<Prompts>().node(cx)
                && let Some(first) = roots.first_mut()
            {
                first.children.push(prompt);
            }
            roots
        });
        View { roots: read.unwrap_or_default() }
    }

    fn perform(&mut self, command: &str) -> Result<(), String> {
        let command = command.to_owned();
        let done = self.on_front(move |it, window, cx| it.perform_command(&command, window, cx));
        self.caught_up();
        done.and_then(|it| it)
    }

    fn press(&mut self, id: &str) -> Result<(), String> {
        if let Some(answer) = id.strip_prefix("prompt.") {
            let answer = answer.to_owned();
            let done = self.ask(move |cx| Prompts::answer(&answer, cx));
            self.caught_up();
            return done.and_then(|it| it);
        }
        if let Some(at) = id.strip_prefix("card.") {
            let at: usize = at.parse().map_err(|_| format!("nothing is {id}"))?;
            let front = self.front.ok_or("no window")?;
            // A card's yes takes a press only once it has been drawn whole, as a
            // person's click would; the view has the card as soon as it is asked.
            let deadline = Instant::now() + ANSWERS_WITHIN;
            loop {
                let pressed = self.ask(move |cx| press_card(front, at, cx)).and_then(|it| it);
                match pressed {
                    Ok(Pressed::NotYet) if Instant::now() < deadline => self.caught_up(),
                    Ok(Pressed::NotYet) => return Err(format!("{id} never could be pressed")),
                    Ok(Pressed::Missing) => return Err(format!("nothing is {id}")),
                    Ok(Pressed::Taken) => break,
                    Err(why) => return Err(why),
                }
            }
            self.caught_up();
            return Ok(());
        }
        let id = id.to_owned();
        let done = self.on_front(move |it, window, cx| it.press_node(&id, window, cx));
        self.caught_up();
        done.and_then(|it| it)
    }

    fn type_text(&mut self, text: &str) {
        for (at, piece) in text.split('\r').enumerate() {
            if at > 0 {
                let _ = self.keystroke("enter");
            }
            for character in piece.chars() {
                let name = match character {
                    ' ' => "space".to_owned(),
                    '\t' => "tab".to_owned(),
                    other => other.to_string(),
                };
                let _ = self.keystroke(&name);
            }
        }
        self.caught_up();
    }

    fn key(&mut self, keystroke: &str) -> Result<(), String> {
        let done = self.keystroke(keystroke);
        self.caught_up();
        done
    }

    fn settle(&mut self, most: Duration) {
        // The app runs on its own meanwhile, by the real clock.
        std::thread::sleep(most.min(Duration::from_millis(30)));
        let _ = self.ask(|cx| cx.refresh_windows());
    }

    fn platform(&self) -> &Platform {
        &self.platform
    }

    fn open_link(&mut self, link: &str) -> Result<(), String> {
        let link = link.to_owned();
        let done = self.ask(move |cx| {
            let editing =
                cx.try_global::<EditingHere>().ok_or_else(|| "no app".to_owned())?.0.clone();
            crate::links::open(&link, &editing, cx);
            Ok(())
        });
        self.caught_up();
        done.and_then(|it| it)
    }

    fn screen(&mut self) -> Option<String> {
        let read =
            self.on_front(|it, _, cx| it.front_terminal().map(|terminal| terminal.read(cx).text()));
        read.ok().flatten()
    }
}

/// The app's part of every window, for a link a scenario hands it: set by the app as it starts.
pub struct EditingHere(pub crate::editing::Editing);

impl Global for EditingHere {}

/// The agents of the app, for what they ask over a pane: set by the app as it makes them.
pub struct AgentsHere(pub gpui::Entity<crate::agents::Agents>);

impl Global for AgentsHere {}

/// The panes of the tab in front of `window`.
fn front_panes(window: WindowHandle<Workspace>, cx: &App) -> Vec<overterm_layout::PaneId> {
    let read = window.read(cx).ok();
    read.and_then(|it| it.tabs().selected().map(|it| it.panes.leaves())).unwrap_or_default()
}

/// The questions over the panes of the tab in front, each with its buttons.
fn cards(window: WindowHandle<Workspace>, cx: &App) -> Vec<(String, Vec<String>)> {
    let Some(agents) = cx.try_global::<AgentsHere>() else { return Vec::new() };
    let agents = agents.0.read(cx);
    front_panes(window, cx).into_iter().filter_map(|pane| agents.asked_over(pane, cx)).collect()
}

/// The button at `at` of the question over a pane of the tab in front.
fn press_card(window: WindowHandle<Workspace>, at: usize, cx: &mut App) -> Result<Pressed, String> {
    let agents = cx.try_global::<AgentsHere>().ok_or("no agents")?.0.clone();
    let panes = front_panes(window, cx);
    let asked = panes.into_iter().find(|it| agents.read(cx).asked_over(*it, cx).is_some());
    let card = asked.and_then(|pane| agents.read(cx).card_over(pane)).ok_or("nothing is asked")?;
    Ok(card.update(cx, |it, cx| it.press_at(at, cx)))
}

/// What the app asks as the system would, asked in the window: the last one
/// asked, until it is answered.
#[derive(Default)]
struct Prompts {
    asking: Vec<gpui::Entity<Prompt>>,
}

impl Global for Prompts {}

impl Prompts {
    fn node(&self, cx: &App) -> Option<Node> {
        let prompt = self.asking.last()?.read(cx);
        let mut node =
            Node::new("prompt").id("prompt").text(&format!("{}\n{}", prompt.asks, prompt.says));
        for answer in &prompt.answers {
            node = node.child(Node::new("button").id(&format!("prompt.{answer}")).text(answer));
        }
        Some(node)
    }

    fn answer(answer: &str, cx: &mut App) -> Result<(), String> {
        let prompt = cx.global::<Prompts>().asking.last().cloned().ok_or("nothing is asked")?;
        let at = prompt.read(cx).answers.iter().position(|it| it == answer);
        let at = at.ok_or_else(|| format!("no answer is {answer}"))?;
        cx.global_mut::<Prompts>().asking.pop();
        prompt.update(cx, |_, cx| cx.emit(PromptResponse(at)));
        Ok(())
    }
}

struct Prompt {
    asks: String,
    says: String,
    answers: Vec<String>,
    focus: FocusHandle,
}

impl EventEmitter<PromptResponse> for Prompt {}

impl Focusable for Prompt {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Render for Prompt {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div().track_focus(&self.focus).child(format!("{}\n{}", self.asks, self.says))
    }
}

fn prompt(
    _: PromptLevel,
    asks: &str,
    says: Option<&str>,
    answers: &[PromptButton],
    handle: gpui::PromptHandle,
    window: &mut Window,
    cx: &mut App,
) -> gpui::RenderablePromptHandle {
    let answers = answers.iter().map(|it| it.label().to_string()).collect();
    let prompt = cx.new(|cx| Prompt {
        asks: asks.to_owned(),
        says: says.unwrap_or_default().to_owned(),
        answers,
        focus: cx.focus_handle(),
    });
    cx.global_mut::<Prompts>().asking.push(prompt.clone());
    handle.with_view(prompt, window, cx)
}
