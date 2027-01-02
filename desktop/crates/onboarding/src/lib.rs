//! Learning as you go (issue-tracker#189): the Start card and the tips (`start`, `card`),
//! the Setup page (`setup`), and the welcome sheet a fresh install opens with, once (Swift's
//! `Welcome`, `WelcomeView`): which panels the person uses and how it should look. Every choice is the
//! setting itself, written as it is pressed — Continue only closes the sheet — so there is
//! nothing to save, and Settings changes each one later. Its words and the looks' settings are
//! `overterm-onboarding`'s; whether this start is a fresh install's first, and remembering that
//! the sheet was offered, the app's.
//!
//! - **Laid over the window**, the keyboard in it: ↑ ↓ ← → move, Space turns a panel on or off
//!   or picks a look, Return or Esc is Continue.
//! - **A panel whose tool isn't on this computer** says so under its name (the fresh install's
//!   look at the computer, `fresh_install::panels_to_hide`); it can still be turned on.

mod card;
mod setup;
mod start;
#[cfg(test)]
mod tests;

pub use card::{Acts, palette_tip, slots};
pub use setup::{Ground as SetupGround, PanelsRead, show as show_setup};
pub use start::{FIRST_LAUNCH_KEY, Ground, Keep, Probe, SCENARIO_KEY, Start, learner, note};

use std::collections::BTreeMap;
use std::rc::Rc;
use std::time::SystemTime;

use gpui::accesskit::Role;
use gpui::{
    App, AppContext as _, Context, DismissEvent, EventEmitter, FocusHandle, Focusable, FontWeight,
    KeyDownEvent, MouseDownEvent, Pixels, Render, SharedString, Stateful, Window, deferred, div,
    prelude::*, px,
};
use overterm_e2e::Node;
use overterm_onboarding::start_state::Step;
use overterm_onboarding::start_text::{PITCH, PRIVACY};
use overterm_onboarding::welcome::{
    self, CHECK_SETUP, DONE, MORE_THEMES, PANELS, PANELS_LINE, PANELS_TITLE, THEME_TITLE, TITLE,
    ThemeChoice,
};
use overterm_onboarding::{NotificationPermission, Panel, Section};
use overterm_settings::value::Value;
use overterm_window::{ChromeTheme, Workspace, over_card, over_ground, over_keys};

const WIDE: Pixels = px(720.0);
const HIGH: Pixels = px(600.0);

const MAC: bool = cfg!(target_os = "macos");

/// A setting as it is now.
pub type Read = Rc<dyn Fn(&str, &App) -> Option<Value>>;
/// A setting written; none takes it back to its default.
pub type Write = Rc<dyn Fn(&'static str, Option<Value>, &mut App)>;
/// Somewhere else in the window.
pub type Go = Rc<dyn Fn(&mut Window, &mut App)>;
/// Something of the app's done.
pub type Does = Rc<dyn Fn(&mut App)>;
/// A command by its name in the file of a person's keys.
pub type Command = Rc<dyn Fn(&str, &mut Window, &mut App)>;
/// A Settings page, at a setting where one is named.
pub type ToSettings = Rc<dyn Fn(Section, Option<&str>, &mut Window, &mut App)>;
/// The key a command is on now, as a person reads it.
pub type KeyOf = Rc<dyn Fn(&str, &App) -> Option<String>>;
/// A line given to the window: copied, or typed into a new tab.
pub type Line = Rc<dyn Fn(String, &mut Window, &mut App)>;
/// An address opened in the system's browser.
pub type OpenUrl = Rc<dyn Fn(&str, &mut App)>;
/// The steps done and when, and when a fresh install first launched.
pub type Steps = Rc<dyn Fn(&App) -> (BTreeMap<Step, SystemTime>, Option<SystemTime>)>;
/// Notifications as the system says now; none where it isn't read.
pub type Permission = Rc<dyn Fn(&App) -> Option<NotificationPermission>>;
/// The panels whose tool wasn't found on this computer, as it is known now.
pub type NotFound = Rc<dyn Fn(&App) -> Vec<Panel>>;

/// What the sheet reads and writes: the app's settings, and where its two buttons go.
#[derive(Clone)]
pub struct Choices {
    /// A setting as it is now.
    pub read: Read,
    /// A setting written; none takes it back to its default.
    pub write: Write,
    /// The panels whose tool wasn't found on this computer, as it is known now.
    pub not_found: NotFound,
    /// Settings ▸ Themes, the sheet closed first.
    pub more_themes: Go,
    /// The setup check, the sheet closed first; none where there is none yet.
    pub check_setup: Option<Go>,
}

/// Where the keyboard is on the sheet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Place {
    Panel(usize),
    Look(usize),
    Continue,
}

