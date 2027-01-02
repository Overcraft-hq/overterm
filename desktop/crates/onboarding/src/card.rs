//! The Start card at the foot of the sidebar's panel (Swift's `StartCardView`): open — what
//! the app is and the five steps —, collapsed to one row, or done — the panels to keep —;
//! and the tip under the strip (Swift's `TipBannerView`). Both are drawn in every window
//! from the app's one [`Start`], each with what its own window says: whether its tab is in
//! a checkout, whether one of its tabs needs you.
//!
//! - **It never takes the keyboard by itself**: no focus, no timer. A press runs the menu
//!   item's own command where it is one; the keyboard lands where that leaves it.
//! - **Its words are `overterm-onboarding`'s**, the keys in them those bound now.

use std::collections::BTreeMap;
use std::rc::Rc;

use gpui::accesskit::Role;
use gpui::{
    AnyElement, App, Entity, FontWeight, Hsla, IntoElement, SharedString, Stateful, Window, div,
    prelude::*, px,
};
use overterm_e2e::Node;
use overterm_onboarding::fresh_install;
use overterm_onboarding::start_state::{Banner, Card, Step};
use overterm_onboarding::start_text::{
    self as text, AgentStep, Facts, StartText, StepButton, TipAction,
};
use overterm_onboarding::{Panel, Section};
use overterm_window::{ChromeTheme, Slot, Workspace};

use crate::start::Start;
use crate::{Command, Does, Go, KeyOf, ToSettings};

/// What the card asks of the window, which knows how.
#[derive(Clone)]
pub struct Acts {
    /// A command by its name in the file of a person's keys, as its menu item does it.
    pub command: Command,
    /// A Settings page, at a setting where one is named.
    pub settings: ToSettings,
    /// The Setup page.
    pub setup: Go,
    /// The system's notification question, by this press.
    pub allow_notifications: Does,
    /// The key a command is on now, as a person reads it.
    pub key: KeyOf,
}

/// What a press does: each the same from a click and from a scenario.
#[derive(Clone, Debug, PartialEq, Eq)]
enum What {
    Toggle,
    Close,
    TurnOffTips,
    CheckAgain,
    CheckSetup,
    ChooseAgent(String),
    SetPanel(Panel),
    ShowHidden,
    ChangeTheme,
    Command(String),
    Tip(TipAction),
}

/// What the card's words depend on in this window.
fn facts(start: &Start, workspace: &Workspace, cx: &App) -> Facts {
    let tabs = workspace.tabs();
    let in_repository = tabs.selected().is_some_and(|it| workspace.checkout(it).is_some());
    Facts {
        in_repository,
        setup: start.setup().cloned(),
        task_agent: start.task_agent(cx),
        any_needs_you: tabs.iter().any(|it| it.activity.needs_attention()),
    }
}

fn words(acts: &Acts, cx: &App) -> StartText {
    let commands = text::COMMANDS.iter().chain(text::TIP_COMMANDS.iter());
    let keys: BTreeMap<String, String> =
        commands.filter_map(|id| Some(((*id).to_owned(), (acts.key)(id, cx)?))).collect();
    StartText::new(keys)
}

/// The palette's hint row (T3) on its first three showings: none otherwise. `key`: the
/// key a command is on now, as a person reads it.
pub fn palette_tip(start: &Start, key: &KeyOf, cx: &App) -> Option<String> {
    if !start.palette_tip() {
        return None;
    }
    let keys: BTreeMap<String, String> =
        text::TIP_COMMANDS.iter().filter_map(|id| Some(((*id).to_owned(), key(id, cx)?))).collect();
    Some(StartText::new(keys).palette_tip(start.theme(cx).ghostty_config))
}

