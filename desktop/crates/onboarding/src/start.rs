//! The app's one learner (Swift's `Start`): the Start card's state, kept, and told what
//! happened by one-line [`note`] calls where the work is done. A call carries no logic of
//! its own: `overterm-onboarding`'s `StartState` has the rules.
//!
//! - **Kept beside the settings, never in them** (`onboarding.json`, by the Swift app's
//!   defaults' keys): agents write the settings and people carry them along. Nothing about
//!   the person's files, folders or commands is kept, nor what the probe found.
//! - **Inert in an isolated run** — every scenario would otherwise look like a first launch
//!   — unless the run asks for it (the onboarding scenario).
//! - **The windows draw it from here** (`card`): every change redraws them.

use std::collections::BTreeSet;
use std::rc::Rc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use gpui::{App, AppContext as _, Context, Entity, Global, Task};
use overterm_onboarding::first_run::Launch;
use overterm_onboarding::fresh_install::{self, THEME_KEYS};
use overterm_onboarding::setup_check::SetupFacts;
use overterm_onboarding::start_state::{Banner, Card, Event, StartState};
use overterm_onboarding::start_text::Theme;
use overterm_onboarding::{NotificationPermission, Panel};
use overterm_settings::value::Value;
use serde_json::{Map, Value as Json};

use crate::{Permission, Read, Write};

pub const CARD_KEY: &str = "onboarding.card";
pub const STEPS_KEY: &str = "onboarding.steps";
pub const TIPS_SEEN_KEY: &str = "onboarding.tipsSeen";
pub const PALETTE_OPENS_KEY: &str = "onboarding.paletteOpens";
/// When a fresh install first launched: what the Setup page's step times count from.
pub const FIRST_LAUNCH_KEY: &str = "onboarding.firstLaunch";
/// In an isolated run's `onboarding.json`: the onboarding scenario's run, which is
/// active, and the launch it begins with.
pub const SCENARIO_KEY: &str = "e2e.onboarding";

