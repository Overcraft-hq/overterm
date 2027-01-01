//! A scenario running: what it is given, and its checks.

use std::io::Write;
use std::time::{Duration, Instant};

use overterm_platform::Platform;
use overterm_settings::keybindings::COMMANDS;

use crate::{Given, View};

/// What the app gives a scenario: one fresh window of an isolated run. The
/// window crate implements it (issue-tracker#160), over GPUI's test window
/// for [`crate::Needs::Headless`] and over a real one for
/// [`crate::Needs::Window`]. Everything goes through the app's own paths,
/// never the system's input.
pub trait Drive {
    /// The window as it is drawn now, as text.
    fn view(&mut self) -> View;

    /// Does a command by its id (`tabs.new`, `tabs.close`: the ids
    /// `keybindings.json` names), as its menu item or key would. `Err` says why
    /// it couldn't: disabled, or nothing to do it on.
    fn perform(&mut self, command: &str) -> Result<(), String>;

    /// Presses the node with this id, as a click on it would.
    fn press(&mut self, id: &str) -> Result<(), String>;

    /// Gives `text` to what has the keyboard, through the app's own input,
    /// as typed. `\r` is Return.
    fn type_text(&mut self, text: &str);

    /// Presses one key, by the keymap's name for it (`down`, `escape`,
    /// `shift-tab`; `secondary-k` is ⌘K on the Mac and Ctrl-K elsewhere), to
    /// what has the keyboard, through the app's own input. `Err` when the name
    /// is no key.
    fn key(&mut self, keystroke: &str) -> Result<(), String>;

    /// Lets the app run for at most `most`, returning once it has nothing
    /// left to do: what was asked has been drawn.
    fn settle(&mut self, most: Duration);

    /// The isolated run the app is: its folders are the scenario's to fill
    /// (a checkout, a settings file), and nothing else is touched.
    fn platform(&self) -> &Platform;

    /// An `overterm://` link, as the system hands one to the app: read and
    /// done, or refused in the corner, as any other.
    fn open_link(&mut self, _link: &str) -> Result<(), String> {
        Err("this app opens no link".into())
    }

    /// The text on the screen of the terminal in front — the focused pane of
    /// the tab in front —, as it is drawn: what was typed there and not run
    /// shows on its last line. None where no terminal is in front.
    fn screen(&mut self) -> Option<String> {
        None
    }
}

/// One scenario's run: its checks said as they are made, in the Swift
/// scenarios' words (`E2E PASS …`, `E2E FAIL … — why`), for whoever reads
/// the output.
pub struct Run<'a> {
    drive: &'a mut dyn Drive,
    given: &'a Given,
    name: String,
    out: &'a mut dyn Write,
    checks: usize,
    failures: usize,
}

impl<'a> Run<'a> {
    pub(crate) fn new(
        name: String,
        drive: &'a mut dyn Drive,
        given: &'a Given,
        out: &'a mut dyn Write,
    ) -> Self {
        Run { drive, given, name, out, checks: 0, failures: 0 }
    }

    /// A fake its [`crate::Scenario::given`] kept: what it was asked.
    pub fn fake<T: std::any::Any>(&self) -> Option<&'a T> {
        self.given.fake()
    }

    /// What it drives.
    pub fn drive(&mut self) -> &mut dyn Drive {
        self.drive
    }

    /// The window now.
    pub fn view(&mut self) -> View {
        self.drive.view()
    }

    /// One check. `detail` is asked only when it fails, and should say what
    /// was seen instead.
    pub fn check(&mut self, what: &str, ok: bool, detail: impl FnOnce() -> String) {
        self.checks += 1;
        if ok {
            self.say(&format!("E2E PASS {}: {what}", self.name));
        } else {
            self.failures += 1;
            let detail = detail();
            let detail = if detail.is_empty() { String::new() } else { format!(" — {detail}") };
            self.say(&format!("E2E FAIL {}: {what}{detail}", self.name));
        }
    }

    /// Whether `holds` comes true within `most`, the app let run between two
    /// looks.
    pub fn eventually(
        &mut self,
        most: Duration,
        mut holds: impl FnMut(&mut dyn Drive) -> bool,
    ) -> bool {
        let deadline = Instant::now() + most;
        loop {
            if holds(self.drive) {
                return true;
            }
            let left = deadline.saturating_duration_since(Instant::now());
            if left.is_zero() {
                return false;
            }
            self.drive.settle(left.min(Duration::from_millis(50)));
        }
    }

    /// A command by its id, which has to be one the app has: a scenario that
    /// names one nobody can bind fails here, not silently.
    pub fn perform(&mut self, command: &str) -> bool {
        if !COMMANDS.iter().any(|it| it.id == command) {
            self.check(&format!("{command} is a command"), false, || {
                "no such id in overterm-settings' commands".to_owned()
            });
            return false;
        }
        match self.drive.perform(command) {
            Ok(()) => true,
            Err(why) => {
                self.check(&format!("{command} can be done"), false, || why);
                false
            }
        }
    }

    /// A measure or a fact, said whether or not anything passes.
    pub fn note(&mut self, text: &str) {
        self.say(&format!("E2E INFO {}: {text}", self.name));
    }

    pub fn checks(&self) -> usize {
        self.checks
    }

    pub fn failures(&self) -> usize {
        self.failures
    }

    pub(crate) fn fail(&mut self, why: &str) {
        self.check("it ran to its end", false, || why.to_owned());
    }

    fn say(&mut self, line: &str) {
        let _ = writeln!(self.out, "{line}");
        let _ = self.out.flush();
    }
}