/// The card and the tip, as the window's two slots.
pub fn slots(start: Entity<Start>, acts: Acts) -> (Slot, Slot) {
    let (drawn, said, pressed) = (start.clone(), start.clone(), start.clone());
    let (on, by) = (acts.clone(), acts.clone());
    let card = Slot {
        draw: Rc::new(move |workspace, window, cx| draw_card(&drawn, &on, workspace, window, cx)),
        say: Rc::new(move |workspace, cx| say_card(said.read(cx), &by, workspace, cx)),
        press: {
            let acts = acts.clone();
            Rc::new(move |workspace, id, window, cx| {
                press_card(&pressed, &acts, workspace, id, window, cx)
            })
        },
    };
    let (drawn, said, pressed) = (start.clone(), start.clone(), start);
    let (on, by) = (acts.clone(), acts.clone());
    let tip = Slot {
        draw: Rc::new(move |workspace, _, cx| draw_tip(&drawn, &on, workspace.theme(), cx)),
        say: Rc::new(move |_, cx| say_tip(said.read(cx), &by, cx)),
        press: Rc::new(move |_, id, window, cx| press_tip(&pressed, &acts, id, window, cx)),
    };
    (card, tip)
}

/// A press, done once the window that heard it is done.
fn act(start: &Entity<Start>, acts: &Acts, what: What, window: &mut Window, cx: &mut App) {
    let (start, acts) = (start.clone(), acts.clone());
    window.defer(cx, move |window, cx| match what {
        What::Toggle => start.update(cx, |it, cx| it.toggle(cx)),
        What::Close => start.update(cx, |it, cx| it.close(cx)),
        What::TurnOffTips => start.update(cx, |it, cx| it.turn_off_tips(cx)),
        What::CheckAgain => start.update(cx, |it, cx| it.probe(true, cx)),
        What::CheckSetup => (acts.setup)(window, cx),
        What::ChooseAgent(value) => start.update(cx, |it, cx| it.choose_agent(&value, cx)),
        What::SetPanel(panel) => start.update(cx, |it, cx| {
            let on = !it.is_on(panel, cx);
            it.set_panel(panel, on, cx);
        }),
        What::ShowHidden => start.update(cx, |it, cx| it.show_hidden(cx)),
        What::ChangeTheme => (acts.settings)(Section::Themes, Some("appearance.theme"), window, cx),
        What::Command(id) => (acts.command)(&id, window, cx),
        What::Tip(action) => match action {
            TipAction::OpenInbox => (acts.command)("inbox.show", window, cx),
            TipAction::AllowNotifications => {
                (acts.allow_notifications)(cx);
                start.update(cx, |it, cx| it.dismiss_tip(cx));
            }
            TipAction::Settings(section, key) => {
                (acts.settings)(section, key.as_deref(), window, cx)
            }
            TipAction::Dismiss => start.update(cx, |it, cx| it.dismiss_tip(cx)),
            TipAction::TurnOffTips => start.update(cx, |it, cx| it.turn_off_tips(cx)),
        },
    });
}

// What it says, and what a scenario presses.

fn say_card(start: &Start, acts: &Acts, workspace: &Workspace, cx: &App) -> Vec<Node> {
    if !start.is_shown() {
        return Vec::new();
    }
    let state = start.state();
    let mut card = Node::new("card").id("start.card").text("Getting Started");
    if state.card == Some(Card::Collapsed) {
        let row = Node::new("button").id("start.collapsed").text(&text::collapsed(state));
        return vec![card.child(row)];
    }
    let facts = facts(start, workspace, cx);
    let words = words(acts, cx);
    let button = |id: &str, words: &str| Node::new("button").id(id).text(words);
    if let Some(line) = fresh_install::hidden_line(&start.still_hidden(cx)) {
        card = card.child(Node::new("text").id("start.hiddenPanels").text(&line));
        card = card.child(button("start.showHidden", fresh_install::SHOW));
    }
    if state.all_done() {
        card = card.child(Node::new("text").id("start.doneTitle").text(text::DONE_TITLE));
        card = card.child(Node::new("text").id("start.doneLine").text(&words.done_line()));
        for panel in Panel::ALL.into_iter().filter(|it| it.toggle_key().is_some()) {
            let id = format!("start.panel.{}", panel.name());
            let tick = Node::new("switch").id(&id).text(&panel.title());
            card = card.child(tick.state(if start.is_on(panel, cx) { "on" } else { "off" }));
        }
        let theme = text::theme_line(&start.theme(cx));
        card = card.child(Node::new("text").id("start.theme").text(&theme));
        card = card.child(button("start.changeTheme", text::CHANGE_THEME));
        card = card.child(button("start.done", text::DONE));
        return vec![card];
    }
    card = card.child(Node::new("text").id("start.title").text(text::TITLE));
    card = card.child(button("start.chevron", "Collapse Getting Started"));
    card = card.child(button("start.close", text::CLOSE));
    for step in Step::ALL {
        let done = state.is_done(step);
        let id = format!("start.step.{}", step.name());
        let mut node = Node::new("step").id(&id).text(text::title(step));
        node = node.state(text::accessibility_value(done));
        if state.current() != Some(step) {
            card = card.child(node);
            continue;
        }
        node = node.state("current");
        if step == Step::Agent {
            node.children.extend(say_agent_step(start, &facts, cx));
        } else {
            node = node.child(Node::new("text").text(&words.line(step, &facts)));
            if let Some(button) = words.button(step, &facts) {
                node = node.child(say_button(&button));
            }
        }
        card = card.child(node);
    }
    card = card.child(button("start.foot.checkSetup", text::CHECK_SETUP));
    card = card.child(button("start.turnOffTips", text::TURN_OFF_TIPS));
    vec![card]
}

