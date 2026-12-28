//! A window whose terminals have no programs, over made-up files in a folder of the test's
//! own.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use ghostty_config::Action;
use gpui::{
    App, Context, Entity, Modifiers, Subscription, Task, TestAppContext, VisualTestContext, Window,
    WindowHandle, px, size,
};
use jiff::{SignedDuration, Timestamp};
use overterm_terminal::{TerminalPane, TerminalSettings};
use overterm_usage::Agent;
use overterm_usage::notices::Budget;
use overterm_usage::totals::{Cut, Period};
use overterm_window::{Host, Item, Panel, Runs, Takes, Workspace, windows};
use serde_json::{Value, json};

use crate::drawing::{amount, stale, unread};
use crate::known::{Options, Source, Spent, Usage, Warning};
use crate::page::{Page, USAGE, View};

#[cfg(any(target_os = "macos", target_os = "linux"))]
mod pictures;

/// So long ago, or in so long.
fn at(minutes: i64) -> Timestamp {
    Timestamp::now().checked_add(SignedDuration::from_mins(minutes)).unwrap()
}

struct Home(tempfile::TempDir);

impl Home {
    fn write(&self, path: &str, lines: &[Value]) {
        write(&self.0.path().join(path), lines);
    }

    /// Claude's limits: percents of the session and the week, and until when each runs.
    fn claude(&self, taken: i64, session: (f64, i64), week: (f64, i64)) {
        let of = |(used, until): (f64, i64)| json!({"utilization": used, "resets_at": at(until).to_string()});
        let answer = json!({"five_hour": of(session), "seven_day": of(week)});
        let cached = json!({"fetchedAtMs": at(taken).as_millisecond(), "utilization": answer});
        self.write(".claude.json", &[json!({"cachedUsageUtilization": cached})]);
        std::fs::create_dir_all(self.0.path().join(".claude/projects")).unwrap();
    }

    /// What it answered with, so many minutes ago.
    fn replies(&self, session: &str, folder: &str, replies: &[(i64, &str, u64)]) {
        let line = |(number, (minutes, model, output)): (usize, &(i64, &str, u64))| {
            let usage = json!({"input_tokens": 1_000, "output_tokens": output});
            let message =
                json!({"id": format!("{session}-{number}"), "model": model, "usage": usage});
            json!({"type": "assistant", "timestamp": at(*minutes).to_string(), "cwd": folder,
                "sessionId": session, "message": message})
        };
        let lines: Vec<Value> = replies.iter().enumerate().map(line).collect();
        let project = folder.replace(['/', '.'], "-");
        self.write(&format!(".claude/projects/{project}/{session}.jsonl"), &lines);
    }

    fn codex(&self, percent: f64) {
        let window = |used: f64, minutes: i64, until: i64| json!({"used_percent": used, "window_minutes": minutes, "resets_at": at(until).as_second()});
        let limits = json!({"limit_id": "codex", "primary": window(percent, 300, 90),
            "secondary": window(37.0, 10_080, 4_000), "plan_type": "plus"});
        let now = at(-1);
        let meta = json!({"id": "one", "timestamp": now.to_string(), "cwd": "/work/site"});
        let lines = [
            json!({"timestamp": now.to_string(), "type": "session_meta", "payload": meta}),
            json!({"timestamp": now.to_string(), "type": "event_msg",
                "payload": {"type": "token_count", "info": null, "rate_limits": limits}}),
        ];
        let day = now.strftime("%Y/%m/%d");
        let name = now.strftime("rollout-%Y-%m-%dT%H-%M-%S-one.jsonl");
        self.write(&format!(".codex/sessions/{day}/{name}"), &lines);
    }
}

fn write(path: &Path, lines: &[Value]) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let lines: String = lines.iter().map(|it| format!("{it}\n")).collect();
    std::fs::write(path, lines).unwrap();
}

fn all() -> Options {
    Options { gauge_in_strip: true, prices: true, ..Options::default() }
}

/// The person's settings, and how often Claude Code was asked.
struct Made {
    options: Cell<Options>,
    asked: Cell<usize>,
}

struct Asked(Rc<Made>);

impl Source for Asked {
    fn options(&self, _: &App) -> Options {
        self.0.options.get()
    }

    fn ask(&self, _: &mut App) -> Option<Task<()>> {
        self.0.asked.set(self.0.asked.get() + 1);
        Some(Task::ready(()))
    }

    /// As the app does: of every window, none of which can be read while it is drawn.
    fn roots(&self, cx: &App) -> Vec<String> {
        let windows = windows(cx);
        let read = windows.iter().filter(|it| it.read(cx).is_ok());
        read.map(|_| "/work/shop".into()).collect()
    }
}

