//! The cards drawn.

use gpui::accesskit::Role;
use gpui::{
    AnyElement, Context, Div, Font, FontFeatures, FontWeight, Hsla, KeyDownEvent, MouseButton,
    MouseDownEvent, Render, SharedString, Stateful, Window, canvas, div, font, prelude::*, px,
};
use overterm_agents::attention::Mark;
use overterm_agents::inbox::{Answer, Card, Key, Offer};
use overterm_agents::question::Question;
use overterm_layout::TabId;
use overterm_window::{ChromeTheme, Icon, button, color, icon, panel_header, push, status, tip};

use crate::list::{Beside, FIRST, INBOX, List};

const KEYS: &str = "J K move · ↩ the marked one · A always · ⌫ no · X dismiss";

/// Each sign as it was written: `->` is no arrow to who has to read a command.
fn plain() -> Font {
    Font { features: FontFeatures::disable_ligatures(), ..font(overterm_fonts::TEXT) }
}

fn small(theme: &ChromeTheme) -> Div {
    div().text_size(px(11.0)).text_color(theme.text3)
}

impl List {
    fn header(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        let theme = &self.theme;
        let finished: Vec<TabId> = self.cards.finished().collect();
        let clear = (!finished.is_empty()).then(|| {
            let says = "Those that failed or are done, as if you had looked at each";
            push("Clear Finished", false, theme)
                .tooltip(tip(says, theme))
                .on_click(cx.listener(move |this, _, _, cx| this.let_go(finished.clone(), cx)))
        });
        let workspace = self.workspace.clone();
        let close = button("close the inbox", Icon::CLOSE, px(20.0), "Close", theme);
        let close = close.on_click(move |_, window, cx| {
            let _ = workspace.update(cx, |it, cx| it.close_aside(INBOX.id, window, cx));
        });
        panel_header(INBOX.name, "What waits for you, in every window", theme)
            .children(clear)
            .child(close)
    }