fn say_button(button: &StepButton) -> Node {
    let id = format!("start.button.{}", button.command);
    let node = Node::new("button").id(&id).text(&button.accessibility_label());
    match &button.disabled_reason {
        Some(reason) => node.state("disabled").child(Node::new("text").text(reason)),
        None => node,
    }
}

fn say_agent_step(start: &Start, facts: &Facts, cx: &App) -> Vec<Node> {
    let mut nodes = Vec::new();
    let shell = || Node::new("button").id("start.shellOnly").text(text::SHELL_ONLY);
    match text::agent_step(start.setup()) {
        AgentStep::Asking => nodes.push(Node::new("text").text(text::ASKING)),
        AgentStep::NoneFound => {
            nodes.push(Node::new("text").id("start.noAgent").text(text::NO_AGENT));
            nodes.push(shell());
        }
        AgentStep::NoAnswer => {
            nodes.push(Node::new("text").id("start.noAnswer").text(text::NO_ANSWER));
            nodes.push(shell());
        }
        AgentStep::Choose(choices) => {
            nodes.push(Node::new("text").text(text::NEW_TASK_STARTS));
            for choice in choices {
                let id = format!("start.agent.{}", choice.value);
                let mut node = Node::new("button").id(&id).text(&choice.title);
                if choice.value == facts.task_agent {
                    node = node.state("selected");
                }
                nodes.push(node);
            }
        }
    }
    for row in text::problems(start.setup(), start.home()) {
        let words = format!("{} — {}", row.title, row.detail);
        nodes.push(Node::new("text").id(&format!("start.problem.{}", row.id.key())).text(&words));
    }
    if start.setup().is_some() {
        nodes.push(Node::new("button").id("start.checkAgain").text(text::CHECK_AGAIN));
        nodes.push(Node::new("button").id("start.checkSetup").text(text::CHECK_SETUP));
    }
    let _ = cx;
    nodes
}

/// What a node's id asks, if it is one of the card's.
fn what_of(id: &str) -> Option<What> {
    let what = match id {
        "start.collapsed" | "start.chevron" => What::Toggle,
        "start.close" | "start.done" => What::Close,
        "start.turnOffTips" => What::TurnOffTips,
        "start.checkAgain" => What::CheckAgain,
        "start.checkSetup" | "start.foot.checkSetup" => What::CheckSetup,
        "start.shellOnly" => What::ChooseAgent(text::SHELL_CHOICE.into()),
        "start.showHidden" => What::ShowHidden,
        "start.changeTheme" => What::ChangeTheme,
        _ => {
            if let Some(value) = id.strip_prefix("start.agent.") {
                What::ChooseAgent(value.into())
            } else if let Some(name) = id.strip_prefix("start.panel.") {
                What::SetPanel(Panel::from_name(name)?)
            } else {
                What::Command(id.strip_prefix("start.button.")?.into())
            }
        }
    };
    Some(what)
}

