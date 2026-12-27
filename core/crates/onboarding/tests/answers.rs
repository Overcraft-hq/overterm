//! Learning as you go, as Swift's onboarding answers it
//! (`Tests/Answers/onboarding`).

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use overterm_answers::{load, text, texts};
use overterm_onboarding::first_run::{self, Launch};
use overterm_onboarding::fresh_install::{self, Tools};
use overterm_onboarding::setup_check::{self, Action, Found, SetupFacts, SetupRow};
use overterm_onboarding::start_state::{Banner, Event, Mark, Production, StartState, Step};
use overterm_onboarding::start_text::{self, AgentStep, Facts, StartText, Theme, TipAction};
use overterm_onboarding::welcome::{self, ThemeChoice};
use overterm_onboarding::{Agent, NotificationPermission, Panel};
use overterm_settings::value::Value as Setting;
use serde_json::{Value, json};

const HOME: &str = "/home/person";
const ORIGIN: u64 = 1_800_000_000;

fn flag(input: &Value, field: &str) -> bool {
    input[field].as_bool().unwrap_or_else(|| panic!("{field}: {input}"))
}

fn launch_json(launch: &Launch) -> Value {
    match launch {
        Launch::Fresh => json!({ "fresh": true }),
        Launch::Upgraded { from } => json!({ "upgraded": from }),
        Launch::Same => json!({ "same": true }),
    }
}

#[test]
fn first_run() {
    load("onboarding", "first-run").check(|input| {
        launch_json(&first_run::decide(
            input["last"].as_str(),
            flag(input, "hasSession"),
            flag(input, "hasSettingsFile"),
            flag(input, "hasUpdateCheck"),
            text(input, "current"),
        ))
    });
}

fn names(panels: &[Panel]) -> Value {
    json!(panels.iter().map(|it| it.name()).collect::<Vec<_>>())
}

#[test]
fn a_fresh_install() {
    load("onboarding", "panels-to-hide").check(|input| {
        let tools = Tools {
            path_known: flag(input, "pathKnown"),
            docker: flag(input, "docker"),
            kubectl: flag(input, "kubectl"),
            terraform: flag(input, "terraform"),
        };
        let set = texts(input, "set");
        names(&fresh_install::panels_to_hide(tools, |key| set.iter().any(|it| it == key)))
    });
    load("onboarding", "hidden").check(|input| {
        let stored: Vec<String> = input
            .as_array()
            .expect("a list")
            .iter()
            .map(|it| it.as_str().expect("a name").to_string())
            .collect();
        let panels = fresh_install::hidden(&stored);
        json!({ "panels": names(&panels), "line": fresh_install::hidden_line(&panels) })
    });
    load("onboarding", "chooses-theme").check(|input| {
        json!(fresh_install::chooses_theme(
            flag(input, "ghostty"),
            flag(input, "settings"),
            flag(input, "available")
        ))
    });
    let configs = load("onboarding", "ghostty-config");
    configs.check(|input| {
        let (theme, includes) = fresh_install::ghostty_config(input.as_str().expect("a config"));
        json!({ "theme": theme, "includes": includes })
    });
    load("onboarding", "ghostty-sets-theme").check(|input| {
        let files: Vec<PathBuf> = texts(input, "files").into_iter().map(PathBuf::from).collect();
        let contents = input["contents"].as_object().expect("contents");
        json!(fresh_install::ghostty_sets_theme(&files, Path::new(HOME), |path| {
            // The files Swift named, by `/`: on Windows the paths asked for
            // are Windows' own, `\` between the parts.
            let path = path.to_string_lossy();
            let path = if cfg!(windows) { path.replace('\\', "/") } else { path.into_owned() };
            contents.get(&path).and_then(Value::as_str).map(str::to_string)
        }))
    });
}

#[test]
fn the_welcome_sheet() {
    load("onboarding", "welcome-lines").check(|input| {
        json!(welcome::line(Panel::from_name(input.as_str().expect("a panel")).expect("a panel")))
    });
    load("onboarding", "theme-choice").check(|input| {
        let choice = ThemeChoice::ALL
            .into_iter()
            .find(|it| it.name() == input.as_str().expect("a choice"))
            .expect("a choice");
        let settings: Vec<Value> = choice
            .settings()
            .into_iter()
            .map(|(key, value)| match value {
                Some(Setting::String(text)) => json!([key, text]),
                Some(Setting::Bool(flag)) => json!([key, flag]),
                None => json!([key, null]),
                Some(_) => json!([key, "other"]),
            })
            .collect();
        json!({ "title": choice.title(), "themes": choice.themes(), "settings": settings })
    });
    load("onboarding", "theme").check(|input| {
        let theme = Theme {
            dark: text(input, "dark").into(),
            light: text(input, "light").into(),
            follows: flag(input, "follows"),
            ghostty_config: flag(input, "ghosttyConfig"),
        };
        json!({
            "current": ThemeChoice::current(&theme.dark, &theme.light, theme.follows).map(ThemeChoice::name),
            "note": welcome::theme_note(&theme),
            "line": start_text::theme_line(&theme),
        })
    });
}