    fn card_drawn(
        &self,
        card: &Card<TabId>,
        is_highlighted: bool,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let beside = self.beside.get(&card.id)?;
        let (theme, tab) = (&self.theme, card.id);
        let (glyph, tone, state) = match card.mark {
            Mark::Waiting => (Icon::WAITS, theme.orange_text, "Waiting for you"),
            Mark::Failed => (Icon::FAILED, color(status::FAILED), "Failed"),
            Mark::Done | Mark::None => (Icon::DONE, theme.green_text, "Finished"),
        };
        let headline: SharedString = card.headline.clone().into();
        let head = div()
            .flex()
            .items_start()
            .gap(px(8.0))
            .child(div().pt(px(2.0)).child(icon(glyph, px(12.0), tone)))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .font_weight(FontWeight::SEMIBOLD)
                    .line_clamp(3)
                    .text_ellipsis()
                    .child(headline.clone()),
            );
        let now = cx.background_executor().now();
        let window = beside.window.map(|at| format!("Window {at}"));
        let place = [card.waited(now), window].into_iter().flatten().collect::<Vec<_>>();
        let group = beside.group.clone().map(|(name, color)| {
            let dot = div().flex_none().size(px(7.0)).rounded(px(2.0)).bg(color);
            div()
                .flex()
                .min_w_0()
                .items_center()
                .gap(px(4.0))
                .child(dot)
                .child(div().min_w_0().truncate().child(name))
        });
        let has_place = group.is_some() || !place.is_empty();
        let place = small(theme).flex().gap(px(8.0)).children(group).child(place.join(" · "));
        let tool = card.tool.clone().map(|tool| {
            let tool = div().font(plain()).line_clamp(2).child(tool);
            tool.text_size(px(11.5)).text_color(theme.text2)
        });
        let says = beside.says.map(|says| {
            div().text_size(px(11.5)).text_color(theme.orange_text).child(says).id("says")
        });
        let ring = if is_highlighted { theme.accent } else { gpui::transparent_black() };
        let press = cx.listener(move |this, event: &MouseDownEvent, window, cx| {
            this.highlight(tab, cx);
            window.focus(&this.focus, cx);
            window.prevent_default();
            if event.click_count == 2 {
                this.go(tab, cx);
            }
        });
        let drawn = div()
            .id(("card", tab.number()))
            .debug_selector(move || format!("card {}", tab.number()))
            .role(Role::ListItem)
            .aria_label(format!("{state}. {headline}"))
            .aria_selected(is_highlighted)
            .flex()
            .flex_none()
            .flex_col()
            .gap(px(8.0))
            .p(px(11.0))
            .rounded(px(9.0))
            .border_1()
            .border_color(ring)
            .bg(theme.row_selected)
            .on_mouse_down(MouseButton::Left, press)
            .child(head)
            .when(has_place, |it| it.child(place))
            .children(tool)
            .children(self.answers(card, beside, cx))
            .children(says)
            .child(self.offers(card, cx));
        Some(drawn.into_any_element())
    }

    /// What it asks, and the ways to answer.
    fn answers(
        &self,
        card: &Card<TabId>,
        beside: &Beside,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        let theme = &self.theme;
        let said =
            |says: &'static str| div().text_color(theme.text2).child(says).into_any_element();
        match &card.answer {
            Answer::None => Vec::new(),
            Answer::Tool => vec![said("Its yes and no are in its tab.")],
            Answer::InPane => {
                vec![said("What it asks can’t be answered from here: look in its tab.")]
            }
            Answer::Words(_) => {
                let Some((field, _)) = &beside.field else { return Vec::new() };
                let field = div()
                    .px(px(8.0))
                    .py(px(5.0))
                    .rounded(px(6.0))
                    .border_1()
                    .border_color(theme.menu_edge)
                    .bg(theme.term)
                    // Its presses are its own.
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .child(field.clone());
                vec![field.into_any_element()]
            }
            Answer::Question(question) => {
                let mut all: Vec<AnyElement> = Vec::new();
                all.extend(self.about(card.id, question, beside, cx));
                all.push(self.choices(card, question, beside, cx).into_any_element());
                all
            }
        }
    }

    /// The command or the change: twelve lines of it, and all as the person asks.
    fn about(
        &self,
        tab: TabId,
        question: &Question,
        beside: &Beside,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let theme = &self.theme;
        let all = &question.about;
        if all.is_empty() && !question.begins_above {
            return None;
        }
        let shown = if beside.is_open { all.len() } else { all.len().min(FIRST) };
        let above = question
            .begins_above
            .then(|| small(theme).child("It begins above what its screen shows"));
        let lines = all[..shown].iter().enumerate().map(|(at, line)| {
            let (sight, this) = (beside.sight.clone(), cx.weak_entity());
            // Whoever may take a yes has had each of them in sight.
            let seen = canvas(
                move |bounds, window, cx| {
                    let mask = window.content_mask().bounds;
                    let from_to = |it: gpui::Bounds<gpui::Pixels>| {
                        (f32::from(it.top()), f32::from(it.bottom()))
                    };
                    if sight.borrow_mut().see(at, from_to(bounds), from_to(mask)) {
                        cx.defer(move |cx| drop(this.update(cx, |_, cx| cx.notify())));
                    }
                },
                |_, (), _, _| (),
            );
            // A change has the number of its line before the sign.
            let sign = line.trim_start_matches(|it: char| it.is_ascii_digit() || it == ' ');
            let ink = match sign.chars().next() {
                Some('+') => theme.green_text,
                Some('-') => color(status::FAILED),
                _ => theme.text2,
            };
            let text = if line.is_empty() { " ".to_owned() } else { line.clone() };
            // Whole, over as many rows as it takes: a command that is cut hides
            // what is allowed with it.
            div().relative().text_color(ink).child(text).child(seen.absolute().inset_0())
        });
        let lines: Vec<Div> = lines.collect();
        let more = (all.len() > shown).then(|| {
            let count = all.len() - shown;
            let words =
                if count == 1 { "1 more line".into() } else { format!("{count} more lines") };
            div()
                .id(("more", tab.number()))
                .debug_selector(move || format!("more {}", tab.number()))
                .role(Role::Button)
                .aria_label(words.clone())
                .tab_index(0)
                .pt(px(4.0))
                .text_color(theme.accent_text)
                .cursor_pointer()
                .child(words)
                .on_click(cx.listener(move |this, _, _, cx| this.open(tab, cx)))
        });
        let lines = div().font(plain()).text_size(px(11.5)).children(lines);
        let block = div().p(px(8.0)).rounded(px(6.0)).bg(theme.term);
        let block = block.children(above).child(lines).children(more);
        Some(block.into_any_element())
    }

    /// The agent's own choices, each whole.
    fn choices(
        &self,
        card: &Card<TabId>,
        question: &Question,
        beside: &Beside,
        cx: &mut Context<Self>,
    ) -> Div {
        let tab = card.id;
        let is_going = beside.answering.is_some();
        let key = |number: u8| {
            let keys = [(Key::Answer, "↩"), (Key::Always, "A"), (Key::Deny, "⌫")];
            keys.into_iter().find(|(key, _)| card.choice(*key) == Some(number)).map(|it| it.1)
        };
        let one = |it: &overterm_agents::question::Choice| {
            let number = it.number;
            let can = self.may(card, number) && !is_going;
            let says = if is_going { "The answer is on its way" } else { "Read all of it first" };
            choice(it, key(number), can, &self.theme)
                .debug_selector(move || format!("choice {} {number}", tab.number()))
                .when(!can, |it| it.tooltip(tip(says, &self.theme)))
                .on_click(cx.listener(move |this, _, window, cx| {
                    this.choose(tab, number, window, cx);
                }))
        };
        let all: Vec<_> = question.choices.iter().map(one).collect();
        div().flex().flex_col().gap(px(4.0)).children(all)
    }

    fn offers(&self, card: &Card<TabId>, cx: &mut Context<Self>) -> Div {
        let (theme, tab) = (&self.theme, card.id);
        let dismiss = card.offers.contains(&Offer::Dismiss).then(|| {
            push("Dismiss", false, theme)
                .on_click(cx.listener(move |this, _, _, cx| this.let_go(vec![tab], cx)))
        });
        let open = push("Open Tab", false, theme)
            .on_click(cx.listener(move |this, _, _, cx| this.go(tab, cx)));
        div().flex().justify_end().gap(px(6.0)).children(dismiss).child(open)
    }
}