/// What is kept: written to `onboarding.json`, the rest of it as it was.
pub type Keep = Rc<dyn Fn(Vec<(&'static str, Option<Json>)>, &mut App)>;
/// What the probe found; `again`: the shell asked again (Check Again).
pub type Probe = Rc<dyn Fn(bool, &mut App) -> Task<SetupFacts>>;

/// What the learner reads and writes of the app's.
#[derive(Clone)]
pub struct Ground {
    /// A setting as it is now.
    pub read: Read,
    /// A setting written; none takes it back to its default.
    pub write: Write,
    pub keep: Keep,
    pub probe: Probe,
    /// The person's home, for the rows' `~`.
    pub home: String,
    /// Notifications as the system says now; none where it isn't read.
    pub permission: Permission,
    /// The clock steps are dated by; a test's own.
    pub now: Rc<dyn Fn() -> SystemTime>,
}

pub struct Start {
    active: bool,
    state: StartState,
    /// What the probe found for the second step; none until it has been asked.
    setup: Option<SetupFacts>,
    probing: Option<Task<()>>,
    /// The panels a fresh install hid, their tool not found.
    hidden_at_install: Vec<Panel>,
    /// The fresh install's look at the computer is done.
    panels_decided: bool,
    /// The person's Ghostty config names a theme.
    ghostty_theme: bool,
    first_launch: Option<SystemTime>,
    ground: Ground,
}

struct Learner(Entity<Start>);

impl Global for Learner {}

/// What happened, told to the app's learner: nothing while there is none or it is inert.
pub fn note(event: Event, cx: &mut App) {
    if let Some(start) = learner(cx) {
        start.update(cx, |it, cx| it.note(event, cx));
    }
}

/// The app's learner, once it was made.
pub fn learner(cx: &App) -> Option<Entity<Start>> {
    cx.try_global::<Learner>().map(|it| it.0.clone())
}

fn seconds(time: SystemTime) -> f64 {
    time.duration_since(UNIX_EPOCH).map(|it| it.as_secs_f64()).unwrap_or_default()
}

fn time(seconds: f64) -> Option<SystemTime> {
    (seconds.is_finite() && seconds >= 0.0).then(|| UNIX_EPOCH + Duration::from_secs_f64(seconds))
}

impl Start {
    /// The app's learner from what `onboarding.json` holds; `active`: the person's app,
    /// or the onboarding scenario's run.
    pub fn install(
        active: bool,
        kept: &Map<String, Json>,
        ground: Ground,
        cx: &mut App,
    ) -> Entity<Start> {
        let tips = (ground.read)("general.tips", cx).and_then(|it| it.as_bool()).unwrap_or(true);
        let steps: Vec<(String, Option<SystemTime>)> = kept
            .get(STEPS_KEY)
            .and_then(Json::as_object)
            .map(|it| it.iter().map(|(k, v)| (k.clone(), v.as_f64().and_then(time))).collect())
            .unwrap_or_default();
        let seen: Vec<String> = kept
            .get(TIPS_SEEN_KEY)
            .and_then(Json::as_array)
            .map(|it| it.iter().filter_map(|it| it.as_str().map(str::to_owned)).collect())
            .unwrap_or_default();
        let state = StartState::stored(
            kept.get(CARD_KEY).and_then(Json::as_str),
            &steps,
            tips,
            &seen,
            kept.get(PALETTE_OPENS_KEY).and_then(Json::as_i64).unwrap_or(0),
        );
        let hidden: Vec<String> = kept
            .get(fresh_install::PANELS_HIDDEN_KEY)
            .and_then(Json::as_array)
            .map(|it| it.iter().filter_map(|it| it.as_str().map(str::to_owned)).collect())
            .unwrap_or_default();
        let start = cx.new(|_| Start {
            active,
            state,
            setup: None,
            probing: None,
            hidden_at_install: fresh_install::hidden(&hidden),
            panels_decided: kept.contains_key(fresh_install::PANELS_DECIDED_KEY),
            ghostty_theme: false,
            first_launch: kept.get(FIRST_LAUNCH_KEY).and_then(Json::as_f64).and_then(time),
            ground,
        });
        cx.set_global(Learner(start.clone()));
        start
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    pub fn state(&self) -> &StartState {
        &self.state
    }

    pub fn setup(&self) -> Option<&SetupFacts> {
        self.setup.as_ref()
    }

    pub fn home(&self) -> &str {
        &self.ground.home
    }

    pub fn first_launch(&self) -> Option<SystemTime> {
        self.first_launch
    }

    pub(crate) fn permission(&self, cx: &App) -> Option<NotificationPermission> {
        (self.ground.permission)(cx)
    }

    /// `agents.newTaskAgent` as Settings has it: an agent's name, or "shell".
    pub fn task_agent(&self, cx: &App) -> String {
        let value = (self.ground.read)("agents.newTaskAgent", cx);
        value.and_then(|it| it.as_str().map(str::to_owned)).unwrap_or_else(|| "claude".into())
    }

    pub fn is_on(&self, panel: Panel, cx: &App) -> bool {
        let Some(key) = panel.toggle_key() else { return true };
        (self.ground.read)(key, cx).and_then(|it| it.as_bool()).unwrap_or(true)
    }

    /// The panels a fresh install hid that are still off: what the card's line names.
    pub fn still_hidden(&self, cx: &App) -> Vec<Panel> {
        self.hidden_at_install.iter().copied().filter(|it| !self.is_on(*it, cx)).collect()
    }

    /// The panels a fresh install hid, their tool not found: what the welcome sheet says.
    pub fn hidden_at_install(&self) -> &[Panel] {
        &self.hidden_at_install
    }

    pub fn panels_decided(&self) -> bool {
        self.panels_decided
    }

    /// The terminal's theme, for the done state's line.
    pub fn theme(&self, cx: &App) -> Theme {
        let word = |key| (self.ground.read)(key, cx).and_then(|it| it.as_str().map(str::to_owned));
        let follows = (self.ground.read)("appearance.followSystemAppearance", cx)
            .and_then(|it| it.as_bool())
            .unwrap_or(false);
        Theme {
            dark: word(THEME_KEYS[0]).unwrap_or_default(),
            light: word(THEME_KEYS[1]).unwrap_or_default(),
            follows,
            ghostty_config: self.ghostty_theme,
        }
    }

    /// What was read of the Ghostty config: whether it names a theme.
    pub fn ghostty_theme_read(&mut self, sets: bool, cx: &mut Context<Self>) {
        self.ghostty_theme = sets;
        self.changed(cx);
    }

    /// The banner tip showing now, if any.
    pub fn banner(&self) -> Option<&Banner> {
        if self.active { self.state.shown_banner() } else { None }
    }

    /// Whether the card is in the sidebar.
    pub fn is_shown(&self) -> bool {
        self.active && self.state.is_shown()
    }

    /// The palette's showing just now says T3.
    pub fn palette_tip(&self) -> bool {
        self.active && self.state.palette_tip
    }

    /// Whether the notification ask waits for T1's button.
    pub fn holds_notification_ask(&self) -> bool {
        self.active && self.state.holds_notification_ask()
    }

    // What happened.

    pub fn note(&mut self, event: Event, cx: &mut Context<Self>) {
        if !self.active {
            return;
        }
        let now = (self.ground.now)();
        let (next, _) = self.state.apply(&event, now);
        self.update(next, cx);
    }

    /// This launch, once the window shows: a fresh install's card open, an open one
    /// collapsed after the first launch, none after an update.
    pub fn begin(&mut self, launch: &Launch, cx: &mut Context<Self>) {
        if !self.active {
            return;
        }
        if *launch == Launch::Fresh && self.first_launch.is_none() {
            let now = (self.ground.now)();
            self.first_launch = Some(now);
            (self.ground.keep)(vec![(FIRST_LAUNCH_KEY, Some(seconds(now).into()))], cx);
        }
        let next = self.state.launched(launch);
        self.update(next, cx);
    }

    /// The banner's ×.
    pub fn dismiss_tip(&mut self, cx: &mut Context<Self>) {
        if self.active {
            let (next, _) = self.state.dismissing_tip((self.ground.now)());
            self.update(next, cx);
        }
    }

    /// What covers a tip's place, and whether the app is in front.
    pub fn room(&mut self, blocked: bool, in_front: bool, cx: &mut Context<Self>) {
        if self.active && (blocked != self.state.blocked || in_front != self.state.in_front) {
            let (next, _) = self.state.with_room(blocked, in_front, (self.ground.now)());
            self.update(next, cx);
        }
    }

    /// Help ▸ Reset Tips.
    pub fn reset_tips(&mut self, cx: &mut Context<Self>) {
        if self.active {
            let next = self.state.resetting_tips();
            self.update(next, cx);
        }
    }

    /// Help ▸ Getting Started.
    pub fn getting_started(&mut self, cx: &mut Context<Self>) {
        if self.active {
            let next = self.state.getting_started();
            self.update(next, cx);
        }
    }

    /// The chevron, or the collapsed row.
    pub fn toggle(&mut self, cx: &mut Context<Self>) {
        if self.active {
            let next = self.state.toggled();
            self.update(next, cx);
        }
    }

    /// × or Done: gone for good.
    pub fn close(&mut self, cx: &mut Context<Self>) {
        if self.active {
            let next = self.state.closed();
            self.update(next, cx);
        }
    }

    /// Turn Off Tips: `general.tips` off — the card and every tip go.
    pub fn turn_off_tips(&mut self, cx: &mut Context<Self>) {
        if !self.active {
            return;
        }
        (self.ground.write)("general.tips", Some(Value::Bool(false)), cx);
        let next = self.state.with_tips(false);
        self.update(next, cx);
    }

    /// The second step's choice: what New Task starts, where Settings ▸ Agents writes it.
    pub fn choose_agent(&mut self, value: &str, cx: &mut Context<Self>) {
        if !self.active {
            return;
        }
        (self.ground.write)("agents.newTaskAgent", Some(Value::String(value.to_owned())), cx);
        self.note(Event::AgentChosen, cx);
    }

    /// A done-state tick: the panel's own setting.
    pub fn set_panel(&mut self, panel: Panel, on: bool, cx: &mut Context<Self>) {
        let Some(key) = panel.toggle_key().filter(|_| self.active) else { return };
        (self.ground.write)(key, Some(Value::Bool(on)), cx);
        self.changed(cx);
    }

    /// The hidden line's Show: each panel it hid that is still off, back to its default.
    pub fn show_hidden(&mut self, cx: &mut Context<Self>) {
        if !self.active {
            return;
        }
        for panel in self.still_hidden(cx) {
            if let Some(key) = panel.toggle_key() {
                (self.ground.write)(key, None, cx);
            }
        }
        self.changed(cx);
    }

    /// The fresh install's decision, made: the panels it hid.
    pub fn panels_hidden(&mut self, hidden: Vec<Panel>, cx: &mut Context<Self>) {
        self.hidden_at_install = hidden;
        self.panels_decided = true;
        self.changed(cx);
    }

    /// Asks the probe while the second step shows: once, and again while the shell
    /// hasn't answered; `force`: Check Again.
    pub fn probe(&mut self, force: bool, cx: &mut Context<Self>) {
        let answered = self.setup.as_ref().is_some_and(|it| it.shell_answered);
        if !self.active || self.probing.is_some() || !force && answered {
            return;
        }
        let asked = (self.ground.probe)(force, cx);
        self.probing = Some(cx.spawn(async move |this, cx| {
            let facts = asked.await;
            let _ = this.update(cx, |this, cx| {
                this.setup = Some(facts);
                this.probing = None;
                this.changed(cx);
            });
        }));
    }

    /// Whether the probe is asking now.
    pub fn is_probing(&self) -> bool {
        self.probing.is_some()
    }

    /// Some settings changed.
    pub fn settings_changed(&mut self, keys: &BTreeSet<&'static str>, cx: &mut Context<Self>) {
        if keys.contains("general.tips") {
            let on = (self.ground.read)("general.tips", cx).and_then(|it| it.as_bool());
            let next = self.state.with_tips(on.unwrap_or(true));
            self.update(next, cx);
        }
        if keys.contains("agents.newTaskAgent") {
            self.note(Event::AgentChosen, cx);
        }
        let toggles = Panel::ALL.iter().filter_map(|it| it.toggle_key());
        let looks = THEME_KEYS.iter().copied();
        if toggles.chain(looks).any(|it| keys.contains(it)) {
            self.changed(cx);
        }
    }

    // Keeping.

    fn update(&mut self, next: StartState, cx: &mut Context<Self>) {
        if next == self.state {
            return;
        }
        let kept = next.card != self.state.card || next.steps != self.state.steps;
        let tips_kept = next.tips_seen != self.state.tips_seen
            || next.palette_opens != self.state.palette_opens;
        let mut writes: Vec<(&'static str, Option<Json>)> = Vec::new();
        if tips_kept {
            let seen: Vec<Json> = next.stored_tips().into_iter().map(Json::from).collect();
            writes.push((TIPS_SEEN_KEY, Some(seen.into())));
            writes.push((PALETTE_OPENS_KEY, Some(next.palette_opens.into())));
        }
        if kept {
            writes.push((CARD_KEY, next.card.map(|it| Card::name(it).into())));
            let steps: Map<String, Json> = next
                .stored_steps()
                .into_iter()
                .map(|(name, date)| (name.to_owned(), seconds(date).into()))
                .collect();
            writes.push((STEPS_KEY, Some(steps.into())));
        }
        self.state = next;
        if !writes.is_empty() {
            (self.ground.keep)(writes, cx);
        }
        self.changed(cx);
    }

    fn changed(&mut self, cx: &mut Context<Self>) {
        cx.notify();
        // The windows draw the card and the tip from here.
        cx.refresh_windows();
    }
}