pub struct Welcome {
    choices: Choices,
    theme: ChromeTheme,
    focus: FocusHandle,
    place: Place,
}

impl EventEmitter<DismissEvent> for Welcome {}

impl Focusable for Welcome {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// Lays the sheet over the window.
pub fn show(
    workspace: &mut Workspace,
    choices: Choices,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let theme = *workspace.theme();
    let view =
        cx.new(|cx| Welcome { choices, theme, focus: cx.focus_handle(), place: Place::Panel(0) });
    workspace.lay_over(&view, window, cx);
    let described = view.downgrade();
    workspace.describe_over(move |_, cx| {
        described
            .upgrade()
            .map_or_else(|| Node::new("welcome").id("welcome"), |it| it.read(cx).describe(cx))
    });
}

impl Welcome {
    fn is_on(&self, panel: Panel, cx: &App) -> bool {
        let Some(key) = panel.toggle_key() else { return true };
        let value = (self.choices.read)(key, cx);
        value.and_then(|it| it.as_bool()).unwrap_or(false)
    }

    /// The look the settings amount to, if one of the three.
    fn look(&self, cx: &App) -> Option<ThemeChoice> {
        let word =
            |key: &str| (self.choices.read)(key, cx).and_then(|it| it.as_str().map(str::to_owned));
        let follows = (self.choices.read)("appearance.followSystemAppearance", cx)
            .and_then(|it| it.as_bool())
            .unwrap_or(false);
        let (dark, light) = (word("appearance.theme"), word("appearance.themeLight"));
        ThemeChoice::current(&dark.unwrap_or_default(), &light.unwrap_or_default(), follows)
    }

    /// A panel turned on or off: its setting, at once.
    pub fn toggle(&mut self, panel: Panel, cx: &mut Context<Self>) {
        let Some(key) = panel.toggle_key() else { return };
        let on = !self.is_on(panel, cx);
        (self.choices.write)(key, Some(Value::Bool(on)), cx);
        cx.notify();
    }

    /// A look picked: its settings, at once.
    pub fn pick(&mut self, look: ThemeChoice, cx: &mut Context<Self>) {
        for (key, value) in look.settings() {
            (self.choices.write)(key, value, cx);
        }
        cx.notify();
    }

    fn done(&mut self, cx: &mut Context<Self>) {
        cx.emit(DismissEvent);
    }

    /// One of its two buttons: the sheet closed, then where it goes.
    fn leave(&mut self, to: Go, window: &mut Window, cx: &mut Context<Self>) {
        cx.emit(DismissEvent);
        window.defer(cx, move |window, cx| to(window, cx));
    }

    fn step(&mut self, across: isize, down: isize) {
        let panels = PANELS.len().cast_signed();
        let looks = ThemeChoice::ALL.len().cast_signed();
        self.place = match self.place {
            // Two panels a row.
            Place::Panel(at) => {
                let at = at.cast_signed() + across + down * 2;
                match at {
                    at if at < 0 => Place::Panel(0),
                    at if at >= panels => Place::Look(0),
                    at => Place::Panel(at.cast_unsigned()),
                }
            }
            Place::Look(at) => {
                let at = at.cast_signed() + across;
                match (down, at) {
                    (-1, _) => Place::Panel((PANELS.len() - 1).min(PANELS.len() - 2)),
                    (1, _) => Place::Continue,
                    (_, at) if at < 0 => Place::Look(0),
                    (_, at) if at >= looks => Place::Look(ThemeChoice::ALL.len() - 1),
                    (_, at) => Place::Look(at.cast_unsigned()),
                }
            }
            Place::Continue if down < 0 => Place::Look(0),
            Place::Continue => Place::Continue,
        };
    }

