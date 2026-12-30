//! The Setup page (Swift's `SetupView`, `SetupPageModel`), laid over the window: what the
//! probe found, read when it opens and on Check Again, dropped when it goes. Each row says
//! what was found and where Overterm looked; its action copies a command, types it into a
//! new tab with no Return, opens a tool's own page or a Settings page — nothing is fixed
//! for the person. Then what runs by itself, and the person's own step times.
//!
//! Opened only by the person: Help ▸ Check Setup…, the Start card, the welcome sheet.
//! Esc or Return gives the keyboard back.

use gpui::accesskit::Role;
use gpui::{
    App, AppContext as _, Context, DismissEvent, EventEmitter, FocusHandle, Focusable, FontWeight,
    Hsla, KeyDownEvent, MouseDownEvent, Pixels, Render, SharedString, Stateful, Task, Window,
    deferred, div, prelude::*, px,
};
use overterm_e2e::Node;
use overterm_onboarding::setup_check::{self as check, Action, SetupFacts, SetupRow};
use overterm_settings::value::Value;
use overterm_window::{ChromeTheme, Workspace, over_card, over_ground, over_keys};

use crate::start::Probe;
use crate::{Does, Line, OpenUrl, Read, Steps, ToSettings, Write};

const WIDE: Pixels = px(760.0);
const HIGH: Pixels = px(640.0);
const USAGE_KEY: &str = "general.usageAsk";

/// What the page reads and does of the app's.
#[derive(Clone)]
pub struct Ground {
    pub probe: Probe,
    pub home: String,
    pub read: Read,
    pub write: Write,
    /// A row's command, on the clipboard.
    pub copy: Line,
    /// A row's command typed into a new tab, no Return.
    pub new_tab: Line,
    /// A tool's own install page, in the system's browser.
    pub open_url: OpenUrl,
    pub settings: ToSettings,
    pub allow_notifications: Does,
    /// Help ▸ Reset Tips.
    pub reset_tips: Does,
    /// The steps done and when, and when a fresh install first launched.
    pub steps: Steps,
}

pub struct Setup {
    ground: Ground,
    theme: ChromeTheme,
    focus: FocusHandle,
    /// None while the shell is being asked.
    facts: Option<SetupFacts>,
    asking: Option<Task<()>>,
    /// Tips were reset from here: said once.
    tips_reset: bool,
}

impl EventEmitter<DismissEvent> for Setup {}

impl Focusable for Setup {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

/// Lays the page over the window, and reads.
pub fn show(
    workspace: &mut Workspace,
    ground: Ground,
    window: &mut Window,
    cx: &mut Context<Workspace>,
) {
    let theme = *workspace.theme();
    let view = cx.new(|cx| {
        let mut setup = Setup {
            ground,
            theme,
            focus: cx.focus_handle(),
            facts: None,
            asking: None,
            tips_reset: false,
        };
        setup.read(false, cx);
        setup
    });
    workspace.lay_over(&view, window, cx);
    let described = view.downgrade();
    workspace.describe_over(move |_, cx| {
        described
            .upgrade()
            .map_or_else(|| Node::new("setup").id("setup"), |it| it.read(cx).describe(cx))
    });
}

impl Setup {
    fn read(&mut self, again: bool, cx: &mut Context<Self>) {
        if self.asking.is_some() {
            return;
        }
        let asked = (self.ground.probe)(again, cx);
        self.asking = Some(cx.spawn(async move |this, cx| {
            let facts = asked.await;
            let _ = this.update(cx, |this, cx| {
                this.facts = Some(facts);
                this.asking = None;
                cx.notify();
            });
        }));
    }

    /// Check Again: the shell asked again, the rows read again.
    pub fn check_again(&mut self, cx: &mut Context<Self>) {
        self.facts = None;
        self.read(true, cx);
        cx.notify();
    }

    fn rows(&self) -> Option<Vec<SetupRow>> {
        self.facts.as_ref().map(|it| check::rows(it, &self.ground.home))
    }

    fn usage_ask(&self, cx: &App) -> bool {
        (self.ground.read)(USAGE_KEY, cx).and_then(|it| it.as_bool()).unwrap_or(true)
    }

    fn steps_line(&self, cx: &App) -> String {
        let (steps, first) = (self.ground.steps)(cx);
        check::step_times(&steps, first).unwrap_or_else(|| check::NO_STEPS_YET.into())
    }

