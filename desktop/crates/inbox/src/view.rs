//! The cards drawn.

use gpui::accesskit::Role;
use gpui::{
    AnyElement, Context, Div, FontWeight, KeyDownEvent, MouseButton, MouseDownEvent, Render,
    SharedString, Window, div, prelude::*, px,
};
use overterm_agents::attention::Mark;
use overterm_agents::inbox::{Answer, Card, Offer};
use overterm_layout::TabId;
use overterm_window::{
    ChromeTheme, Icon, button, color, icon, panel_header, plain, push, status, tip,
};

use crate::asked::elsewhere;
use crate::list::{Beside, INBOX, List};

const KEYS: &str = "J K move · ↩ the marked one · A always · ⌫ no · X dismiss";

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
            .children(self.answers(card, beside))
            .children(says)
            .child(self.offers(card, cx));
        Some(drawn.into_any_element())
    }

    /// What it asks, and the ways to answer.
    fn answers(&self, card: &Card<TabId>, beside: &Beside) -> Option<AnyElement> {
        let theme = &self.theme;
        if let Some(says) = elsewhere(&card.answer) {
            return Some(div().text_color(theme.text2).child(says).into_any_element());
        }
        match &card.answer {
            Answer::Words(_) => {
                let (field, _) = beside.field.as_ref()?;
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
                Some(field.into_any_element())
            }
            _ => Some(beside.asked.as_ref()?.0.clone().into_any_element()),
        }
    }

    fn offers(&self, card: &Card<TabId>, cx: &mut Context<Self>) -> Div {
        let (theme, tab) = (&self.theme, card.id);
        let dismiss = card.offers.contains(&Offer::Dismiss).then(|| {
            push("Dismiss", false, theme)
                .on_click(cx.listener(move |this, _, _, cx| this.let_go(vec![tab], cx)))
        });
        let shows = self.left_behind.clone().filter(|_| card.offers.contains(&Offer::LeftBehind));
        let shows = shows.map(|shows| {
            push("Show", false, theme)
                .debug_selector(move || format!("left behind {}", tab.number()))
                .on_click(cx.listener(move |this, _, window, cx| {
                    // It is before the person then: the card has said its word.
                    this.let_go(vec![tab], cx);
                    shows(tab, window, cx);
                }))
        });
        let why = self.asks_why.clone().filter(|_| card.offers.contains(&Offer::AskWhy));
        let why = why.map(|why| {
            push("Ask Why", false, theme)
                .debug_selector(move || format!("ask why {}", tab.number()))
                .on_click(move |_, window, cx| why(tab, window, cx))
        });
        let mends = self.mends.clone().filter(|_| card.offers.contains(&Offer::Checks));
        let (log, fix) = mends
            .map(|(log, fix)| {
                let log = push("Show Log", false, theme)
                    .debug_selector(move || format!("ci log {}", tab.number()))
                    .on_click(move |_, window, cx| log(tab, window, cx));
                let fix = push("Ask Agent to Fix It", false, theme)
                    .debug_selector(move || format!("ci fix {}", tab.number()))
                    .on_click(move |_, window, cx| fix(tab, window, cx));
                (log, fix)
            })
            .unzip();
        let open = push("Open Tab", false, theme)
            .on_click(cx.listener(move |this, _, _, cx| this.go(tab, cx)));
        let row = div().flex().flex_wrap().justify_end().gap(px(6.0));
        row.children(dismiss).children(shows).children(why).children(log).children(fix).child(open)
    }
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