fn press_card(
    start: &Entity<Start>,
    acts: &Acts,
    workspace: &Workspace,
    id: &str,
    window: &mut Window,
    cx: &mut App,
) -> Option<Result<(), String>> {
    let what = what_of(id)?;
    // Only what the card shows now: a button that is greyed, or gone, isn't pressed.
    let shown = say_card(start.read(cx), acts, workspace, cx);
    let node = shown.iter().find_map(|it| find(it, id));
    match node {
        Some(node) if node.states.iter().any(|it| it == "disabled") => {
            Some(Err(format!("{id} is greyed")))
        }
        Some(_) => {
            act(start, acts, what, window, cx);
            Some(Ok(()))
        }
        None => Some(Err(format!("nothing is {id}"))),
    }
}

fn find<'a>(node: &'a Node, id: &str) -> Option<&'a Node> {
    if node.id == id {
        return Some(node);
    }
    node.children.iter().find_map(|it| find(it, id))
}

fn say_tip(start: &Start, acts: &Acts, cx: &App) -> Vec<Node> {
    let Some(banner) = start.banner() else { return Vec::new() };
    let words = words(acts, cx);
    let mut text = words.tip(banner);
    if let Some(offer) = text::tip_offer(banner, start.permission(cx)) {
        text = format!("{text}\n{offer}");
    }
    let mut node = Node::new("tip").id("tip").text(&text).state(banner.tip().seen_key());
    for button in text::tip_buttons(banner, start.permission(cx)) {
        node = node.child(Node::new("button").id(&button.id).text(&button.title));
    }
    vec![node.child(Node::new("button").id("tip.close").text(text::CLOSE_TIP))]
}

fn tip_what(banner: &Banner, id: &str, start: &Start, cx: &App) -> Option<What> {
    if id == "tip.close" {
        return Some(What::Tip(TipAction::Dismiss));
    }
    let buttons = text::tip_buttons(banner, start.permission(cx));
    buttons.into_iter().find(|it| it.id == id).map(|it| What::Tip(it.action))
}

fn press_tip(
    start: &Entity<Start>,
    acts: &Acts,
    id: &str,
    window: &mut Window,
    cx: &mut App,
) -> Option<Result<(), String>> {
    if !id.starts_with("tip.") {
        return None;
    }
    let read = start.read(cx);
    let Some(banner) = read.banner() else { return Some(Err(format!("nothing is {id}"))) };
    let Some(what) = tip_what(banner, id, read, cx) else {
        return Some(Err(format!("nothing is {id}")));
    };
    act(start, acts, what, window, cx);
    Some(Ok(()))
}

// Drawing.

fn line(words: impl Into<SharedString>, color: Hsla, size: f32) -> gpui::Div {
    div().text_size(px(size)).text_color(color).child(words.into())
}

fn link(
    id: impl Into<SharedString>,
    words: impl Into<SharedString>,
    theme: &ChromeTheme,
) -> Stateful<gpui::Div> {
    let (id, words): (SharedString, SharedString) = (id.into(), words.into());
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(words.clone())
        .text_size(px(10.5))
        .text_color(theme.accent_text)
        .cursor_pointer()
        .child(words)
}

fn small_button(
    id: impl Into<SharedString>,
    words: impl Into<SharedString>,
    theme: &ChromeTheme,
) -> Stateful<gpui::Div> {
    let (id, words): (SharedString, SharedString) = (id.into(), words.into());
    let hovered = theme.row_hovered;
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(words.clone())
        .px(px(8.0))
        .py(px(2.0))
        .rounded(px(5.0))
        .border_1()
        .border_color(theme.border)
        .text_size(px(11.0))
        .hover(move |it| it.bg(hovered))
        .child(words)
}

fn on_press(
    element: Stateful<gpui::Div>,
    start: &Entity<Start>,
    acts: &Acts,
    what: What,
) -> Stateful<gpui::Div> {
    let (start, acts) = (start.clone(), acts.clone());
    element.on_click(move |_, window, cx| {
        cx.stop_propagation();
        act(&start, &acts, what.clone(), window, cx);
    })
}

