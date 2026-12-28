//! The runner against a stand-in for the window: a strip of tabs, and New Tab.

use std::collections::BTreeSet;
use std::time::Duration;

use overterm_e2e::runner::{self, Report};
use overterm_e2e::{Drive, Node, Run, Scenario, System, View, areas};
use overterm_platform::{App, Platform};

/// A window that holds tabs and does New Tab; `broken` does nothing.
struct StandIn {
    tabs: usize,
    broken: bool,
    platform: Platform,
}

impl StandIn {
    fn new(broken: bool) -> Self {
        StandIn { tabs: 1, broken, platform: Platform::isolated(App::PREVIEW).expect("isolated") }
    }
}

impl Drive for StandIn {
    fn view(&mut self) -> View {
        let mut strip = Node::new("strip");
        for index in 1..=self.tabs {
            let mut tab = Node::new("tab").id(&format!("tab.{index}")).text("zsh");
            if index == self.tabs {
                tab = tab.state("selected");
            }
            strip = strip.child(tab);
        }
        View { roots: vec![Node::new("window").text("Overterm").child(strip)] }
    }

    fn perform(&mut self, command: &str) -> Result<(), String> {
        match command {
            "tabs.new" if !self.broken => {
                self.tabs += 1;
                Ok(())
            }
            "tabs.new" => Ok(()),
            other => Err(format!("{other} isn't done here")),
        }
    }

    fn press(&mut self, id: &str) -> Result<(), String> {
        Err(format!("nothing to press at {id}"))
    }

    fn type_text(&mut self, _: &str) {}

    fn settle(&mut self, most: Duration) {
        std::thread::sleep(most.min(Duration::from_millis(5)));
    }

    fn platform(&self) -> &Platform {
        &self.platform
    }
}

fn run(scenarios: &[&Scenario], broken: bool) -> (Report, String) {
    let mut out = Vec::new();
    let report = runner::run(
        scenarios,
        &mut |_| Ok(Box::new(StandIn::new(broken)) as Box<dyn Drive>),
        &mut out,
    );
    (report, String::from_utf8(out).expect("words"))
}

fn made(name: &'static str, steps: fn(&mut Run<'_>)) -> Scenario {
    Scenario::new("made here", steps).placed("tests::here", name)
}

#[test]
fn every_scenario_is_named_by_its_area_and_file() {
    let all = areas::all();
    let names: Vec<String> = all.iter().map(Scenario::full_name).collect();
    assert!(names.contains(&"app::smoke".to_owned()), "{names:?}");
    assert_eq!(names.iter().collect::<BTreeSet<_>>().len(), names.len(), "a name twice");
    for scenario in &all {
        assert!(!scenario.area().is_empty() && !scenario.name().is_empty());
        assert!(!scenario.about().is_empty(), "{} says what it asks", scenario.full_name());
    }
    assert!(runner::listing(&all).contains("app::smoke\theadless\tmac,linux,windows\t"));
}

#[test]
fn picked_by_name_area_or_all() {
    let all = vec![
        made("one", |_| {}),
        made("two", |_| {}).window(),
        made("three", |_| {}).only(&[System::Windows]),
    ];
    let names = |words: &str, system: System, screen: bool| {
        runner::select(&all, words, system, screen)
            .map(|picked| picked.iter().map(|it| it.name()).collect::<Vec<_>>())
    };
    assert_eq!(names("here::one", System::Mac, true), Ok(vec!["one"]));
    assert_eq!(names("here", System::Mac, true), Ok(vec!["one", "two"]));
    assert_eq!(names("*", System::Windows, false), Ok(vec!["one", "three"]));
    assert_eq!(names("here::one, here::one", System::Linux, false), Ok(vec!["one"]));
    assert_eq!(names("here::on", System::Mac, true), Err("no scenario is \"here::on\"".to_owned()));
}

#[test]
fn the_smoke_scenario_passes_where_the_window_does_what_it_asks() {
    let all = areas::all();
    let smoke = runner::select(&all, "app::smoke", System::here(), false).expect("there");
    let (report, out) = run(&smoke, false);
    assert_eq!(report.passed, ["app::smoke"], "{out}");
    assert!(out.contains("E2E PASS app::smoke: New Tab adds one\n"), "{out}");
    assert!(out.ends_with("E2E DONE 0\n"), "{out}");
}

#[test]
fn and_fails_saying_what_it_saw_where_it_doesnt() {
    let all = areas::all();
    let smoke = runner::select(&all, "app::smoke", System::here(), false).expect("there");
    let (report, out) = run(&smoke, true);
    assert_eq!(report.failed, [("app::smoke".to_owned(), 1)], "{out}");
    assert!(out.contains("E2E FAIL app::smoke: New Tab adds one — window \"Overterm\"\n"), "{out}");
    assert!(out.ends_with("E2E DONE 1\n"), "{out}");
}

#[test]
fn a_panic_an_unknown_command_or_no_check_fails_and_the_rest_run() {
    let all = [
        made("panics", |_| panic!("lost")),
        made("unknown", |run| {
            run.perform("tabs.nothing");
        }),
        made("silent", |_| {}),
        made("fine", |run| run.check("yes", true, String::new)),
    ];
    let picked: Vec<&Scenario> = all.iter().collect();
    let (report, out) = run(&picked, false);
    assert_eq!(report.passed, ["here::fine"]);
    let failed: Vec<&str> = report.failed.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(failed, ["here::panics", "here::unknown", "here::silent"]);
    assert!(out.contains("E2E FAIL here::panics: it ran to its end — lost\n"), "{out}");
    assert!(out.contains("tabs.nothing is a command"), "{out}");
    assert!(
        out.contains("E2E FAIL here::silent: it ran to its end — it checked nothing\n"),
        "{out}"
    );
}

#[test]
fn a_window_that_cant_be_made_fails_its_scenario() {
    let all = [made("fine", |run| run.check("yes", true, String::new))];
    let picked: Vec<&Scenario> = all.iter().collect();
    let mut out = Vec::new();
    let report = runner::run(&picked, &mut |_| Err("no screen".to_owned()), &mut out);
    assert_eq!(report.failures(), 1);
    assert!(String::from_utf8(out).expect("words").contains("its window opens — no screen"));
}
