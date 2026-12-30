//! Which scenarios run, and running them: each in a fresh window of its own.

use std::collections::BTreeSet;
use std::fmt::Write as _;
use std::io::Write;
use std::panic::{self, AssertUnwindSafe};

use crate::{Drive, Given, Needs, Run, Scenario, System};

/// Picks scenarios by words, comma-separated: `window::tabs` one, `window`
/// an area's, `*` all, `default` [`crate::areas::DEFAULT`]'s. Those this system can't run are left out, and those
/// that need a window when there is no screen; a word that names nothing is
/// an error, so a typo never runs nothing and passes.
pub fn select<'a>(
    all: &'a [Scenario],
    words: &str,
    system: System,
    screen: bool,
) -> Result<Vec<&'a Scenario>, String> {
    let mut picked = BTreeSet::new();
    let words = words.split(',').map(str::trim);
    let words = words.flat_map(|word| match word {
        "default" => crate::areas::DEFAULT.split(',').map(str::trim).collect(),
        word => vec![word],
    });
    for word in words.filter(|word| !word.is_empty()) {
        let matching: Vec<usize> = (0..all.len())
            .filter(|&index| {
                let scenario = &all[index];
                word == "*" || word == scenario.area() || word == scenario.full_name()
            })
            .collect();
        if matching.is_empty() {
            return Err(format!("no scenario is {word:?}"));
        }
        picked.extend(matching);
    }
    Ok(picked
        .into_iter()
        .map(|index| &all[index])
        .filter(|scenario| scenario.runs_on(system))
        .filter(|scenario| screen || scenario.needs() == Needs::Headless)
        .collect())
}

/// What makes a scenario its window: a fresh isolated run of the app each
/// time, in the folder [`Given`] made and with what it hands, or why it
/// couldn't.
pub type Open<'a> = dyn FnMut(&Scenario, &Given) -> Result<Box<dyn Drive>, String> + 'a;

/// What a run of several came to.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub passed: Vec<String>,
    /// Each with how many of its checks failed.
    pub failed: Vec<(String, usize)>,
}

impl Report {
    pub fn failures(&self) -> usize {
        self.failed.iter().map(|(_, count)| count).sum()
    }
}

/// Runs each, in a window `open` makes for it alone, and ends with
/// `E2E DONE <failures>`. A scenario that panics, checks nothing, or whose
/// window can't be made, fails; the others still run.
pub fn run(scenarios: &[&Scenario], open: &mut Open<'_>, out: &mut dyn Write) -> Report {
    let mut report = Report::default();
    for scenario in scenarios {
        let name = scenario.full_name();
        let given = match ground(scenario) {
            Ok(given) => given,
            Err(why) => {
                let _ = writeln!(out, "E2E FAIL {name}: what it needs is set up — {why}");
                report.failed.push((name, 1));
                continue;
            }
        };
        let failures = match open(scenario, &given) {
            Err(why) => {
                let _ = writeln!(out, "E2E FAIL {name}: its window opens — {why}");
                1
            }
            Ok(mut drive) => run_one(scenario, &given, drive.as_mut(), out),
        };
        if failures == 0 {
            report.passed.push(name);
        } else {
            report.failed.push((name, failures));
        }
    }
    let _ = writeln!(out, "E2E DONE {}", report.failures());
    report
}

/// What `scenario` needs before its app opens: the run's folder, its fakes
/// started ([`Scenario::given`]).
pub fn ground(scenario: &Scenario) -> Result<Given, String> {
    prepare(scenario, Given::new()?)
}

/// The same in a folder `given` already is.
pub fn prepare(scenario: &Scenario, mut given: Given) -> Result<Given, String> {
    scenario.ground().map_or(Ok(()), |make| make(&mut given))?;
    Ok(given)
}

/// One scenario's steps on the app `drive` is, opened on `given`: how many of
/// its checks failed. A panic, or no check at all, is one.
pub fn run_one(
    scenario: &Scenario,
    given: &Given,
    drive: &mut dyn Drive,
    out: &mut dyn Write,
) -> usize {
    let mut run = Run::new(scenario.full_name(), drive, given, out);
    let steps = scenario.steps();
    let ended = panic::catch_unwind(AssertUnwindSafe(|| steps(&mut run)));
    if let Err(panic) = ended {
        let why = panic
            .downcast_ref::<&str>()
            .map(|it| (*it).to_owned())
            .or_else(|| panic.downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "it panicked".to_owned());
        run.fail(&why);
    }
    if run.checks() == 0 {
        run.fail("it checked nothing");
    }
    run.failures()
}

/// Every scenario, a line each: its name, whether it needs a window, which
/// systems, what it asks.
pub fn listing(all: &[Scenario]) -> String {
    let mut out = String::new();
    for scenario in all {
        let needs = match scenario.needs() {
            Needs::Headless => "headless",
            Needs::Window => "window",
        };
        let systems: Vec<&str> = System::ALL
            .iter()
            .filter(|system| scenario.runs_on(**system))
            .map(|system| match system {
                System::Mac => "mac",
                System::Linux => "linux",
                System::Windows => "windows",
            })
            .collect();
        let _ = writeln!(
            out,
            "{}\t{needs}\t{}\t{}",
            scenario.full_name(),
            systems.join(","),
            scenario.about()
        );
    }
    out
}
