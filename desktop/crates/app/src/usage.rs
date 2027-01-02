//! What the agents used, as the app has a part in it: the settings, Claude Code's program,
//! the checkouts that are open, and what becomes of a limit or a budget that is passed.

use std::path::PathBuf;
use std::time::Duration;

use gpui::{App, Entity, EntityId, Task, WeakEntity};
#[cfg(target_os = "macos")]
use jiff::Timestamp;
use overterm_activity::process::Id;
use overterm_activity::snapshot::{Demand, Level};
use overterm_agents::attention::{Mark, Source as From};
use overterm_agents::card::log_of;
use overterm_agents::start::Had;
#[cfg(target_os = "macos")]
use overterm_layout::Limit;
use overterm_layout::TabId;
use overterm_platform::process::Processes;
use overterm_platform::{Folder, Platform};
use overterm_terminal::TerminalPane;
use overterm_usage::notices::{Budget, Pane, Passed, What};
#[cfg(target_os = "macos")]
use overterm_usage::quota::State;
use overterm_usage_view::{Asking, Options, Source, USAGE, Usage, Warning};
#[cfg(target_os = "macos")]
use overterm_usage_view::{Limits, tightest};
use overterm_window::{Question, Workspace, windows};

use crate::agents::Agents;
use crate::earlier::having;
use crate::notices::Told;
use crate::panes::Panes;
use crate::settings::{Changed, Settings};
use crate::tasks::{asks, in_its_window};

/// How the notices of it are called, for whoever presses one.
pub const NOTICES: &str = "usage|";

/// Older than this, and the age is said beside a figure.
#[cfg(target_os = "macos")]
const RECENT: Duration = Duration::from_secs(90);

/// What the person lets the agents spend.
pub fn budget(settings: &Settings) -> Budget {
    let number = |key| settings.value(key).and_then(|it| it.as_number());
    Budget::new(number("general.usageDayBudget"), number("general.usageTaskBudget"))
}

struct Asks {
    settings: Entity<Settings>,
    agents: Entity<Agents>,
    asking: Asking,
    home: PathBuf,
}

impl Source for Asks {
    fn options(&self, cx: &App) -> Options {
        let it = self.settings.read(cx);
        let warns_at = it.value("general.usageWarnAt");
        Options {
            gauge_in_strip: it.is_on("general.usageChip"),
            gauge_in_menu_bar: cfg!(target_os = "macos") && it.is_on("general.menuBarUsage"),
            asks: it.is_on("general.usageAsk"),
            prices: it.is_on("general.usageCost"),
            // "off" is no number.
            warns_at: warns_at.and_then(|it| it.as_str()?.parse().ok()),
            budget: budget(it),
        }
    }

    fn ask(&self, cx: &mut App) -> Option<Task<()>> {
        let claude = self.agents.read(cx).claude()?;
        let (asking, home) = (self.asking.clone(), self.home.clone());
        Some(cx.background_executor().spawn(async move {
            if let Some((program, environment)) = claude() {
                asking.ask(&program, &environment, &home);
            }
        }))
    }

    fn roots(&self, cx: &App) -> Vec<String> {
        let mut roots = Vec::new();
        for window in windows(cx) {
            let Ok(it) = window.read(cx) else { continue };
            let tops = it.tabs().iter().filter_map(|tab| Some(&it.checkout(tab)?.top));
            roots.extend(tops.map(|it| it.to_string_lossy().into_owned()));
        }
        roots.sort_unstable();
        roots.dedup();
        roots
    }
}

/// One for the app.
pub fn usage(
    platform: &Platform,
    processes: &Processes,
    settings: &Entity<Settings>,
    agents: &Entity<Agents>,
    panes: &Entity<Panes>,
    told: &Entity<Told>,
    cx: &mut App,
) -> Entity<Usage> {
    let home = platform.folders().path(Folder::Home).to_owned();
    let (settings, agents) = (settings.clone(), agents.clone());
    let asking = Asking::new(processes);
    let asks =
        Asks { settings: settings.clone(), agents: agents.clone(), asking, home: home.clone() };
    let environment = platform.environment();
    let variable = move |name: &str| environment.get(name).map(ToOwned::to_owned);
    let usage = Usage::new(asks, home, variable, cx);
    let changed = usage.clone();
    cx.subscribe(&settings, move |_, Changed(keys), cx| {
        let is_its = |key: &str| key.starts_with("general.usage") || key == "general.menuBarUsage";
        if keys.iter().any(|key| is_its(key)) {
            changed.update(cx, |it, cx| it.changed(cx));
        }
    })
    .detach();
    let (panes, told) = (panes.clone(), told.clone());
    cx.subscribe(&usage, move |_, warning: &Warning, cx| {
        let (id, title, body) = match warning {
            Warning::Limit(it) => (it.id.clone(), it.title.clone(), it.body.clone()),
            Warning::Budget(it) => (it.id(), it.title(), it.body()),
        };
        let name = format!("{NOTICES}{id}");
        told.update(cx, |it, cx| it.tells_all(&name, &title, &body, cx));
        if let Warning::Budget(passed) = warning {
            let offers = settings.read(cx).is_on("general.usageBudgetStop");
            marks(passed.clone(), offers, &panes, &agents, cx);
        }
    })
    .detach();
    usage
}