fn draw_card(
    start: &Entity<Start>,
    acts: &Acts,
    workspace: &Workspace,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    let read = start.read(cx);
    if !read.is_shown() {
        return None;
    }
    // The second step asks the probe while it shows: once.
    if read.state().current() == Some(Step::Agent) && read.setup().is_none() && !read.is_probing() {
        let asked = start.clone();
        window.defer(cx, move |_, cx| asked.update(cx, |it, cx| it.probe(false, cx)));
    }
    let read = start.read(cx);
    let theme = *workspace.theme();
    let state = read.state();
    let top = div().w_full().h(px(1.0)).bg(theme.border);
    if state.card == Some(Card::Collapsed) {
        let row = div()
            .id("start.collapsed")
            .role(Role::Button)
            .aria_label(SharedString::from(text::collapsed(state)))
            .flex()
            .items_center()
            .h(px(28.0))
            .px(px(12.0))
            .cursor_pointer()
            .child(line(text::collapsed(state), theme.text2, 11.5).flex_1())
            .child(line("⌃", theme.text3, 10.0));
        let row = on_press(row, start, acts, What::Toggle);
        return Some(div().flex_none().bg(theme.card).child(top).child(row).into_any_element());
    }
    let most = window.viewport_size().height * 0.4;
    let body = if state.all_done() {
        done_card(read, acts, start, &theme, cx)
    } else {
        open_card(read, acts, start, workspace, &theme, cx)
    };
    let scrolled = div()
        .id("start.card")
        .max_h(most.max(px(80.0)))
        .overflow_y_scroll()
        .px(px(12.0))
        .py(px(10.0))
        .child(body);
    Some(div().flex_none().bg(theme.card).child(top).child(scrolled).into_any_element())
}

fn header(
    title: &'static str,
    collapsible: bool,
    start: &Entity<Start>,
    acts: &Acts,
    theme: &ChromeTheme,
) -> gpui::Div {
    let chevron = collapsible.then(|| {
        let it = small_icon("start.chevron", "⌄", "Collapse Getting Started", theme);
        on_press(it, start, acts, What::Toggle)
    });
    let close =
        on_press(small_icon("start.close", "×", text::CLOSE, theme), start, acts, What::Close);
    div()
        .flex()
        .items_center()
        .gap(px(6.0))
        .child(
            div()
                .flex_1()
                .text_size(px(12.0))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(theme.text)
                .child(title),
        )
        .children(chevron)
        .child(close)
}

fn small_icon(
    id: &'static str,
    glyph: &'static str,
    says: &'static str,
    theme: &ChromeTheme,
) -> Stateful<gpui::Div> {
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(says)
        .flex()
        .justify_center()
        .w(px(18.0))
        .text_size(px(11.0))
        .text_color(theme.text3)
        .cursor_pointer()
        .child(glyph)
}

fn hidden_panels(
    read: &Start,
    start: &Entity<Start>,
    acts: &Acts,
    theme: &ChromeTheme,
    cx: &App,
) -> Option<gpui::Div> {
    let still = read.still_hidden(cx);
    let words = fresh_install::hidden_line(&still)?;
    let show = on_press(
        link("start.showHidden", fresh_install::SHOW, theme),
        start,
        acts,
        What::ShowHidden,
    );
    Some(div().flex().gap(px(8.0)).child(line(words, theme.text2, 10.5)).child(show))
}

