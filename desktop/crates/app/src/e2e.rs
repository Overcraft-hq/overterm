//! The scenarios (`overterm-e2e`) against the whole app in GPUI's test window:
//! no screen, a fresh isolated run for each, everything through the app's own
//! paths. `OVERTERM_E2E=<words>` picks which (`window::tabs`, `window`, `*`);
//! by default `default`, the areas whose window is this app's
//! (`overterm_e2e::areas::DEFAULT`).

use std::io::Write as _;
use std::path::Path;
use std::time::{Duration, Instant};

use gpui::{
    AnyWindowHandle, Keystroke, Modifiers, TestAppContext, VisualTestContext, WindowHandle,
};
use overterm_e2e::{Drive, Given, Node, System, View, areas, runner};
use overterm_platform::Platform;
use overterm_window::Workspace;

use crate::editing::Editing;
use crate::host::{First, workspace};

/// One scenario's app, with its first window.
pub struct Headless {
    cx: TestAppContext,
    editing: Editing,
    /// The window things are done in: the one in front.
    front: WindowHandle<Workspace>,
    /// The windows there were at the last look.
    known: Vec<WindowHandle<Workspace>>,
    /// The one the system said was active then.
    active: Option<WindowHandle<Workspace>>,
}

impl Headless {
    /// In the folder `given` made, handed what it hands: where its fakes are.
    pub fn open(given: &Given) -> Result<Self, String> {
        let platform = Platform::isolated_handed(crate::APP, given.root(), &given.handed())
            .map_err(|error| error.to_string())?;
        let launch = crate::isolated_on(platform);
        let mut cx = TestAppContext::single();
        // A shell's output comes on threads the test's clock doesn't know.
        cx.executor().allow_parking();
        cx.update(overterm_editor::init);
        let mut editing = cx.update(|cx| Editing::isolated_in(launch, cx));
        // A shell that says its folder (shell integration), where there is one.
        if cfg!(unix) {
            let bash = ["/bin/bash", "/usr/bin/bash"].into_iter().find(|it| Path::new(it).exists());
            editing.launch.shell = Some(bash.unwrap_or("/bin/sh").into());
        }
        // The keys, as the app binds them: ⌥⌘P and the rest go through them.
        cx.update(|cx| crate::bind_keys(&editing.settings, &editing.configuration, cx));
        // What ran, for ⌘K: the run's own history.json, as the app keeps it.
        cx.update(|cx| crate::commands_run(&editing.launch.platform, cx));
        let home =
            editing.launch.platform.folders().path(overterm_platform::Folder::Home).to_owned();
        let first = First::Terminal(Some(home));
        let front = cx.add_window(|window, cx| workspace(&editing, first, window, cx));
        front.update(&mut cx, |_, window, _| window.activate_window()).unwrap();
        cx.run_until_parked();
        Ok(Self { cx, editing, front, known: vec![front], active: None })
    }

    /// Every window of the app, the front one first.
    fn windows(&mut self) -> Vec<WindowHandle<Workspace>> {
        let all = self.cx.update(|cx| overterm_window::windows(cx));
        let front = self.front;
        let mut windows: Vec<_> = all.iter().copied().filter(|it| *it == front).collect();
        windows.extend(all.into_iter().filter(|it| *it != front));
        windows
    }

    /// The front one: a window that came, as the system puts a new window in
    /// front; else the one the system says is; else, when it went, the last.
    fn follow_front(&mut self) {
        let windows = self.cx.update(|cx| overterm_window::windows(cx));
        let came = windows.iter().copied().rfind(|it| !self.known.contains(it));
        let active = self.cx.update(|cx| cx.active_window());
        let active =
            active.and_then(|it| windows.iter().copied().find(|w| AnyWindowHandle::from(*w) == it));
        // The system's word counts when it changes: a window activated.
        let activated = active.filter(|it| Some(*it) != self.active);
        self.active = active;
        let gone = !windows.contains(&self.front);
        let left = || gone.then(|| windows.last().copied()).flatten();
        if let Some(front) = came.or(activated).or_else(left) {
            self.front = front;
        }
        self.known = windows;
    }

    /// A click where the button is drawn: a card takes none before it has been seen for a
    /// moment, and a yes only once all of it was.
    fn press_card(&mut self, at: &str) -> Result<(), String> {
        self.cx.executor().advance_clock(overterm_ask::MOMENT);
        self.cx.run_until_parked();
        let mut inside = VisualTestContext::from_window(self.front.into(), &self.cx);
        let button: &'static str = Box::leak(format!("answer-{at}").into_boxed_str());
        let place = inside.debug_bounds(button).ok_or_else(|| format!("nothing is card.{at}"))?;
        inside.simulate_click(place.center(), Modifiers::none());
        self.cx.run_until_parked();
        Ok(())
    }
}

impl Drop for Headless {
    fn drop(&mut self) {
        self.cx.update(|cx| cx.shutdown());
    }
}