/// The tabs whose agents spent it say so, and where the person wants that he is asked whether
/// to stop the one of a task. Nothing is stopped by itself.
fn marks(
    passed: Passed,
    offers: bool,
    panes: &Entity<Panes>,
    agents: &Entity<Agents>,
    cx: &mut App,
) {
    let look = having(panes, agents, cx);
    let (tags, sampler) = {
        let panes = panes.read(cx);
        (panes.tags(), panes.readings().read(cx).sampler().clone())
    };
    let looked = cx.background_executor().spawn(async move {
        let all = look().into_iter().filter(|(_, it, had)| {
            let session = match had {
                Had::Named(name) => Some(name.as_str()),
                // None that is written down is its own.
                Had::Nothing => return false,
                Had::Unknown => None,
            };
            let folder = it.folder.to_string_lossy();
            log_of(it.agent).is_some_and(|agent| {
                passed.is_about(Pane { agent, session, folder: Some(&folder) })
            })
        });
        // Which process it is: it is asked about that one, whatever runs there later.
        let demand = Demand::of(&[Level::Panes(None)]);
        let snapshot = sampler.look_up(&demand, Duration::from_secs(5), |_| true);
        let id = |pane: EntityId| snapshot.as_ref()?.pane(tags.get(&pane)?)?.agent;
        let all: Vec<_> = all.map(|(pane, it, _)| (pane, it, id(pane))).collect();
        (passed, all)
    });
    cx.spawn(async move |cx| {
        let (passed, all) = looked.await;
        cx.update(|cx| {
            let words = passed.title();
            for window in windows(cx) {
                let _ = window.update(cx, |it, window, cx| {
                    let found = it.terminals().filter_map(|(tab, pane)| {
                        let id = all.iter().find(|it| it.0 == pane.entity_id())?.2;
                        Some((tab, pane.downgrade(), it.pane_of(pane)?, id))
                    });
                    let found: Vec<(TabId, _, _, _)> = found.collect();
                    for (tab, terminal, pane, runs) in found {
                        it.tell(pane, From::Budget, Mark::Waiting, &words, window, cx);
                        let runs = runs.filter(|_| offers && passed.what == What::Task);
                        if let Some((id, agent)) = runs {
                            let title = it.tabs().get(tab).map(|it| it.title().to_owned());
                            let title = title.unwrap_or_default();
                            offer(terminal, question(&title, agent.product(), &passed), id, cx);
                        }
                    }
                });
            }
        });
    })
    .detach();
}

fn question(title: &str, agent: &str, passed: &Passed) -> Question {
    let words = format!(
        "{}. {} Stop Agent… asks once more before anything is sent.",
        passed.title(),
        passed.body()
    );
    Question {
        title: format!("Stop {agent} in “{title}”?").into(),
        words: words.into(),
        answers: vec!["Stop Agent…".into(), "Keep Going".into()],
    }
}

/// Once nothing else is asked in its window: two may have passed theirs at once, and what
/// somebody else asks there isn't to be lost for it.
fn offer(terminal: WeakEntity<TerminalPane>, question: Question, id: Id, cx: &App) {
    cx.spawn(async move |cx| {
        if asks(&terminal, &question, cx).await.flatten() == Some(0) {
            in_its_window(&terminal, cx, |_, window, cx| {
                overterm_activity_page::stop(id, window, cx);
            });
        }
    })
    .detach();
}

/// To the page, from a notice of it.
pub fn show(cx: &mut App) {
    cx.activate(true);
    let front = cx.active_window().and_then(|it| it.downcast::<Workspace>());
    let Some(window) = front.or_else(|| windows(cx).pop()) else { return };
    let _ = window.update(cx, |it, window, cx| {
        window.activate_window();
        // One that is there stays, wherever the keyboard is.
        it.show_aside(USAGE.id, window, cx);
    });
}

/// Of each agent its tightest, for the item in the menu bar; the tightest of all first.
#[cfg(target_os = "macos")]
pub fn limits(usage: &Usage, now: Timestamp) -> Vec<Limit> {
    let of = |it: &Limits| {
        let gauge = tightest(std::slice::from_ref(it), now);
        // Of a window that has begun anew nothing is known but how old the figures are.
        let meter = gauge.map(|it| it.1);
        let used = meter.and_then(|it| match it.state(now) {
            State::Used { percent, .. } => Some((it.name.clone(), percent)),
            State::RolledOver => None,
        });
        let youngest = it.quotas.iter().map(|it| it.taken.age(now).unsigned_abs()).min()?;
        Some(Limit {
            agent: it.agent.name().to_owned(),
            used,
            age: (youngest >= RECENT).then_some(youngest),
            resets: meter.map(|it| it.resets(now)).filter(|it| !it.is_empty()),
        })
    };
    let mut all: Vec<Limit> = usage.limits.iter().flatten().filter_map(of).collect();
    let percent = |it: &Limit| it.used.as_ref().map_or(-1.0, |it| it.1);
    all.sort_by(|one, other| percent(other).total_cmp(&percent(one)));
    all
}