fn open_card(
    read: &Start,
    acts: &Acts,
    start: &Entity<Start>,
    workspace: &Workspace,
    theme: &ChromeTheme,
    cx: &App,
) -> gpui::Div {
    let facts = facts(read, workspace, cx);
    let words = words(acts, cx);
    let state = read.state();
    let mut steps = div().flex().flex_col().gap(px(6.0)).pt(px(2.0));
    for step in Step::ALL {
        let done = state.is_done(step);
        let current = state.current() == Some(step);
        let mark = if done { "●" } else { "○" };
        let title = div()
            .flex()
            .gap(px(6.0))
            .child(line(mark, if done { theme.green_text } else { theme.text3 }, 10.5))
            .child(
                line(text::title(step), if done { theme.text2 } else { theme.text }, 11.5)
                    .when(current, |it| it.font_weight(FontWeight::MEDIUM)),
            );
        let mut body = div().flex().flex_col().gap(px(5.0)).pl(px(16.5));
        if current {
            if step == Step::Agent {
                body = body.children(agent_step(read, &facts, start, acts, theme, cx));
            } else {
                body = body.child(line(words.line(step, &facts), theme.text2, 11.0));
                if let Some(button) = words.button(step, &facts) {
                    body = body.child(step_button(&button, start, acts, theme));
                }
            }
        }
        steps = steps.child(
            div().flex().flex_col().gap(px(4.0)).child(title).when(current, |it| it.child(body)),
        );
    }
    let check = on_press(
        link("start.foot.checkSetup", text::CHECK_SETUP, theme),
        start,
        acts,
        What::CheckSetup,
    );
    let off = on_press(
        link("start.turnOffTips", text::TURN_OFF_TIPS, theme),
        start,
        acts,
        What::TurnOffTips,
    );
    let foot = div()
        .flex()
        .gap(px(6.0))
        .text_color(theme.text3)
        .child(check.text_color(theme.text3))
        .child(line("·", theme.text3, 11.0))
        .child(off.text_color(theme.text3));
    div()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(header(text::TITLE, true, start, acts, theme))
        .child(
            div()
                .flex()
                .flex_col()
                .gap(px(2.0))
                .child(line(text::PITCH, theme.text, 11.0))
                .child(line(text::PRIVACY, theme.text3, 11.0)),
        )
        .children(hidden_panels(read, start, acts, theme, cx))
        .child(steps)
        .child(foot)
}

fn step_button(
    button: &StepButton,
    start: &Entity<Start>,
    acts: &Acts,
    theme: &ChromeTheme,
) -> gpui::Div {
    let id = format!("start.button.{}", button.command);
    let mut pressed = small_button(id, button.title.clone(), theme);
    if button.disabled_reason.is_some() {
        pressed = pressed.text_color(theme.text3);
    } else {
        pressed = on_press(pressed, start, acts, What::Command(button.command.clone()));
    }
    let key = button.key.clone().map(|it| line(it, theme.text3, 10.5));
    let why = button.disabled_reason.clone().map(|it| line(it, theme.text3, 10.5));
    div()
        .flex()
        .flex_col()
        .gap(px(2.0))
        .child(div().flex().items_center().gap(px(6.0)).child(pressed).children(key))
        .children(why)
}

fn agent_step(
    read: &Start,
    facts: &Facts,
    start: &Entity<Start>,
    acts: &Acts,
    theme: &ChromeTheme,
    cx: &App,
) -> Vec<AnyElement> {
    let mut parts: Vec<AnyElement> = Vec::new();
    let shell = || {
        let it = small_button("start.shellOnly", text::SHELL_ONLY, theme);
        on_press(it, start, acts, What::ChooseAgent(text::SHELL_CHOICE.into())).into_any_element()
    };
    match text::agent_step(read.setup()) {
        AgentStep::Asking => parts.push(line(text::ASKING, theme.text3, 11.0).into_any_element()),
        AgentStep::NoneFound => {
            parts.push(line(text::NO_AGENT, theme.orange_text, 11.0).into_any_element());
            parts.push(shell());
        }
        AgentStep::NoAnswer => {
            parts.push(line(text::NO_ANSWER, theme.orange_text, 11.0).into_any_element());
            parts.push(shell());
        }
        AgentStep::Choose(choices) => {
            parts.push(line(text::NEW_TASK_STARTS, theme.text2, 11.0).into_any_element());
            let mut row = div().flex().flex_wrap().gap(px(4.0));
            for choice in choices {
                let picked = choice.value == facts.task_agent;
                let id = format!("start.agent.{}", choice.value);
                let it = small_button(id, choice.title.clone(), theme)
                    .when(picked, |it| it.bg(theme.row_selected).border_color(theme.accent));
                row = row.child(on_press(it, start, acts, What::ChooseAgent(choice.value)));
            }
            parts.push(row.into_any_element());
        }
    }
    for row in text::problems(read.setup(), read.home()) {
        let words = format!("{} — {}", row.title, row.detail);
        parts.push(line(words, theme.orange_text, 10.5).into_any_element());
    }
    if let Some(setup) = read.setup() {
        if setup.shell_answered {
            parts.push(line(text::PROBE_NOTE, theme.text3, 10.0).into_any_element());
        }
        let again = on_press(
            link("start.checkAgain", text::CHECK_AGAIN, theme),
            start,
            acts,
            What::CheckAgain,
        );
        let check = on_press(
            link("start.checkSetup", text::CHECK_SETUP, theme),
            start,
            acts,
            What::CheckSetup,
        );
        parts.push(div().flex().gap(px(10.0)).child(again).child(check).into_any_element());
    }
    let _ = cx;
    parts
}