fn date(seconds: f64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(ORIGIN) + Duration::from_secs_f64(seconds)
}

fn seconds(date: Option<SystemTime>) -> Value {
    date.map_or(Value::Null, |it| {
        let value = it
            .duration_since(SystemTime::UNIX_EPOCH + Duration::from_secs(ORIGIN))
            .expect("after")
            .as_secs_f64();
        if value.fract() == 0.0 { json!(value as i64) } else { json!(value) }
    })
}

fn mark_name(mark: Mark) -> &'static str {
    match mark {
        Mark::Waiting => "waiting",
        Mark::Done => "done",
        Mark::Failed => "failed",
    }
}

fn banner_json(banner: Option<&Banner>) -> Value {
    match banner {
        None => Value::Null,
        Some(Banner::NeedsYou { tab, mark, id }) => {
            json!({ "needsYou": tab, "mark": mark_name(*mark), "id": id })
        }
        Some(Banner::Production(Production::Kubernetes { context })) => {
            json!({ "kubernetes": context })
        }
        Some(Banner::Production(Production::Terraform { root })) => json!({ "terraform": root }),
        Some(Banner::AgentTools) => json!({ "agentTools": true }),
    }
}

fn state_json(state: &StartState) -> Value {
    let steps: serde_json::Map<String, Value> = state
        .steps
        .iter()
        .map(|(step, date)| (step.name().to_string(), seconds(Some(*date))))
        .collect();
    json!({
        "steps": steps,
        "card": state.card.map(|it| it.name()),
        "tips": state.tips,
        "asked": state.asked,
        "tipsSeen": state.stored_tips(),
        "paletteOpens": state.palette_opens,
        "fresh": state.fresh,
        "banner": banner_json(state.banner.as_ref()),
        "placedAt": seconds(state.banner_placed_at),
        "displaced": banner_json(state.displaced.as_ref()),
        "waiting": state.waiting.iter().map(|it| banner_json(Some(it))).collect::<Vec<_>>(),
        "bannerThisLaunch": state.banner_this_launch,
        "paletteTip": state.palette_tip,
        "blocked": state.blocked,
        "inFront": state.in_front,
        "doneCount": state.done_count(),
        "current": state.current().map(Step::name),
        "isShown": state.is_shown(),
        "holdsAsk": state.holds_notification_ask(),
        "shown": banner_json(state.shown_banner()),
        "allDone": state.all_done(),
    })
}

fn mark(name: &str) -> Mark {
    match name {
        "waiting" => Mark::Waiting,
        "done" => Mark::Done,
        _ => Mark::Failed,
    }
}

fn event(op: &Value) -> Event {
    let id = op["id"].as_str().map(str::to_string);
    match text(op, "event") {
        "inRepository" => Event::InRepository,
        "agentChosen" => Event::AgentChosen,
        "agentTabStarted" => Event::AgentTabStarted,
        "taskCreated" => Event::TaskCreated,
        "inboxOpened" => Event::InboxOpened { waiting: flag(op, "waiting") },
        "waitingTabSelected" => Event::WaitingTabSelected(id),
        "changesShown" => Event::ChangesShown,
        "markRaised" => {
            Event::MarkRaised { mark: mark(text(op, "mark")), tab: text(op, "tab").into(), id }
        }
        "kubernetes" => {
            Event::ProductionPane(Production::Kubernetes { context: text(op, "context").into() })
        }
        "terraform" => {
            Event::ProductionPane(Production::Terraform { root: text(op, "root").into() })
        }
        _ => Event::PaletteOpened,
    }
}

