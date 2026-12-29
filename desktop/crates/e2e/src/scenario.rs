//! What a scenario is: what it asks, where it can run, and its steps.

use crate::{Given, Run};

/// What a scenario needs to run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Needs {
    /// GPUI's test window: no screen, seconds.
    Headless,
    /// A real window on a screen (on Linux, a virtual one): a picture, the
    /// system's own drag, full screen, the title bar.
    Window,
}

/// A system the app runs on.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum System {
    Mac,
    Linux,
    Windows,
}

impl System {
    pub const ALL: &'static [System] = &[System::Mac, System::Linux, System::Windows];

    /// The one this was built for.
    pub fn here() -> System {
        if cfg!(target_os = "macos") {
            System::Mac
        } else if cfg!(windows) {
            System::Windows
        } else {
            System::Linux
        }
    }
}

/// What a scenario sets up before its app opens ([`Scenario::given`]).
pub type Ground = fn(&mut Given) -> Result<(), String>;

/// One scenario.
#[derive(Clone, Debug)]
pub struct Scenario {
    area: &'static str,
    name: &'static str,
    about: &'static str,
    needs: Needs,
    systems: &'static [System],
    given: Option<Ground>,
    steps: fn(&mut Run<'_>),
}

impl Scenario {
    /// What it asks, in a line, and its steps. Without a screen, on every
    /// system, until said otherwise.
    pub fn new(about: &'static str, steps: fn(&mut Run<'_>)) -> Self {
        Scenario {
            area: "",
            name: "",
            about,
            needs: Needs::Headless,
            systems: System::ALL,
            given: None,
            steps,
        }
    }

    /// It needs a real window.
    pub fn window(mut self) -> Self {
        self.needs = Needs::Window;
        self
    }

    /// What it sets up before the app opens: its fakes started and handed to
    /// the app, files in the run's folders ([`Given`]). An `Err` fails it
    /// before its app is made.
    pub fn given(mut self, given: Ground) -> Self {
        self.given = Some(given);
        self
    }

    /// Only on these systems: what the others don't have (the Mac's menu bar,
    /// its Dock).
    pub fn only(mut self, systems: &'static [System]) -> Self {
        self.systems = systems;
        self
    }

    /// Where it was named: by [`crate::scenarios!`], from the area's module path
    /// and the file's name.
    #[doc(hidden)]
    pub fn placed(mut self, module: &'static str, name: &'static str) -> Self {
        self.area = module.rsplit("::").next().unwrap_or(module);
        self.name = name;
        self
    }

    pub fn area(&self) -> &'static str {
        self.area
    }

    pub fn name(&self) -> &'static str {
        self.name
    }

    /// `area::name`.
    pub fn full_name(&self) -> String {
        format!("{}::{}", self.area, self.name)
    }

    pub fn about(&self) -> &'static str {
        self.about
    }

    pub fn needs(&self) -> Needs {
        self.needs
    }

    pub fn runs_on(&self, system: System) -> bool {
        self.systems.contains(&system)
    }

    pub(crate) fn ground(&self) -> Option<Ground> {
        self.given
    }

    pub(crate) fn steps(&self) -> fn(&mut Run<'_>) {
        self.steps
    }
}