impl Drive for Headless {
    fn view(&mut self) -> View {
        self.follow_front();
        let mut roots = Vec::new();
        for (at, handle) in self.windows().into_iter().enumerate() {
            let read = handle.update(&mut self.cx, |it, window, cx| it.describe(window, cx));
            let Ok(mut view) = read else { continue };
            for root in &mut view.roots {
                root.id = format!("window.{at}");
                if at == 0 {
                    root.states.push("front".into());
                }
            }
            roots.extend(view.roots);
        }
        // What an agent asks, over its pane in the tab in front.
        let agents = self.editing.agents.clone();
        let cards = self.front.read_with(&self.cx, |it, cx| {
            let panes = it.tabs().selected().map(|it| it.panes.leaves()).unwrap_or_default();
            let asked = |pane| agents.read(cx).asked_over(pane, cx);
            panes.into_iter().filter_map(asked).collect::<Vec<_>>()
        });
        for (words, answers) in cards.unwrap_or_default() {
            let mut card = Node::new("card").id("card").text(&words);
            for (at, answer) in answers.iter().enumerate() {
                card = card.child(Node::new("button").id(&format!("card.{at}")).text(answer));
            }
            if let Some(first) = roots.first_mut() {
                first.children.push(card);
            }
        }
        // What a window asks as the system does: a sheet over it.
        if let Some((asks, says)) = self.cx.pending_prompt() {
            let prompt = Node::new("prompt").id("prompt").text(&format!("{asks}\n{says}"));
            if let Some(first) = roots.first_mut() {
                first.children.push(prompt);
            }
        }
        View { roots }
    }

    fn perform(&mut self, command: &str) -> Result<(), String> {
        self.follow_front();
        let done = self
            .front
            .update(&mut self.cx, |it, window, cx| it.perform_command(command, window, cx));
        let done = done.map_err(|_| "no window".to_owned()).and_then(|it| it);
        self.cx.run_until_parked();
        self.follow_front();
        done
    }

    fn press(&mut self, id: &str) -> Result<(), String> {
        // A button of what the system asks: by its words.
        if let Some(answer) = id.strip_prefix("prompt.") {
            if !self.cx.has_pending_prompt() {
                return Err("nothing is asked".into());
            }
            self.cx.simulate_prompt_answer(answer);
            self.cx.run_until_parked();
            self.follow_front();
            return Ok(());
        }
        self.follow_front();
        if let Some(at) = id.strip_prefix("card.") {
            return self.press_card(at);
        }
        let done = self.front.update(&mut self.cx, |it, window, cx| it.press_node(id, window, cx));
        let done = done.map_err(|_| "no window".to_owned()).and_then(|it| it);
        self.cx.run_until_parked();
        self.follow_front();
        done
    }

    fn type_text(&mut self, text: &str) {
        self.follow_front();
        let window = AnyWindowHandle::from(self.front);
        let os = self.cx.read(|cx| cx.platform_info().os);
        for (at, piece) in text.split('\r').enumerate() {
            if at > 0 {
                self.cx.dispatch_keystroke(window, Keystroke::parse("enter").unwrap());
            }
            for character in piece.chars() {
                let name = match character {
                    ' ' => "space".to_owned(),
                    '\t' => "tab".to_owned(),
                    other => other.to_string(),
                };
                if let Ok(keystroke) = Keystroke::parse_with_os(&name, os) {
                    self.cx.dispatch_keystroke(window, keystroke);
                }
            }
        }
        self.cx.run_until_parked();
    }

    fn key(&mut self, keystroke: &str) -> Result<(), String> {
        self.follow_front();
        let window = AnyWindowHandle::from(self.front);
        let os = self.cx.read(|cx| cx.platform_info().os);
        let keystroke = Keystroke::parse_with_os(keystroke, os).map_err(|it| it.to_string())?;
        self.cx.dispatch_keystroke(window, keystroke);
        self.cx.run_until_parked();
        self.follow_front();
        Ok(())
    }

    fn open_link(&mut self, link: &str) -> Result<(), String> {
        self.follow_front();
        let editing = self.editing.clone();
        self.cx.update(|cx| crate::links::open(link, &editing, cx));
        self.cx.run_until_parked();
        self.follow_front();
        Ok(())
    }

    fn screen(&mut self) -> Option<String> {
        self.follow_front();
        let read = self.front.read_with(&self.cx, |it, cx| {
            it.front_terminal().map(|terminal| terminal.read(cx).text())
        });
        read.ok().flatten()
    }

    fn settle(&mut self, most: Duration) {
        // The app's timers go by the test's clock: it goes as fast as the
        // real one meanwhile, so that what waits a second waits one.
        let deadline = Instant::now() + most.min(Duration::from_millis(30));
        loop {
            self.cx.run_until_parked();
            if Instant::now() >= deadline {
                break;
            }
            let began = Instant::now();
            std::thread::sleep(Duration::from_millis(5));
            self.cx.executor().advance_clock(began.elapsed());
        }
    }

    fn platform(&self) -> &Platform {
        &self.editing.launch.platform
    }
}

/// The areas this app's window answers for, without a screen: `default`
/// ([`areas::DEFAULT`]) unless `OVERTERM_E2E` names others.
#[test]
fn scenarios_without_a_screen() {
    let all = areas::all();
    let words = std::env::var("OVERTERM_E2E").unwrap_or_else(|_| "default".to_owned());
    let picked = runner::select(&all, &words, System::here(), false).unwrap();
    let mut out = std::io::stdout();
    let report =
        runner::run(&picked, &mut |_, given| Ok(Box::new(Headless::open(given)?)), &mut out);
    let _ = out.flush();
    assert_eq!(report.failures(), 0, "{:?}", report.failed);
}