fn done_card(
    read: &Start,
    acts: &Acts,
    start: &Entity<Start>,
    theme: &ChromeTheme,
    cx: &App,
) -> gpui::Div {
    let words = words(acts, cx);
    let mut ticks = div().flex().flex_wrap().gap(px(4.0));
    for panel in Panel::ALL.into_iter().filter(|it| it.toggle_key().is_some()) {
        let on = read.is_on(panel, cx);
        let id = format!("start.panel.{}", panel.name());
        let tick = div()
            .id(SharedString::from(id))
            .role(Role::CheckBox)
            .aria_label(SharedString::from(panel.title()))
            .aria_toggled(on.into())
            .flex()
            .gap(px(4.0))
            .w(px(96.0))
            .cursor_pointer()
            .child(line(if on { "☑" } else { "☐" }, theme.text, 11.0))
            .child(line(panel.title(), theme.text, 11.0));
        ticks = ticks.child(on_press(tick, start, acts, What::SetPanel(panel)));
    }
    let change = on_press(
        link("start.changeTheme", text::CHANGE_THEME, theme),
        start,
        acts,
        What::ChangeTheme,
    );
    let done = on_press(small_button("start.done", text::DONE, theme), start, acts, What::Close);
    div()
        .flex()
        .flex_col()
        .gap(px(8.0))
        .child(header(text::DONE_TITLE, false, start, acts, theme))
        .child(line(words.done_line(), theme.text2, 11.0))
        .children(hidden_panels(read, start, acts, theme, cx))
        .child(line(text::WHAT_YOU_USE, theme.text, 11.0))
        .child(ticks)
        .child(
            div()
                .flex()
                .gap(px(8.0))
                .child(line(text::theme_line(&read.theme(cx)), theme.text2, 10.5))
                .child(change),
        )
        .child(div().flex().child(done))
}

fn draw_tip(
    start: &Entity<Start>,
    acts: &Acts,
    theme: &ChromeTheme,
    cx: &mut App,
) -> Option<AnyElement> {
    let read = start.read(cx);
    let banner = read.banner()?.clone();
    let words = words(acts, cx);
    let permission = read.permission(cx);
    let offer = text::tip_offer(&banner, permission).map(|it| line(it, theme.text2, 11.0));
    let mut buttons = div().flex().items_center().gap(px(6.0));
    for button in text::tip_buttons(&banner, permission) {
        let it = small_button(button.id.clone(), button.title.clone(), theme);
        buttons = buttons.child(on_press(it, start, acts, What::Tip(button.action)));
    }
    let close = small_icon("tip.close", "×", text::CLOSE_TIP, theme);
    buttons = buttons.child(on_press(close, start, acts, What::Tip(TipAction::Dismiss)));
    let ground = theme.accent.opacity(if theme.is_dark { 0.14 } else { 0.10 });
    let tip = div()
        .id("tip")
        .role(Role::Banner)
        .aria_label(SharedString::from(words.tip(&banner)))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(10.0))
        .mx(px(10.0))
        .mt(px(6.0))
        .px(px(12.0))
        .py(px(6.0))
        .rounded(px(8.0))
        .bg(ground)
        .child(
            div()
                .flex()
                .flex_col()
                .flex_1()
                .min_w_0()
                .child(line(words.tip(&banner), theme.text, 11.5))
                .children(offer),
        )
        .child(buttons);
    Some(tip.into_any_element())
}