    pub(crate) fn describe(&self, cx: &App) -> Node {
        let mut node = Node::new("setup").id("setup").text(check::TITLE);
        node = node.child(Node::new("button").id("setup.checkAgain").text(check::CHECK_AGAIN));
        match self.rows() {
            None => node = node.child(Node::new("text").id("setup.asking").text(check::ASKING)),
            Some(rows) => {
                for row in rows {
                    let id = format!("setup.row.{}", row.id.key());
                    let mut it =
                        Node::new("row").id(&id).text(&format!("{} — {}", row.title, row.detail));
                    it = it.state(if row.found { "found" } else { "not found" });
                    if row.is_problem {
                        it = it.state("problem");
                    }
                    if let Some(looked) = &row.looked {
                        it = it.child(Node::new("text").text(looked));
                    }
                    for (suffix, words) in action_buttons(row.action.as_ref()) {
                        it = it
                            .child(Node::new("button").id(&format!("{id}.{suffix}")).text(&words));
                    }
                    node = node.child(it);
                }
            }
        }
        let usage = Node::new("switch").id("setup.usageAsk").text(check::USAGE_TITLE);
        node = node.child(usage.state(if self.usage_ask(cx) { "on" } else { "off" }));
        node = node.child(Node::new("text").id("setup.steps").text(&self.steps_line(cx)));
        let mut reset = Node::new("button").id("setup.resetTips").text(check::RESET_TIPS);
        if self.tips_reset {
            reset = reset.state("done");
        }
        node.child(reset)
    }

    fn act(&mut self, action: &Action, which: &str, window: &mut Window, cx: &mut Context<Self>) {
        let ground = self.ground.clone();
        match (action, which) {
            (Action::Command(command), "copy") => (ground.copy)(command.clone(), window, cx),
            (Action::Command(command), _) => {
                let command = command.clone();
                cx.emit(DismissEvent);
                window.defer(cx, move |window, cx| (ground.new_tab)(command, window, cx));
            }
            (Action::Page(url), _) => (ground.open_url)(url, cx),
            (Action::Settings(section, key), _) => {
                let (section, key) = (*section, key.clone());
                cx.emit(DismissEvent);
                window.defer(cx, move |window, cx| {
                    (ground.settings)(section, key.as_deref(), window, cx);
                });
            }
            (Action::AllowNotifications, _) => (ground.allow_notifications)(cx),
        }
    }

    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        match event.keystroke.key.as_str() {
            "enter" | "escape" => cx.emit(DismissEvent),
            _ => return,
        }
        cx.stop_propagation();
    }

    // Drawing.

    fn button(
        &self,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
    ) -> Stateful<gpui::Div> {
        let theme = self.theme;
        let label: SharedString = label.into();
        div()
            .id(id.into())
            .role(Role::Button)
            .aria_label(label.clone())
            .px(px(8.0))
            .py(px(3.0))
            .rounded(px(5.0))
            .border_1()
            .border_color(theme.border)
            .text_size(px(11.0))
            .cursor_pointer()
            .child(label)
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
    }

    fn row(&self, row: &SetupRow, cx: &Context<Self>) -> gpui::Div {
        let theme = self.theme;
        let dot: Hsla = match (row.found, row.is_problem) {
            (_, true) => theme.orange_text,
            (true, false) => theme.green_text,
            (false, false) => theme.text3,
        };
        let key = row.id.key();
        let mut buttons = div().flex().gap(px(6.0));
        for (suffix, words) in action_buttons(row.action.as_ref()) {
            let action = row.action.clone();
            let button = self.button(format!("setup.{key}.{suffix}"), words).on_click(cx.listener(
                move |this, _, window, cx| {
                    if let Some(action) = &action {
                        this.act(action, suffix, window, cx);
                    }
                },
            ));
            buttons = buttons.child(button);
        }
        let looked = row.looked.clone().map(|it| {
            div().text_size(px(10.5)).text_color(theme.text3).child(format!("Looked: {it}"))
        });
        let more = row
            .more
            .iter()
            .map(|it| div().text_size(px(10.5)).text_color(theme.text3).child(it.clone()));
        div()
            .flex()
            .gap(px(10.0))
            .items_start()
            .py(px(6.0))
            .border_b_1()
            .border_color(theme.divider)
            .child(
                div()
                    .pt(px(3.0))
                    .size(px(8.0))
                    .flex_none()
                    .child(div().size(px(8.0)).rounded_full().bg(dot)),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .flex_1()
                    .min_w_0()
                    .gap(px(2.0))
                    .child(
                        div()
                            .flex()
                            .gap(px(6.0))
                            .child(div().font_weight(FontWeight::MEDIUM).child(row.title.clone()))
                            .child(div().text_color(theme.text2).child(row.detail.clone())),
                    )
                    .children(looked)
                    .children(more),
            )
            .child(buttons)
    }
}