fn choice(
    it: &overterm_agents::question::Choice,
    key: Option<&'static str>,
    can: bool,
    theme: &ChromeTheme,
) -> Stateful<Div> {
    let (hovered, ring) = (theme.row_hovered, theme.accent);
    let is_first = it.is_marked && can;
    let ink: Hsla = match (can, is_first) {
        (false, _) => theme.text3,
        (_, true) => gpui::white(),
        _ => theme.text,
    };
    let key = key.map(|key| div().flex_none().opacity(0.7).child(key));
    div()
        .id(("choice", usize::from(it.number)))
        .role(Role::Button)
        .aria_label(match can {
            true => it.label.clone(),
            false => format!("{}, not to be taken yet", it.label),
        })
        .tab_index(0)
        .flex()
        .gap(px(8.0))
        .px(px(10.0))
        .py(px(5.0))
        .rounded(px(6.0))
        .border_1()
        .border_color(gpui::transparent_black())
        .focus_visible(move |style| style.border_color(ring))
        .bg(if is_first { theme.accent } else { theme.icon })
        .when(can && !is_first, |it| it.hover(move |style| style.bg(hovered)))
        .text_color(ink)
        .child(div().flex_none().child(format!("{}.", it.number)))
        // All of it: what is cut may say what is allowed.
        .child(div().flex_1().min_w_0().child(it.label.clone()))
        .children(key)
}

impl Render for List {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.theme;
        let highlighted = self.cards.highlighted().map(|it| it.id);
        let cards: Vec<Card<TabId>> = self.cards.cards().to_vec();
        let drawn: Vec<AnyElement> = cards
            .iter()
            .filter_map(|it| self.card_drawn(it, Some(it.id) == highlighted, cx))
            .collect();
        let is_empty = drawn.is_empty();
        let empty = is_empty.then(|| {
            let line = |words: &'static str| div().text_center().child(words);
            let more = "An agent that asks something, a command that failed or is done \
                        while you look elsewhere: it is here, from every window.";
            div()
                .flex()
                .flex_1()
                .flex_col()
                .items_center()
                .justify_center()
                .gap(px(6.0))
                .px(px(28.0))
                .child(line("Nothing is waiting for you").text_color(theme.text2))
                .child(small(&theme).child(line(more)))
        });
        let list = div()
            .id("cards")
            .role(Role::List)
            .aria_label("What waits for you")
            .flex()
            .flex_col()
            .flex_1()
            .min_h_0()
            .gap(px(8.0))
            .px(px(8.0))
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .children(drawn);
        let press = cx.listener(|this, _: &MouseDownEvent, window, cx| {
            window.focus(&this.focus, cx);
            window.prevent_default();
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .track_focus(&self.focus)
            .text_size(px(12.5))
            .text_color(theme.text)
            .on_mouse_down(MouseButton::Left, press)
            .on_key_down(cx.listener(|this, event: &KeyDownEvent, window, cx| {
                let is_own = this.focus.is_focused(window) && !event.keystroke.modifiers.modified();
                if is_own && this.key(&event.keystroke.key, window, cx) {
                    cx.stop_propagation();
                }
            }))
            .child(self.header(cx))
            .children(empty)
            .when(!is_empty, |it| it.child(list))
            .when(!is_empty, |it| it.child(small(&theme).px(px(12.0)).py(px(6.0)).child(KEYS)))
    }
}
