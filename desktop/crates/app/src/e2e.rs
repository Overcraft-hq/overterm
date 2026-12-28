//! The scenarios (`overterm-e2e`) against the whole app in GPUI's test window:
//! no screen, a fresh isolated run for each, everything through the app's own
//! paths. `OVERTERM_E2E=<words>` picks which (`window::tabs`, `window`, `*`);
//! by default the areas whose window is this app's: `app` and `window`.

use std::io::Write as _;
use std::time::{Duration, Instant};

use gpui::{AnyWindowHandle, Keystroke, TestAppContext, WindowHandle};
use overterm_e2e::{Drive, Node, System, View, areas, runner};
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
}

impl Headless {
    pub fn open() -> Self {
        let mut cx = TestAppContext::single();
        // A shell's output comes on threads the test's clock doesn't know.
        cx.executor().allow_parking();
        cx.update(overterm_editor::init);
        let mut editing = cx.update(Editing::isolated);
        if cfg!(unix) {
            editing.launch.shell = Some("/bin/sh".into());
        }
        let home =
            editing.launch.platform.folders().path(overterm_platform::Folder::Home).to_owned();
        let first = First::Terminal(Some(home));
        let front = cx.add_window(|window, cx| workspace(&editing, first, window, cx));
        front.update(&mut cx, |_, window, _| window.activate_window()).unwrap();
        cx.run_until_parked();
        Self { cx, editing, front }
    }

    /// Every window of the app, the front one first.
    fn windows(&mut self) -> Vec<WindowHandle<Workspace>> {
        let all = self.cx.update(|cx| overterm_window::windows(cx));
        let front = self.front;
        let mut windows: Vec<_> = all.iter().copied().filter(|it| *it == front).collect();
        windows.extend(all.into_iter().filter(|it| *it != front));
        windows
    }

    /// The front one is the one the system says is: a window that came, or the
    /// one left when it went.
    fn follow_front(&mut self) {
        let active = self.cx.update(|cx| cx.active_window());
        let windows = self.cx.update(|cx| overterm_window::windows(cx));
        let active =
            active.and_then(|it| windows.iter().copied().find(|w| AnyWindowHandle::from(*w) == it));
        if let Some(front) = active
            .or_else(|| (!windows.contains(&self.front)).then(|| windows.last().copied()).flatten())
        {
            self.front = front;
        }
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

    fn settle(&mut self, most: Duration) {
        let deadline = Instant::now() + most.min(Duration::from_millis(30));
        loop {
            self.cx.run_until_parked();
            if Instant::now() >= deadline {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
    }

    fn platform(&self) -> &Platform {
        &self.editing.launch.platform
    }
}

/// The areas this app's window answers for, without a screen.
#[test]
fn scenarios_without_a_screen() {
    let all = areas::all();
    let words = std::env::var("OVERTERM_E2E").unwrap_or_else(|_| "app,window".to_owned());
    let picked = runner::select(&all, &words, System::here(), false).unwrap();
    let mut out = std::io::stdout();
    let report = runner::run(&picked, &mut |_| Ok(Box::new(Headless::open())), &mut out);
    let _ = out.flush();
    assert_eq!(report.failures(), 0, "{:?}", report.failed);
}