    fn key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "left" => self.step(-1, 0),
            "right" => self.step(1, 0),
            "up" => self.step(0, -1),
            "down" => self.step(0, 1),
            "space" => match self.place {
                Place::Panel(at) => self.toggle(PANELS[at], cx),
                Place::Look(at) => self.pick(ThemeChoice::ALL[at], cx),
                Place::Continue => self.done(cx),
            },
            "enter" | "escape" => self.done(cx),
            _ => return,
        }
        cx.notify();
        let _ = window;
        cx.stop_propagation();
    }

    pub(crate) fn describe(&self, cx: &App) -> Node {
        let mut node = Node::new("welcome").id("welcome").text(TITLE);
        for (at, panel) in PANELS.into_iter().enumerate() {
            let mut tile = Node::new("switch")
                .id(&format!("welcome.panel.{}", panel.name()))
                .text(&panel.title());
            tile = tile.state(if self.is_on(panel, cx) { "on" } else { "off" });
            if (self.choices.not_found)(cx).contains(&panel) {
                tile = tile.state("not found");
            }
            if self.place == Place::Panel(at) {
                tile = tile.state("focused");
            }
            node = node.child(tile);
        }
        let look = self.look(cx);
        for (at, choice) in ThemeChoice::ALL.into_iter().enumerate() {
            let mut tile = Node::new("button")
                .id(&format!("welcome.theme.{}", choice.name()))
                .text(choice.title());
            if look == Some(choice) {
                tile = tile.state("selected");
            }
            if self.place == Place::Look(at) {
                tile = tile.state("focused");
            }
            node = node.child(tile);
        }
        let mut done = Node::new("button").id("welcome.continue").text(DONE);
        if self.place == Place::Continue {
            done = done.state("focused");
        }
        node.child(done)
    }

    // Drawing.

    fn panel_tile(&self, at: usize, panel: Panel, cx: &Context<Self>) -> Stateful<gpui::Div> {
        let theme = self.theme;
        let on = self.is_on(panel, cx);
        let focused = self.place == Place::Panel(at);
        let missing = (self.choices.not_found)(cx).contains(&panel).then(|| {
            div().text_size(px(10.5)).text_color(theme.orange_text).child(welcome::NOT_FOUND)
        });
        div()
            .id(("panel", at))
            .role(Role::Switch)
            .aria_label(SharedString::from(panel.title()))
            .aria_toggled(on.into())
            .flex()
            .gap(px(10.0))
            .items_start()
            .w(px(320.0))
            .p(px(10.0))
            .rounded(px(8.0))
            .border_1()
            .border_color(if focused { theme.accent } else { theme.border })
            .when(on, |it| it.bg(theme.row_selected))
            .child(div().flex_none().w(px(16.0)).child(if on { "☑" } else { "☐" }))
            .child(
                div()
                    .flex()
                    .flex_col()
                    .min_w_0()
                    .child(div().font_weight(FontWeight::MEDIUM).child(panel.title()))
                    .child(
                        div()
                            .text_size(px(11.0))
                            .text_color(theme.text3)
                            .child(welcome::line(panel)),
                    )
                    .children(missing),
            )
            .on_click(cx.listener(move |this, _, _, cx| {
                this.place = Place::Panel(at);
                this.toggle(panel, cx);
            }))
    }

    fn look_tile(
        &self,
        at: usize,
        look: ThemeChoice,
        picked: bool,
        cx: &Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = self.theme;
        let focused = self.place == Place::Look(at);
        div()
            .id(("look", at))
            .role(Role::RadioButton)
            .aria_label(look.title())
            .aria_selected(picked)
            .flex()
            .justify_center()
            .w(px(140.0))
            .py(px(10.0))
            .rounded(px(8.0))
            .border_1()
            .border_color(if focused { theme.accent } else { theme.border })
            .when(picked, |it| it.bg(theme.row_selected).font_weight(FontWeight::SEMIBOLD))
            .child(look.title())
            .on_click(cx.listener(move |this, _, _, cx| {
                this.place = Place::Look(at);
                this.pick(look, cx);
            }))
    }

    fn button(
        &self,
        id: &'static str,
        label: &'static str,
        cx: &Context<Self>,
    ) -> Stateful<gpui::Div> {
        let theme = self.theme;
        div()
            .id(id)
            .role(Role::Button)
            .aria_label(label)
            .px(px(12.0))
            .py(px(5.0))
            .rounded(px(6.0))
            .border_1()
            .border_color(theme.border)
            .child(label)
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|_, _, _, cx| cx.stop_propagation()),
            )
    }
}