struct Scripted {
    usage: Entity<Usage>,
    home: PathBuf,
    view: RefCell<Option<Entity<View>>>,
}

impl Host for Scripted {
    fn open_with(&self, _: Takes, _: &Workspace, _: &mut App) {}

    fn terminal(
        &self,
        _: Option<PathBuf>,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Entity<TerminalPane>, String> {
        let settings = TerminalSettings::default();
        TerminalPane::scripted(settings, window, cx).map_err(|it| it.to_string())
    }

    fn runs(&self, _: &Entity<TerminalPane>, _: &App) -> Runs {
        Box::new(|| false)
    }

    fn file(&self, _: &Path, _: &mut Window, _: &mut Context<Workspace>) -> Rc<dyn Item> {
        unreachable!("no file is opened here")
    }

    fn panels(&self, _: &mut Window, cx: &mut Context<Workspace>) -> Vec<Rc<dyn Panel>> {
        let page = Page::new(self.usage.clone(), &self.home, cx);
        self.view.replace(Some(page.0.clone()));
        vec![Rc::new(page)]
    }

    fn perform(&self, _: &Action, _: &Workspace, _: &mut App) {}
}

struct Stage {
    cx: VisualTestContext,
    window: WindowHandle<Workspace>,
    host: Rc<Scripted>,
    made: Rc<Made>,
    usage: Entity<Usage>,
    /// What the person was told.
    told: Rc<RefCell<Vec<String>>>,
    _hears: Subscription,
    home: Home,
}

impl Stage {
    fn new(options: Options, home: Home, cx: &mut TestAppContext) -> Self {
        // The files are read on threads that a test's clock doesn't know.
        cx.executor().allow_parking();
        let made = Rc::new(Made { options: Cell::new(options), asked: Cell::new(0) });
        let folder = home.0.path().to_owned();
        let usage = cx.update(|cx| Usage::new(Asked(made.clone()), folder.clone(), |_| None, cx));
        let told: Rc<RefCell<Vec<String>>> = Rc::default();
        let hears = told.clone();
        let hears = cx.update(|cx| {
            cx.subscribe(&usage, move |_, warning: &Warning, _| {
                hears.borrow_mut().push(match warning {
                    Warning::Limit(it) => it.title.clone(),
                    Warning::Budget(it) => it.title(),
                });
            })
        });
        let view = RefCell::default();
        let host = Rc::new(Scripted { usage: usage.clone(), home: folder, view });
        let opens = host.clone();
        let window = cx.open_window(size(px(1_300.), px(900.)), |window, cx| {
            Workspace::new(opens, TerminalSettings::default(), true, window, cx)
        });
        let mut cx = VisualTestContext::from_window(window.into(), cx);
        cx.update(|window, cx| {
            overterm_window::bind_keys(&ghostty_config::Keybinds::default(), &[&USAGE], cx);
            window.activate_window();
        });
        window.update(&mut cx, |it, window, cx| it.new_tab(window, cx)).unwrap();
        let mut stage = Self { cx, window, host, made, usage, told, _hears: hears, home };
        stage.pass(60);
        stage
    }

    fn pass(&mut self, seconds: u64) {
        for _ in 0..seconds.div_ceil(30) {
            self.cx.executor().advance_clock(Duration::from_secs(30));
            self.cx.run_until_parked();
        }
    }

    fn until(&mut self, what: &str, is_so: impl Fn(&Usage) -> bool) {
        let begun = std::time::Instant::now();
        loop {
            self.cx.run_until_parked();
            if self.usage.read_with(&self.cx, |it, _| !it.is_reading() && is_so(it)) {
                return;
            }
            assert!(begun.elapsed().as_secs() < 20, "never: {what}");
            std::thread::sleep(Duration::from_millis(2));
        }
    }

    fn shows(&mut self) {
        self.window
            .update(&mut self.cx, |it, window, cx| it.show_panel(USAGE.id, window, cx))
            .unwrap();
        self.until("the page is read", |it| it.limits.is_some() && it.spent.is_some());
        self.cx.run_until_parked();
    }

    /// The words at the strip's end, and what they say to who can't see them.
    fn gauge(&mut self) -> Option<(String, String)> {
        let view = self.host.view.borrow().clone().unwrap();
        self.cx.read(|cx| {
            let gauge = Page(view).gauge(cx)?;
            Some((gauge.words.to_string(), gauge.says.to_string()))
        })
    }