/// A row's buttons, by the last part of their ids.
fn action_buttons(action: Option<&Action>) -> Vec<(&'static str, String)> {
    match action {
        Some(Action::Command(_)) => {
            vec![("copy", check::COPY.into()), ("newTab", check::PUT_IN_NEW_TAB.into())]
        }
        Some(Action::Page(_)) => vec![("page", check::INSTALL_PAGE.into())],
        Some(Action::Settings(section, _)) => {
            vec![("settings", overterm_onboarding::start_text::settings_name(*section))]
        }
        Some(Action::AllowNotifications) => vec![("allow", check::ALLOW_NOTIFICATIONS.into())],
        None => Vec::new(),
    }
}

impl Render for Setup {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let title = |words: &'static str| {
            div().pt(px(8.0)).text_size(px(13.0)).font_weight(FontWeight::SEMIBOLD).child(words)
        };
        let again = self
            .button("setup.checkAgain", check::CHECK_AGAIN)
            .on_click(cx.listener(|this, _, _, cx| this.check_again(cx)));
        let header = div()
            .flex()
            .items_center()
            .child(
                div()
                    .flex_1()
                    .text_size(px(20.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(check::TITLE),
            )
            .child(again);
        let rows: Vec<gpui::Div> = match self.rows() {
            None => vec![div().text_color(theme.text3).child(check::ASKING)],
            Some(rows) => rows.iter().map(|it| self.row(it, cx)).collect(),
        };
        let on = self.usage_ask(cx);
        let usage = div()
            .id("setup.usageAsk")
            .role(Role::Switch)
            .aria_label(check::USAGE_TITLE)
            .aria_toggled(on.into())
            .flex()
            .gap(px(8.0))
            .cursor_pointer()
            .child(div().flex_none().child(if on { "☑" } else { "☐" }))
            .child(div().flex().flex_col().child(div().child(check::USAGE_TITLE)).child(
                div().text_size(px(11.0)).text_color(theme.text3).child(check::USAGE_DETAIL),
            ))
            .on_click(cx.listener(move |this, _, _, cx| {
                (this.ground.write)(USAGE_KEY, Some(Value::Bool(!on)), cx);
                cx.notify();
            }));
        let reset = self
            .button("setup.resetTips", check::RESET_TIPS)
            .when(self.tips_reset, |it| it.text_color(theme.text3))
            .on_click(cx.listener(|this, _, _, cx| {
                (this.ground.reset_tips)(cx);
                this.tips_reset = true;
                cx.notify();
            }));
        let body = div()
            .id("setup-body")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap(px(8.0))
            .p(px(20.0))
            .overflow_y_scroll()
            .child(header)
            .child(div().text_size(px(11.5)).text_color(theme.text3).child(check::NOTE))
            .child(div().flex().flex_col().children(rows))
            .child(title(check::RUNS_BY_ITSELF_TITLE))
            .child(usage)
            .child(title(check::GETTING_STARTED_TITLE))
            .child(div().text_color(theme.text2).child(self.steps_line(cx)))
            .child(div().text_size(px(11.0)).text_color(theme.text3).child(check::KEPT_HERE))
            .child(div().flex().child(reset));
        let keys: Vec<(&'static str, SharedString)> = match cfg!(target_os = "macos") {
            true => vec![("esc", "Close".into())],
            false => vec![("Esc", "Close".into())],
        };
        let card = over_card("Setup", (WIDE, HIGH), window, &theme)
            .track_focus(&self.focus)
            .text_size(px(12.5))
            .child(body)
            .child(over_keys(keys, &theme));
        let ground = over_ground(card)
            .capture_key_down(cx.listener(Self::key))
            .on_any_mouse_down(cx.listener(|_, _: &MouseDownEvent, _, cx| cx.stop_propagation()));
        deferred(ground).with_priority(1)
    }
}