impl Render for Welcome {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let look = self.look(cx);
        let cx: &Context<Self> = cx;
        let title = |words: &'static str| {
            div().text_size(px(13.0)).font_weight(FontWeight::SEMIBOLD).child(words)
        };
        let panels: Vec<_> =
            PANELS.into_iter().enumerate().map(|(at, it)| self.panel_tile(at, it, cx)).collect();
        let looks: Vec<_> = ThemeChoice::ALL
            .into_iter()
            .enumerate()
            .map(|(at, it)| self.look_tile(at, it, look == Some(it), cx))
            .collect();
        let more = self.choices.more_themes.clone();
        let more = self
            .button("more-themes", MORE_THEMES, cx)
            .on_click(cx.listener(move |this, _, window, cx| this.leave(more.clone(), window, cx)));
        let check = self.choices.check_setup.clone().map(|to| {
            self.button("check-setup", CHECK_SETUP, cx).on_click(
                cx.listener(move |this, _, window, cx| this.leave(to.clone(), window, cx)),
            )
        });
        let done = self
            .button("continue", DONE, cx)
            .when(self.place == Place::Continue, |it| it.border_color(theme.accent))
            .on_click(cx.listener(|this, _, _, cx| this.done(cx)));
        let body = div()
            .id("welcome-body")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap(px(10.0))
            .p(px(18.0))
            .overflow_y_scroll()
            .child(div().text_size(px(20.0)).font_weight(FontWeight::BOLD).child(TITLE))
            .child(div().text_color(theme.text2).child(PITCH))
            .child(div().text_size(px(11.5)).text_color(theme.text3).child(PRIVACY))
            .child(title(PANELS_TITLE))
            .child(div().text_size(px(11.5)).text_color(theme.text3).child(PANELS_LINE))
            .child(div().flex().flex_wrap().gap(px(8.0)).children(panels))
            .child(title(THEME_TITLE))
            .child(div().flex().gap(px(8.0)).children(looks).child(more));
        let foot = div()
            .flex()
            .flex_none()
            .gap(px(8.0))
            .px(px(18.0))
            .py(px(10.0))
            .border_t_1()
            .border_color(theme.border)
            .children(check)
            .child(div().flex_1())
            .child(done);
        let keys: Vec<(&'static str, SharedString)> = match MAC {
            true => vec![("␣", "Turn On or Off".into()), ("↩", "Continue".into())],
            false => vec![("Space", "Turn On or Off".into()), ("Enter", "Continue".into())],
        };
        let card = over_card("Welcome to Overterm", (WIDE, HIGH), window, &theme)
            .track_focus(&self.focus)
            .text_size(px(12.5))
            .child(body)
            .child(foot)
            .child(over_keys(keys, &theme));
        let ground = over_ground(card)
            .capture_key_down(cx.listener(Self::key))
            .on_any_mouse_down(cx.listener(|_, _: &MouseDownEvent, _, cx| cx.stop_propagation()));
        deferred(ground).with_priority(1)
    }
}