#[test]
fn the_start_card() {
    load("onboarding", "start-state").check(|input| {
        let mut state = StartState::default();
        let mut placed = Vec::new();
        for op in input["operations"].as_array().expect("operations") {
            let at = date(op["at"].as_f64().unwrap_or(0.0));
            match text(op, "op") {
                "launched" => {
                    let launch = match text(op, "launch") {
                        "fresh" => Launch::Fresh,
                        "upgraded" => Launch::Upgraded { from: Some("1.6.9".into()) },
                        _ => Launch::Same,
                    };
                    state = state.launched(&launch);
                }
                "apply" => {
                    let (next, tip) = state.apply(&event(op), at);
                    state = next;
                    placed.push(banner_json(tip.as_ref()));
                }
                "dismiss" => {
                    let (next, tip) = state.dismissing_tip(at);
                    state = next;
                    placed.push(banner_json(tip.as_ref()));
                }
                "room" => {
                    let (next, tip) = state.with_room(flag(op, "blocked"), flag(op, "inFront"), at);
                    state = next;
                    placed.push(banner_json(tip.as_ref()));
                }
                "reset" => state = state.resetting_tips(),
                "gettingStarted" => state = state.getting_started(),
                "toggled" => state = state.toggled(),
                "closed" => state = state.closed(),
                "tips" => state = state.with_tips(flag(op, "on")),
                other => panic!("no such operation: {other}"),
            }
        }
        json!({ "state": state_json(&state), "placed": placed })
    });
    load("onboarding", "stored").check(|input| {
        let steps: Vec<(String, Option<SystemTime>)> = input["steps"]
            .as_object()
            .expect("steps")
            .iter()
            .map(|(name, at)| (name.clone(), at.as_f64().map(date)))
            .collect();
        state_json(&StartState::stored(
            input["card"].as_str(),
            &steps,
            flag(input, "tips"),
            &texts(input, "tipsSeen"),
            input["paletteOpens"].as_i64().expect("paletteOpens"),
        ))
    });
}

fn setup_facts(input: &Value) -> SetupFacts {
    let mut facts = SetupFacts::new(flag(input, "shellAnswered"));
    if let Some(agents) = input["agents"].as_object() {
        for (name, value) in agents {
            let Some(agent) = Agent::from_name(name) else { continue };
            let found = match value {
                Value::Object(found) => Found::Found {
                    path: found["path"].as_str().expect("a path").into(),
                    on_path: found["onPath"].as_bool().expect("onPath"),
                },
                Value::String(it) if it == "missing" => Found::Missing,
                _ => Found::Unknown,
            };
            facts.agents.insert(agent, found);
        }
    }
    facts.used_before = input["usedBefore"]
        .as_array()
        .map(|it| it.iter().filter_map(|it| Agent::from_name(it.as_str()?)).collect())
        .unwrap_or_default();
    facts.developer_tools = input["developerTools"].as_bool().unwrap_or(true);
    facts.gh = input["gh"].as_str().map(str::to_string);
    facts.gh_on_path = input["ghOnPath"].as_str().map(str::to_string);
    facts.gemini_system_defaults = input["gemini"].as_bool().unwrap_or(false);
    facts.notifications = input["notifications"].as_str().and_then(permission);
    facts.tool_groups =
        input["toolGroups"].as_u64().map_or(0, |it| usize::try_from(it).expect("a count"));
    facts.bridge_serving = input["serving"].as_bool().unwrap_or(false);
    facts
}

fn permission(name: &str) -> Option<NotificationPermission> {
    match name {
        "notAsked" => Some(NotificationPermission::NotAsked),
        "allowed" => Some(NotificationPermission::Allowed),
        "denied" => Some(NotificationPermission::Denied),
        _ => None,
    }
}

fn row_json(row: &SetupRow) -> Value {
    let action = match &row.action {
        None => Value::Null,
        Some(Action::Command(text)) => json!({ "command": text }),
        Some(Action::Page(url)) => json!({ "page": url }),
        Some(Action::Settings(section, key)) => json!({ "settings": section.title(), "key": key }),
        Some(Action::AllowNotifications) => json!({ "allowNotifications": true }),
    };
    json!({
        "id": row.id.key(),
        "title": row.title,
        "detail": row.detail,
        "found": row.found,
        "problem": row.is_problem,
        "looked": row.looked,
        "action": action,
        "more": row.more,
    })
}

fn keys(input: &Value) -> BTreeMap<String, String> {
    input["keys"]
        .as_object()
        .expect("keys")
        .iter()
        .map(|(command, key)| (command.clone(), key.as_str().expect("a key").to_string()))
        .collect()
}