    fn set(&mut self, options: Options) {
        self.made.options.set(options);
        self.usage.update(&mut self.cx, |it, cx| it.changed(cx));
        self.cx.run_until_parked();
    }
}

fn home() -> Home {
    let home = Home(tempfile::tempdir().unwrap());
    home.claude(-5, (42.0, 130), (71.0, 5_000));
    home
}

#[gpui::test]
fn the_gauge_is_of_the_fullest_that_somebody_works_in(cx: &mut TestAppContext) {
    let home = home();
    home.codex(83.0);
    let mut stage = Stage::new(all(), home, cx);
    stage.until("the limits are read", |it| it.limits.is_some());
    let (words, says) = stage.gauge().unwrap();
    // The week of Claude's isn't what one works in.
    assert_eq!(words, "83%");
    assert!(says.starts_with("Usage: Codex ") && says.contains("near the limit"), "{says}");
    assert!(stage.usage.read_with(&stage.cx, |it, _| it.spent.is_none()), "nobody looks");
    stage.set(Options { gauge_in_strip: false, ..all() });
    assert_eq!(stage.gauge(), None);
}

#[gpui::test]
fn a_limit_that_began_anew_has_no_figure(cx: &mut TestAppContext) {
    let home = Home(tempfile::tempdir().unwrap());
    home.claude(-600, (90.0, -300), (71.0, -10));
    let mut stage = Stage::new(all(), home, cx);
    stage.until("the limits are read", |it| it.limits.is_some());
    let (words, says) = stage.gauge().unwrap();
    assert_eq!(words, "—");
    assert!(!says.contains("90"), "{says}");
    let says = stage.usage.read_with(&stage.cx, |it, _| {
        let limits = &it.limits.as_ref().unwrap()[0];
        stale(limits.agent, &limits.quotas[0], Timestamp::now()).unwrap()
    });
    assert!(says.starts_with("Written 10 h ago"), "{says}");
}

#[gpui::test]
fn claude_is_asked_where_its_figures_are_old_and_the_person_lets_it(cx: &mut TestAppContext) {
    let asks = Options { asks: true, ..all() };
    let mut stage = Stage::new(asks, home(), cx);
    stage.until("the limits are read", |it| it.limits.is_some());
    assert_eq!(stage.made.asked.get(), 0, "five minutes are no age");
    stage.home.claude(-20, (42.0, 130), (71.0, 5_000));
    stage.pass(150);
    stage.until("it is asked", |_| true);
    assert_eq!(stage.made.asked.get(), 1);
    // It didn't answer: it isn't asked again each time.
    stage.pass(240);
    stage.until("it is read again", |_| true);
    assert_eq!(stage.made.asked.get(), 1);
    stage.pass(600);
    stage.until("it is asked again", |_| true);
    assert_eq!(stage.made.asked.get(), 2);
    stage.set(all());
    stage.pass(1_200);
    assert_eq!(stage.made.asked.get(), 2, "it was switched off");
    // A press is the person's own word.
    stage.shows();
    let before = stage.made.asked.get();
    stage.cx.simulate_keystrokes("r");
    assert_eq!(stage.made.asked.get(), before + 1);
}

#[gpui::test]
fn nothing_is_read_for_nobody(cx: &mut TestAppContext) {
    let mut stage = Stage::new(Options { gauge_in_strip: false, asks: true, ..all() }, home(), cx);
    stage.pass(300);
    assert!(stage.usage.read_with(&stage.cx, |it, _| it.limits.is_none() && !it.is_reading()));
    assert_eq!(stage.made.asked.get(), 0);
}

#[gpui::test]
fn the_page_says_what_was_used_and_where(cx: &mut TestAppContext) {
    let home = home();
    home.replies("a1b2c3d4", "/work/shop/api", &[(0, "claude-opus-5", 20_000)]);
    home.replies("e5f60718", "/work/site", &[(0, "claude-opus-5", 4_000), (0, "a-new-one", 500)]);
    let mut stage = Stage::new(all(), home, cx);
    stage.shows();
    let view = stage.host.view.borrow().clone().unwrap();
    let sums = |stage: &Stage| {
        stage.usage.read_with(&stage.cx, |it, _| {
            let Spent { totals, roots, .. } = &**it.spent(Timestamp::now()).unwrap();
            let rows = totals.by_project(roots);
            let rows: Vec<_> = rows.iter().map(|it| (it.title(), amount(&it.sum))).collect();
            (amount(&totals.sum()), rows)
        })
    };
    let (whole, rows) = sums(&stage);
    assert!(whole.starts_with("≈ $") && whole.ends_with(" or more"), "{whole}");
    assert_eq!([rows[0].0.as_str(), rows[1].0.as_str()], ["shop", "site"]);
    // A model without a price is no zero.
    assert!(!rows[0].1.ends_with("or more") && rows[1].1.ends_with(" or more"), "{rows:?}");
    // A day has no days to compare, a week has.
    let cut = |stage: &Stage| {
        let period = stage.usage.read_with(&stage.cx, |it, _| it.period);
        (period, view.read_with(&stage.cx, |it, _| it.cut(period)))
    };
    assert_eq!(cut(&stage), (Period::Today, Cut::Project));
    stage.cx.simulate_keystrokes("2");
    stage.until("the week is read", |it| it.spent.as_ref().unwrap().period == Period::Week);
    for expected in [Cut::Session, Cut::Model, Cut::Day] {
        stage.cx.simulate_keystrokes("c");
        assert_eq!(cut(&stage), (Period::Week, expected));
    }
    let press = stage.cx.debug_bounds("Today").unwrap().center();
    stage.cx.simulate_click(press, Modifiers::none());
    stage.until("the day is read", |it| it.spent.as_ref().unwrap().period == Period::Today);
    assert_eq!(cut(&stage), (Period::Today, Cut::Project));
    // Without prices the logs aren't read at all.
    stage.set(Options { prices: false, ..all() });
    assert!(stage.usage.read_with(&stage.cx, |it, _| it.spent.is_none() && !it.is_reading()));
    stage.cx.simulate_keystrokes("escape");
    let shown = stage.window.update(&mut stage.cx, |it, _, _| it.shown_aside().is_some());
    assert!(!shown.unwrap());
}

#[gpui::test]
fn what_is_passed_is_told_once(cx: &mut TestAppContext) {
    let home = home();
    home.replies("a1b2c3d4", "/work/shop", &[(0, "claude-opus-5", 2_000_000)]);
    let options = Options {
        gauge_in_strip: false,
        warns_at: Some(40.0),
        budget: Budget::new(Some(5.0), Some(1_000.0)),
        ..all()
    };
    let mut stage = Stage::new(options, home, cx);
    let told = stage.told.clone();
    for _ in 0..200 {
        stage.pass(30);
        std::thread::sleep(Duration::from_millis(2));
        if told.borrow().len() >= 3 {
            break;
        }
    }
    stage.pass(600);
    let mut told = told.borrow().clone();
    told.sort();
    assert_eq!(told.len(), 3, "{told:?}");
    assert!(told[0].starts_with("Agents today: ≈ $") && told[0].ends_with("past your $5.00 a day"));
    assert!(told[1].starts_with("Claude: ") && told[1].ends_with(" at 42%"), "{told:?}");
    assert!(told[2].ends_with(" at 71%"), "{told:?}");
}

/// The logs of a month take their time, and nobody waits for them any more.
#[gpui::test]
fn a_window_that_closes_takes_its_page_along(cx: &mut TestAppContext) {
    let mut stage = Stage::new(Options { gauge_in_strip: false, ..all() }, home(), cx);
    stage.shows();
    assert!(stage.usage.read_with(&stage.cx, |it, _| it.is_seen()));
    stage.host.view.take();
    stage.window.update(&mut stage.cx, |_, window, _| window.remove_window()).unwrap();
    stage.cx.run_until_parked();
    assert!(!stage.usage.read_with(&stage.cx, |it, _| it.is_seen()));
}

/// Yesterday's sum isn't today's, however short the page was away.
#[gpui::test]
fn what_was_used_is_of_the_day_it_was_read_on(cx: &mut TestAppContext) {
    let mut stage = Stage::new(all(), home(), cx);
    stage.shows();
    stage.usage.read_with(&stage.cx, |it, _| {
        assert!(it.spent(Timestamp::now()).is_some());
        assert!(it.spent(at(24 * 60)).is_none());
    });
}

/// The app starts before its window is in front.
#[gpui::test]
fn the_first_figures_wait_for_nobody(cx: &mut TestAppContext) {
    cx.executor().allow_parking();
    let home = home();
    let made = Rc::new(Made { options: Cell::new(all()), asked: Cell::new(0) });
    let folder = home.0.path().to_owned();
    let usage = cx.update(|cx| Usage::new(Asked(made), folder, |_| None, cx));
    let begun = std::time::Instant::now();
    while usage.read_with(cx, |it, _| it.limits.is_none()) {
        assert!(begun.elapsed().as_secs() < 20, "never read");
        cx.run_until_parked();
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn who_has_no_card_is_named() {
    let limits = [crate::known::Limits { agent: Agent::Claude, quotas: Vec::new() }];
    let lines = unread(&limits);
    assert_eq!(lines[0], "Codex: nothing written on this computer yet");
    assert_eq!(lines.len(), 4);
    assert!(lines.iter().all(|it| !it.starts_with("Claude")));
}