#[test]
fn the_cards_words_and_the_setup_check() {
    load("onboarding", "start-text").check(|input| {
        let text = StartText::new(keys(input));
        let facts = Facts {
            in_repository: flag(input, "inRepository"),
            setup: (!input["setup"].is_null()).then(|| setup_facts(&input["setup"])),
            task_agent: overterm_answers::text(input, "taskAgent").into(),
            any_needs_you: flag(input, "inRepository"),
        };
        let steps: Vec<Value> = Step::ALL
            .into_iter()
            .map(|step| {
                let button = text.button(step, &facts).map_or(Value::Null, |it| {
                    json!({
                        "title": it.title,
                        "command": it.command,
                        "key": it.key,
                        "disabled": it.disabled_reason,
                        "label": it.accessibility_label(),
                    })
                });
                json!({ "title": start_text::title(step), "line": text.line(step, &facts), "button": button })
            })
            .collect();
        json!({ "steps": steps, "shellOnly": facts.shell_only(), "done": text.done_line() })
    });
    load("onboarding", "tips").check(|input| {
        let text = StartText::new(keys(input));
        if let Some(ghostty) = input["paletteTip"].as_bool() {
            return json!(text.palette_tip(ghostty));
        }
        let raw = &input["banner"];
        let banner = if let Some(tab) = raw["needsYou"].as_str() {
            Banner::NeedsYou { tab: tab.into(), mark: mark(text_of(raw, "mark")), id: raw["id"].as_str().map(str::to_string) }
        } else if let Some(context) = raw["kubernetes"].as_str() {
            Banner::Production(Production::Kubernetes { context: context.into() })
        } else if let Some(root) = raw["terraform"].as_str() {
            Banner::Production(Production::Terraform { root: root.into() })
        } else {
            Banner::AgentTools
        };
        let permission = input["permission"].as_str().and_then(permission);
        let buttons: Vec<Value> = start_text::tip_buttons(&banner, permission)
            .into_iter()
            .map(|button| {
                let action = match button.action {
                    TipAction::OpenInbox => json!("openInbox"),
                    TipAction::AllowNotifications => json!("allowNotifications"),
                    TipAction::Settings(section, key) => json!({ "settings": section.title(), "key": key }),
                    TipAction::Dismiss => json!("dismiss"),
                    TipAction::TurnOffTips => json!("turnOffTips"),
                };
                json!({ "title": button.title, "action": action, "id": button.id })
            })
            .collect();
        json!({ "words": text.tip(&banner), "offer": start_text::tip_offer(&banner, permission), "buttons": buttons })
    });
    load("onboarding", "setup").check(|input| {
        let facts = setup_facts(input);
        let step = match start_text::agent_step(Some(&facts)) {
            AgentStep::Asking => json!("asking"),
            AgentStep::NoAnswer => json!("noAnswer"),
            AgentStep::NoneFound => json!("noneFound"),
            AgentStep::Choose(choices) => json!(choices.iter().map(|it| json!([it.value, it.title])).collect::<Vec<_>>()),
        };
        json!({
            "rows": setup_check::rows(&facts, HOME).iter().map(row_json).collect::<Vec<_>>(),
            "agentStep": step,
            "problems": start_text::problems(Some(&facts), HOME).iter().map(|it| it.id.key()).collect::<Vec<_>>(),
            "found": facts.agents_found().iter().map(|it| it.name()).collect::<Vec<_>>(),
        })
    });
    load("onboarding", "choice-title")
        .check(|input| json!(start_text::choice_title(input.as_str().expect("a choice"))));
    load("onboarding", "duration")
        .check(|input| json!(setup_check::duration(input.as_f64().expect("seconds"))));
    load("onboarding", "step-times").check(|input| {
        let steps: BTreeMap<Step, SystemTime> = input["steps"]
            .as_object()
            .expect("steps")
            .iter()
            .map(|(name, at)| {
                (Step::from_name(name).expect("a step"), date(at.as_f64().expect("seconds")))
            })
            .collect();
        json!(setup_check::step_times(&steps, input["firstLaunch"].as_f64().map(date)))
    });
    load("onboarding", "collapsed").check(|input| {
        let steps = input
            .as_array()
            .expect("steps")
            .iter()
            .enumerate()
            .map(|(at, name)| {
                (Step::from_name(name.as_str().expect("a step")).expect("a step"), date(at as f64))
            })
            .collect();
        json!(start_text::collapsed(&StartState::new(steps, None, true, false, BTreeSet::new(), 0)))
    });
}

fn text_of<'a>(input: &'a Value, field: &str) -> &'a str {
    overterm_answers::text(input, field)
}
